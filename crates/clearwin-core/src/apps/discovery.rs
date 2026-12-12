//! Real application discovery and management data for the Applications page.
//!
//! This module reads what Windows actually records about installed software:
//! per-user and machine uninstall registry keys (both 64-bit and 32-bit views),
//! the per-user MSIX/UWP package repository, and executable folders inside the
//! standard per-user programs directory that Windows does not track at all. It
//! never invents an application, never treats a missing value as zero, and never
//! guesses an install path.
//!
//! Discovery is read-only. Uninstall commands are only launched after the user
//! approves the official Windows mechanism in the interface. Leftover scanning
//! only proposes reviewed candidates; no directory is ever removed implicitly.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::WalkDir;

use super::{AppKind, AppRoots};

/// How Windows knows about the installation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InstallKind {
    #[default]
    Win32,
    Store,
    Portable,
}

impl InstallKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Win32 => "Win32",
            Self::Store => "Microsoft Store",
            Self::Portable => "Portable",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Win32 => "win32",
            Self::Store => "store",
            Self::Portable => "portable",
        }
    }
}

/// Whether the install is visible to the current user only or to everyone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InstallScope {
    #[default]
    CurrentUser,
    AllUsers,
}

impl InstallScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CurrentUser => "Current user",
            Self::AllUsers => "All users",
        }
    }
}

/// Truthful status of a record. Unavailable information is not an error by
/// itself; only a known path that is gone, or missing uninstall data, is noted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppStatus {
    Ready,
    MissingPath,
    Incomplete,
}

impl AppStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ready => "READY",
            Self::MissingPath => "PATH MISSING",
            Self::Incomplete => "INCOMPLETE",
        }
    }
}

/// The official Windows uninstall mechanism recorded for an application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallKind {
    Command,
    Msi { product: String },
    Store { package: String },
}

/// Uninstall information exactly as Windows stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallInfo {
    pub kind: UninstallKind,
    /// The command shown to the user. It is never run as a shell string.
    pub display: String,
}

impl UninstallInfo {
    pub fn usable(&self) -> bool {
        match &self.kind {
            UninstallKind::Command => !self.display.trim().is_empty(),
            UninstallKind::Msi { product } => !product.is_empty(),
            UninstallKind::Store { package } => !package.is_empty(),
        }
    }
}

/// One application discovered on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    /// `YYYY-MM-DD` only when Windows recorded a valid date.
    pub install_date: Option<String>,
    /// Bytes reported by Windows (`EstimatedSize`). `None` is unavailable, not 0.
    pub estimated_size: Option<u64>,
    pub kind: InstallKind,
    pub scope: InstallScope,
    /// Human-readable architecture label when Windows records one.
    pub architecture: Option<String>,
    /// Where this record came from, e.g. `Registry · current user · 64-bit`.
    pub source: String,
    /// Executable, image, or package logo used for the application icon.
    pub icon_source: Option<PathBuf>,
    pub uninstall: Option<UninstallInfo>,
    pub status: AppStatus,
    pub status_note: Option<String>,
    /// Supported cache-cleanup profile, when ClearWin can clean this app.
    pub supported: Option<AppKind>,
    /// Existing cache-only folders for a supported application.
    pub cache_roots: Vec<PathBuf>,
    pub running: bool,
}

impl Application {
    pub fn search_matches(&self, query: &str) -> bool {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return true;
        }
        let haystack = format!(
            "{} {} {} {} {}",
            self.name,
            self.publisher.as_deref().unwrap_or(""),
            self.version.as_deref().unwrap_or(""),
            self.install_location
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            self.kind.label()
        )
        .to_ascii_lowercase();
        query.split_whitespace().all(|term| haystack.contains(term))
    }

    pub fn size_bytes(&self) -> Option<u64> {
        self.estimated_size.filter(|bytes| *bytes > 0)
    }

    pub fn has_cleanup(&self) -> bool {
        self.supported.is_some() && !self.cache_roots.is_empty() && !self.running
    }
}

/// Which records the interface shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppFilter {
    All,
    Win32,
    Store,
    Portable,
    Large,
    Cleanup,
}

impl AppFilter {
    pub const fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Win32 => "win32",
            Self::Store => "store",
            Self::Portable => "portable",
            Self::Large => "large",
            Self::Cleanup => "cleanup",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "win32" => Self::Win32,
            "store" => Self::Store,
            "portable" => Self::Portable,
            "large" => Self::Large,
            "cleanup" => Self::Cleanup,
            _ => Self::All,
        }
    }
}

/// Applications at or above this reported size are considered large.
pub const LARGE_APP_BYTES: u64 = 512 * 1024 * 1024;

impl AppFilter {
    pub fn accepts(self, app: &Application) -> bool {
        match self {
            Self::All => true,
            Self::Win32 => app.kind == InstallKind::Win32,
            Self::Store => app.kind == InstallKind::Store,
            Self::Portable => app.kind == InstallKind::Portable,
            Self::Large => app
                .size_bytes()
                .is_some_and(|bytes| bytes >= LARGE_APP_BYTES),
            Self::Cleanup => app.supported.is_some() && !app.cache_roots.is_empty(),
        }
    }
}

/// Sort order for the application list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSort {
    Name,
    Size,
    Publisher,
    InstallDate,
}

impl AppSort {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Publisher => "publisher",
            Self::InstallDate => "installed",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "size" => Self::Size,
            "publisher" => Self::Publisher,
            "installed" => Self::InstallDate,
            _ => Self::Name,
        }
    }
}

/// One raw record collected from a discovery source, before deduplication.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawRecord {
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<String>,
    pub install_date: Option<String>,
    pub estimated_size_kb: Option<u64>,
    pub display_icon: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub windows_installer: bool,
    pub system_component: bool,
    pub parent_key: Option<String>,
    pub release_type: Option<String>,
    pub kind: InstallKind,
    pub scope: InstallScope,
    pub architecture: Option<String>,
    pub source: String,
    pub store_package: Option<String>,
}

/// Discovery result with explicit warnings instead of silently missing sources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveryReport {
    pub applications: Vec<Application>,
    pub warnings: Vec<String>,
    /// Number of distinct Windows sources read successfully.
    pub sources_read: usize,
    /// Records merged into another entry.
    pub merged_duplicates: usize,
}

/// Discover applications on this machine using the real Windows sources.
pub fn discover() -> DiscoveryReport {
    let roots = AppRoots::from_env();
    let running = crate::browsers::running_processes();
    #[cfg(windows)]
    {
        let mut records = Vec::new();
        let mut warnings = Vec::new();
        let mut sources_read = 0;
        windows::read_uninstall_records(&mut records, &mut warnings, &mut sources_read);
        windows::read_store_records(&mut records, &mut warnings, &mut sources_read);
        windows::read_portable_records(&mut records, &mut warnings, &mut sources_read, &roots);
        let mut report = build_catalog(records, &roots, &running);
        report.warnings.extend(warnings);
        report.sources_read = sources_read;
        report
    }
    #[cfg(not(windows))]
    {
        let _ = (&roots, &running);
        DiscoveryReport {
            warnings: vec!["Application discovery is only available on Windows.".to_string()],
            ..DiscoveryReport::default()
        }
    }
}

/// Build a deduplicated, truthful catalog from raw records.
///
/// Kept separate from registry access so deduplication, status, supported-app
/// mapping, and filtering can be tested with fixtures.
pub fn build_catalog(
    records: Vec<RawRecord>,
    roots: &AppRoots,
    running_processes: &HashSet<String>,
) -> DiscoveryReport {
    let running_names: HashSet<String> = running_processes
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mut accepted: Vec<Application> = Vec::new();
    let mut merged_duplicates = 0usize;

    for record in records {
        let Some(application) = application_from_record(record, roots, &running_names) else {
            continue;
        };
        if let Some(existing) = accepted
            .iter_mut()
            .find(|existing| same_application(existing, &application))
        {
            merge_application(existing, &application);
            merged_duplicates += 1;
        } else {
            accepted.push(application);
        }
    }

    for application in &mut accepted {
        application.cache_roots = application
            .supported
            .map(|app| app.cache_roots_in(roots))
            .unwrap_or_default();
        application.status = status_for(application);
    }

    accepted.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });

    DiscoveryReport {
        applications: accepted,
        warnings: Vec::new(),
        sources_read: 0,
        merged_duplicates,
    }
}

