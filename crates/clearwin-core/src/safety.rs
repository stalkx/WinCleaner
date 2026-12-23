//! Protected-path policy.
//!
//! Every filesystem mutation in ClearWin must pass [`SafetyPolicy::check`].
//! The policy follows a deny-by-default model:
//!
//! * critical Windows directories are always rejected;
//! * protected user/system directories are rejected unless they sit inside an
//!   explicitly approved cleanup root;
//! * a target must live inside one of the approved cleanup roots;
//! * paths containing `..`, relative paths, symbolic links and junctions are
//!   rejected before any filesystem operation.
//!
//! The policy is deliberately independent from the scanner and cleaner so it
//! can be tested exhaustively and reused by both.

use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Reasons a path may not be touched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SafetyViolation {
    #[error("path is not absolute: {0}")]
    NotAbsolute(PathBuf),

    #[error("path contains a parent-directory traversal: {0}")]
    Traversal(PathBuf),

    #[error("path is a symbolic link or reparse point: {0}")]
    ReparsePoint(PathBuf),

    #[error("path is critical to Windows and is never cleaned: {0}")]
    Critical(PathBuf),

    #[error("path is inside a protected location: {0}")]
    Protected(PathBuf),

    #[error("path is outside the approved cleanup locations: {0}")]
    OutsideApprovedRoots(PathBuf),
}

/// Deny-by-default cleanup policy.
#[derive(Debug, Clone, Default)]
pub struct SafetyPolicy {
    critical: Vec<PathBuf>,
    protected: Vec<PathBuf>,
    approved: Vec<PathBuf>,
}

impl SafetyPolicy {
    pub fn new(protected: Vec<PathBuf>, approved: Vec<PathBuf>) -> Self {
        Self {
            critical: Vec::new(),
            protected: normalize_roots(protected),
            approved: normalize_roots(approved),
        }
    }

    pub fn with_critical(mut self, critical: Vec<PathBuf>) -> Self {
        self.critical = normalize_roots(critical);
        self
    }

    /// Build the policy used by the shipping application.
    pub fn windows_default() -> Self {
        let mut critical = Vec::new();
        let mut protected = Vec::new();
        let mut approved = Vec::new();

        if let Some(system_root) = env::var_os("SystemRoot") {
            let windows = PathBuf::from(system_root);
            critical.push(windows.join("System32"));
            critical.push(windows.join("SysWOW64"));
            critical.push(windows.join("WinSxS"));
            critical.push(windows.join("servicing"));
            critical.push(windows.join("Boot"));
            critical.push(windows.join("Fonts"));
            critical.push(windows.join("assembly"));
            critical.push(windows.join("System32").join("drivers"));

            protected.push(windows.clone());
            approved.push(windows.join("Temp"));
            approved.push(windows.join("SystemTemp"));
        }

        for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
            if let Some(value) = env::var_os(key) {
                protected.push(PathBuf::from(value));
            }
        }

        if let Some(profile) = env::var_os("USERPROFILE") {
            let profile = PathBuf::from(profile);
            // The entire profile is protected by default; approved cache and
            // temporary folders inside it remain eligible because `check`
            // accepts an approved root underneath a protected one.
            protected.push(profile.clone());
            for folder in [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Videos",
                "Music",
                "OneDrive",
                "Favorites",
                "Links",
                "Contacts",
                "Saved Games",
                "Searches",
            ] {
                protected.push(profile.join(folder));
            }
        }

        if let Some(drive) = env::var_os("SystemDrive") {
            let root = drive_root(&drive);
            protected.push(root.join("$Recycle.Bin"));
            protected.push(root.join("System Volume Information"));
            protected.push(root.join("Recovery"));
        }

