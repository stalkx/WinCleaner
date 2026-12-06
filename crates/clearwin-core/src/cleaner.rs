//! Cleanup preview and execution for approved files.
//!
//! Cleanup is deliberately two-phase:
//!
//! 1. [`plan`] walks selected categories and opens every candidate with delete
//!    access, without deleting anything. The resulting [`CleanupPlan`] is the
//!    preview the user reviews.
//! 2. [`execute`] re-opens each candidate by path, confirms the handle still
//!    points at the same file identity and previewed size, checks that the final
//!    path is still inside the category root, and only then marks the file for
//!    deletion through that handle.
//!
//! The second phase never trusts a path check alone. Reparse points are opened
//! without following them, locked files are skipped with a reason, and a file
//! that changed or moved after the preview is left untouched. Nothing is ever
//! moved to the Recycle Bin: deletion is permanent and requires the caller to
//! have obtained explicit confirmation.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::{CoreError, Result};
use crate::safety::{self, SafetyPolicy, SafetyViolation};
use crate::scanner::{CleanupCategory, display_path};

/// Hard upper bound on a preview, so an enormous temporary folder cannot use
/// unbounded memory. When reached the plan is marked truncated and the user is
/// told to narrow the selection.
const MAX_PLAN_FILES: usize = 200_000;

/// Number of skipped entries retained for display and reporting.
const SKIP_SAMPLE_LIMIT: usize = 40;

/// Number of paths shown as preview samples by the interface.
pub const SAMPLE_PATH_LIMIT: usize = 8;

/// Why a file was not previewed or removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    Unreadable,
    ReparsePoint,
    Directory,
    ReadOnly,
    InUse,
    AccessDenied,
    Missing,
    Changed,
    Moved,
    OutsideApprovedRoots,
    DeleteFailed,
    Other,
}

impl SkipReason {
    /// Lower-case phrase suitable for a sentence or a list.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::ReparsePoint => "link or junction",
            Self::Directory => "directory",
            Self::ReadOnly => "read-only",
            Self::InUse => "in use by another app",
            Self::AccessDenied => "access denied",
            Self::Missing => "already gone",
            Self::Changed => "changed since preview",
            Self::Moved => "moved since preview",
            Self::OutsideApprovedRoots => "outside approved folders",
            Self::DeleteFailed => "deletion failed",
            Self::Other => "other error",
        }
    }

    #[cfg(windows)]
    fn from_os_error(code: u32) -> Self {
        use windows_sys::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_FILE_INVALID, ERROR_FILE_NOT_FOUND, ERROR_LOCK_VIOLATION,
            ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, ERROR_WRITE_PROTECT,
        };

        match code {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_FILE_INVALID => Self::Missing,
            ERROR_ACCESS_DENIED => Self::AccessDenied,
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION => Self::InUse,
            ERROR_WRITE_PROTECT => Self::ReadOnly,
            _ => Self::Other,
        }
    }
}

/// Aggregated reason counts. Serialized with cleanup reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkipCount {
    pub reason: SkipReason,
    pub count: u64,
}

/// One skipped path, kept for transparency. The list is capped so a report can
/// never grow without bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedItem {
    pub path: String,
    pub reason: SkipReason,
}

/// Stable identity of an open file. Comparing this after reopening a candidate
/// proves the path still refers to the same file object from the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileIdentity {
    volume: u64,
    index: u64,
}

/// A file that passed every check during preview and may be removed after an
/// explicit confirmation.
#[derive(Debug, Clone)]
pub struct CleanupCandidate {
    pub path: PathBuf,
    pub category_id: String,
    pub bytes: u64,
    root: PathBuf,
    identity: FileIdentity,
}

/// Preview totals for one selected category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedCategory {
    pub id: String,
    pub title: String,
    pub safety: crate::scanner::CategorySafety,
    pub roots_scanned: u64,
    pub roots_skipped: u64,
    /// Files that passed validation and are ready for removal.
    pub files: u64,
    pub bytes: u64,
    /// Files that could not be previewed, with reasons in the plan summary.
    pub skipped: u64,
}

/// Complete, reviewable cleanup preview. Holds the validated candidate list in
/// memory; it is never persisted and is discarded when the selection changes.
#[derive(Debug, Clone)]
pub struct CleanupPlan {
    pub started_at_unix: i64,
    pub finished_at_unix: i64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub truncated: bool,
    pub categories: Vec<PlannedCategory>,
    pub categories_planned: usize,
    pub total_files: u64,
    pub total_bytes: u64,
    pub skipped: Vec<SkipCount>,
    pub skipped_samples: Vec<SkippedItem>,
    candidates: Vec<CleanupCandidate>,
}