fn application_from_record(
    record: RawRecord,
    roots: &AppRoots,
    running: &HashSet<String>,
) -> Option<Application> {
    if record.system_component {
        return None;
    }
    if record
        .parent_key
        .as_deref()
        .is_some_and(|parent| !parent.trim().is_empty())
    {
        return None;
    }
    if record.release_type.as_deref().is_some_and(|kind| {
        let kind = kind.to_ascii_lowercase();
        kind.contains("update") || kind.contains("hotfix") || kind.contains("service pack")
    }) {
        return None;
    }
    let name = clean_text(&record.name)?;
    let install_location = record
        .install_location
        .as_deref()
        .and_then(clean_path)
        .filter(|path| !path.as_os_str().is_empty());
    let publisher = record.publisher.as_deref().and_then(clean_text);
    let version = record.version.as_deref().and_then(clean_text);
    let install_date = record.install_date.as_deref().and_then(parse_install_date);
    let estimated_size = record
        .estimated_size_kb
        .filter(|kb| *kb > 0)
        .map(|kb| kb.saturating_mul(1024));
    let icon_source = record
        .display_icon
        .as_deref()
        .and_then(parse_display_icon)
        .filter(|path| path.is_file());
    let uninstall = uninstall_info(&record);
    let supported = match record.kind {
        InstallKind::Win32 if matches!(record.scope, InstallScope::AllUsers) => {
            AppKind::from_display_name(&name)
        }
        _ => AppKind::from_display_name(&name),
    };
    let running = supported.is_some_and(|app| {
        app.process_names()
            .iter()
            .any(|process| running.contains(*process))
    });
    let id = application_id(
        &record,
        &name,
        publisher.as_deref(),
        install_location.as_deref(),
    );
    let mut application = Application {
        id,
        name,
        publisher,
        version,
        install_location,
        install_date,
        estimated_size,
        kind: record.kind,
        scope: record.scope,
        architecture: record.architecture.and_then(|value| clean_text(&value)),
        source: if record.source.trim().is_empty() {
            record.kind.label().to_string()
        } else {
            record.source
        },
        icon_source,
        uninstall,
        status: AppStatus::Ready,
        status_note: None,
        supported,
        cache_roots: Vec::new(),
        running,
    };
    application.status = status_for(&application);
    let _ = roots;
    Some(application)
}

fn status_for(application: &Application) -> AppStatus {
    if let Some(location) = &application.install_location
        && !location.is_dir()
    {
        return AppStatus::MissingPath;
    }
    if application.uninstall.is_none() && application.kind == InstallKind::Win32 {
        return AppStatus::Incomplete;
    }
    AppStatus::Ready
}

impl Application {
    /// Explain a non-ready status without hiding it.
    pub fn status_explanation(&self) -> Option<String> {
        match self.status {
            AppStatus::Ready => None,
            AppStatus::MissingPath => Some(
                "Windows records this install path, but the folder is not present.".to_string(),
            ),
            AppStatus::Incomplete => {
                Some("Windows does not record an uninstall command for this entry.".to_string())
            }
        }
    }
}

fn same_application(left: &Application, right: &Application) -> bool {
    if let (Some(left_path), Some(right_path)) = (&left.install_location, &right.install_location) {
        return normalize_path(left_path) == normalize_path(right_path);
    }
    let left_name = normalize_name(&left.name);
    let right_name = normalize_name(&right.name);
    let same_name = left_name == right_name;
    let same_publisher = match (
        left.publisher.as_deref().map(normalize_name),
        right.publisher.as_deref().map(normalize_name),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    };
    same_name && same_publisher
}

fn merge_application(target: &mut Application, other: &Application) {
    // Prefer a record that actually has an existing install path.
    if target.install_location.is_none()
        || target
            .install_location
            .as_ref()
            .is_some_and(|path| !path.is_dir())
            && other
                .install_location
                .as_ref()
                .is_some_and(|path| path.is_dir())
    {
        target.install_location = other.install_location.clone();
    }
    if target.publisher.is_none() {
        target.publisher = other.publisher.clone();
    }
    if target.version.is_none() {
        target.version = other.version.clone();
    }
    if target.install_date.is_none() {
        target.install_date = other.install_date.clone();
    }
    if target.estimated_size.is_none() {
        target.estimated_size = other.estimated_size;
    }
    if target.icon_source.is_none() {
        target.icon_source = other.icon_source.clone();
    }
    if target.uninstall.is_none() {
        target.uninstall = other.uninstall.clone();
    }
    if target.architecture.is_none() {
        target.architecture = other.architecture.clone();
    }
    if target.supported.is_none() {
        target.supported = other.supported;
    }
    if other
        .install_location
        .as_ref()
        .is_some_and(|path| path.is_dir())
        && target.kind == InstallKind::Portable
    {
        target.kind = other.kind;
    }
    target.running |= other.running;
    if !other.source.is_empty() && !target.source.contains(&other.source) {
        target.source = format!("{} · {}", target.source, other.source);
    }
    target.status = status_for(target);
}

fn application_id(
    record: &RawRecord,
    name: &str,
    publisher: Option<&str>,
    install_location: Option<&Path>,
) -> String {
    if let Some(package) = &record.store_package
        && !package.trim().is_empty()
    {
        return format!("store:{}", normalize_name(package));
    }
    if let Some(location) = install_location {
        let normalized = normalize_path(location);
        if !normalized.is_empty() {
            return format!("path:{}", fnv1a(&normalized));
        }
    }
    format!(
        "name:{}",
        fnv1a(&format!(
            "{}|{}",
            normalize_name(name),
            publisher.map(normalize_name).unwrap_or_default()
        ))
    )
}

