//! Read-only startup inspection with explicit, reversible enable/disable.
//!
//! ClearWin reads the per-user and machine `Run` keys plus both Startup folders.
//! It never deletes a startup entry. Enabling or disabling writes the same
//! `StartupApproved` status that Windows Task Manager uses, and only after the
//! user confirms the change in the interface.
//!
//! Scheduled tasks, services, and logon scripts are deliberately out of scope:
//! they are not startup entries in the Task Manager sense and are never
//! modified by this module.
//!
//! Publisher and description strings come from the executable's version
//! resource. When a resource is missing, the field is reported as unavailable
//! rather than guessed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};
use crate::scanner::display_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartupSource {
    RunUser,
    RunUser32,
    RunMachine,
    RunMachine32,
    StartupFolderUser,
    StartupFolderCommon,
}

impl StartupSource {
    pub const ALL: [Self; 6] = [
        Self::RunUser,
        Self::RunUser32,
        Self::RunMachine,
        Self::RunMachine32,
        Self::StartupFolderUser,
        Self::StartupFolderCommon,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::RunUser => "run-user",
            Self::RunUser32 => "run-user-32",
            Self::RunMachine => "run-machine",
            Self::RunMachine32 => "run-machine-32",
            Self::StartupFolderUser => "startup-folder-user",
            Self::StartupFolderCommon => "startup-folder-common",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::RunUser => "Current user · Run key",
            Self::RunUser32 => "Current user · 32-bit Run key",
            Self::RunMachine => "All users · Run key",
            Self::RunMachine32 => "All users · 32-bit Run key",
            Self::StartupFolderUser => "Current user · Startup folder",
            Self::StartupFolderCommon => "All users · Startup folder",
        }
    }

    pub const fn scope(self) -> &'static str {
        match self {
            Self::RunUser | Self::RunUser32 | Self::StartupFolderUser => "USER",
            Self::RunMachine | Self::RunMachine32 | Self::StartupFolderCommon => "MACHINE",
        }
    }

    pub const fn is_startup_folder(self) -> bool {
        matches!(self, Self::StartupFolderUser | Self::StartupFolderCommon)
    }
}

/// One startup item discovered on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupEntry {
    /// Stable identifier used by the interface. Derived from the source and the
    /// registry value name (or shortcut file name).
    pub id: String,
    /// Human-readable name. For registry entries this is the value name; for
    /// shortcuts it is the file stem.
    pub name: String,
    /// Exact registry value name or shortcut file name. Used only to write the
    /// matching StartupApproved status; it is never used as an arbitrary path.
    pub value_name: String,
    /// Full command line for `Run` entries, or the shortcut path.
    pub command: String,
    /// Parsed executable for `Run` entries, or the resolved shortcut target.
    pub executable: Option<PathBuf>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub source: StartupSource,
    /// Registry key or folder that contains the entry.
    pub location: String,
    pub enabled: bool,
    /// `None` when the command could not be resolved to a single executable.
    pub target_exists: Option<bool>,
    pub note: Option<String>,
}

impl StartupEntry {
    pub fn scope_label(&self) -> &'static str {
        self.source.scope()
    }
}

/// Result of one startup inspection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupReport {
    pub entries: Vec<StartupEntry>,
    /// Locations that could not be read. They are reported instead of hidden.
    pub warnings: Vec<String>,
    /// Number of Run keys and Startup folders that were available.
    pub sources_read: usize,
}

impl StartupReport {
    pub fn enabled_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.enabled).count()
    }

    pub fn disabled_count(&self) -> usize {
        self.entries.len() - self.enabled_count()
    }
}

/// Inspect startup entries on this machine.
pub fn detect() -> StartupReport {
    #[cfg(windows)]
    {
        windows::detect()
    }
    #[cfg(not(windows))]
    {
        StartupReport {
            warnings: vec!["Startup inspection is only available on Windows.".to_string()],
            ..StartupReport::default()
        }
    }
}

