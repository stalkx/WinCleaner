//! Read-only disk space analysis.
//!
//! The analyzer measures one folder tree and reports the largest immediate
//! subfolders plus the largest files below it. It never deletes, moves, or
//! changes anything, and it never follows junctions or symbolic links.
//!
//! Every byte comes from `metadata.len()` of a file that was actually read. A
//! folder that cannot be opened is counted as skipped and is excluded from the
//! totals rather than estimated.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use chrono::Utc;
use walkdir::WalkDir;

use crate::error::{CoreError, Result};
use crate::safety;
use crate::scanner::display_path;

/// Number of large files reported by default.
pub const LARGE_FILE_LIMIT: usize = 100;

/// Maximum number of immediate subfolders reported. A folder with tens of
/// thousands of children would otherwise create an unusable interface.
pub const FOLDER_LIMIT: usize = 250;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// Measured size of one immediate subfolder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderUsage {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
}

/// One of the largest files found below the analyzed root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LargeFile {
    pub path: PathBuf,
    pub bytes: u64,
    /// Seconds since the Unix epoch, when the filesystem provides it.
    pub modified_unix: Option<i64>,
}

/// Live counters for a running analysis. There is intentionally no percentage:
/// the total size is unknown until the tree has been walked, so showing one
/// would be an invented number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyzeProgress {
    pub bytes: u64,
    pub files: u64,
    /// Current location without the Windows verbatim prefix, for display only.
    pub current_path: String,
}

/// Complete result of one analysis. Partial results are kept when the user
/// cancels, with `cancelled` set and counters left at their measured values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzeReport {
    pub root: PathBuf,
    pub started_at_unix: i64,
    pub finished_at_unix: i64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub total_bytes: u64,
    pub total_files: u64,
    /// Files or folders that could not be read. They are never included in the
    /// totals.
    pub skipped: u64,
    /// Regular files that sit directly in the analyzed folder.
    pub loose_bytes: u64,
    pub loose_files: u64,
    /// Immediate subfolders, largest first. Empty folders are included with a
    /// size of zero so the user can still navigate into them.
    pub folders: Vec<FolderUsage>,
    /// Number of immediate subfolders before the display limit was applied.
    pub folder_count: usize,
    /// Largest files below the root, largest first.
    pub large_files: Vec<LargeFile>,
}

impl AnalyzeReport {
    pub fn root_text(&self) -> String {
        display_path(&self.root)
    }

    pub fn duration_text(&self) -> String {
        if self.duration_ms < 1_000 {
            format!("{} ms", self.duration_ms)
        } else {
            format!("{:.1} s", self.duration_ms as f64 / 1_000.0)
        }
    }
}

/// Analyze `root` with the default report limits.
pub fn analyze(
    root: &Path,
    cancel: &AtomicBool,
    on_progress: impl FnMut(&AnalyzeProgress),
) -> Result<AnalyzeReport> {
    analyze_with_limits(root, LARGE_FILE_LIMIT, FOLDER_LIMIT, cancel, on_progress)
}