fn normalize_name(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(|character| character.to_lowercase())
        .collect()
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy()
        .trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn fnv1a(text: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn clean_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

fn expand_environment(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let variable = &after[..end];
                if variable.is_empty() {
                    output.push('%');
                    rest = after;
                    continue;
                }
                match env::var(variable) {
                    Ok(value) => output.push_str(&value),
                    Err(_) => {
                        output.push('%');
                        output.push_str(variable);
                        output.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                output.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    output.push_str(rest);
    output
}

fn clean_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unquoted = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        trimmed
    };
    let expanded = expand_environment(unquoted);
    let expanded = expanded.trim().trim_end_matches(['\\', '/']);
    if expanded.is_empty() {
        None
    } else {
        Some(PathBuf::from(expanded))
    }
}

fn is_icon_index(text: &str) -> bool {
    let digits = text.trim().strip_prefix('-').unwrap_or(text.trim());
    !digits.is_empty() && digits.chars().all(|character| character.is_ascii_digit())
}

fn parse_display_icon(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Formats seen in the registry: `"C:\App\app.exe",0`, `C:\App\app.exe,-101`,
    // and a bare path.
    let without_index = match trimmed.rsplit_once(',') {
        Some((path, index)) if is_icon_index(index) => path,
        _ => trimmed,
    };
    clean_path(without_index)
}

fn parse_install_date(raw: &str) -> Option<String> {
    let digits: String = raw
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect();
    if digits.len() != 8 {
        return None;
    }
    let year = &digits[..4];
    let month = &digits[4..6];
    let day = &digits[6..8];
    let month_value: u32 = month.parse().ok()?;
    let day_value: u32 = day.parse().ok()?;
    if !(1..=12).contains(&month_value) || !(1..=31).contains(&day_value) {
        return None;
    }
    Some(format!("{year}-{month}-{day}"))
}

fn uninstall_info(record: &RawRecord) -> Option<UninstallInfo> {
    if let Some(package) = record.store_package.as_deref().and_then(clean_text) {
        return Some(UninstallInfo {
            kind: UninstallKind::Store {
                package: package.clone(),
            },
            display: format!("Windows Settings · {package}"),
        });
    }

    let command = record
        .uninstall_string
        .as_deref()
        .and_then(clean_text)
        .or_else(|| {
            record
                .quiet_uninstall_string
                .as_deref()
                .and_then(clean_text)
        })?;

    let lower = command.to_ascii_lowercase();
    if (record.windows_installer || lower.contains("msiexec"))
        && let Some(product) = msi_product_code(&command)
    {
        return Some(UninstallInfo {
            kind: UninstallKind::Msi {
                product: product.clone(),
            },
            display: command,
        });
    }

    Some(UninstallInfo {
        kind: UninstallKind::Command,
        display: command,
    })
}

/// Extract the product GUID from a Windows Installer uninstall string.
pub fn msi_product_code(command: &str) -> Option<String> {
    let upper = command.to_ascii_uppercase();
    if !upper.contains("MSIEXEC") {
        return None;
    }
    let bytes = upper.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{'
            && let Some(end) = upper[index..].find('}')
        {
            let candidate = &upper[index..index + end + 1];
            if candidate.len() == 38
                && candidate.chars().all(|character| {
                    character == '{'
                        || character == '}'
                        || character == '-'
                        || character.is_ascii_hexdigit()
                })
            {
                return Some(candidate.to_string());
            }
        }
        index += 1;
    }
    None
}

/// A concrete process launch for an official uninstall mechanism.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallLaunch {
    pub program: String,
    pub args: Vec<String>,
}

impl UninstallLaunch {
    pub fn display(&self) -> String {
        if self.args.is_empty() {
            self.program.clone()
        } else {
            format!("{} {}", self.program, self.args.join(" "))
        }
    }
}

/// Build the process launch for an application's official uninstall command.
///
/// Registry commands are split into program and arguments without invoking a
/// shell. Windows Installer uses `msiexec /x <product>`. Store packages use the
/// official `Remove-AppxPackage` cmdlet, which Windows itself implements.
pub fn uninstall_launch(info: &UninstallInfo) -> Option<UninstallLaunch> {
    match &info.kind {
        UninstallKind::Msi { product } => Some(UninstallLaunch {
            program: "msiexec.exe".to_string(),
            args: vec!["/x".to_string(), product.clone()],
        }),
        UninstallKind::Store { package } => {
            if package.trim().is_empty() {
                return None;
            }
            let escaped = package.replace('\'', "''");
            Some(UninstallLaunch {
                program: "powershell.exe".to_string(),
                args: vec![
                    "-NoProfile".to_string(),
                    "-NonInteractive".to_string(),
                    "-Command".to_string(),
                    format!("Remove-AppxPackage -Package '{escaped}'"),
                ],
            })
        }
        UninstallKind::Command => split_command(&info.display),
    }
}

fn split_command(command: &str) -> Option<UninstallLaunch> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    let (program, rest) = if let Some(without_quote) = command.strip_prefix('"') {
        let end = without_quote.find('"')?;
        (
            without_quote[..end].to_string(),
            without_quote[end + 1..].trim(),
        )
    } else {
        let lower = command.to_ascii_lowercase();
        match lower.find(".exe") {
            Some(end) => (command[..end + 4].to_string(), command[end + 4..].trim()),
            None => {
                let mut parts = command.splitn(2, char::is_whitespace);
                (
                    parts.next().unwrap_or("").to_string(),
                    parts.next().unwrap_or("").trim(),
                )
            }
        }
    };
    if program.trim().is_empty() {
        return None;
    }
    Some(UninstallLaunch {
        program: program.trim().to_string(),
        args: split_arguments(rest),
    })
}

#[cfg(windows)]
fn split_arguments(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut count = 0i32;
    let argv = unsafe { CommandLineToArgvW(wide.as_ptr(), &mut count) };
    if argv.is_null() {
        return text.split_whitespace().map(str::to_string).collect();
    }
    let mut arguments = Vec::new();
    for index in 0..count {
        let pointer = unsafe { *argv.add(index as usize) };
        if pointer.is_null() {
            continue;
        }
        let mut length = 0usize;
        while unsafe { *pointer.add(length) } != 0 {
            length += 1;
        }
        let units = unsafe { std::slice::from_raw_parts(pointer, length) };
        arguments.push(String::from_utf16_lossy(units));
    }
    unsafe { LocalFree(argv.cast::<core::ffi::c_void>()) };
    arguments
}

#[cfg(not(windows))]
fn split_arguments(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

// ---------------------------------------------------------------------------
// Sorting and filtering
// ---------------------------------------------------------------------------

/// Return indices in display order after applying search, filter, and sort.
pub fn filter_sort(
    applications: &[Application],
    query: &str,
    filter: AppFilter,
    sort: AppSort,
) -> Vec<usize> {
    let mut indices: Vec<usize> = applications
        .iter()
        .enumerate()
        .filter(|(_, app)| filter.accepts(app) && app.search_matches(query))
        .map(|(index, _)| index)
        .collect();

    indices.sort_by(|left, right| {
        let left = &applications[*left];
        let right = &applications[*right];
        let order = match sort {
            AppSort::Name => left
                .name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase()),
            AppSort::Size => match (left.size_bytes(), right.size_bytes()) {
                (Some(left), Some(right)) => right.cmp(&left),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            AppSort::Publisher => match (left.publisher.as_deref(), right.publisher.as_deref()) {
                (Some(left), Some(right)) => {
                    left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase())
                }
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            AppSort::InstallDate => match (&left.install_date, &right.install_date) {
                (Some(left), Some(right)) => right.cmp(left),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
        };
        order.then_with(|| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        })
    });
    indices
}

// ---------------------------------------------------------------------------
// Leftovers
// ---------------------------------------------------------------------------

/// How strongly a leftover folder is associated with an uninstalled app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftoverConfidence {
    /// A documented, app-specific data location for a supported application.
    Verified,
    /// A folder whose name matches the application but is not documented.
    Possible,
}

impl LeftoverConfidence {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Possible => "REVIEW",
        }
    }
}

/// One folder proposed for review after an uninstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftoverCandidate {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    /// Where the folder was found: AppData, ProgramData, or the install root.
    pub origin: String,
    pub bytes: u64,
    pub files: u64,
    pub confidence: LeftoverConfidence,
    pub note: String,
}

/// Leftover scan result. Ambiguous folders are always review-only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftoverReport {
    pub app_id: String,
    pub app_name: String,
    pub candidates: Vec<LeftoverCandidate>,
    pub scanned_roots: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub cancelled: bool,
    pub duration_ms: u64,
}

impl LeftoverReport {
    pub fn total_bytes(&self) -> u64 {
        self.candidates
            .iter()
            .map(|candidate| candidate.bytes)
            .sum()
    }
}

/// Folder names that are never proposed as leftovers for any application.
const NEVER_LEFTOVER: &[&str] = &[
    "microsoft",
    "windows",
    "google",
    "mozilla",
    "temp",
    "tmp",
    "packages",
    "programs",
    "programdata",
    "appdata",
    "local",
    "roaming",
    "common files",
    "internet explorer",
];

