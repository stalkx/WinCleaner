//! Read-only, cancellable scanning of approved cleanup categories.
//!
//! The scanner never deletes or modifies anything. It resolves each category
//! root, validates it against the [`SafetyPolicy`], then walks regular files
//! without following reparse points. Every byte reported to the user comes from
//! `metadata.len()`; there are no estimates or simulated results.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::{CoreError, Result};
use crate::gpu_cache::{self, GpuVendor};
use crate::safety::{self, SafetyPolicy};

/// Whether a category is ordinary disposable data or something that can contain
/// private information (and therefore needs explicit consent later).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategorySafety {
    Safe,
    Sensitive,
}

impl CategorySafety {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Safe => "SAFE",
            Self::Sensitive => "SENSITIVE",
        }
    }
}

/// Restrict which files inside a category root are measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoryFilter {
    /// Every regular file below the root.
    Everything,
    /// File names with one of the prefixes and the given extension. An empty
    /// prefix list accepts any name with the extension.
    Names {
        prefixes: Vec<&'static str>,
        extension: &'static str,
    },
}

impl CategoryFilter {
    pub(crate) fn matches(&self, path: &Path) -> bool {
        match self {
            Self::Everything => true,
            Self::Names {
                prefixes,
                extension,
            } => {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    return false;
                };
                if !name.to_ascii_lowercase().ends_with(extension) {
                    return false;
                }
                prefixes.is_empty()
                    || prefixes
                        .iter()
                        .any(|prefix| name.to_ascii_lowercase().starts_with(prefix))
            }
        }
    }
}

/// A named, explainable group of disposable files.
#[derive(Debug, Clone)]
pub struct CleanupCategory {
    pub id: String,
    pub title: String,
    pub description: String,
    /// Why the category is considered disposable and what is deliberately
    /// excluded. Shown in the preview before any cleanup exists.
    pub note: String,
    pub safety: CategorySafety,
    pub filter: CategoryFilter,
    pub roots: Vec<PathBuf>,
}

impl CleanupCategory {
    /// The categories ClearWin measures in this build. Every root is an
    /// approved cleanup location or a cache-specific folder inside one.
    pub fn windows_defaults() -> Vec<Self> {
        let mut categories = Vec::new();
        let local_app_data = env::var_os("LOCALAPPDATA").map(PathBuf::from);

        let mut user_roots: Vec<PathBuf> = Vec::new();
        for key in ["TEMP", "TMP"] {
            if let Some(value) = env::var_os(key) {
                user_roots.push(PathBuf::from(value));
            }
        }
        if let Some(local) = &local_app_data {
            user_roots.push(local.join("Temp"));
        }
        if !user_roots.is_empty() {
            categories.push(Self {
                id: "user-temp".into(),
                title: "Your temporary files".into(),
                description: "Scratch files that applications leave behind in your temporary folder."
                    .into(),
                note: "Only the folders reported by TEMP, TMP, and LocalAppData\\Temp are read. Personal folders are never scanned.".into(),
                safety: CategorySafety::Safe,
                filter: CategoryFilter::Everything,
                roots: user_roots,
            });
        }

        if let Some(system_root) = env::var_os("SystemRoot") {
            let system_root = PathBuf::from(system_root);
            categories.push(Self {
                id: "windows-temp".into(),
                title: "Windows temporary files".into(),
                description: "Installer, servicing, and setup leftovers in the Windows temp folders."
                    .into(),
                note: "Restricted to Windows\\Temp and Windows\\SystemTemp. No other Windows directory is touched.".into(),
                safety: CategorySafety::Safe,
                filter: CategoryFilter::Everything,
                roots: vec![system_root.join("Temp"), system_root.join("SystemTemp")],
            });
        }

        if let Some(local) = &local_app_data {
            categories.push(Self {
                id: "thumbnail-cache".into(),
                title: "Thumbnail & icon cache".into(),
                description: "Rebuildable image previews and Explorer icon cache entries.".into(),
                note: "Only thumbcache_*.db and iconcache_*.db files are measured. Explorer rebuilds them on demand.".into(),
                safety: CategorySafety::Safe,
                filter: CategoryFilter::Names {
                    prefixes: vec!["thumbcache_", "iconcache_"],
                    extension: ".db",
                },
                roots: vec![local.join("Microsoft").join("Windows").join("Explorer")],
            });
        }

        for (vendor, roots) in gpu_cache::vendor_cache_roots() {
            if roots.is_empty() {
                continue;
            }
            let (title, description, note) = match vendor {
                GpuVendor::Nvidia => (
                    "NVIDIA shader cache",
                    "Compiled DirectX, OpenGL, and compute shader caches created by NVIDIA drivers.",
                    "Only NVIDIA DXCache, GLCache, ComputeCache, OptixCache, PerDriverVersion, and legacy NV_Cache folders are measured. Game saves, profiles, and driver files are never touched.",
                ),
                GpuVendor::Amd => (
                    "AMD shader cache",
                    "Compiled DirectX, OpenGL, and Vulkan shader caches created by AMD graphics drivers.",
                    "Only AMD Dx9Cache, DxCache, DxcCache, GLCache, OglpCache, and VkCache folders under Local and LocalLow are measured. Game saves, profiles, and driver files are never touched.",
                ),
                GpuVendor::Intel => (
                    "Intel shader cache",
                    "Compiled shader caches created by Intel graphics drivers.",
                    "Only Intel ShaderCache folders under Local and LocalLow are measured. Game saves, profiles, and driver files are never touched.",
                ),
            };
            categories.push(Self {
                id: vendor.category_id().into(),
                title: title.into(),
                description: description.into(),
                note: note.into(),
                safety: CategorySafety::Safe,
                filter: CategoryFilter::Everything,
                roots,
            });
        }

        if let Some(local) = &local_app_data {
            categories.push(Self {
                id: "crash-dumps".into(),
                title: "Application crash dumps".into(),
                description: "Memory dumps written when an application stops responding or crashes."
                    .into(),
                note: "Only .dmp files in LocalAppData\\CrashDumps are measured. They can contain private memory contents, so they are marked sensitive.".into(),
                safety: CategorySafety::Sensitive,
                filter: CategoryFilter::Names {
                    prefixes: Vec::new(),
                    extension: ".dmp",
                },
                roots: vec![local.join("CrashDumps")],
            });
        }

        categories
    }
}