impl CleanupPlan {
    pub fn candidates(&self) -> &[CleanupCandidate] {
        &self.candidates
    }

    pub fn skipped_total(&self) -> u64 {
        self.skipped.iter().map(|item| item.count).sum()
    }

    /// A bounded sample of real candidate paths for the preview.
    pub fn sample_paths(&self, limit: usize) -> Vec<String> {
        self.candidates
            .iter()
            .take(limit)
            .map(|candidate| display_path(&candidate.path))
            .collect()
    }
}

/// Live counters produced while a preview is built.
#[derive(Debug, Clone, Default)]
pub struct PlanProgress {
    pub category_title: String,
    pub current_path: String,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub categories_done: usize,
    pub categories_total: usize,
    /// Fraction of the category/root plan completed, in `0.0..=1.0`.
    pub progress: f32,
}

/// Options for the destructive phase.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CleanupOptions {
    /// Validate each candidate and report what would happen, without deleting.
    pub dry_run: bool,
}

/// Totals for one category after execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupCategoryResult {
    pub id: String,
    pub title: String,
    pub safety: crate::scanner::CategorySafety,
    /// Removed files, or files that would be removed during a dry run.
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
}

/// Result of a cleanup attempt. This is what is persisted and journalled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupReport {
    pub started_at_unix: i64,
    pub finished_at_unix: i64,
    pub duration_ms: u64,
    pub dry_run: bool,
    pub cancelled: bool,
    pub plan_truncated: bool,
    pub planned_files: u64,
    pub planned_bytes: u64,
    /// Candidates examined during execution, including skipped ones.
    pub processed_files: u64,
    /// Files removed, or files that would be removed by a dry run.
    pub files: u64,
    pub bytes: u64,
    pub categories: Vec<CleanupCategoryResult>,
    pub skipped: Vec<SkipCount>,
    pub skipped_samples: Vec<SkippedItem>,
}

impl CleanupReport {
    pub fn skipped_total(&self) -> u64 {
        self.skipped.iter().map(|item| item.count).sum()
    }
}

/// Live counters produced while files are removed.
#[derive(Debug, Clone, Default)]
pub struct CleanupProgress {
    pub category_title: String,
    pub current_path: String,
    pub files: u64,
    pub bytes: u64,
    pub processed: u64,
    pub total_files: u64,
    pub skipped: u64,
    /// Fraction of candidates processed, in `0.0..=1.0`.
    pub progress: f32,
}