        // Per-user temporary directories.
        for key in ["TEMP", "TMP"] {
            if let Some(value) = env::var_os(key) {
                approved.push(PathBuf::from(value));
            }
        }
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            approved.push(local.join("Temp"));
            // Rebuildable Explorer caches and application crash dumps. Scan
            // categories further restrict these folders to known file names.
            approved.push(local.join("Microsoft").join("Windows").join("Explorer"));
            approved.push(local.join("CrashDumps"));
        }
        // Exact GPU-driver shader-cache leaves only; vendor folders and driver
        // install locations remain outside the approved set.
        approved.extend(crate::gpu_cache::all_cache_roots());

        Self {
            critical: normalize_roots(critical),
            protected: normalize_roots(protected),
            approved: normalize_roots(approved),
        }
    }

    pub fn critical_roots(&self) -> &[PathBuf] {
        &self.critical
    }

    pub fn protected_roots(&self) -> &[PathBuf] {
        &self.protected
    }

    pub fn approved_roots(&self) -> &[PathBuf] {
        &self.approved
    }

    /// Extend the approved roots with additional, already-discovered cache
    /// folders. Used by the browser cleaner so only the exact cache roots that
    /// detection returned become eligible; nothing broader is approved.
    pub fn with_extra_approved(mut self, extra: impl IntoIterator<Item = PathBuf>) -> Self {
        self.approved.extend(extra);
        self.approved = normalize_roots(self.approved);
        self
    }

    /// Whether a path is inside a critical Windows location.
    pub fn is_critical(&self, path: &Path) -> bool {
        let path = normalize(path);
        self.critical.iter().any(|root| is_within(&path, root))
    }

    /// Whether a path is inside a protected location. Note that an approved
    /// cleanup root underneath a protected directory (for example
    /// `C:\Windows\Temp`) is still accepted by [`Self::check`].
    pub fn is_protected(&self, path: &Path) -> bool {
        let path = normalize(path);
        self.protected.iter().any(|root| is_within(&path, root))
    }

    pub fn is_approved(&self, path: &Path) -> bool {
        let path = normalize(path);
        self.approved.iter().any(|root| is_within(&path, root))
    }

    /// Validate a prospective cleanup target. Does not require the path to
    /// exist, so callers can validate categories before scanning them.
    pub fn check(&self, path: &Path) -> Result<(), SafetyViolation> {
        if !path.is_absolute() {
            return Err(SafetyViolation::NotAbsolute(path.to_path_buf()));
        }
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(SafetyViolation::Traversal(path.to_path_buf()));
        }
        if is_reparse_point(path) {
            return Err(SafetyViolation::ReparsePoint(path.to_path_buf()));
        }

        let normalized = normalize(path);
        if self
            .critical
            .iter()
            .any(|root| is_within(&normalized, root))
        {
            return Err(SafetyViolation::Critical(path.to_path_buf()));
        }

        let approved = self
            .approved
            .iter()
            .any(|root| is_within(&normalized, root));
        let protected = self
            .protected
            .iter()
            .any(|root| is_within(&normalized, root));

        if protected && !approved {
            return Err(SafetyViolation::Protected(path.to_path_buf()));
        }
        if !approved {
            return Err(SafetyViolation::OutsideApprovedRoots(path.to_path_buf()));
        }
        Ok(())
    }
}

fn normalize_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = roots.into_iter().map(|root| normalize(&root)).collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Canonicalize when possible so `..`, junctions and 8.3 aliases are resolved;
/// otherwise fall back to the lexical path.
fn normalize(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Component-wise, case-insensitive Windows path comparison.
pub(crate) fn is_within(path: &Path, root: &Path) -> bool {
    let path = comparable_components(path);
    let root = comparable_components(root);
    !root.is_empty() && path.len() >= root.len() && path[..root.len()] == root[..]
}

/// Whether two path strings identify the same location. Used to confirm that a
/// file opened by handle is still the path that was previewed.
pub(crate) fn paths_equal(left: &Path, right: &Path) -> bool {
    comparable_components(left) == comparable_components(right)
}

fn comparable_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| match component {
            Component::Prefix(prefix) => {
                Some(normalize_prefix(&prefix.as_os_str().to_string_lossy()))
            }
            Component::Normal(part) => Some(part.to_string_lossy().to_ascii_lowercase()),
            Component::ParentDir => Some("..".to_string()),
            Component::RootDir | Component::CurDir => None,
        })
        .collect()
}