/// Analyze `root` with explicit limits. Limits exist for tests and for keeping
/// the UI responsive; they never change the measured totals.
pub fn analyze_with_limits(
    root: &Path,
    large_file_limit: usize,
    folder_limit: usize,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&AnalyzeProgress),
) -> Result<AnalyzeReport> {
    let started = Instant::now();
    let started_at_unix = Utc::now().timestamp();

    let metadata = fs::symlink_metadata(root).map_err(|error| CoreError::io(root, error))?;
    if safety::is_reparse_point(root) {
        return Err(CoreError::Config(format!(
            "Refusing to analyze a symbolic link or junction: {}",
            root.display()
        )));
    }
    if !metadata.is_dir() {
        return Err(CoreError::Config(format!(
            "Not a folder: {}",
            root.display()
        )));
    }

    let root = fs::canonicalize(root).map_err(|error| CoreError::io(root, error))?;

    // Seed the folder table with the immediate children so empty folders remain
    // visible and navigable even when no file is ever found below them.
    let mut folders: HashMap<String, FolderUsage> = HashMap::new();
    if let Ok(children) = fs::read_dir(&root) {
        for child in children.flatten() {
            let path = child.path();
            let is_dir = fs::symlink_metadata(&path)
                .map(|metadata| metadata.is_dir() && !safety::is_reparse_point(&path))
                .unwrap_or(false);
            if !is_dir {
                continue;
            }
            let name = child.file_name().to_string_lossy().into_owned();
            folders.insert(
                name.clone(),
                FolderUsage {
                    name,
                    path,
                    bytes: 0,
                    files: 0,
                },
            );
        }
    }

    let mut total_bytes: u64 = 0;
    let mut total_files: u64 = 0;
    let mut skipped: u64 = 0;
    let mut loose_bytes: u64 = 0;
    let mut loose_files: u64 = 0;
    let mut cancelled = false;
    let mut last_emit = Instant::now();
    let mut largest: BinaryHeap<std::cmp::Reverse<FileCandidate>> = BinaryHeap::new();

    on_progress(&AnalyzeProgress {
        bytes: 0,
        files: 0,
        current_path: display_path(&root),
    });

    let walker = WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !safety::is_reparse_point(entry.path()));

    for entry in walker {
        if cancel.load(AtomicOrdering::Relaxed) {
            cancelled = true;
            break;
        }

        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                skipped += 1;
                tracing::debug!(%error, "skipping unreadable analysis entry");
                continue;
            }
        };

        if entry.depth() == 0 || !entry.file_type().is_file() {
            continue;
        }

        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                skipped += 1;
                tracing::debug!(path = %entry.path().display(), %error, "skipping unreadable file");
                continue;
            }
        };
        let bytes = metadata.len();
        total_bytes = total_bytes.saturating_add(bytes);
        total_files += 1;

        let relative = entry.path().strip_prefix(&root).ok();
        let component_count = relative.map(|path| path.components().count()).unwrap_or(1);
        if component_count == 1 {
            loose_bytes = loose_bytes.saturating_add(bytes);
            loose_files += 1;
        } else if let Some(first) = relative.and_then(|path| path.components().next()) {
            let name = first.as_os_str().to_string_lossy().into_owned();
            let folder = folders.entry(name.clone()).or_insert_with(|| FolderUsage {
                path: root.join(first.as_os_str()),
                name: name.clone(),
                bytes: 0,
                files: 0,
            });
            folder.bytes = folder.bytes.saturating_add(bytes);
            folder.files += 1;
        }

        if large_file_limit > 0 {
            let modified_unix = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs() as i64);
            largest.push(std::cmp::Reverse(FileCandidate {
                bytes,
                path: entry.path().to_path_buf(),
                modified_unix,
            }));
            if largest.len() > large_file_limit {
                largest.pop();
            }
        }

        if last_emit.elapsed() >= PROGRESS_INTERVAL {
            on_progress(&AnalyzeProgress {
                bytes: total_bytes,
                files: total_files,
                current_path: display_path(entry.path()),
            });
            last_emit = Instant::now();
        }
    }

    let folder_count = folders.len();
    let mut folders: Vec<FolderUsage> = folders.into_values().collect();
    folders.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
            .then_with(|| left.path.cmp(&right.path))
    });
    folders.truncate(folder_limit);

    let mut large_files: Vec<LargeFile> = largest
        .into_iter()
        .map(|std::cmp::Reverse(candidate)| LargeFile {
            path: candidate.path,
            bytes: candidate.bytes,
            modified_unix: candidate.modified_unix,
        })
        .collect();
    large_files.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| left.path.cmp(&right.path))
    });

    let finished_at_unix = Utc::now().timestamp();
    let report = AnalyzeReport {
        root: root.clone(),
        started_at_unix,
        finished_at_unix,
        duration_ms: started.elapsed().as_millis() as u64,
        cancelled,
        total_bytes,
        total_files,
        skipped,
        loose_bytes,
        loose_files,
        folders,
        folder_count,
        large_files,
    };

    on_progress(&AnalyzeProgress {
        bytes: report.total_bytes,
        files: report.total_files,
        current_path: display_path(&report.root),
    });

    Ok(report)
}

/// Candidate kept in the bounded large-file heap. Ordering is by size and then
/// path so the heap is deterministic when many files share a size.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileCandidate {
    bytes: u64,
    path: PathBuf,
    modified_unix: Option<i64>,
}