/// Find real leftover folders for `app` below the current user's AppData,
/// ProgramData, and the recorded install location.
///
/// The scan is read-only and cancellable. A candidate is only marked
/// `Verified` when it is a documented ClearWin cleanup data location; every
/// other name match is `Possible` and requires explicit review.
pub fn find_leftovers(app: &Application, roots: &AppRoots, cancel: &AtomicBool) -> LeftoverReport {
    let started = std::time::Instant::now();
    let mut report = LeftoverReport {
        app_id: app.id.clone(),
        app_name: app.name.clone(),
        ..LeftoverReport::default()
    };

    let tokens = leftover_tokens(app);
    if tokens.is_empty() {
        report.warnings.push(
            "No reliable application name token was found; nothing was proposed.".to_string(),
        );
        report.duration_ms = started.elapsed().as_millis() as u64;
        return report;
    }

    let mut roots_to_scan: Vec<(PathBuf, &str)> = Vec::new();
    if let Some(roaming) = &roots.roaming_appdata {
        roots_to_scan.push((roaming.clone(), "AppData · Roaming"));
    }
    if let Some(local) = &roots.local_appdata {
        roots_to_scan.push((local.clone(), "AppData · Local"));
    }
    if let Some(program_data) = &roots.program_data {
        roots_to_scan.push((program_data.clone(), "ProgramData"));
    }

    let mut seen: HashSet<String> = HashSet::new();

    // Documented app-specific data locations come first and are verified.
    if let Some(supported) = app.supported {
        for (base, origin) in supported_locations(supported, roots) {
            if cancel.load(Ordering::SeqCst) {
                report.cancelled = true;
                report.duration_ms = started.elapsed().as_millis() as u64;
                return report;
            }
            if base.is_dir() && seen.insert(normalize_path(&base)) {
                let (bytes, files) = measure(&base, cancel);
                report.candidates.push(LeftoverCandidate {
                    id: format!("leftover:{}", fnv1a(&normalize_path(&base))),
                    name: base
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| base.display().to_string()),
                    path: base.clone(),
                    origin: origin.to_string(),
                    bytes,
                    files,
                    confidence: LeftoverConfidence::Verified,
                    note: "Documented application data location. It may contain settings or user files; review before removing.".to_string(),
                });
            }
        }
    }

    for (root, origin) in roots_to_scan {
        report.scanned_roots.push(root.clone());
        if !root.is_dir() {
            continue;
        }
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) => {
                report
                    .warnings
                    .push(format!("{} could not be read: {error}", root.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::SeqCst) {
                report.cancelled = true;
                break;
            }
            let path = entry.path();
            if crate::safety::is_reparse_point(&path) || !path.is_dir() {
                continue;
            }
            let Some(folder_name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            let normalized = normalize_name(&folder_name);
            if NEVER_LEFTOVER.contains(&normalized.as_str()) {
                continue;
            }
            let matched = tokens.iter().any(|token| {
                token.len() >= 4
                    && (normalized == *token
                        || normalized.starts_with(token)
                        || token.starts_with(&normalized) && normalized.len() >= 4)
            });
            if !matched {
                continue;
            }
            let identity = normalize_path(&path);
            if !seen.insert(identity) {
                continue;
            }
            let (bytes, files) = measure(&path, cancel);
            report.candidates.push(LeftoverCandidate {
                id: format!("leftover:{}", fnv1a(&normalize_path(&path))),
                name: folder_name,
                path,
                origin: origin.to_string(),
                bytes,
                files,
                confidence: LeftoverConfidence::Possible,
                note: "Name matches the application, but the folder is not documented. Review its contents before removing.".to_string(),
            });
        }
        if report.cancelled {
            break;
        }
    }

    // A remaining install directory is a real leftover, but it is never
    // proposed as disposable automatically.
    if let Some(location) = &app.install_location
        && location.is_dir()
        && seen.insert(normalize_path(location))
    {
        let (bytes, files) = measure(location, cancel);
        report.candidates.push(LeftoverCandidate {
            id: format!("leftover:{}", fnv1a(&normalize_path(location))),
            name: location
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| location.display().to_string()),
            path: location.clone(),
            origin: "Install location".to_string(),
            bytes,
            files,
            confidence: LeftoverConfidence::Verified,
            note: "The recorded install folder still exists. It may contain user files; review before removing.".to_string(),
        });
    }

    report
        .candidates
        .sort_by_key(|candidate| std::cmp::Reverse(candidate.bytes));
    report.duration_ms = started.elapsed().as_millis() as u64;
    report
}

fn leftover_tokens(app: &Application) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut push = |text: &str| {
        let normalized = normalize_name(text);
        if normalized.len() >= 4 && !tokens.contains(&normalized) {
            tokens.push(normalized);
        }
    };
    push(&app.name);
    if let Some(publisher) = &app.publisher {
        // Publishers are broad shared folders; only use a distinctive name.
        let normalized = normalize_name(publisher);
        if normalized.len() >= 8
            && !normalized.contains("microsoft")
            && !normalized.contains("corporation")
        {
            push(publisher);
        }
    }
    if let Some(location) = &app.install_location
        && let Some(name) = location.file_name()
    {
        push(&name.to_string_lossy());
    }
    tokens.retain(|token| token != "microsoft" && token != "windows");
    tokens
}

fn supported_locations(app: AppKind, roots: &AppRoots) -> Vec<(PathBuf, &'static str)> {
    let mut locations = Vec::new();
    if let Some(roaming) = &roots.roaming_appdata
        && let Some(path) = supported_data_folder(app, roaming, true)
    {
        locations.push((path, "AppData · Roaming"));
    }
    if let Some(local) = &roots.local_appdata
        && let Some(path) = supported_data_folder(app, local, false)
    {
        locations.push((path, "AppData · Local"));
    }
    locations
}

fn supported_data_folder(app: AppKind, base: &Path, roaming: bool) -> Option<PathBuf> {
    let relative = match (app, roaming) {
        (AppKind::Discord, true) => "discord",
        (AppKind::DiscordPtb, true) => "discordptb",
        (AppKind::DiscordCanary, true) => "discordcanary",
        (AppKind::Slack, true) => "Slack",
        (AppKind::VisualStudioCode, true) => "Code",
        (AppKind::Telegram, true) => "Telegram Desktop",
        (AppKind::Teams, true) => "Microsoft/Teams",
        (AppKind::EpicGames, false) => "EpicGamesLauncher",
        (AppKind::Spotify, false) => "Spotify",
        _ => return None,
    };
    Some(
        relative
            .split('/')
            .fold(base.to_path_buf(), |path, part| path.join(part)),
    )
}

fn measure(root: &Path, cancel: &AtomicBool) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if entry.file_type().is_file()
            && let Ok(metadata) = entry.metadata()
        {
            bytes = bytes.saturating_add(metadata.len());
            files += 1;
        }
    }
    (bytes, files)
}