/// Normalize verbatim prefixes (`\\?\C:`) and UNC prefixes so canonicalized
/// and plain paths compare equal.
fn normalize_prefix(prefix: &str) -> String {
    let text = prefix.strip_prefix(r"\\?\UNC\").map_or_else(
        || prefix.strip_prefix(r"\\?\").unwrap_or(prefix).to_string(),
        |rest| format!(r"\\{rest}"),
    );
    text.trim_end_matches('\\').to_ascii_lowercase()
}

fn drive_root(value: &std::ffi::OsStr) -> PathBuf {
    let text = value.to_string_lossy();
    PathBuf::from(format!("{}\\", text.trim_end_matches('\\')))
}

#[cfg(windows)]
pub fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn allow_only(approved: &Path) -> SafetyPolicy {
        SafetyPolicy::new(Vec::new(), vec![approved.to_path_buf()])
    }

    #[test]
    fn accepts_paths_inside_approved_roots() {
        let approved = tempfile::tempdir().unwrap();
        let file = approved.path().join("cache").join("entry.tmp");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"x").unwrap();

        assert!(allow_only(approved.path()).check(&file).is_ok());
        assert!(allow_only(approved.path()).check(approved.path()).is_ok());
    }

    #[test]
    fn rejects_relative_paths() {
        let approved = tempfile::tempdir().unwrap();
        let policy = allow_only(approved.path());
        assert!(matches!(
            policy.check(Path::new("cache\\entry.tmp")),
            Err(SafetyViolation::NotAbsolute(_))
        ));
    }

    #[test]
    fn rejects_parent_directory_traversal() {
        let approved = tempfile::tempdir().unwrap();
        let policy = allow_only(approved.path());
        let sneaky = approved.path().join("..").join("outside.txt");
        assert!(matches!(
            policy.check(&sneaky),
            Err(SafetyViolation::Traversal(_))
        ));
    }

    #[test]
    fn rejects_paths_outside_approved_roots() {
        let approved = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let policy = allow_only(approved.path());
        assert!(matches!(
            policy.check(&elsewhere.path().join("file.txt")),
            Err(SafetyViolation::OutsideApprovedRoots(_))
        ));
    }

    #[test]
    fn rejects_protected_locations() {
        let approved = tempfile::tempdir().unwrap();
        let documents = tempfile::tempdir().unwrap();
        let policy = SafetyPolicy::new(
            vec![documents.path().to_path_buf()],
            vec![approved.path().to_path_buf()],
        );

        let target = documents.path().join("letter.docx");
        fs::write(&target, b"x").unwrap();
        assert!(matches!(
            policy.check(&target),
            Err(SafetyViolation::Protected(_))
        ));
    }

    #[test]
    fn critical_roots_are_never_cleaned_even_if_approved() {
        let root = tempfile::tempdir().unwrap();
        let policy = SafetyPolicy::new(
            vec![root.path().to_path_buf()],
            vec![root.path().to_path_buf()],
        )
        .with_critical(vec![root.path().to_path_buf()]);

        let target = root.path().join("drivers").join("disk.sys");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"x").unwrap();
        assert!(matches!(
            policy.check(&target),
            Err(SafetyViolation::Critical(_))
        ));
    }

    #[test]
    fn approved_root_is_not_treated_as_protected() {
        let approved = tempfile::tempdir().unwrap();
        let policy = SafetyPolicy::new(
            vec![approved.path().to_path_buf()],
            vec![approved.path().to_path_buf()],
        );
        assert!(policy.is_protected(approved.path()));
        assert!(policy.check(approved.path()).is_ok());
    }

    #[test]
    fn extra_approved_roots_extend_but_do_not_broaden_existing_roots() {
        let base = tempfile::tempdir().unwrap();
        let policy = SafetyPolicy::default()
            .with_extra_approved(vec![base.path().join("Chrome").join("Cache")]);
        let approved_file = base.path().join("Chrome").join("Cache").join("data_0");
        fs::create_dir_all(approved_file.parent().unwrap()).unwrap();
        fs::write(&approved_file, b"x").unwrap();
        assert!(policy.check(&approved_file).is_ok());
        assert!(!policy.is_approved(&base.path().join("Chrome")));
    }

    #[test]
    fn windows_default_approves_only_exact_gpu_cache_roots() {
        let roots = crate::gpu_cache::all_cache_roots();
        if roots.is_empty() {
            return;
        }
        let policy = SafetyPolicy::windows_default();
        for root in roots {
            assert!(
                policy.is_approved(&root),
                "expected approved GPU shader-cache root {}",
                root.display()
            );
            assert!(
                policy.is_approved(&root.join("nested").join("shader.bin")),
                "files inside {} must be approved",
                root.display()
            );
            let parent = root.parent().expect("cache root has a parent");
            assert!(
                !policy.is_approved(parent),
                "GPU cache parent {} must not be approved",
                parent.display()
            );
        }
    }

    #[test]
    fn windows_paths_compare_case_insensitively() {
        let approved = tempfile::tempdir().unwrap();
        let policy = allow_only(approved.path());
        let upper = PathBuf::from(approved.path().to_string_lossy().to_uppercase());
        assert!(policy.is_approved(&upper));
    }

    #[test]
    fn symlinks_outside_approved_roots_are_rejected() {
        let approved = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("private.txt"), b"secret").unwrap();

        let link = approved.path().join("link");
        if create_dir_link(outside.path(), &link).is_err() {
            // Creating symlinks/junctions may require privileges; skip then.
            return;
        }

        let policy = allow_only(approved.path());
        let result = policy.check(&link.join("private.txt"));
        assert!(
            result.is_err(),
            "path through a directory link must not be cleaned: {result:?}"
        );
    }

    #[cfg(windows)]
    fn create_dir_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_dir(target, link)
    }

    #[cfg(not(windows))]
    fn create_dir_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }
}