/// Build a read-only preview of the files that would be removed from the
/// supplied categories. The callback is throttled and the operation is
/// cooperatively cancellable.
pub fn plan(
    categories: &[CleanupCategory],
    policy: &SafetyPolicy,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&PlanProgress),
) -> CleanupPlan {
    let started = Instant::now();
    let started_at_unix = Utc::now().timestamp();
    let categories_total = categories.len();

    let mut plan = CleanupPlan {
        started_at_unix,
        finished_at_unix: started_at_unix,
        duration_ms: 0,
        cancelled: false,
        truncated: false,
        categories: Vec::new(),
        categories_planned: categories_total,
        total_files: 0,
        total_bytes: 0,
        skipped: Vec::new(),
        skipped_samples: Vec::new(),
        candidates: Vec::new(),
    };

    let mut skip_counts: BTreeMap<SkipReason, u64> = BTreeMap::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut last_emit = Instant::now();
    let mut last_progress = 0.0f32;
    let mut stop = false;

    for (index, category) in categories.iter().enumerate() {
        let mut planned = PlannedCategory {
            id: category.id.clone(),
            title: category.title.clone(),
            safety: category.safety,
            roots_scanned: 0,
            roots_skipped: 0,
            files: 0,
            bytes: 0,
            skipped: 0,
        };

        let mut roots = resolve_roots(
            category,
            policy,
            &mut planned,
            &mut skip_counts,
            &mut plan.skipped_samples,
        );
        roots.sort_by_key(|path| path.components().count());
        roots.dedup();
        let roots_total = roots.len().max(1);

        for (root_index, root) in roots.iter().enumerate() {
            if stop || cancel.load(Ordering::Relaxed) {
                plan.cancelled = true;
                stop = true;
                break;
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
                    plan.cancelled = true;
                    stop = true;
                    break;
                }

                if plan.candidates.len() >= MAX_PLAN_FILES {
                    plan.truncated = true;
                    stop = true;
                    break;
                }

                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        tracing::debug!(%error, "skipping unreadable cleanup entry");
                        record_skip(
                            SkipReason::Unreadable,
                            Path::new(""),
                            &mut planned,
                            &mut skip_counts,
                            &mut plan.skipped_samples,
                        );
                        continue;
                    }
                };

                if entry.depth() == 0 {
                    continue;
                }
                let path = entry.path();
                if entry.file_type().is_symlink() || safety::is_reparse_point(path) {
                    record_skip(
                        SkipReason::ReparsePoint,
                        path,
                        &mut planned,
                        &mut skip_counts,
                        &mut plan.skipped_samples,
                    );
                    continue;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                if !category.filter.matches(path) {
                    continue;
                }

                let key = path.to_string_lossy().to_ascii_lowercase();
                if !seen_paths.insert(key) {
                    // The same file can appear through overlapping roots. It is
                    // measured and previewed once.
                    continue;
                }

                match inspect_candidate(path, root, policy) {
                    Ok((identity, bytes)) => {
                        planned.files += 1;
                        planned.bytes = planned.bytes.saturating_add(bytes);
                        plan.total_files += 1;
                        plan.total_bytes = plan.total_bytes.saturating_add(bytes);
                        plan.candidates.push(CleanupCandidate {
                            path: path.to_path_buf(),
                            category_id: category.id.to_string(),
                            bytes,
                            root: root.clone(),
                            identity,
                        });
                    }
                    Err(reason) => {
                        tracing::debug!(path = %path.display(), ?reason, "candidate skipped");
                        record_skip(
                            reason,
                            path,
                            &mut planned,
                            &mut skip_counts,
                            &mut plan.skipped_samples,
                        );
                    }
                }

                if last_emit.elapsed() >= Duration::from_millis(120) {
                    push_plan_progress(
                        &mut on_progress,
                        category,
                        categories_total,
                        plan.total_files,
                        plan.total_bytes,
                        skipped_total(&skip_counts),
                        path,
                        last_progress,
                        plan.categories.len(),
                    );
                    last_emit = Instant::now();
                }
            }

            if !stop {
                planned.roots_scanned += 1;
                last_progress = (index as f32 + (root_index + 1) as f32 / roots_total as f32)
                    / categories_total.max(1) as f32;
                push_plan_progress(
                    &mut on_progress,
                    category,
                    categories_total,
                    plan.total_files,
                    plan.total_bytes,
                    skipped_total(&skip_counts),
                    Path::new(""),
                    last_progress,
                    plan.categories.len(),
                );
            }
        }

        plan.categories.push(planned);
        if stop {
            break;
        }
    }

    plan.skipped = summarize_skips(skip_counts);
    plan.finished_at_unix = Utc::now().timestamp();
    plan.duration_ms = started.elapsed().as_millis() as u64;

    let final_category = plan
        .categories
        .last()
        .map(|category| category.title.clone())
        .unwrap_or_default();
    on_progress(&PlanProgress {
        category_title: final_category,
        current_path: String::new(),
        files: plan.total_files,
        bytes: plan.total_bytes,
        skipped: plan.skipped_total(),
        categories_done: plan.categories.len(),
        categories_total,
        progress: if plan.cancelled {
            last_progress.clamp(0.0, 1.0)
        } else {
            1.0
        },
    });

    plan
}

fn skipped_total(counts: &BTreeMap<SkipReason, u64>) -> u64 {
    counts.values().sum()
}

