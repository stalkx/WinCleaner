//! Portable-first application data locations.
//!
//! ClearWin prefers to keep its configuration next to the executable so it can
//! run from a USB drive. When that directory is not writable (for example when
//! the EXE lives under `C:\Program Files`), it falls back to the per-user
//! roaming profile for configuration and the local profile for logs/history.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};

/// Resolved locations for everything ClearWin persists locally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub reports_dir: PathBuf,
    pub history_file: PathBuf,
    pub portable: bool,
}

impl AppPaths {
    /// Resolve paths for the current process.
    pub fn resolve() -> Result<Self> {
        let exe = env::current_exe().map_err(|e| CoreError::io("<current executable>", e))?;
        let exe_dir = exe
            .parent()
            .ok_or_else(|| CoreError::Config("executable has no parent directory".into()))?;

        let roaming = env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| exe_dir.join("userdata").join("roaming"));
        let local = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| exe_dir.join("userdata").join("local"));

        Self::resolve_with(exe_dir, &roaming, &local)
    }

    /// Testable path resolution.
    pub fn resolve_with(exe_dir: &Path, roaming: &Path, local: &Path) -> Result<Self> {
        let portable = is_writable_dir(exe_dir);
        let (config_file, data_dir) = if portable {
            (exe_dir.join("clearwin.toml"), exe_dir.join("data"))
        } else {
            (
                roaming.join("ClearWin").join("clearwin.toml"),
                local.join("ClearWin").join("data"),
            )
        };

        let log_dir = data_dir.join("logs");
        let reports_dir = data_dir.join("reports");
        let history_file = data_dir.join("history.jsonl");

        for dir in [&data_dir, &log_dir, &reports_dir] {
            fs::create_dir_all(dir).map_err(|e| CoreError::io(dir.clone(), e))?;
        }
        if let Some(parent) = config_file.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::io(parent.to_path_buf(), e))?;
        }

        Ok(Self {
            config_file,
            data_dir,
            log_dir,
            reports_dir,
            history_file,
            portable,
        })
    }
}

/// Returns `true` when a probe file can be created in `dir`.
fn is_writable_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".clearwin-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(probe);
            true
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => true,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_when_executable_directory_is_writable() {
        let exe = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();

        let paths = AppPaths::resolve_with(exe.path(), roaming.path(), local.path()).unwrap();
        assert!(paths.portable);
        assert_eq!(paths.config_file, exe.path().join("clearwin.toml"));
        assert_eq!(paths.data_dir, exe.path().join("data"));
        assert!(paths.log_dir.is_dir());
        assert!(paths.reports_dir.is_dir());
    }

    #[test]
    fn falls_back_to_user_profile_when_needed() {
        let exe = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();

        // A path below a *file* can never be created, forcing the fallback.
        let blocked = exe.path().join("not-a-directory");
        fs::write(&blocked, b"x").unwrap();

        let paths = AppPaths::resolve_with(&blocked, roaming.path(), local.path()).unwrap();
        assert!(!paths.portable);
        assert_eq!(
            paths.config_file,
            roaming.path().join("ClearWin").join("clearwin.toml")
        );
        assert_eq!(paths.data_dir, local.path().join("ClearWin").join("data"));
    }
}