/// Live counters delivered while a scan runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanProgress {
    pub category_id: String,
    pub category_title: String,
    /// 1-based index of the category currently being scanned.
    pub category_index: usize,
    pub categories_total: usize,
    pub bytes: u64,
    pub files: u64,
    /// Current location without the Windows verbatim prefix, for display only.
    pub current_path: String,
    /// Fraction of the category/root plan completed, in `0.0..=1.0`.
    pub progress: f32,
    /// Categories that have finished scanning. Their measurements are final;
    /// the category currently in progress is not included.
    pub completed: Vec<CategoryResult>,
}

/// Measured result for one category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryResult {
    pub id: String,
    pub title: String,
    pub description: String,
    pub note: String,
    pub safety: CategorySafety,
    pub bytes: u64,
    pub files: u64,
    /// Files or directories that could not be read. They are never counted as
    /// reclaimable space.
    pub skipped: u64,
    /// Roots from this category that were valid and scanned.
    pub roots_scanned: u64,
}

/// Complete scan result, also used as the persisted last-scan summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScanReport {
    pub started_at_unix: i64,
    pub finished_at_unix: i64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub categories: Vec<CategoryResult>,
    /// Number of categories the scan planned to measure. This can exceed
    /// `categories.len()` when the user cancels partway through.
    #[serde(default)]
    pub categories_planned: usize,
    pub skipped_files: u64,
    /// Roots that were missing, unreadable, or rejected by the safety policy.
    pub skipped_roots: u64,
}

impl ScanReport {
    pub fn total_bytes(&self) -> u64 {
        self.categories.iter().map(|item| item.bytes).sum()
    }

    pub fn total_files(&self) -> u64 {
        self.categories.iter().map(|item| item.files).sum()
    }

    pub fn categories_total(&self) -> usize {
        self.categories_planned.max(self.categories.len())
    }

    /// Categories with at least one readable root, even when they contain no
    /// files. Categories whose roots were all skipped are not meaningful.
    pub fn scanned_category_count(&self) -> usize {
        self.categories
            .iter()
            .filter(|category| category.roots_scanned > 0)
            .count()
    }
}