/// Execute a previously reviewed plan.
///
/// Every candidate is revalidated through an open handle immediately before
/// deletion. A failure affects only that file; it is counted with a reason and
/// the operation continues. Cancellation leaves already-removed files removed
/// and reports honest partial totals.
pub fn execute(
    plan: &CleanupPlan,
    policy: &SafetyPolicy,
    cancel: &AtomicBool,
    options: CleanupOptions,
    mut on_progress: impl FnMut(&CleanupProgress),
) -> CleanupReport {
    let started = Instant::now();
    let started_at_unix = Utc::now().timestamp();

    let mut categories: Vec<CleanupCategoryResult> = plan
        .categories
        .iter()
        .map(|category| CleanupCategoryResult {
            id: category.id.clone(),
            title: category.title.clone(),
            safety: category.safety,
            files: 0,
            bytes: 0,
            skipped: 0,
        })
        .collect();
    let mut category_index: BTreeMap<String, usize> = BTreeMap::new();
    for (index, category) in categories.iter().enumerate() {
        category_index.entry(category.id.clone()).or_insert(index);
    }

    let mut report = CleanupReport {
        started_at_unix,
        finished_at_unix: started_at_unix,
        duration_ms: 0,
        dry_run: options.dry_run,
        cancelled: false,
        plan_truncated: plan.truncated,
        planned_files: plan.total_files,
        planned_bytes: plan.total_bytes,
        processed_files: 0,
        files: 0,
        bytes: 0,
        categories: Vec::new(),
        skipped: Vec::new(),
        skipped_samples: Vec::new(),
    };

    let mut skip_counts: BTreeMap<SkipReason, u64> = BTreeMap::new();
    let mut last_emit = Instant::now();
    let total_files = plan.candidates.len().max(1);
    let mut processed = 0u64;

    for candidate in plan.candidates() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }

        processed += 1;
        match remove_candidate(candidate, policy, options.dry_run) {
            Ok(()) => {
                report.files += 1;
                report.bytes = report.bytes.saturating_add(candidate.bytes);
                if let Some(index) = category_index.get(candidate.category_id.as_str()) {
                    categories[*index].files += 1;
                    categories[*index].bytes =
                        categories[*index].bytes.saturating_add(candidate.bytes);
                }
            }
            Err(reason) => {
                tracing::debug!(
                    path = %candidate.path.display(),
                    ?reason,
                    dry_run = options.dry_run,
                    "cleanup candidate skipped"
                );
                *skip_counts.entry(reason).or_default() += 1;
                if let Some(index) = category_index.get(candidate.category_id.as_str()) {
                    categories[*index].skipped += 1;
                }
                if report.skipped_samples.len() < SKIP_SAMPLE_LIMIT {
                    report.skipped_samples.push(SkippedItem {
                        path: display_path(&candidate.path),
                        reason,
                    });
                }
            }
        }

        if last_emit.elapsed() >= Duration::from_millis(120) {
            push_cleanup_progress(
                &mut on_progress,
                candidate,
                report.files,
                report.bytes,
                processed,
                total_files as u64,
                skip_counts.values().sum(),
                processed as f32 / total_files as f32,
            );
            last_emit = Instant::now();
        }
    }

    report.cancelled |= cancel.load(Ordering::Relaxed);
    report.processed_files = processed;
    report.categories = categories;
    report.skipped = summarize_skips(skip_counts);
    report.finished_at_unix = Utc::now().timestamp();
    report.duration_ms = started.elapsed().as_millis() as u64;

    on_progress(&CleanupProgress {
        category_title: String::new(),
        current_path: String::new(),
        files: report.files,
        bytes: report.bytes,
        processed,
        total_files: plan.candidates.len() as u64,
        skipped: report.skipped_total(),
        progress: if report.cancelled {
            processed as f32 / total_files as f32
        } else {
            1.0
        },
    });

    report
}

fn inspect_candidate(
    path: &Path,
    root: &Path,
    policy: &SafetyPolicy,
) -> std::result::Result<(FileIdentity, u64), SkipReason> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        tracing::debug!(path = %path.display(), %error, "could not read candidate metadata");
        if error.kind() == std::io::ErrorKind::NotFound {
            SkipReason::Missing
        } else {
            SkipReason::Unreadable
        }
    })?;

    if safety::is_reparse_point(path) {
        return Err(SkipReason::ReparsePoint);
    }
    if !metadata.is_file() {
        return Err(SkipReason::Directory);
    }
    if metadata.permissions().readonly() {
        return Err(SkipReason::ReadOnly);
    }

    policy.check(path).map_err(map_safety_reason)?;

    let opened = OpenedFile::open(path).map_err(reason_from_failure)?;
    if !safety::is_within(&opened.final_path, root)
        || !safety::paths_equal(&opened.final_path, path)
    {
        return Err(SkipReason::Moved);
    }

    Ok((opened.identity, opened.bytes))
}

fn remove_candidate(
    candidate: &CleanupCandidate,
    policy: &SafetyPolicy,
    dry_run: bool,
) -> std::result::Result<(), SkipReason> {
    // The path-based gate still runs first, so a candidate can never reach an
    // open call outside the approved policy even if the plan is tampered with.
    policy.check(&candidate.path).map_err(map_safety_reason)?;

    let opened = OpenedFile::open(&candidate.path).map_err(reason_from_failure)?;

    // Identity plus size proves this is the same file object previewed earlier.
    if opened.identity != candidate.identity || opened.bytes != candidate.bytes {
        return Err(SkipReason::Changed);
    }

    // A file can be renamed between preview and execution. The handle follows
    // the object, so confirm the object is still at the reviewed path and still
    // inside the approved category root before deleting it.
    if !safety::is_within(&opened.final_path, &candidate.root)
        || !safety::paths_equal(&opened.final_path, &candidate.path)
    {
        return Err(SkipReason::Moved);
    }

    if !dry_run {
        opened.dispose().map_err(reason_from_failure)?;
    }
    Ok(())
}