impl Ord for FileCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bytes
            .cmp(&other.bytes)
            .then_with(|| self.path.cmp(&other.path))
    }
}

impl PartialOrd for FileCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    #[test]
    fn measures_folders_loose_files_and_totals() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("alpha/a.bin"), 100);
        write(&dir.path().join("alpha/nested/b.bin"), 50);
        write(&dir.path().join("beta/c.bin"), 25);
        write(&dir.path().join("loose.bin"), 10);
        fs::create_dir_all(dir.path().join("empty")).unwrap();

        let cancel = AtomicBool::new(false);
        let report = analyze(dir.path(), &cancel, |_| {}).unwrap();

        assert_eq!(report.total_bytes, 185);
        assert_eq!(report.total_files, 4);
        assert_eq!(report.loose_bytes, 10);
        assert_eq!(report.loose_files, 1);
        assert_eq!(report.folder_count, 3);
        assert_eq!(report.folders[0].name, "alpha");
        assert_eq!(report.folders[0].bytes, 150);
        assert_eq!(report.folders[0].files, 2);
        assert_eq!(report.folders[1].name, "beta");
        assert_eq!(report.folders[1].bytes, 25);
        assert!(report.folders.iter().any(|f| f.name == "empty"));
        assert!(!report.cancelled);
        assert_eq!(report.skipped, 0);
    }

    #[test]
    fn large_files_are_sorted_and_limited() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("one/a.bin"), 30);
        write(&dir.path().join("two/b.bin"), 90);
        write(&dir.path().join("three/c.bin"), 60);

        let cancel = AtomicBool::new(false);
        let report = analyze_with_limits(dir.path(), 2, 10, &cancel, |_| {}).unwrap();

        assert_eq!(report.large_files.len(), 2);
        assert_eq!(report.large_files[0].bytes, 90);
        assert_eq!(report.large_files[1].bytes, 60);
        assert!(report.total_bytes == 180, "totals must not be limited");
    }

    #[test]
    fn folder_and_file_limits_only_affect_the_report() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..6 {
            write(
                &dir.path().join(format!("folder-{index}/file.bin")),
                10 + index,
            );
        }

        let cancel = AtomicBool::new(false);
        let report = analyze_with_limits(dir.path(), 0, 2, &cancel, |_| {}).unwrap();

        assert_eq!(report.folder_count, 6);
        assert_eq!(report.folders.len(), 2);
        assert!(report.large_files.is_empty());
        assert_eq!(report.total_files, 6);
    }

    #[test]
    fn cancellation_returns_a_partial_report() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("alpha/a.bin"), 10);
        write(&dir.path().join("beta/b.bin"), 20);

        let cancel = AtomicBool::new(true);
        let report = analyze(dir.path(), &cancel, |_| {}).unwrap();

        assert!(report.cancelled);
        assert_eq!(report.total_files, 0);
        assert!(report.folders.iter().all(|folder| folder.files == 0));
    }

    #[test]
    fn rejects_missing_and_non_directory_roots() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);

        let missing = analyze(&dir.path().join("missing"), &cancel, |_| {});
        assert!(missing.is_err());

        let file = dir.path().join("file.bin");
        write(&file, 1);
        let not_folder = analyze(&file, &cancel, |_| {});
        assert!(not_folder.is_err());
    }

    #[test]
    fn progress_reports_real_counters() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("alpha/a.bin"), 7);

        let cancel = AtomicBool::new(false);
        let mut last = AnalyzeProgress::default();
        let report = analyze(dir.path(), &cancel, |progress| {
            last = progress.clone();
        })
        .unwrap();

        assert_eq!(report.total_bytes, 7);
        assert_eq!(last.bytes, 7);
        assert_eq!(last.files, 1);
        assert!(!last.current_path.is_empty());
    }

    #[test]
    fn display_path_is_used_for_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let report = analyze(dir.path(), &cancel, |_| {}).unwrap();

        assert!(!report.root_text().starts_with(r"\\?\"));
        assert!(report.duration_text().ends_with("ms") || report.duration_text().ends_with('s'));
    }
}