/// Scan the supplied categories. The callback is invoked at a bounded rate and
/// at category/root boundaries. Cancellation is cooperative and leaves all
/// counters at their measured values.
pub fn scan(
    categories: &[CleanupCategory],
    policy: &SafetyPolicy,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&ScanProgress),
) -> ScanReport {
    let started = Instant::now();
    let started_at_unix = Utc::now().timestamp();
    let categories_total = categories.len();

    let mut report = ScanReport {
        started_at_unix,
        finished_at_unix: started_at_unix,
        categories_planned: categories_total,
        ..ScanReport::default()
    };

    let mut total_bytes: u64 = 0;
    let mut total_files: u64 = 0;
    let mut last_emit = Instant::now();
    let mut last_progress = 0.0f32;
    // A category that was interrupted after measuring at least one file. Its
    // partial measurement is kept so a cancelled scan never hides work it did.
    let mut partial: Option<CategoryResult> = None;

    'categories: for (index, category) in categories.iter().enumerate() {
        let mut result = CategoryResult {
            id: category.id.to_string(),
            title: category.title.to_string(),
            description: category.description.to_string(),
            note: category.note.to_string(),
            safety: category.safety,
            bytes: 0,
            files: 0,
            skipped: 0,
            roots_scanned: 0,
        };

        // Resolve, validate, and de-duplicate roots before walking them.
        let mut roots = resolve_roots(category, policy, &mut report.skipped_roots);
        roots.sort_by_key(|path| path.components().count());
        roots.dedup();

        let roots_total = roots.len().max(1);

        for (root_index, root) in roots.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                if result.files > 0 || result.skipped > 0 || result.roots_scanned > 0 {
                    partial = Some(result);
                }
                break 'categories;
            }

            last_progress = (index as f32 + root_index as f32 / roots_total as f32)
                / categories_total.max(1) as f32;

            let walker = WalkDir::new(root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    entry.depth() == 0 || !safety::is_reparse_point(entry.path())
                });

            for entry in walker {
                if cancel.load(Ordering::Relaxed) {
                    report.cancelled = true;
                    if result.files > 0 || result.skipped > 0 || result.roots_scanned > 0 {
                        partial = Some(result);
                    }
                    break 'categories;
                }

                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        result.skipped += 1;
                        tracing::debug!(%error, "skipping unreadable scan entry");
                        continue;
                    }
                };

                if entry.depth() == 0 || !entry.file_type().is_file() {
                    continue;
                }
                if !category.filter.matches(entry.path()) {
                    continue;
                }

                let bytes = match entry.metadata() {
                    Ok(metadata) => metadata.len(),
                    Err(error) => {
                        result.skipped += 1;
                        tracing::debug!(path = %entry.path().display(), %error, "skipping unreadable file");
                        continue;
                    }
                };

                result.files += 1;
                result.bytes = result.bytes.saturating_add(bytes);
                total_files += 1;
                total_bytes = total_bytes.saturating_add(bytes);

                if last_emit.elapsed() >= Duration::from_millis(120) {
                    push_progress(
                        &mut on_progress,
                        category,
                        index,
                        categories_total,
                        total_bytes,
                        total_files,
                        entry.path(),
                        last_progress,
                        &report.categories,
                    );
                    last_emit = Instant::now();
                }
            }

            result.roots_scanned += 1;
            last_progress = (index as f32 + (root_index + 1) as f32 / roots_total as f32)
                / categories_total.max(1) as f32;
            push_progress(
                &mut on_progress,
                category,
                index,
                categories_total,
                total_bytes,
                total_files,
                root,
                last_progress,
                &report.categories,
            );
        }

        report.categories.push(result);
        push_progress(
            &mut on_progress,
            category,
            index,
            categories_total,
            total_bytes,
            total_files,
            Path::new(""),
            last_progress,
            &report.categories,
        );
    }

    if let Some(result) = partial {
        report.categories.push(result);
    }

    report.skipped_files = report
        .categories
        .iter()
        .map(|category| category.skipped)
        .sum();
    report.finished_at_unix = Utc::now().timestamp();
    report.duration_ms = started.elapsed().as_millis() as u64;

    let completed = report.categories.clone();
    on_progress(&ScanProgress {
        category_id: String::new(),
        category_title: completed
            .last()
            .map(|category| category.title.clone())
            .unwrap_or_default(),
        category_index: categories_total,
        categories_total,
        bytes: total_bytes,
        files: total_files,
        current_path: String::new(),
        progress: if report.cancelled {
            last_progress.clamp(0.0, 1.0)
        } else {
            1.0
        },
        completed,
    });

    report
}

/// Render a path for the interface. Windows canonicalization returns verbatim
/// paths (`\\?\C:\...`); they are correct but unpleasant to read.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

#[allow(clippy::too_many_arguments)]
fn push_progress(
    on_progress: &mut impl FnMut(&ScanProgress),
    category: &CleanupCategory,
    index: usize,
    categories_total: usize,
    bytes: u64,
    files: u64,
    path: &Path,
    progress: f32,
    completed: &[CategoryResult],
) {
    on_progress(&ScanProgress {
        category_id: category.id.to_string(),
        category_title: category.title.to_string(),
        category_index: index + 1,
        categories_total,
        bytes,
        files,
        current_path: display_path(path),
        progress: progress.clamp(0.0, 1.0),
        completed: completed.to_vec(),
    });
}