fn map_safety_reason(violation: SafetyViolation) -> SkipReason {
    match violation {
        SafetyViolation::ReparsePoint(_) => SkipReason::ReparsePoint,
        SafetyViolation::Critical(_)
        | SafetyViolation::Protected(_)
        | SafetyViolation::OutsideApprovedRoots(_)
        | SafetyViolation::NotAbsolute(_)
        | SafetyViolation::Traversal(_) => SkipReason::OutsideApprovedRoots,
    }
}

fn reason_from_failure(failure: OpenFailure) -> SkipReason {
    match failure {
        OpenFailure::Skip(reason) => reason,
        OpenFailure::Os(code) => SkipReason::from_os_error(code),
    }
}

fn summarize_skips(counts: BTreeMap<SkipReason, u64>) -> Vec<SkipCount> {
    counts
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(reason, count)| SkipCount { reason, count })
        .collect()
}

fn record_skip(
    reason: SkipReason,
    path: &Path,
    planned: &mut PlannedCategory,
    counts: &mut BTreeMap<SkipReason, u64>,
    samples: &mut Vec<SkippedItem>,
) {
    planned.skipped += 1;
    *counts.entry(reason).or_default() += 1;
    if !path.as_os_str().is_empty() && samples.len() < SKIP_SAMPLE_LIMIT {
        samples.push(SkippedItem {
            path: display_path(path),
            reason,
        });
    }
}

fn record_root_skip(
    reason: SkipReason,
    root: &Path,
    planned: &mut PlannedCategory,
    counts: &mut BTreeMap<SkipReason, u64>,
    samples: &mut Vec<SkippedItem>,
) {
    planned.roots_skipped += 1;
    *counts.entry(reason).or_default() += 1;
    if samples.len() < SKIP_SAMPLE_LIMIT {
        samples.push(SkippedItem {
            path: display_path(root),
            reason,
        });
    }
}

/// Canonicalize and validate every root before any file below it is considered.
fn resolve_roots(
    category: &CleanupCategory,
    policy: &SafetyPolicy,
    planned: &mut PlannedCategory,
    counts: &mut BTreeMap<SkipReason, u64>,
    samples: &mut Vec<SkippedItem>,
) -> Vec<PathBuf> {
    let mut resolved = Vec::new();
    for root in &category.roots {
        let canonical = match fs::canonicalize(root) {
            Ok(path) => path,
            Err(error) => {
                tracing::debug!(
                    category = category.id,
                    path = %root.display(),
                    %error,
                    "category root unavailable"
                );
                record_root_skip(
                    if error.kind() == std::io::ErrorKind::NotFound {
                        SkipReason::Missing
                    } else {
                        SkipReason::Unreadable
                    },
                    root,
                    planned,
                    counts,
                    samples,
                );
                continue;
            }
        };
        if !canonical.is_dir() {
            record_root_skip(SkipReason::Directory, root, planned, counts, samples);
            continue;
        }
        match policy.check(&canonical) {
            Ok(()) => resolved.push(canonical),
            Err(error) => {
                tracing::warn!(
                    category = category.id,
                    path = %canonical.display(),
                    %error,
                    "category root rejected by safety policy"
                );
                record_root_skip(
                    SkipReason::OutsideApprovedRoots,
                    root,
                    planned,
                    counts,
                    samples,
                );
            }
        }
    }
    resolved
}

#[allow(clippy::too_many_arguments)]
fn push_plan_progress(
    on_progress: &mut impl FnMut(&PlanProgress),
    category: &CleanupCategory,
    categories_total: usize,
    files: u64,
    bytes: u64,
    skipped: u64,
    path: &Path,
    progress: f32,
    categories_done: usize,
) {
    on_progress(&PlanProgress {
        category_title: category.title.to_string(),
        current_path: display_path(path),
        files,
        bytes,
        skipped,
        categories_done,
        categories_total,
        progress: progress.clamp(0.0, 1.0),
    });
}