/// Enable or disable an entry through Windows' own StartupApproved status.
///
/// The startup entry itself is never deleted or rewritten. Only the approval
/// value that Task Manager also uses is changed, and the result is read back to
/// confirm that Windows stored it.
pub fn set_enabled(entry: &StartupEntry, enabled: bool) -> Result<()> {
    if entry.value_name.trim().is_empty() {
        return Err(CoreError::Startup(
            "This startup entry has no registry value name to update.".to_string(),
        ));
    }

    #[cfg(windows)]
    {
        windows::set_enabled(entry, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (entry, enabled);
        Err(CoreError::Startup(
            "Startup changes are only available on Windows.".to_string(),
        ))
    }
}

/// Extract the executable from a Windows command line without interpreting the
/// rest of the line. Quoted paths are taken up to the closing quote; unquoted
/// paths are taken through the first `.exe` so spaces in a path remain intact.
pub fn command_executable(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let candidate = if let Some(rest) = trimmed.strip_prefix('"') {
        match rest.find('"') {
            Some(end) => &rest[..end],
            None => rest,
        }
    } else {
        let lower = trimmed.to_ascii_lowercase();
        match lower.find(".exe") {
            Some(end) => &trimmed[..end + 4],
            None => trimmed.split_whitespace().next().unwrap_or(""),
        }
    };

    let candidate = candidate.trim();
    if candidate.is_empty() {
        None
    } else {
        Some(PathBuf::from(candidate))
    }
}

/// Decode a `StartupApproved` binary value. Missing values mean enabled; the
/// first byte is even when enabled and odd when disabled.
pub fn enabled_from_blob(blob: Option<&[u8]>) -> bool {
    match blob {
        Some(bytes) if !bytes.is_empty() => bytes[0].is_multiple_of(2),
        _ => true,
    }
}

/// The 12-byte value written by Task Manager when enabling or disabling.
pub fn approval_blob(enabled: bool) -> [u8; 12] {
    let mut blob = [0u8; 12];
    blob[0] = if enabled { 2 } else { 3 };
    blob
}

pub fn entry_id(source: StartupSource, value_name: &str) -> String {
    format!("{}:{}", source.id(), value_name)
}

pub(crate) fn make_run_entry(
    source: StartupSource,
    name: &str,
    command: &str,
    approved: Option<&[u8]>,
) -> StartupEntry {
    let expanded = expand_environment(command);
    let executable = command_executable(&expanded);
    let publisher = executable
        .as_deref()
        .and_then(|path| file_version_value(path, "CompanyName"));
    let description = executable
        .as_deref()
        .and_then(|path| file_version_value(path, "FileDescription"));
    let target_exists = executable.as_ref().map(|path| path.is_file());

    let note = match target_exists {
        Some(false) => Some("The executable was not found at this location.".to_string()),
        None => Some("The command line could not be resolved to a single executable.".to_string()),
        Some(true) => None,
    };

    StartupEntry {
        id: entry_id(source, name),
        name: name.to_string(),
        value_name: name.to_string(),
        command: command.to_string(),
        executable,
        publisher,
        description,
        source,
        location: source_location(source),
        enabled: enabled_from_blob(approved),
        target_exists,
        note,
    }
}

pub(crate) fn make_folder_entry(
    source: StartupSource,
    folder: &Path,
    file_name: &str,
    file_path: &Path,
    approved: Option<&[u8]>,
    target: Option<PathBuf>,
) -> StartupEntry {
    let display_name = Path::new(file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());

    let publisher = target
        .as_deref()
        .and_then(|path| file_version_value(path, "CompanyName"));
    let description = target
        .as_deref()
        .and_then(|path| file_version_value(path, "FileDescription"));
    let target_exists = target.as_ref().map(|path| path.is_file());

    let note = match (&target, target_exists) {
        (None, _) => Some(
            "The shortcut target could not be resolved; the shortcut file itself is shown."
                .to_string(),
        ),
        (Some(_), Some(false)) => Some("The shortcut target was not found.".to_string()),
        _ => None,
    };

    StartupEntry {
        id: entry_id(source, file_name),
        name: display_name,
        value_name: file_name.to_string(),
        command: display_path(file_path),
        executable: target,
        publisher,
        description,
        source,
        location: display_path(folder),
        enabled: enabled_from_blob(approved),
        target_exists,
        note,
    }
}

fn source_location(source: StartupSource) -> String {
    match source {
        StartupSource::RunUser => {
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run".to_string()
        }
        StartupSource::RunUser32 => {
            r"HKEY_CURRENT_USER\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
                .to_string()
        }
        StartupSource::RunMachine => {
            r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Run".to_string()
        }
        StartupSource::RunMachine32 => {
            r"HKEY_LOCAL_MACHINE\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
                .to_string()
        }
        StartupSource::StartupFolderUser | StartupSource::StartupFolderCommon => String::new(),
    }
}

fn expand_environment(text: &str) -> String {
    #[cfg(windows)]
    {
        windows::expand_environment(text).unwrap_or_else(|| text.to_string())
    }
    #[cfg(not(windows))]
    {
        text.to_string()
    }
}

fn file_version_value(path: &Path, key: &str) -> Option<String> {
    #[cfg(windows)]
    {
        windows::file_version_value(path, key)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, key);
        None
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
        ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY,
        REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
        RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::core::GUID;

    use super::*;
    use crate::safety;

    const RUN_USER: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_USER_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const RUN_MACHINE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_MACHINE_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED_RUN: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const APPROVED_RUN32: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
    const APPROVED_FOLDER: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

    pub fn detect() -> StartupReport {
        let mut report = StartupReport::default();

        for source in [
            StartupSource::RunUser,
            StartupSource::RunUser32,
            StartupSource::RunMachine,
            StartupSource::RunMachine32,
        ] {
            let (root, run_key, approved_key) = run_target(source);
            match read_run_values(root, run_key) {
                Ok(values) => {
                    report.sources_read += 1;
                    for (name, command) in values {
                        let approved = match read_approved(root, approved_key, &name) {
                            Ok(value) => value,
                            Err(error) => {
                                report
                                    .warnings
                                    .push(format!("{} · {name}: {error}", source.label()));
                                None
                            }
                        };
                        report.entries.push(make_run_entry(
                            source,
                            &name,
                            &command,
                            approved.as_deref(),
                        ));
                    }
                }
                Err(error) => report
                    .warnings
                    .push(format!("{} could not be read: {error}", source.label())),
            }
        }

        for (source, folder) in startup_folders() {
            if !folder.is_dir() {
                continue;
            }
            report.sources_read += 1;
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) => {
                    report.warnings.push(format!(
                        "{} could not be read: {error}",
                        display_path(&folder)
                    ));
                    continue;
                }
            };

            for entry in entries.flatten() {
                let path = entry.path();
                if safety::is_reparse_point(&path) || !path.is_file() {
                    continue;
                }
                let file_name = match path.file_name() {
                    Some(name) => name.to_string_lossy().into_owned(),
                    None => continue,
                };
                if file_name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }

                let target = if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
                {
                    resolve_shortcut(&path)
                } else {
                    Some(path.clone())
                };

                let approved =
                    match read_approved(approval_root(source), APPROVED_FOLDER, &file_name) {
                        Ok(value) => value,
                        Err(error) => {
                            report
                                .warnings
                                .push(format!("{} · {file_name}: {error}", display_path(&folder)));
                            None
                        }
                    };

                report.entries.push(make_folder_entry(
                    source,
                    &folder,
                    &file_name,
                    &path,
                    approved.as_deref(),
                    target,
                ));
            }
        }

        report.entries.sort_by(|left, right| {
            right
                .enabled
                .cmp(&left.enabled)
                .then_with(|| {
                    left.name
                        .to_ascii_lowercase()
                        .cmp(&right.name.to_ascii_lowercase())
                })
                .then_with(|| left.id.cmp(&right.id))
        });

        report
    }

    pub fn set_enabled(entry: &StartupEntry, enabled: bool) -> Result<()> {
        let (root, approved_key) = approval_target(entry.source);
        write_approved(
            root,
            approved_key,
            &entry.value_name,
            &approval_blob(enabled),
        )?;

        let stored = read_approved(root, approved_key, &entry.value_name)?;
        match stored {
            Some(blob) if enabled_from_blob(Some(&blob)) == enabled => Ok(()),
            _ => Err(CoreError::Startup(
                "Windows did not store the new startup status.".to_string(),
            )),
        }
    }

    fn run_target(source: StartupSource) -> (HKEY, &'static str, &'static str) {
        match source {
            StartupSource::RunUser => (HKEY_CURRENT_USER, RUN_USER, APPROVED_RUN),
            StartupSource::RunUser32 => (HKEY_CURRENT_USER, RUN_USER_32, APPROVED_RUN32),
            StartupSource::RunMachine => (HKEY_LOCAL_MACHINE, RUN_MACHINE, APPROVED_RUN),
            StartupSource::RunMachine32 => (HKEY_LOCAL_MACHINE, RUN_MACHINE_32, APPROVED_RUN32),
            StartupSource::StartupFolderUser | StartupSource::StartupFolderCommon => {
                unreachable!("startup folders are not Run keys")
            }
        }
    }

    fn approval_target(source: StartupSource) -> (HKEY, &'static str) {
        match source {
            StartupSource::RunUser => (HKEY_CURRENT_USER, APPROVED_RUN),
            StartupSource::RunUser32 => (HKEY_CURRENT_USER, APPROVED_RUN32),
            StartupSource::RunMachine => (HKEY_LOCAL_MACHINE, APPROVED_RUN),
            StartupSource::RunMachine32 => (HKEY_LOCAL_MACHINE, APPROVED_RUN32),
            StartupSource::StartupFolderUser => (HKEY_CURRENT_USER, APPROVED_FOLDER),
            StartupSource::StartupFolderCommon => (HKEY_LOCAL_MACHINE, APPROVED_FOLDER),
        }
    }

    fn approval_root(source: StartupSource) -> HKEY {
        match source {
            StartupSource::StartupFolderCommon => HKEY_LOCAL_MACHINE,
            _ => HKEY_CURRENT_USER,
        }
    }

    fn startup_folders() -> Vec<(StartupSource, PathBuf)> {
        let mut folders = Vec::new();
        if let Some(appdata) = env::var_os("APPDATA") {
            folders.push((
                StartupSource::StartupFolderUser,
                PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
            ));
        }
        let program_data = env::var_os("ProgramData").map(PathBuf::from).or_else(|| {
            env::var_os("SystemDrive").map(|drive| PathBuf::from(drive).join("ProgramData"))
        });
        if let Some(program_data) = program_data {
            folders.push((
                StartupSource::StartupFolderCommon,
                program_data.join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
            ));
        }
        folders
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn decode_utf16(bytes: &[u16]) -> String {
        String::from_utf16_lossy(bytes)
            .trim_end_matches('\0')
            .to_string()
    }

    fn error_for(code: u32, action: &str) -> CoreError {
        if code == ERROR_ACCESS_DENIED {
            CoreError::Startup(format!(
                "{action}: Windows denied access. Machine-wide startup entries require administrator permission."
            ))
        } else {
            CoreError::Startup(format!(
                "{action}: {} (Windows error {code})",
                std::io::Error::from_raw_os_error(code as i32)
            ))
        }
    }

    fn read_run_values(root: HKEY, subkey: &str) -> Result<Vec<(String, String)>> {
        let mut key: HKEY = null_mut();
        let status = unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ, &mut key) };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(Vec::new());
        }
        if status != ERROR_SUCCESS {
            return Err(error_for(status, "Could not open the Run key"));
        }

        let mut values = Vec::new();
        let mut index = 0u32;
        loop {
            let mut name_buffer = vec![0u16; 16_384];
            let mut name_length = name_buffer.len() as u32;
            let mut kind = 0u32;
            let mut data_buffer = vec![0u8; 65_536];
            let mut data_length = data_buffer.len() as u32;

            let status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    name_buffer.as_mut_ptr(),
                    &mut name_length,
                    null(),
                    &mut kind,
                    data_buffer.as_mut_ptr(),
                    &mut data_length,
                )
            };

            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;

            if status == ERROR_MORE_DATA {
                tracing::debug!("skipping an oversized startup registry value");
                continue;
            }
            if status != ERROR_SUCCESS {
                unsafe { RegCloseKey(key) };
                return Err(error_for(status, "Could not read the Run key"));
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                continue;
            }

            let name = decode_utf16(&name_buffer[..name_length as usize]);
            let value_bytes = &data_buffer[..(data_length as usize).min(data_buffer.len())];
            let value_units: Vec<u16> = value_bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            let value = decode_utf16(&value_units);
            if !name.is_empty() {
                values.push((name, value));
            }
        }

        unsafe { RegCloseKey(key) };
        values.sort_by(|left, right| {
            left.0
                .to_ascii_lowercase()
                .cmp(&right.0.to_ascii_lowercase())
        });
        Ok(values)
    }

    fn read_approved(root: HKEY, subkey: &str, value_name: &str) -> Result<Option<Vec<u8>>> {
        let mut key: HKEY = null_mut();
        let status = unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ, &mut key) };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(error_for(status, "Could not open StartupApproved"));
        }

        let value_wide = wide(value_name);
        let mut kind = 0u32;
        let mut length = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                value_wide.as_ptr(),
                null(),
                &mut kind,
                null_mut(),
                &mut length,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            unsafe { RegCloseKey(key) };
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            unsafe { RegCloseKey(key) };
            return Err(error_for(status, "Could not read StartupApproved"));
        }
        if length == 0 {
            unsafe { RegCloseKey(key) };
            return Ok(None);
        }

        let mut data = vec![0u8; length as usize];
        let mut read_length = length;
        let status = unsafe {
            RegQueryValueExW(
                key,
                value_wide.as_ptr(),
                null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut read_length,
            )
        };
        unsafe { RegCloseKey(key) };
        if status != ERROR_SUCCESS {
            return Err(error_for(status, "Could not read StartupApproved"));
        }
        data.truncate(read_length as usize);
        Ok(Some(data))
    }

    fn write_approved(root: HKEY, subkey: &str, value_name: &str, data: &[u8]) -> Result<()> {
        let mut key: HKEY = null_mut();
        let mut disposition = 0u32;
        let status = unsafe {
            RegCreateKeyExW(
                root,
                wide(subkey).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(error_for(
                status,
                "Could not open StartupApproved for writing",
            ));
        }

        let value_wide = wide(value_name);
        let status = unsafe {
            RegSetValueExW(
                key,
                value_wide.as_ptr(),
                0,
                REG_BINARY,
                data.as_ptr(),
                data.len() as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        if status != ERROR_SUCCESS {
            return Err(error_for(status, "Could not save the startup status"));
        }
        Ok(())
    }

    pub fn expand_environment(text: &str) -> Option<String> {
        let source = wide(text);
        let needed = unsafe { ExpandEnvironmentStringsW(source.as_ptr(), null_mut(), 0) };
        if needed == 0 {
            return None;
        }
        let mut buffer = vec![0u16; needed as usize];
        let written =
            unsafe { ExpandEnvironmentStringsW(source.as_ptr(), buffer.as_mut_ptr(), needed) };
        if written == 0 || written > needed {
            return None;
        }
        Some(decode_utf16(&buffer[..written.saturating_sub(1) as usize]))
    }

    // ---------------------------------------------------------------------
    // Version resources
    // ---------------------------------------------------------------------

    pub fn file_version_value(path: &Path, key: &str) -> Option<String> {
        let file = wide(&path.to_string_lossy());
        let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), null_mut()) };
        if size == 0 {
            return None;
        }

        let mut block = vec![0u8; size as usize];
        let loaded = unsafe {
            GetFileVersionInfoW(file.as_ptr(), 0, size, block.as_mut_ptr() as *mut c_void)
        };
        if loaded == 0 {
            return None;
        }

        let mut translations: *mut c_void = null_mut();
        let mut translation_length = 0u32;
        let translation_query = wide(r"\VarFileInfo\Translation");
        let found = unsafe {
            VerQueryValueW(
                block.as_ptr() as *const c_void,
                translation_query.as_ptr(),
                &mut translations,
                &mut translation_length,
            )
        };
        if found == 0 || translations.is_null() || translation_length < 4 {
            return None;
        }

        let words = unsafe {
            std::slice::from_raw_parts(
                translations as *const u16,
                (translation_length as usize) / 2,
            )
        };

        for pair in words.as_chunks::<2>().0 {
            let query = wide(&format!(
                r"\StringFileInfo\{:04x}{:04x}\{key}",
                pair[0], pair[1]
            ));
            let mut value: *mut c_void = null_mut();
            let mut value_length = 0u32;
            let found = unsafe {
                VerQueryValueW(
                    block.as_ptr() as *const c_void,
                    query.as_ptr(),
                    &mut value,
                    &mut value_length,
                )
            };
            if found == 0 || value.is_null() || value_length == 0 {
                continue;
            }
            let text =
                unsafe { std::slice::from_raw_parts(value as *const u16, value_length as usize) };
            let text = decode_utf16(text);
            if !text.trim().is_empty() {
                return Some(text.trim().to_string());
            }
        }

        None
    }

    // ---------------------------------------------------------------------
    // Shell shortcuts
    // ---------------------------------------------------------------------

    type HResult = i32;

    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    const RPC_E_CHANGED_MODE: HResult = 0x8001_0106u32 as HResult;

    #[repr(C)]
    struct IShellLinkWVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_path:
            unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HResult,
    }

    #[repr(C)]
    struct IShellLinkW {
        vtable: *const IShellLinkWVtbl,
    }

    #[repr(C)]
    struct IPersistFileVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_class_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HResult,
        is_dirty: unsafe extern "system" fn(*mut c_void) -> HResult,
        load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HResult,
    }

    #[repr(C)]
    struct IPersistFile {
        vtable: *const IPersistFileVtbl,
    }

    fn resolve_shortcut(path: &Path) -> Option<PathBuf> {
        let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        let should_uninitialize = initialized == 0 || initialized == 1;
        if initialized < 0 && initialized != RPC_E_CHANGED_MODE {
            return None;
        }

        let result = resolve_shortcut_inner(path);

        if should_uninitialize {
            unsafe { CoUninitialize() };
        }
        result
    }

    fn resolve_shortcut_inner(path: &Path) -> Option<PathBuf> {
        let mut link: *mut c_void = null_mut();
        let created = unsafe {
            CoCreateInstance(
                &CLSID_SHELL_LINK,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ISHELL_LINK_W,
                &mut link,
            )
        };
        if created < 0 || link.is_null() {
            return None;
        }

        let shell = unsafe { &*(link as *const IShellLinkW) };
        let mut persist: *mut c_void = null_mut();
        let queried =
            unsafe { ((*shell.vtable).query_interface)(link, &IID_IPERSIST_FILE, &mut persist) };
        if queried < 0 || persist.is_null() {
            unsafe { ((*shell.vtable).release)(link) };
            return None;
        }

        let persist_file = unsafe { &*(persist as *const IPersistFile) };
        let path_wide = wide(&path.to_string_lossy());
        let loaded = unsafe { ((*persist_file.vtable).load)(persist, path_wide.as_ptr(), 0) };
        if loaded < 0 {
            unsafe {
                ((*persist_file.vtable).release)(persist);
                ((*shell.vtable).release)(link);
            }
            return None;
        }

        let mut buffer = vec![0u16; 32_768];
        let got_path = unsafe {
            ((*shell.vtable).get_path)(
                link,
                buffer.as_mut_ptr(),
                buffer.len() as i32,
                null_mut(),
                0,
            )
        };
        unsafe {
            ((*persist_file.vtable).release)(persist);
            ((*shell.vtable).release)(link);
        }
        if got_path < 0 {
            return None;
        }

        let length = buffer
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(buffer.len());
        let text = String::from_utf16_lossy(&buffer[..length]);
        let text = text.trim();
        if text.is_empty() {
            return None;
        }

        let target = PathBuf::from(text);
        if target.is_absolute() {
            Some(target)
        } else {
            path.parent().map(|parent| parent.join(&target))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_file(path: &Path, bytes: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn extracts_quoted_and_unquoted_executables() {
        assert_eq!(
            command_executable(r#""C:\Program Files\App\app.exe" --background"#),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            command_executable(r"C:\Program Files\App\app.exe -minimized"),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            command_executable("rundll32.exe shell32.dll,Control_RunDLL"),
            Some(PathBuf::from("rundll32.exe"))
        );
        assert_eq!(command_executable("   "), None);
    }

    #[test]
    fn decodes_startup_approved_state() {
        assert!(enabled_from_blob(None));
        assert!(enabled_from_blob(Some(&[2, 0, 0, 0])));
        assert!(enabled_from_blob(Some(&[4, 0, 0, 0])));
        assert!(enabled_from_blob(Some(&[6, 0, 0, 0])));
        assert!(!enabled_from_blob(Some(&[3, 0, 0, 0])));
        assert!(!enabled_from_blob(Some(&[5, 0, 0, 0])));
    }

    #[test]
    fn writes_the_documented_approval_values() {
        assert_eq!(approval_blob(true)[0], 2);
        assert_eq!(approval_blob(false)[0], 3);
        assert_eq!(approval_blob(true).len(), 12);
        assert_eq!(approval_blob(false)[1..], [0u8; 11]);
    }

    #[test]
    fn run_entries_report_real_targets_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("app.exe");
        write_file(&executable, 4);

        let present = make_run_entry(
            StartupSource::RunUser,
            "Example",
            &format!("\"{}\" /background", executable.display()),
            Some(&approval_blob(true)),
        );
        assert!(present.enabled);
        assert_eq!(present.executable, Some(executable.clone()));
        assert_eq!(present.target_exists, Some(true));
        assert_eq!(present.id, "run-user:Example");
        assert_eq!(present.scope_label(), "USER");
        assert!(present.note.is_none());

        let missing = make_run_entry(
            StartupSource::RunMachine,
            "Gone",
            r#""C:\missing\gone.exe""#,
            Some(&approval_blob(false)),
        );
        assert!(!missing.enabled);
        assert_eq!(missing.target_exists, Some(false));
        assert!(missing.note.unwrap().contains("not found"));
    }

    #[test]
    fn shortcut_entries_keep_unresolved_targets_honest() {
        let dir = tempfile::tempdir().unwrap();
        let shortcut = dir.path().join("Example.lnk");
        write_file(&shortcut, 4);

        let unresolved = make_folder_entry(
            StartupSource::StartupFolderUser,
            dir.path(),
            "Example.lnk",
            &shortcut,
            None,
            None,
        );
        assert_eq!(unresolved.name, "Example");
        assert_eq!(unresolved.target_exists, None);
        assert!(
            unresolved
                .note
                .as_ref()
                .unwrap()
                .contains("could not be resolved")
        );
        assert_eq!(unresolved.scope_label(), "USER");
    }

    #[test]
    fn source_metadata_is_explicit() {
        assert_eq!(StartupSource::RunMachine.scope(), "MACHINE");
        assert_eq!(StartupSource::RunUser32.scope(), "USER");
        assert!(StartupSource::StartupFolderCommon.is_startup_folder());
        assert!(!StartupSource::RunUser.is_startup_folder());
        assert_eq!(
            entry_id(StartupSource::StartupFolderUser, "App.lnk"),
            "startup-folder-user:App.lnk"
        );
    }

    #[test]
    fn report_counts_only_real_states() {
        let entries = vec![
            StartupEntry {
                enabled: true,
                ..blank_entry()
            },
            StartupEntry {
                enabled: false,
                ..blank_entry()
            },
            StartupEntry {
                enabled: false,
                ..blank_entry()
            },
        ];
        let report = StartupReport {
            entries,
            ..StartupReport::default()
        };
        assert_eq!(report.enabled_count(), 1);
        assert_eq!(report.disabled_count(), 2);
    }

    fn blank_entry() -> StartupEntry {
        StartupEntry {
            id: String::new(),
            name: String::new(),
            value_name: String::new(),
            command: String::new(),
            executable: None,
            publisher: None,
            description: None,
            source: StartupSource::RunUser,
            location: String::new(),
            enabled: true,
            target_exists: None,
            note: None,
        }
    }
}