/// Canonicalize and validate category roots. Rejected roots are counted and
/// logged; they never contribute bytes.
fn resolve_roots(
    category: &CleanupCategory,
    policy: &SafetyPolicy,
    skipped_roots: &mut u64,
) -> Vec<PathBuf> {
    let mut resolved = Vec::new();
    for root in &category.roots {
        let canonical = match fs::canonicalize(root) {
            Ok(path) => path,
            Err(error) => {
                *skipped_roots += 1;
                tracing::debug!(
                    category = category.id,
                    path = %root.display(),
                    %error,
                    "category root unavailable"
                );
                continue;
            }
        };
        if !canonical.is_dir() {
            *skipped_roots += 1;
            continue;
        }
        match policy.check(&canonical) {
            Ok(()) => resolved.push(canonical),
            Err(error) => {
                *skipped_roots += 1;
                tracing::warn!(
                    category = category.id,
                    path = %canonical.display(),
                    %error,
                    "category root rejected by safety policy"
                );
            }
        }
    }
    resolved
}

/// Persist the last completed scan so the dashboard can report it honestly
/// after a restart. The file lives inside the local ClearWin data directory.
#[derive(Debug, Clone)]
pub struct ScanStore {
    path: PathBuf,
}

impl ScanStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Option<ScanReport> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "could not read last scan");
                return None;
            }
        };
        match serde_json::from_str(&text) {
            Ok(report) => Some(report),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "last scan file is malformed");
                None
            }
        }
    }

    pub fn save(&self, report: &ScanReport) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::io(parent.to_path_buf(), e))?;
        }
        let body = serde_json::to_string_pretty(report)
            .map_err(|e| CoreError::Config(format!("could not serialize scan report: {e}")))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| CoreError::io(tmp.clone(), e))?;
        fs::rename(&tmp, &self.path).map_err(|e| CoreError::io(self.path.clone(), e))?;
        Ok(())
    }

    /// Discard the persisted summary. Used after a cleanup changes the files on
    /// disk, so the dashboard never shows a stale recoverable total.
    pub fn clear(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(CoreError::io(self.path.clone(), error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn category(root: &Path) -> CleanupCategory {
        CleanupCategory {
            id: "test".into(),
            title: "Test category".into(),
            description: String::new(),
            note: String::new(),
            safety: CategorySafety::Safe,
            filter: CategoryFilter::Everything,
            roots: vec![root.to_path_buf()],
        }
    }

    fn policy(root: &Path) -> SafetyPolicy {
        SafetyPolicy::new(Vec::new(), vec![root.to_path_buf()])
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    #[test]
    fn measures_real_files_and_bytes() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 100);
        write(&dir.path().join("nested").join("b.tmp"), 250);
        fs::create_dir_all(dir.path().join("empty")).unwrap();

        let cancel = AtomicBool::new(false);
        let report = scan(
            &[category(dir.path())],
            &policy(dir.path()),
            &cancel,
            |_| {},
        );

        assert!(!report.cancelled);
        assert_eq!(report.categories.len(), 1);
        assert_eq!(report.total_files(), 2);
        assert_eq!(report.total_bytes(), 350);
        assert_eq!(report.categories[0].skipped, 0);
        assert_eq!(report.categories[0].roots_scanned, 1);
        assert_eq!(report.scanned_category_count(), 1);
    }

    #[test]
    fn honours_name_filters() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("thumbcache_64.db"), 10);
        write(&dir.path().join("iconcache_32.db"), 20);
        write(&dir.path().join("settings.dat"), 30);

        let mut item = category(dir.path());
        item.filter = CategoryFilter::Names {
            prefixes: vec!["thumbcache_", "iconcache_"],
            extension: ".db",
        };

        let cancel = AtomicBool::new(false);
        let report = scan(&[item], &policy(dir.path()), &cancel, |_| {});
        assert_eq!(report.total_files(), 2);
        assert_eq!(report.total_bytes(), 30);
    }

    #[test]
    fn cancelled_scan_reports_partial_measurements() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 10);
        write(&dir.path().join("b.tmp"), 20);

        let cancel = AtomicBool::new(true);
        let report = scan(
            &[category(dir.path())],
            &policy(dir.path()),
            &cancel,
            |_| {},
        );
        assert!(report.cancelled);
        assert!(report.categories.is_empty());
    }

    #[test]
    fn rejects_roots_outside_the_policy() {
        let scanned = tempfile::tempdir().unwrap();
        let allowed = tempfile::tempdir().unwrap();
        write(&scanned.path().join("a.tmp"), 5);

        let cancel = AtomicBool::new(false);
        let report = scan(
            &[category(scanned.path())],
            &policy(allowed.path()),
            &cancel,
            |_| {},
        );

        assert_eq!(report.total_files(), 0);
        assert_eq!(report.skipped_roots, 1);
        assert_eq!(report.categories[0].roots_scanned, 0);
    }

    #[test]
    fn deduplicates_overlapping_roots() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 10);

        let mut item = category(dir.path());
        item.roots = vec![dir.path().to_path_buf(), dir.path().to_path_buf()];

        let cancel = AtomicBool::new(false);
        let report = scan(&[item], &policy(dir.path()), &cancel, |_| {});
        assert_eq!(report.total_files(), 1);
        assert_eq!(report.total_bytes(), 10);
    }

    #[test]
    fn scan_store_roundtrips_and_ignores_missing_or_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("last_scan.json");
        let store = ScanStore::new(&path);
        assert!(store.load().is_none());

        let report = ScanReport {
            started_at_unix: 10,
            finished_at_unix: 20,
            duration_ms: 1000,
            cancelled: false,
            categories: vec![CategoryResult {
                id: "test".into(),
                title: "Test".into(),
                description: String::new(),
                note: String::new(),
                safety: CategorySafety::Safe,
                bytes: 42,
                files: 2,
                skipped: 0,
                roots_scanned: 1,
            }],
            categories_planned: 1,
            skipped_files: 0,
            skipped_roots: 0,
        };
        store.save(&report).unwrap();
        assert_eq!(store.load().unwrap(), report);
        assert!(!dir.path().join("last_scan.json.tmp").exists());

        fs::write(&path, "broken").unwrap();
        assert!(store.load().is_none());
    }

    #[test]
    fn progress_provides_real_counters() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 7);
        let cancel = AtomicBool::new(false);
        let mut last = ScanProgress::default();
        let report = scan(&[category(dir.path())], &policy(dir.path()), &cancel, |p| {
            last = p.clone();
        });
        assert_eq!(report.total_files(), 1);
        assert_eq!(last.files, 1);
        assert_eq!(last.bytes, 7);
        assert_eq!(last.progress, 1.0);
        assert_eq!(last.completed.len(), 1);
        assert_eq!(last.completed[0].files, 1);
    }

    #[test]
    fn cancellation_keeps_measurements_already_taken() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        write(&first.join("a.tmp"), 11);
        write(&second.join("b.tmp"), 22);

        let mut item = category(dir.path());
        item.roots = vec![first, second];

        let cancel = AtomicBool::new(false);
        let report = scan(&[item], &policy(dir.path()), &cancel, |_| {
            // Called at the root boundary after `first` was fully measured.
            cancel.store(true, Ordering::SeqCst);
        });

        assert!(report.cancelled);
        assert_eq!(report.categories.len(), 1);
        assert_eq!(report.total_files(), 1);
        assert_eq!(report.total_bytes(), 11);
        assert_eq!(report.categories[0].roots_scanned, 1);
    }

    #[test]
    fn vendor_shader_categories_are_safe_and_use_exact_roots() {
        let categories = CleanupCategory::windows_defaults();
        for (vendor, roots) in crate::gpu_cache::vendor_cache_roots() {
            if roots.is_empty() {
                continue;
            }
            let category = categories
                .iter()
                .find(|category| category.id == vendor.category_id())
                .expect("vendor category is present when roots are available");
            assert_eq!(category.safety, CategorySafety::Safe);
            assert!(matches!(category.filter, CategoryFilter::Everything));
            assert_eq!(category.roots, roots);
            assert!(!category.title.is_empty());
            assert!(!category.description.is_empty());
            assert!(!category.note.is_empty());
        }
    }

    #[test]
    fn strips_verbatim_prefix_for_display() {
        assert_eq!(
            display_path(Path::new(r"\\?\C:\Windows\Temp\file.tmp")),
            r"C:\Windows\Temp\file.tmp"
        );
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share\file.tmp")),
            r"\\server\share\file.tmp"
        );
        assert_eq!(
            display_path(Path::new(r"C:\Windows\Temp\file.tmp")),
            r"C:\Windows\Temp\file.tmp"
        );
    }
}