#[allow(clippy::too_many_arguments)]
fn push_cleanup_progress(
    on_progress: &mut impl FnMut(&CleanupProgress),
    candidate: &CleanupCandidate,
    files: u64,
    bytes: u64,
    processed: u64,
    total_files: u64,
    skipped: u64,
    progress: f32,
) {
    on_progress(&CleanupProgress {
        category_title: String::new(),
        current_path: display_path(&candidate.path),
        files,
        bytes,
        processed,
        total_files,
        skipped,
        progress: progress.clamp(0.0, 1.0),
    });
}

/// Persisted result of the most recent cleanup. Unlike a plan, this contains no
/// complete file list: only totals, reason counts, and a bounded sample.
#[derive(Debug, Clone)]
pub struct CleanupStore {
    path: PathBuf,
}

impl CleanupStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Option<CleanupReport> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "could not read last cleanup");
                return None;
            }
        };
        match serde_json::from_str(&text) {
            Ok(report) => Some(report),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "last cleanup file is malformed");
                None
            }
        }
    }

    pub fn save(&self, report: &CleanupReport) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::io(parent.to_path_buf(), e))?;
        }
        let body = serde_json::to_string_pretty(report)
            .map_err(|e| CoreError::Config(format!("could not serialize cleanup report: {e}")))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| CoreError::io(tmp.clone(), e))?;
        fs::rename(&tmp, &self.path).map_err(|e| CoreError::io(self.path.clone(), e))?;
        Ok(())
    }
}

enum OpenFailure {
    /// The open succeeded far enough to identify a reason this object must not
    /// be touched (read-only, directory, reparse point).
    Skip(SkipReason),
    /// A Windows error code. Mapped to a user-facing reason by the caller.
    Os(u32),
}

/// A file opened without following reparse points. Dropping the value closes
/// the handle; a disposed handle finishes the deletion when it closes.
struct OpenedFile {
    identity: FileIdentity,
    bytes: u64,
    final_path: PathBuf,
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    path: PathBuf,
}

#[cfg(windows)]
impl OpenedFile {
    fn open(path: &Path) -> std::result::Result<Self, OpenFailure> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ATTRIBUTE_DIRECTORY,
            FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
        };

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                DELETE | FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(OpenFailure::Os(unsafe { GetLastError() }));
        }

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
            let code = unsafe { GetLastError() };
            unsafe { CloseHandle(handle) };
            return Err(OpenFailure::Os(code));
        }

        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            unsafe { CloseHandle(handle) };
            return Err(OpenFailure::Skip(SkipReason::ReparsePoint));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            unsafe { CloseHandle(handle) };
            return Err(OpenFailure::Skip(SkipReason::Directory));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0 {
            unsafe { CloseHandle(handle) };
            return Err(OpenFailure::Skip(SkipReason::ReadOnly));
        }

        let final_path = match final_path(handle) {
            Ok(path) => path,
            Err(code) => {
                unsafe { CloseHandle(handle) };
                return Err(OpenFailure::Os(code));
            }
        };

        Ok(Self {
            identity: FileIdentity {
                volume: u64::from(info.dwVolumeSerialNumber),
                index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            },
            bytes: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
            final_path,
            handle,
        })
    }

    /// Mark the opened file for deletion. Windows performs the removal when the
    /// last handle closes; this handle is closed immediately by the caller's
    /// drop, so no path is re-resolved.
    fn dispose(&self) -> std::result::Result<(), OpenFailure> {
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
        };

        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        let ok = unsafe {
            SetFileInformationByHandle(
                self.handle,
                FileDispositionInfo,
                &disposition as *const _ as *const core::ffi::c_void,
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            Err(OpenFailure::Os(unsafe { GetLastError() }))
        } else {
            Ok(())
        }
    }
}

#[cfg(windows)]
impl Drop for OpenedFile {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(windows)]
fn final_path(handle: windows_sys::Win32::Foundation::HANDLE) -> std::result::Result<PathBuf, u32> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, VOLUME_NAME_DOS};

    let mut buffer = vec![0u16; 512];
    loop {
        let length = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                VOLUME_NAME_DOS,
            )
        };
        if length == 0 {
            return Err(unsafe { GetLastError() });
        }
        let length = length as usize;
        if length < buffer.len() {
            return Ok(PathBuf::from(OsString::from_wide(&buffer[..length])));
        }
        // The return value includes the terminating null when the buffer is too
        // small, so grow to the reported size and ask again.
        buffer.resize(length + 1, 0);
    }
}