// ---------------------------------------------------------------------------
// Windows sources
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod windows {
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
        ERROR_SUCCESS,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        REG_DWORD, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    };

    use super::*;

    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const APP_MODEL_PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

    #[derive(Debug, Clone)]
    enum Value {
        Text(String),
        Dword(u32),
    }

    pub fn read_uninstall_records(
        records: &mut Vec<RawRecord>,
        warnings: &mut Vec<String>,
        sources_read: &mut usize,
    ) {
        let targets = [
            (
                HKEY_CURRENT_USER,
                InstallScope::CurrentUser,
                KEY_WOW64_64KEY,
                "64-bit",
            ),
            (
                HKEY_CURRENT_USER,
                InstallScope::CurrentUser,
                KEY_WOW64_32KEY,
                "32-bit",
            ),
            (
                HKEY_LOCAL_MACHINE,
                InstallScope::AllUsers,
                KEY_WOW64_64KEY,
                "64-bit",
            ),
            (
                HKEY_LOCAL_MACHINE,
                InstallScope::AllUsers,
                KEY_WOW64_32KEY,
                "32-bit",
            ),
        ];
        for (root, scope, view, architecture) in targets {
            let label = format!(
                "{} · {}",
                if scope == InstallScope::AllUsers {
                    "Registry · all users"
                } else {
                    "Registry · current user"
                },
                architecture
            );
            match read_subkeys(root, UNINSTALL, view) {
                Ok(subkeys) => {
                    *sources_read += 1;
                    for subkey in subkeys {
                        match read_values(root, &format!("{UNINSTALL}\\{subkey}"), view) {
                            Ok(values) => {
                                if let Some(record) =
                                    record_from_values(&values, scope, &label, architecture)
                                {
                                    records.push(record);
                                }
                            }
                            Err(error) => warnings.push(format!("{label} · {subkey}: {error}")),
                        }
                    }
                }
                Err(error) => {
                    // A 32-bit view does not exist on some systems; only warn
                    // when the primary view failed.
                    if view == KEY_WOW64_64KEY {
                        warnings.push(format!("{label} uninstall key could not be read: {error}"));
                    }
                }
            }
        }
        let _ = KEY_READ;
    }

    fn record_from_values(
        values: &HashMap<String, Value>,
        scope: InstallScope,
        source: &str,
        architecture: &str,
    ) -> Option<RawRecord> {
        let name = text(values, "DisplayName")?;
        let record = RawRecord {
            name,
            publisher: text(values, "Publisher"),
            version: text(values, "DisplayVersion"),
            install_location: text(values, "InstallLocation"),
            install_date: text(values, "InstallDate"),
            estimated_size_kb: dword(values, "EstimatedSize").map(u64::from),
            display_icon: text(values, "DisplayIcon"),
            uninstall_string: text(values, "UninstallString"),
            quiet_uninstall_string: text(values, "QuietUninstallString"),
            windows_installer: dword(values, "WindowsInstaller").is_some_and(|value| value != 0),
            system_component: dword(values, "SystemComponent").is_some_and(|value| value != 0),
            parent_key: text(values, "ParentKeyName"),
            release_type: text(values, "ReleaseType"),
            kind: InstallKind::Win32,
            scope,
            architecture: Some(architecture.to_string()),
            source: source.to_string(),
            store_package: None,
        };
        Some(record)
    }

    pub fn read_store_records(
        records: &mut Vec<RawRecord>,
        warnings: &mut Vec<String>,
        sources_read: &mut usize,
    ) {
        let subkeys = match read_subkeys(HKEY_CURRENT_USER, APP_MODEL_PACKAGES, KEY_WOW64_64KEY) {
            Ok(subkeys) => subkeys,
            Err(error) => {
                warnings.push(format!(
                    "Microsoft Store package list could not be read: {error}"
                ));
                return;
            }
        };
        *sources_read += 1;
        for full_name in subkeys {
            let key_path = format!("{APP_MODEL_PACKAGES}\\{full_name}");
            let values = match read_values(HKEY_CURRENT_USER, &key_path, KEY_WOW64_64KEY) {
                Ok(values) => values,
                Err(error) => {
                    warnings.push(format!(
                        "Store package {full_name} could not be read: {error}"
                    ));
                    continue;
                }
            };
            let Some(root_folder) =
                text(&values, "PackageRootFolder").and_then(|value| clean_path(&value))
            else {
                continue;
            };
            if is_framework_or_system_package(&full_name, &root_folder) {
                continue;
            }
            let manifest = read_manifest(&root_folder);
            let identity_name = manifest
                .as_ref()
                .and_then(|manifest| manifest.identity_name.clone())
                .or_else(|| full_name.split('_').next().map(str::to_string))
                .unwrap_or_else(|| full_name.clone());
            let registry_display = text(&values, "DisplayName");
            let manifest_display = manifest
                .as_ref()
                .and_then(|manifest| manifest.display_name.clone());
            let name = registry_display
                .as_deref()
                .filter(|value| !is_resource_reference(value))
                .map(str::to_string)
                .or_else(|| manifest_display.filter(|value| !is_resource_reference(value)))
                .unwrap_or_else(|| pretty_package_name(&identity_name));
            let publisher = manifest
                .as_ref()
                .and_then(|manifest| manifest.publisher_display_name.clone())
                .filter(|value| !is_resource_reference(value))
                .or_else(|| {
                    manifest
                        .as_ref()
                        .and_then(|manifest| manifest.publisher.clone())
                        .filter(|value| !is_resource_reference(value))
                        .map(|value| friendly_publisher(&value))
                });
            let version = manifest
                .as_ref()
                .and_then(|manifest| manifest.version.clone())
                .or_else(|| full_name.split('_').nth(1).map(str::to_string));
            let architecture = manifest
                .as_ref()
                .and_then(|manifest| manifest.architecture.clone())
                .or_else(|| {
                    full_name.split('_').nth(2).map(|value| {
                        match value.to_ascii_lowercase().as_str() {
                            "x64" => "64-bit".to_string(),
                            "x86" => "32-bit".to_string(),
                            "arm64" => "ARM64".to_string(),
                            other => other.to_string(),
                        }
                    })
                });
            let icon = manifest
                .as_ref()
                .and_then(|manifest| manifest.executable.as_ref())
                .and_then(|executable| {
                    let path = root_folder.join(executable.replace('\\', "/"));
                    path.is_file().then_some(path)
                })
                .or_else(|| {
                    manifest
                        .as_ref()
                        .and_then(|manifest| manifest.logo.as_ref())
                        .and_then(|logo| {
                            let path = root_folder.join(logo.replace('\\', "/"));
                            path.is_file().then_some(path)
                        })
                })
                .or_else(|| {
                    [
                        "Images/Square44x44Logo.png",
                        "Images/StoreLogo.png",
                        "Images/Square150x150Logo.png",
                    ]
                    .iter()
                    .map(|relative| root_folder.join(relative))
                    .find(|path| path.is_file())
                });
            records.push(RawRecord {
                name,
                publisher,
                version,
                install_location: Some(root_folder.display().to_string()),
                install_date: None,
                estimated_size_kb: None,
                display_icon: icon.map(|path| path.display().to_string()),
                uninstall_string: None,
                quiet_uninstall_string: None,
                windows_installer: false,
                system_component: false,
                parent_key: None,
                release_type: None,
                kind: InstallKind::Store,
                scope: InstallScope::CurrentUser,
                architecture,
                source: "Microsoft Store · current user".to_string(),
                store_package: Some(full_name),
            });
        }
    }

    #[derive(Debug, Default)]
    struct Manifest {
        identity_name: Option<String>,
        publisher: Option<String>,
        version: Option<String>,
        architecture: Option<String>,
        display_name: Option<String>,
        publisher_display_name: Option<String>,
        logo: Option<String>,
        executable: Option<String>,
    }

    fn read_manifest(folder: &Path) -> Option<Manifest> {
        let text = fs::read_to_string(folder.join("AppxManifest.xml")).ok()?;
        let identity = xml_element(&text, "Identity");
        let properties = xml_element(&text, "Properties");
        let application = xml_element(&text, "Application");
        if identity.is_none() && properties.is_none() {
            return None;
        }
        Some(Manifest {
            identity_name: identity
                .as_deref()
                .and_then(|element| xml_attr(element, "Name")),
            publisher: identity
                .as_deref()
                .and_then(|element| xml_attr(element, "Publisher")),
            version: identity
                .as_deref()
                .and_then(|element| xml_attr(element, "Version")),
            architecture: identity
                .as_deref()
                .and_then(|element| xml_attr(element, "ProcessorArchitecture"))
                .map(|value| match value.to_ascii_lowercase().as_str() {
                    "x64" => "64-bit".to_string(),
                    "x86" => "32-bit".to_string(),
                    _ => value,
                }),
            display_name: properties
                .as_deref()
                .and_then(|element| xml_attr(element, "DisplayName")),
            publisher_display_name: properties
                .as_deref()
                .and_then(|element| xml_attr(element, "PublisherDisplayName")),
            logo: properties
                .as_deref()
                .and_then(|element| xml_attr(element, "Logo")),
            executable: application
                .as_deref()
                .and_then(|element| xml_attr(element, "Executable")),
        })
    }

    /// Programs that live in a normal folder with no uninstall registration.
    /// Windows does not track these at all, so discovery stays inside the
    /// standard per-user programs directory and reads the executable's own
    /// version resource instead of guessing metadata.
    pub fn read_portable_records(
        records: &mut Vec<RawRecord>,
        warnings: &mut Vec<String>,
        sources_read: &mut usize,
        roots: &AppRoots,
    ) {
        let Some(local) = &roots.local_appdata else {
            return;
        };
        let base = local.join("Programs");
        if !base.is_dir() {
            return;
        }
        *sources_read += 1;
        let entries = match fs::read_dir(&base) {
            Ok(entries) => entries,
            Err(error) => {
                warnings.push(format!(
                    "Portable programs folder could not be read: {error}"
                ));
                return;
            }
        };
        for entry in entries.flatten().take(256) {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let folder = entry.path();
            if let Some(executable) = main_executable(&folder) {
                records.push(portable_record(&folder, &executable));
            }
        }
    }

    fn main_executable(folder: &Path) -> Option<PathBuf> {
        let mut best: Option<(u64, PathBuf)> = None;
        for entry in WalkDir::new(folder)
            .max_depth(2)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            {
                continue;
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if ["unins", "setup", "update", "crash", "helper"]
                .iter()
                .any(|needle| name.contains(needle))
            {
                continue;
            }
            let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            if best.as_ref().is_none_or(|(best_size, _)| size > *best_size) {
                best = Some((size, path.to_path_buf()));
            }
        }
        best.map(|(_, path)| path)
    }

    fn portable_record(folder: &Path, executable: &Path) -> RawRecord {
        let info = file_version_info(executable);
        let fallback = executable
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Portable application".to_string());
        let name = info
            .product_name
            .or(info.description)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(fallback);
        RawRecord {
            name,
            publisher: info
                .company
                .filter(|value| !value.trim().is_empty() && !value.eq_ignore_ascii_case("unknown")),
            version: info.version.filter(|value| !value.trim().is_empty()),
            install_location: Some(folder.display().to_string()),
            install_date: None,
            estimated_size_kb: None,
            display_icon: Some(executable.display().to_string()),
            uninstall_string: None,
            quiet_uninstall_string: None,
            windows_installer: false,
            system_component: false,
            parent_key: None,
            release_type: None,
            kind: InstallKind::Portable,
            scope: InstallScope::CurrentUser,
            architecture: None,
            source: "Portable · AppData · Local".to_string(),
            store_package: None,
        }
    }

    #[derive(Default)]
    struct VersionInfo {
        product_name: Option<String>,
        description: Option<String>,
        company: Option<String>,
        version: Option<String>,
    }

    fn file_version_info(path: &Path) -> VersionInfo {
        let wide_path = wide(&path.display().to_string());
        let mut handle = 0u32;
        let size = unsafe { GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle) };
        if size == 0 {
            return VersionInfo::default();
        }
        let mut buffer = vec![0u8; size as usize];
        if unsafe {
            GetFileVersionInfoW(
                wide_path.as_ptr(),
                0,
                size,
                buffer.as_mut_ptr().cast::<core::ffi::c_void>(),
            )
        } == 0
        {
            return VersionInfo::default();
        }
        let (language, code_page) = translation_pair(&buffer);
        let query = |name: &str| {
            let sub_block = format!(r"\StringFileInfo\{language:04x}{code_page:04x}\{name}");
            query_string(&buffer, &sub_block)
        };
        VersionInfo {
            product_name: query("ProductName"),
            description: query("FileDescription"),
            company: query("CompanyName").map(|value| friendly_publisher(&value)),
            version: query("FileVersion").or_else(|| query("ProductVersion")),
        }
    }

    fn translation_pair(buffer: &[u8]) -> (u16, u16) {
        if let Some((pointer, length)) = query_raw(buffer, r"\VarFileInfo\Translation")
            && length >= 4
        {
            let values = unsafe { std::slice::from_raw_parts(pointer as *const u16, 2) };
            return (values[0], values[1]);
        }
        (0x0409, 0x04b0)
    }

    fn query_string(buffer: &[u8], sub_block: &str) -> Option<String> {
        let (pointer, length) = query_raw(buffer, sub_block)?;
        let units = unsafe { std::slice::from_raw_parts(pointer as *const u16, length as usize) };
        let text = String::from_utf16_lossy(units);
        let trimmed = text.trim_matches('\0').trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    fn query_raw(buffer: &[u8], sub_block: &str) -> Option<(*mut core::ffi::c_void, u32)> {
        let wide_block = wide(sub_block);
        let mut pointer: *mut core::ffi::c_void = null_mut();
        let mut length = 0u32;
        let found = unsafe {
            VerQueryValueW(
                buffer.as_ptr().cast::<core::ffi::c_void>(),
                wide_block.as_ptr(),
                &mut pointer,
                &mut length,
            )
        };
        if found == 0 || pointer.is_null() || length == 0 {
            return None;
        }
        Some((pointer, length))
    }

    fn is_framework_or_system_package(full_name: &str, root_folder: &Path) -> bool {
        let lower_root = root_folder.to_string_lossy().to_ascii_lowercase();
        if lower_root.contains(r"\windows\systemapps\") {
            return true;
        }
        let identity = full_name
            .split('_')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        const SKIP: &[&str] = &[
            "microsoft.vclibs.",
            "microsoft.net.",
            "microsoft.ui.xaml.",
            "microsoft.windowsappruntime.",
            "microsoft.services.",
            "microsoft.desktopappinstaller",
            "microsoft.storepurchaseapp",
            "microsoft.windowsstore",
            "microsoft.aad.",
            "microsoft.accountscontrol",
            "microsoft.creddialoghost",
            "microsoft.windowscamera",
            "microsoft.windows.photos",
        ];
        SKIP.iter().any(|prefix| identity.starts_with(prefix))
    }

    fn read_subkeys(root: HKEY, subkey: &str, view: u32) -> Result<Vec<String>, String> {
        let mut key: HKEY = null_mut();
        let status =
            unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ | view, &mut key) };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(Vec::new());
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "{} (Windows error {status})",
                std::io::Error::from_raw_os_error(status as i32)
            ));
        }
        let mut names = Vec::new();
        let mut index = 0u32;
        loop {
            let mut buffer = vec![0u16; 1024];
            let mut length = buffer.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    buffer.as_mut_ptr(),
                    &mut length,
                    std::ptr::null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if status != ERROR_SUCCESS {
                unsafe { RegCloseKey(key) };
                return Err(format!(
                    "enumerating subkeys failed (Windows error {status})"
                ));
            }
            names.push(decode_utf16(&buffer[..length as usize]));
        }
        unsafe { RegCloseKey(key) };
        Ok(names)
    }

    fn read_values(root: HKEY, subkey: &str, view: u32) -> Result<HashMap<String, Value>, String> {
        let mut key: HKEY = null_mut();
        let status =
            unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ | view, &mut key) };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "{} (Windows error {status})",
                std::io::Error::from_raw_os_error(status as i32)
            ));
        }
        let mut values = HashMap::new();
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
                    std::ptr::null(),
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
                continue;
            }
            if status != ERROR_SUCCESS {
                unsafe { RegCloseKey(key) };
                return Err(format!(
                    "enumerating values failed (Windows error {status})"
                ));
            }
            let name = decode_utf16(&name_buffer[..name_length as usize]);
            let bytes = &data_buffer[..(data_length as usize).min(data_buffer.len())];
            match kind {
                REG_SZ | REG_EXPAND_SZ => {
                    let units: Vec<u16> = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_le_bytes(*pair))
                        .collect();
                    let text = decode_utf16(&units);
                    if !text.is_empty() {
                        values.insert(name, Value::Text(text));
                    }
                }
                REG_DWORD if bytes.len() >= 4 => {
                    let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    values.insert(name, Value::Dword(value));
                }
                _ => {}
            }
        }
        unsafe { RegCloseKey(key) };
        Ok(values)
    }

    fn text(values: &HashMap<String, Value>, name: &str) -> Option<String> {
        match values.get(name) {
            Some(Value::Text(text)) => clean_text(text),
            _ => None,
        }
    }

    fn dword(values: &HashMap<String, Value>, name: &str) -> Option<u32> {
        match values.get(name) {
            Some(Value::Dword(value)) => Some(*value),
            _ => None,
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn decode_utf16(bytes: &[u16]) -> String {
        String::from_utf16_lossy(bytes)
            .trim_end_matches('\0')
            .to_string()
    }

    fn friendly_publisher(value: &str) -> String {
        if let Some(rest) = value.split("CN=").nth(1) {
            let common = rest.split(',').next().unwrap_or(rest).trim();
            if !common.is_empty() {
                return common.to_string();
            }
        }
        value.to_string()
    }

    pub fn is_resource_reference(text: &str) -> bool {
        let text = text.trim();
        text.starts_with("@{") || text.to_ascii_lowercase().starts_with("ms-resource:")
    }

    pub fn pretty_package_name(identity: &str) -> String {
        let last = identity.rsplit('.').next().unwrap_or(identity);
        let mut output = String::with_capacity(last.len() + 4);
        let mut previous_lower = false;
        for character in last.chars() {
            if character.is_uppercase() && previous_lower {
                output.push(' ');
            }
            output.push(character);
            previous_lower = character.is_lowercase();
        }
        if output.trim().is_empty() {
            identity.to_string()
        } else {
            output
        }
    }

    fn xml_element(text: &str, name: &str) -> Option<String> {
        let needle = format!("<{name}");
        let start = text.find(&needle)?;
        let rest = &text[start..];
        let end = rest.find('>')?;
        Some(rest[..end].to_string())
    }

    fn xml_attr(element: &str, name: &str) -> Option<String> {
        let needle = format!("{name}=\"");
        let start = element.find(&needle)? + needle.len();
        let rest = &element[start..];
        let end = rest.find('"')?;
        let value = rest[..end].trim();
        (!value.is_empty()).then(|| value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(base: &Path) -> AppRoots {
        AppRoots {
            roaming_appdata: Some(base.join("roaming")),
            local_appdata: Some(base.join("local")),
            program_data: Some(base.join("program-data")),
            program_files: Some(base.join("program-files")),
            program_files_x86: Some(base.join("program-files-x86")),
        }
    }

    fn record(name: &str, location: Option<&Path>) -> RawRecord {
        RawRecord {
            name: name.to_string(),
            publisher: Some("Example Corp".to_string()),
            version: Some("1.2.3".to_string()),
            install_location: location.map(|path| path.display().to_string()),
            install_date: Some("20240131".to_string()),
            estimated_size_kb: Some(2048),
            display_icon: None,
            uninstall_string: Some(format!("\"{}\\app.exe\" /uninstall", name)),
            quiet_uninstall_string: None,
            windows_installer: false,
            system_component: false,
            parent_key: None,
            release_type: None,
            kind: InstallKind::Win32,
            scope: InstallScope::CurrentUser,
            architecture: Some("64-bit".to_string()),
            source: "Registry · current user · 64-bit".to_string(),
            store_package: None,
        }
    }

    #[test]
    fn deduplicates_the_same_install_path_and_merges_fields() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("ExampleApp");
        fs::create_dir_all(&install).unwrap();
        let mut first = record("Example App", Some(&install));
        first.publisher = None;
        let mut second = record("Example App", Some(&install));
        second.version = None;
        second.uninstall_string = None;
        second.install_date = None;

        let report = build_catalog(vec![first, second], &roots(dir.path()), &HashSet::new());
        assert_eq!(report.applications.len(), 1);
        assert_eq!(report.merged_duplicates, 1);
        let app = &report.applications[0];
        assert_eq!(app.publisher.as_deref(), Some("Example Corp"));
        assert_eq!(app.version.as_deref(), Some("1.2.3"));
        assert!(app.uninstall.is_some());
    }

    #[test]
    fn deduplicates_duplicate_name_without_install_paths() {
        let dir = tempfile::tempdir().unwrap();
        let first = record("Example App", None);
        let second = record("EXAMPLE APP", None);
        let report = build_catalog(vec![first, second], &roots(dir.path()), &HashSet::new());
        assert_eq!(report.applications.len(), 1);
        assert_eq!(report.merged_duplicates, 1);
    }

    #[test]
    fn keeps_different_applications_apart() {
        let dir = tempfile::tempdir().unwrap();
        let first = record("Example App", None);
        let mut second = record("Other App", None);
        second.publisher = Some("Other Corp".to_string());
        let report = build_catalog(vec![first, second], &roots(dir.path()), &HashSet::new());
        assert_eq!(report.applications.len(), 2);
    }

    #[test]
    fn missing_values_are_unavailable_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let mut raw = record("Example App", None);
        raw.estimated_size_kb = Some(0);
        raw.install_date = Some("not-a-date".to_string());
        let report = build_catalog(vec![raw], &roots(dir.path()), &HashSet::new());
        let app = &report.applications[0];
        assert_eq!(app.estimated_size, None);
        assert_eq!(app.install_date, None);
    }

    #[test]
    fn filters_out_system_components_updates_and_framework_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut system = record("System Component", None);
        system.system_component = true;
        let mut update = record("Update for Example", None);
        update.release_type = Some("Update".to_string());
        let mut child = record("Child Entry", None);
        child.parent_key = Some("Parent".to_string());
        let report = build_catalog(
            vec![system, update, child],
            &roots(dir.path()),
            &HashSet::new(),
        );
        assert!(report.applications.is_empty());
    }

    #[test]
    fn portable_records_are_filtered_and_upgraded_by_registry_data() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("PortableTool");
        fs::create_dir_all(&install).unwrap();
        let mut portable = record("Portable Tool", Some(&install));
        portable.kind = InstallKind::Portable;
        portable.uninstall_string = None;
        portable.display_icon = None;
        portable.source = "Portable · AppData · Local".to_string();

        let report = build_catalog(vec![portable.clone()], &roots(dir.path()), &HashSet::new());
        let app = &report.applications[0];
        assert_eq!(app.kind, InstallKind::Portable);
        assert_eq!(app.status, AppStatus::Ready);
        assert!(AppFilter::Portable.accepts(app));
        assert!(!AppFilter::Win32.accepts(app));

        let registry = record("Portable Tool", Some(&install));
        let merged = build_catalog(
            vec![portable, registry],
            &roots(dir.path()),
            &HashSet::new(),
        );
        assert_eq!(merged.applications.len(), 1);
        assert_eq!(merged.applications[0].kind, InstallKind::Win32);
        assert!(merged.applications[0].uninstall.is_some());
    }

    #[test]
    fn maps_supported_apps_and_their_cache_roots() {
        let dir = tempfile::tempdir().unwrap();
        let discord = dir.path().join("roaming/discord");
        fs::create_dir_all(discord.join("Cache")).unwrap();
        fs::write(discord.join("Cache/data_0"), [0u8; 8]).unwrap();
        fs::create_dir_all(discord.join("GPUCache")).unwrap();

        let mut raw = record("Discord", None);
        raw.publisher = Some("Discord Inc.".to_string());
        let report = build_catalog(vec![raw], &roots(dir.path()), &HashSet::new());
        let app = &report.applications[0];
        assert_eq!(app.supported, Some(AppKind::Discord));
        assert_eq!(
            app.cache_roots
                .iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
                .collect::<Vec<_>>(),
            vec!["Cache", "GPUCache"]
        );
        assert!(app.has_cleanup());
    }

    #[test]
    fn status_reports_missing_install_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("NotThere");
        let report = build_catalog(
            vec![record("Example App", Some(&missing))],
            &roots(dir.path()),
            &HashSet::new(),
        );
        assert_eq!(report.applications[0].status, AppStatus::MissingPath);
        assert!(report.applications[0].status_explanation().is_some());
    }

    #[test]
    fn status_reports_incomplete_uninstall_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut raw = record("Example App", None);
        raw.uninstall_string = None;
        let report = build_catalog(vec![raw], &roots(dir.path()), &HashSet::new());
        assert_eq!(report.applications[0].status, AppStatus::Incomplete);
    }

    #[test]
    fn parses_display_icon_variants() {
        assert_eq!(
            parse_display_icon(r#""C:\App\app.exe",0"#),
            Some(PathBuf::from(r"C:\App\app.exe"))
        );
        assert_eq!(
            parse_display_icon(r"C:\App\app.exe,-101"),
            Some(PathBuf::from(r"C:\App\app.exe"))
        );
        assert_eq!(
            parse_display_icon(r"C:\App\app.exe"),
            Some(PathBuf::from(r"C:\App\app.exe"))
        );
        assert_eq!(parse_display_icon(""), None);
    }

    #[test]
    fn parses_install_dates_strictly() {
        assert_eq!(
            parse_install_date("20240131").as_deref(),
            Some("2024-01-31")
        );
        assert_eq!(
            parse_install_date("2024-01-31").as_deref(),
            Some("2024-01-31")
        );
        assert_eq!(parse_install_date("20241331"), None);
        assert_eq!(parse_install_date(""), None);
    }

    #[test]
    fn extracts_msi_product_codes_and_builds_the_launch() {
        let command = r"msiexec.exe /I{9E0D9A54-1234-5678-9ABC-DEF012345678}";
        let info = UninstallInfo {
            kind: UninstallKind::Msi {
                product: msi_product_code(command).unwrap(),
            },
            display: command.to_string(),
        };
        let launch = uninstall_launch(&info).unwrap();
        assert_eq!(launch.program, "msiexec.exe");
        assert_eq!(launch.args[0], "/x");
        assert_eq!(launch.args[1], "{9E0D9A54-1234-5678-9ABC-DEF012345678}");
    }

    #[test]
    fn builds_a_shell_free_launch_from_a_quoted_command() {
        let info = UninstallInfo {
            kind: UninstallKind::Command,
            display: r#""C:\Program Files\Example\uninstall.exe" --uninstall --channel=stable --system-level"#.to_string(),
        };
        let launch = uninstall_launch(&info).unwrap();
        assert_eq!(launch.program, r"C:\Program Files\Example\uninstall.exe");
        assert_eq!(
            launch.args,
            vec!["--uninstall", "--channel=stable", "--system-level"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn preserves_quoted_uninstall_arguments_as_single_tokens() {
        let info = UninstallInfo {
            kind: UninstallKind::Command,
            display: r#""C:\Program Files\Example\uninstall.exe" "/quiet" "--name=My App""#
                .to_string(),
        };
        let launch = uninstall_launch(&info).unwrap();
        assert_eq!(launch.program, r"C:\Program Files\Example\uninstall.exe");
        assert_eq!(launch.args, vec!["/quiet", "--name=My App"]);
    }

    #[test]
    fn store_launch_uses_the_official_powershell_cmdlet() {
        let info = UninstallInfo {
            kind: UninstallKind::Store {
                package: "Example.App_1.0_x64__abc".to_string(),
            },
            display: "Windows Settings".to_string(),
        };
        let launch = uninstall_launch(&info).unwrap();
        assert_eq!(launch.program, "powershell.exe");
        assert!(launch.args.last().unwrap().contains("Remove-AppxPackage"));
    }

    #[test]
    fn filters_and_sorts_applications() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = record("Store App", None);
        store.kind = InstallKind::Store;
        store.estimated_size_kb = Some(1_048_576);
        let mut small = record("Alpha", None);
        small.estimated_size_kb = Some(10);
        let catalog = build_catalog(
            vec![record("Zulu", None), small, store],
            &roots(dir.path()),
            &HashSet::new(),
        );
        let names = |filter, sort| {
            filter_sort(&catalog.applications, "", filter, sort)
                .into_iter()
                .map(|index| catalog.applications[index].name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(AppFilter::All, AppSort::Name),
            vec!["Alpha", "Store App", "Zulu"]
        );
        assert_eq!(names(AppFilter::Store, AppSort::Name), vec!["Store App"]);
        assert_eq!(names(AppFilter::Large, AppSort::Name), vec!["Store App"]);
        assert_eq!(
            names(AppFilter::All, AppSort::Size),
            vec!["Store App", "Zulu", "Alpha"]
        );
        assert_eq!(names(AppFilter::All, AppSort::Name).len(), 3);
        assert!(
            filter_sort(
                &catalog.applications,
                "store app",
                AppFilter::All,
                AppSort::Name
            )
            .into_iter()
            .map(|index| &catalog.applications[index])
            .all(|app| app.search_matches("store app"))
        );
    }

    #[test]
    fn unknown_sizes_sort_last_instead_of_being_treated_as_zero() {
        let dir = tempfile::tempdir().unwrap();
        let mut large = record("Large", None);
        large.estimated_size_kb = Some(4096);
        let mut small = record("Small", None);
        small.estimated_size_kb = Some(16);
        let mut unknown = record("Unknown", None);
        unknown.estimated_size_kb = None;
        let catalog = build_catalog(
            vec![small, unknown, large],
            &roots(dir.path()),
            &HashSet::new(),
        );
        let names: Vec<String> =
            filter_sort(&catalog.applications, "", AppFilter::All, AppSort::Size)
                .into_iter()
                .map(|index| catalog.applications[index].name.clone())
                .collect();
        assert_eq!(names, vec!["Large", "Small", "Unknown"]);
    }

    #[test]
    fn finds_reviewable_leftovers_and_never_auto_selects_them() {
        let dir = tempfile::tempdir().unwrap();
        let roaming = dir.path().join("roaming");
        let local = dir.path().join("local");
        fs::create_dir_all(roaming.join("Example App")).unwrap();
        fs::write(roaming.join("Example App/settings.json"), [0u8; 4]).unwrap();
        fs::create_dir_all(local.join("example-app")).unwrap();
        fs::write(local.join("example-app/cache.bin"), [0u8; 8]).unwrap();
        fs::create_dir_all(roaming.join("Unrelated")).unwrap();

        let catalog = build_catalog(
            vec![record("Example App", None)],
            &roots(dir.path()),
            &HashSet::new(),
        );
        let report = find_leftovers(
            &catalog.applications[0],
            &roots(dir.path()),
            &AtomicBool::new(false),
        );
        assert!(!report.cancelled);
        assert_eq!(report.candidates.len(), 2);
        assert!(
            report
                .candidates
                .iter()
                .all(|candidate| candidate.confidence == LeftoverConfidence::Possible)
        );
        assert!(report.total_bytes() >= 12);
        assert!(
            report
                .candidates
                .iter()
                .all(|candidate| candidate.id.starts_with("leftover:"))
        );
    }

    #[test]
    fn leftover_scan_is_cancellable() {
        let dir = tempfile::tempdir().unwrap();
        let roaming = dir.path().join("roaming");
        fs::create_dir_all(roaming.join("Example App")).unwrap();
        let catalog = build_catalog(
            vec![record("Example App", None)],
            &roots(dir.path()),
            &HashSet::new(),
        );
        let cancel = AtomicBool::new(true);
        let report = find_leftovers(&catalog.applications[0], &roots(dir.path()), &cancel);
        assert!(report.cancelled);
    }

    #[test]
    fn expands_environment_variables_for_paths() {
        assert_eq!(
            expand_environment(r"%SystemDrive%\Example"),
            format!("{}\\Example", env::var("SystemDrive").unwrap_or_default())
        );
        assert_eq!(expand_environment(r"C:\Literal"), r"C:\Literal");
    }
}