#[cfg(not(windows))]
impl OpenedFile {
    fn open(path: &Path) -> std::result::Result<Self, OpenFailure> {
        let metadata =
            fs::symlink_metadata(path).map_err(|_| OpenFailure::Skip(SkipReason::Unreadable))?;
        if metadata.file_type().is_symlink() {
            return Err(OpenFailure::Skip(SkipReason::ReparsePoint));
        }
        if !metadata.is_file() {
            return Err(OpenFailure::Skip(SkipReason::Directory));
        }
        if metadata.permissions().readonly() {
            return Err(OpenFailure::Skip(SkipReason::ReadOnly));
        }
        let final_path =
            fs::canonicalize(path).map_err(|_| OpenFailure::Skip(SkipReason::Unreadable))?;

        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            identity: FileIdentity {
                volume: metadata.dev(),
                index: metadata.ino(),
            },
            bytes: metadata.len(),
            final_path,
            path: path.to_path_buf(),
        })
    }

    fn dispose(&self) -> std::result::Result<(), OpenFailure> {
        fs::remove_file(&self.path).map_err(|_| OpenFailure::Skip(SkipReason::DeleteFailed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::{CategoryFilter, CategorySafety};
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

    fn make_plan(root: &Path) -> CleanupPlan {
        let cancel = AtomicBool::new(false);
        plan(&[category(root)], &policy(root), &cancel, |_| {})
    }

    #[test]
    fn preview_measures_real_files_without_deleting_them() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("a.tmp");
        let second = dir.path().join("nested").join("b.tmp");
        write(&first, 100);
        write(&second, 250);

        let plan = make_plan(dir.path());
        assert!(!plan.cancelled);
        assert_eq!(plan.total_files, 2);
        assert_eq!(plan.total_bytes, 350);
        assert_eq!(plan.candidates().len(), 2);
        assert_eq!(plan.categories.len(), 1);
        assert_eq!(plan.categories[0].files, 2);
        assert!(first.exists());
        assert!(second.exists());
        assert_eq!(plan.sample_paths(1).len(), 1);
    }

    #[test]
    fn preview_honours_category_filters() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("thumbcache_64.db"), 10);
        write(&dir.path().join("settings.dat"), 30);

        let mut item = category(dir.path());
        item.filter = CategoryFilter::Names {
            prefixes: vec!["thumbcache_"],
            extension: ".db",
        };
        let cancel = AtomicBool::new(false);
        let plan = plan(&[item], &policy(dir.path()), &cancel, |_| {});

        assert_eq!(plan.total_files, 1);
        assert_eq!(plan.total_bytes, 10);
    }

    #[test]
    fn preview_rejects_roots_outside_the_policy() {
        let scanned = tempfile::tempdir().unwrap();
        let allowed = tempfile::tempdir().unwrap();
        write(&scanned.path().join("a.tmp"), 5);

        let cancel = AtomicBool::new(false);
        let plan = plan(
            &[category(scanned.path())],
            &policy(allowed.path()),
            &cancel,
            |_| {},
        );

        assert_eq!(plan.total_files, 0);
        assert_eq!(plan.categories[0].roots_skipped, 1);
        assert_eq!(plan.categories[0].roots_scanned, 0);
        assert!(
            plan.skipped
                .iter()
                .any(|item| item.reason == SkipReason::OutsideApprovedRoots)
        );
        assert!(scanned.path().join("a.tmp").exists());
    }

    #[test]
    fn execute_removes_reviewed_files_and_reports_totals() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 40);
        write(&dir.path().join("nested").join("b.tmp"), 60);

        let plan = make_plan(dir.path());
        let cancel = AtomicBool::new(false);
        let report = execute(
            &plan,
            &policy(dir.path()),
            &cancel,
            CleanupOptions::default(),
            |_| {},
        );

        assert!(!report.cancelled);
        assert_eq!(report.files, 2);
        assert_eq!(report.bytes, 100);
        assert_eq!(report.categories[0].files, 2);
        assert!(!dir.path().join("a.tmp").exists());
        assert!(!dir.path().join("nested").join("b.tmp").exists());
        assert!(dir.path().exists());
    }

    #[test]
    fn dry_run_never_deletes_but_reports_would_remove_totals() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 12);

        let plan = make_plan(dir.path());
        let cancel = AtomicBool::new(false);
        let report = execute(
            &plan,
            &policy(dir.path()),
            &cancel,
            CleanupOptions { dry_run: true },
            |_| {},
        );

        assert!(report.dry_run);
        assert_eq!(report.files, 1);
        assert_eq!(report.bytes, 12);
        assert!(dir.path().join("a.tmp").exists());
    }

    #[test]
    // The crate is Windows-only; the lint's Unix world-writable concern does not
    // apply. The permission reset lets TempDir clean up the fixture.
    #[allow(clippy::permissions_set_readonly_false)]
    fn read_only_files_are_previewed_as_skipped_and_remain() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("readonly.tmp");
        write(&file, 9);
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();

        let plan = make_plan(dir.path());
        assert_eq!(plan.total_files, 0);
        assert!(
            plan.skipped
                .iter()
                .any(|item| item.reason == SkipReason::ReadOnly)
        );
        assert!(file.exists());

        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&file, permissions).unwrap();
    }

    #[test]
    fn replacement_after_preview_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.tmp");
        write(&file, 10);

        let plan = make_plan(dir.path());
        assert_eq!(plan.total_files, 1);

        fs::remove_file(&file).unwrap();
        write(&file, 99);

        let cancel = AtomicBool::new(false);
        let report = execute(
            &plan,
            &policy(dir.path()),
            &cancel,
            CleanupOptions::default(),
            |_| {},
        );

        assert_eq!(report.files, 0);
        assert!(
            report
                .skipped
                .iter()
                .any(|item| item.reason == SkipReason::Changed)
        );
        assert_eq!(fs::read(&file).unwrap().len(), 99);
    }

    #[test]
    fn cancellation_before_execution_leaves_everything_untouched() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 10);

        let plan = make_plan(dir.path());
        let cancel = AtomicBool::new(true);
        let report = execute(
            &plan,
            &policy(dir.path()),
            &cancel,
            CleanupOptions::default(),
            |_| {},
        );

        assert!(report.cancelled);
        assert_eq!(report.files, 0);
        assert!(dir.path().join("a.tmp").exists());
    }

    #[cfg(windows)]
    #[test]
    fn files_locked_after_preview_are_skipped_at_execution() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("locked-later.tmp");
        write(&file, 8);

        let plan = make_plan(dir.path());
        assert_eq!(plan.total_files, 1);

        let wide: Vec<u16> = file
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE);

        let cancel = AtomicBool::new(false);
        let report = execute(
            &plan,
            &policy(dir.path()),
            &cancel,
            CleanupOptions::default(),
            |_| {},
        );

        assert_eq!(report.files, 0);
        assert!(
            report
                .skipped
                .iter()
                .any(|item| item.reason == SkipReason::InUse),
            "expected an in-use skip, got {:?}",
            report.skipped
        );
        assert!(file.exists());

        unsafe { CloseHandle(handle) };
    }

    #[test]
    fn cleanup_store_roundtrips_and_tolerates_missing_or_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("last_cleanup.json");
        let store = CleanupStore::new(&path);
        assert!(store.load().is_none());

        let report = CleanupReport {
            started_at_unix: 1,
            finished_at_unix: 2,
            duration_ms: 3,
            dry_run: false,
            cancelled: false,
            plan_truncated: false,
            planned_files: 2,
            planned_bytes: 30,
            processed_files: 2,
            files: 2,
            bytes: 30,
            categories: vec![CleanupCategoryResult {
                id: "test".into(),
                title: "Test".into(),
                safety: CategorySafety::Safe,
                files: 2,
                bytes: 30,
                skipped: 0,
            }],
            skipped: vec![SkipCount {
                reason: SkipReason::InUse,
                count: 0,
            }],
            skipped_samples: Vec::new(),
        };
        store.save(&report).unwrap();
        assert_eq!(store.load().unwrap(), report);
        assert!(!dir.path().join("last_cleanup.json.tmp").exists());

        fs::write(&path, "broken").unwrap();
        assert!(store.load().is_none());
    }

    #[test]
    fn preview_reports_progress_with_real_counts() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.tmp"), 7);
        let cancel = AtomicBool::new(false);
        let mut last = PlanProgress::default();
        let plan = plan(&[category(dir.path())], &policy(dir.path()), &cancel, |p| {
            last = p.clone();
        });
        assert_eq!(plan.total_files, 1);
        assert_eq!(last.files, 1);
        assert_eq!(last.bytes, 7);
        assert_eq!(last.progress, 1.0);
        assert_eq!(last.categories_done, 1);
    }

    #[cfg(windows)]
    #[test]
    fn locked_files_are_skipped_with_a_reason() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("locked.tmp");
        write(&file, 8);

        let wide: Vec<u16> = file
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE);

        let plan = make_plan(dir.path());
        assert_eq!(plan.total_files, 0);
        assert!(
            plan.skipped
                .iter()
                .any(|item| item.reason == SkipReason::InUse),
            "expected an in-use skip, got {:?}",
            plan.skipped
        );
        assert!(file.exists());

        unsafe { CloseHandle(handle) };
    }
}
