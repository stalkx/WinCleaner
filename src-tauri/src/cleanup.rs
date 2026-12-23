//! Cleanup domain: scan, preview, confirm, and execute.
//!
//! The state machine and every formatted string mirror `crates/clearwin/src/bridge.rs`
//! exactly. Scanning, planning, and removal are performed by `clearwin-core`.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use clearwin_core::cleaner::{
    self, CleanupCategoryResult, CleanupOptions, CleanupPlan, CleanupProgress, CleanupReport,
    CleanupStore, PlanProgress, PlannedCategory, SAMPLE_PATH_LIMIT, SkipCount,
};
use clearwin_core::config::Settings;
use clearwin_core::format;
use clearwin_core::history::{HistoryStore, OperationKind, OperationRecord};
use clearwin_core::safety::SafetyPolicy;
use clearwin_core::scanner::{
    self, CategorySafety, CleanupCategory, ScanProgress, ScanReport, ScanStore,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tracing::{info, warn};

use crate::commands::{SharedState, emit, lock_state, report_error};
use crate::dto::{ApiError, CommandAck};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupCategoryRowView {
    pub id: String,
    pub title: String,
    pub description: String,
    pub note: String,
    pub safety: String,
    pub size: String,
    pub files: String,
    pub skipped: String,
    pub measured: bool,
    pub selected: bool,
    pub present: bool,
    pub sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupSummaryRowView {
    pub title: String,
    pub files: String,
    pub size: String,
    pub note: String,
    pub safety: String,
    pub sensitive: bool,
    pub present: bool,
}

/// Complete cleanup workspace state. Stored in canonical English and localized
/// on emission so a language change re-renders every string immediately.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupView {
    // Scan
    pub scanning: bool,
    pub scan_has_result: bool,
    pub scan_last_cancelled: bool,
    pub scan_progress: f32,
    pub scan_status: String,
    pub scan_headline: String,
    pub scan_detail: String,
    pub scan_current_category: String,
    pub scan_current_path: String,
    pub scan_category_progress: String,
    pub scan_total: String,
    pub scan_files: String,
    pub scan_duration: String,
    pub scan_last_completed: String,

    // Cleanup workspace
    pub cleanup_planning: bool,
    pub cleanup_has_plan: bool,
    pub cleanup_confirming: bool,
    pub cleanup_running: bool,
    pub cleanup_has_report: bool,
    pub cleanup_last_cancelled: bool,
    pub cleanup_dry_run: bool,
    pub cleanup_can_remove: bool,
    pub cleanup_progress: f32,
    pub cleanup_status: String,
    pub cleanup_headline: String,
    pub cleanup_detail: String,
    pub cleanup_current_path: String,
    pub cleanup_category_progress: String,
    pub cleanup_total: String,
    pub cleanup_files: String,
    pub cleanup_total_label: String,
    pub cleanup_files_label: String,
    pub cleanup_duration: String,
    pub cleanup_selection: String,
    pub cleanup_sensitive_note: String,
    pub cleanup_skipped_text: String,
    pub cleanup_sample_caption: String,
    pub cleanup_selected_count: i32,
    pub cleanup_selected_total: String,
    pub cleanup_selected_files: String,

    pub categories: Vec<CleanupCategoryRowView>,
    pub summary: Vec<CleanupSummaryRowView>,
    pub samples: Vec<String>,
    pub confirm_before_delete: bool,
    pub dry_run_default: bool,
    pub revision: u64,
}

impl CleanupView {
    pub fn base(settings: &Settings) -> Self {
        Self {
            scanning: false,
            scan_has_result: false,
            scan_last_cancelled: false,
            scan_progress: 0.0,
            scan_status: "READY".into(),
            scan_headline: "Ready to scan".into(),
            scan_detail: "ClearWin inspects approved temporary folders and caches only.".into(),
            scan_current_category: String::new(),
            scan_current_path: String::new(),
            scan_category_progress: String::new(),
            scan_total: "—".into(),
            scan_files: "—".into(),
            scan_duration: "—".into(),
            scan_last_completed: "Never".into(),

            cleanup_planning: false,
            cleanup_has_plan: false,
            cleanup_confirming: false,
            cleanup_running: false,
            cleanup_has_report: false,
            cleanup_last_cancelled: false,
            cleanup_dry_run: false,
            cleanup_can_remove: false,
            cleanup_progress: 0.0,
            cleanup_status: "READY".into(),
            cleanup_headline: "Nothing has been removed".into(),
            cleanup_detail:
                "Select categories and build a preview. ClearWin validates every file before asking for approval."
                    .into(),
            cleanup_current_path: String::new(),
            cleanup_category_progress: String::new(),
            cleanup_total: "—".into(),
            cleanup_files: "—".into(),
            cleanup_total_label: "Selected".into(),
            cleanup_files_label: "Files".into(),
            cleanup_duration: "—".into(),
            cleanup_selection: String::new(),
            cleanup_sensitive_note: String::new(),
            cleanup_skipped_text: String::new(),
            cleanup_sample_caption: String::new(),
            cleanup_selected_count: 0,
            cleanup_selected_total: "—".into(),
            cleanup_selected_files: "0 files".into(),

            categories: Vec::new(),
            summary: Vec::new(),
            samples: Vec::new(),
            confirm_before_delete: settings.behavior.confirm_before_delete,
            dry_run_default: settings.behavior.dry_run_by_default,
            revision: 0,
        }
    }
}

/// Build the initial cleanup view from persisted state (default safe selection,
/// last scan restored if present).
pub fn initial_view(
    settings: &Settings,
    categories: &[CleanupCategory],
    selected: &HashSet<String>,
    last_scan: Option<&ScanReport>,
) -> CleanupView {
    let mut view = CleanupView::base(settings);
    apply_cleanup_categories(&mut view, categories, last_scan, selected);
    if let Some(report) = last_scan {
        apply_scan_report(&mut view, report, false);
    }
    view
}

// ---------------------------------------------------------------------------
// Core-derived formatting helpers (identical to the Slint bridge)
// ---------------------------------------------------------------------------

pub(crate) fn files_text(count: u64) -> String {
    match count {
        0 => "0 files".to_string(),
        1 => "1 file".to_string(),
        count => format!("{} files", format::count(count)),
    }
}

pub(crate) fn skip_text(prefix: &str, counts: &[SkipCount]) -> String {
    let total: u64 = counts.iter().map(|item| item.count).sum();
    if total == 0 {
        return String::new();
    }
    let parts: Vec<String> = counts
        .iter()
        .filter(|item| item.count > 0)
        .map(|item| format!("{} {}", format::count(item.count), item.reason.label()))
        .collect();
    format!(
        "{prefix} skipped {} items: {}.",
        format::count(total),
        parts.join(", ")
    )
}

pub(crate) fn plan_skip_text(plan: &CleanupPlan) -> String {
    let mut text = skip_text("Preview", &plan.skipped);
    if plan.truncated {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(
            "The preview reached its file limit; narrow the selection to review the rest.",
        );
    }
    text
}

pub(crate) fn plan_sample_caption(total: u64, shown: usize) -> String {
    if total == 0 {
        return String::new();
    }
    if total <= shown as u64 {
        format!("All {} in this preview:", files_text(total))
    } else {
        format!(
            "Showing {} of {} files in this preview:",
            format::count(shown as u64),
            format::count(total)
        )
    }
}

pub fn format_duration(milliseconds: u64) -> String {
    if milliseconds < 1_000 {
        format!("{milliseconds} ms")
    } else if milliseconds < 60_000 {
        format!("{:.1} s", milliseconds as f64 / 1_000.0)
    } else {
        format!(
            "{}m {}s",
            milliseconds / 60_000,
            (milliseconds % 60_000) / 1_000
        )
    }
}

pub(crate) fn build_plan_summary(categories: &[PlannedCategory]) -> Vec<CleanupSummaryRowView> {
    categories
        .iter()
        .map(|category| {
            let present = category.roots_scanned > 0 || category.files > 0 || category.skipped > 0;
            let note = if category.roots_scanned == 0 && category.files == 0 {
                "Not on this PC".to_string()
            } else if category.skipped > 0 {
                format!("{} skipped", format::count(category.skipped))
            } else {
                String::new()
            };
            CleanupSummaryRowView {
                title: category.title.clone(),
                files: files_text(category.files),
                size: if present {
                    format::bytes(category.bytes)
                } else {
                    "—".to_string()
                },
                note,
                safety: category.safety.label().to_string(),
                sensitive: category.safety == CategorySafety::Sensitive,
                present,
            }
        })
        .collect()
}

pub(crate) fn build_report_summary(
    categories: &[CleanupCategoryResult],
) -> Vec<CleanupSummaryRowView> {
    categories
        .iter()
        .map(|category| CleanupSummaryRowView {
            title: category.title.clone(),
            files: files_text(category.files),
            size: format::bytes(category.bytes),
            note: if category.skipped > 0 {
                format!("{} skipped", format::count(category.skipped))
            } else {
                String::new()
            },
            safety: category.safety.label().to_string(),
            sensitive: category.safety == CategorySafety::Sensitive,
            present: category.files > 0 || category.skipped > 0,
        })
        .collect()
}

fn reset_cleanup_to_idle(view: &mut CleanupView) {
    view.cleanup_planning = false;
    view.cleanup_running = false;
    view.cleanup_has_plan = false;
    view.cleanup_confirming = false;
    view.cleanup_has_report = false;
    view.cleanup_last_cancelled = false;
    view.cleanup_dry_run = false;
    view.cleanup_can_remove = false;
    view.cleanup_progress = 0.0;
    view.cleanup_status = "READY".into();
    view.cleanup_headline = "Nothing has been removed".into();
    view.cleanup_detail =
        "Select categories and build a preview. ClearWin validates every file before asking for approval."
            .into();
    view.cleanup_total = "—".into();
    view.cleanup_files = "—".into();
    view.cleanup_total_label = "Selected".into();
    view.cleanup_files_label = "Files".into();
    view.cleanup_duration = "—".into();
    view.cleanup_current_path = String::new();
    view.cleanup_category_progress = String::new();
    view.summary = Vec::new();
    view.samples = Vec::new();
    view.cleanup_sample_caption = String::new();
    view.cleanup_skipped_text = String::new();
}

fn apply_cleanup_categories(
    view: &mut CleanupView,
    categories: &[CleanupCategory],
    scan: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    let rows: Vec<CleanupCategoryRowView> = categories
        .iter()
        .map(|category| {
            let result = scan
                .and_then(|report| report.categories.iter().find(|item| item.id == category.id));
            let present = result
                .map(|item| item.roots_scanned > 0 || item.files > 0 || item.bytes > 0)
                .unwrap_or(false);
            let (size, files) = match result {
                Some(item) if present => (format::bytes(item.bytes), files_text(item.files)),
                Some(_) => ("Not on this PC".to_string(), "0 files".to_string()),
                None => (
                    "Not measured".to_string(),
                    "Preview measures live".to_string(),
                ),
            };
            let skipped = result
                .filter(|item| item.skipped > 0)
                .map(|item| {
                    format!(
                        "{} items could not be read and are excluded from the total.",
                        format::count(item.skipped)
                    )
                })
                .unwrap_or_default();
            CleanupCategoryRowView {
                id: category.id.clone(),
                title: category.title.clone(),
                description: category.description.clone(),
                note: result.map(|item| item.note.clone()).unwrap_or_default(),
                safety: category.safety.label().to_string(),
                size,
                files,
                skipped,
                measured: result.is_some(),
                selected: selected.contains(&category.id),
                present,
                sensitive: category.safety == CategorySafety::Sensitive,
            }
        })
        .collect();
    view.categories = rows;

    let selection_text = if selected.is_empty() {
        "No categories selected".to_string()
    } else {
        let mut text = format!(
            "{} of {} categories selected",
            selected.len(),
            categories.len()
        );
        if let Some(report) = scan {
            if report.cancelled {
                text.push_str(" · last scan was cancelled; the preview measures live");
            } else {
                let measured: u64 = report
                    .categories
                    .iter()
                    .filter(|item| selected.contains(&item.id))
                    .map(|item| item.bytes)
                    .sum();
                text.push_str(&format!(
                    " · {} measured in the last scan",
                    format::bytes(measured)
                ));
            }
        } else {
            text.push_str(" · the preview measures current files live");
        }
        text
    };
    view.cleanup_selection = selection_text;

    let mut selected_present = 0i32;
    let mut selected_files = 0u64;
    let mut selected_bytes = 0u64;
    if let Some(report) = scan {
        for item in &report.categories {
            let present = item.roots_scanned > 0 || item.files > 0 || item.bytes > 0;
            if selected.contains(&item.id) && present {
                selected_present += 1;
                selected_files += item.files;
                selected_bytes += item.bytes;
            }
        }
    }
    view.cleanup_selected_count = selected_present;
    view.cleanup_selected_total = if scan.is_some() {
        format::bytes(selected_bytes)
    } else {
        "—".to_string()
    };
    view.cleanup_selected_files = files_text(selected_files);

    let sensitive: Vec<&str> = categories
        .iter()
        .filter(|category| {
            selected.contains(&category.id) && category.safety == CategorySafety::Sensitive
        })
        .map(|category| category.title.as_str())
        .collect();
    view.cleanup_sensitive_note = if sensitive.is_empty() {
        String::new()
    } else {
        format!(
            "Includes sensitive categories: {}. They can contain private data; review them separately.",
            sensitive.join(", ")
        )
    };
}

fn reset_scan_after_cleanup(view: &mut CleanupView) {
    view.scan_has_result = false;
    view.scan_last_cancelled = false;
    view.scan_progress = 0.0;
    view.scan_status = "READY".into();
    view.scan_headline = "Ready to scan".into();
    view.scan_detail =
        "Cleanup changed files on disk. Run a new scan to measure the current recoverable space."
            .into();
    view.scan_total = "—".into();
    view.scan_files = "—".into();
    view.scan_duration = "—".into();
    view.scan_current_category = String::new();
    view.scan_current_path = String::new();
    view.scan_category_progress = String::new();
    view.scan_last_completed = "Never".into();
}

fn apply_scan_report(view: &mut CleanupView, report: &ScanReport, just_finished: bool) {
    let measured_anything = !report.categories.is_empty();

    view.scan_has_result = report.started_at_unix > 0;
    view.scan_last_cancelled = report.cancelled;
    view.scan_progress = 1.0;
    view.scan_total = if report.cancelled && !measured_anything {
        "—".to_string()
    } else {
        format::bytes(report.total_bytes())
    };
    view.scan_files = if report.cancelled && !measured_anything {
        "—".to_string()
    } else {
        format::count(report.total_files())
    };
    view.scan_duration = format_duration(report.duration_ms);
    view.scan_current_category = String::new();
    view.scan_current_path = String::new();
    view.scan_category_progress = if report.cancelled {
        format!(
            "{} of {} categories checked",
            report.categories.len(),
            report.categories_total()
        )
    } else {
        format!(
            "{} of {} categories present",
            report.scanned_category_count(),
            report.categories_total()
        )
    };

    let completed_at = format::local_datetime(report.finished_at_unix);
    view.scan_last_completed = completed_at.clone();

    if report.cancelled {
        view.scan_status = "SCAN CANCELLED".into();
        view.scan_headline = "Scan cancelled".into();
        view.scan_detail = if just_finished {
            "You stopped this scan. Every measurement already taken is shown and saved."
        } else {
            "The last scan was cancelled before it finished. Run it again for a complete preview."
        }
        .into();
    } else {
        view.scan_status = "SCAN COMPLETE".into();
        view.scan_headline = if just_finished {
            "Scan complete"
        } else {
            "Last scan complete"
        }
        .into();
        view.scan_detail = format!(
            "Measured {} categories at {completed_at}. Review the breakdown below.",
            report.scanned_category_count()
        );
    }
}

fn apply_scan_progress(view: &mut CleanupView, progress: &ScanProgress) {
    view.scanning = true;
    view.scan_progress = progress.progress;
    view.scan_total = format::bytes(progress.bytes);
    view.scan_files = format::count(progress.files);
    view.scan_current_category = progress.category_title.clone();
    view.scan_current_path = progress.current_path.clone();
    view.scan_category_progress = format!(
        "{} of {} categories finished",
        progress.completed.len(),
        progress.categories_total
    );
    view.scan_has_result = !progress.completed.is_empty();
}

fn apply_plan_progress(view: &mut CleanupView, progress: &PlanProgress) {
    view.cleanup_planning = true;
    view.cleanup_progress = progress.progress;
    view.cleanup_total = format::bytes(progress.bytes);
    view.cleanup_files = format::count(progress.files);
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    view.cleanup_current_path = location;
    view.cleanup_category_progress = format!(
        "{} of {} categories checked",
        progress.categories_done, progress.categories_total
    );
    if progress.skipped > 0 {
        view.cleanup_skipped_text = format!(
            "{} items skipped so far; they are left untouched.",
            format::count(progress.skipped)
        );
    }
}

fn apply_plan_ui(view: &mut CleanupView, plan: &CleanupPlan) {
    view.cleanup_planning = false;
    view.cleanup_running = false;
    view.cleanup_has_plan = true;
    view.cleanup_confirming = false;
    view.cleanup_has_report = false;
    view.cleanup_last_cancelled = false;
    view.cleanup_dry_run = false;
    view.cleanup_progress = 1.0;
    view.cleanup_total = format::bytes(plan.total_bytes);
    view.cleanup_files = format::count(plan.total_files);
    view.cleanup_total_label = "Ready to remove".into();
    view.cleanup_files_label = "Files in preview".into();
    view.cleanup_duration = format_duration(plan.duration_ms);
    view.cleanup_current_path = String::new();
    view.cleanup_category_progress = format!(
        "{} of {} categories checked",
        plan.categories.len(),
        plan.categories_planned
    );
    view.summary = build_plan_summary(&plan.categories);

    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    view.cleanup_sample_caption = plan_sample_caption(plan.total_files, samples.len());
    view.samples = samples;
    view.cleanup_skipped_text = plan_skip_text(plan);
    view.cleanup_can_remove = plan.total_files > 0;

    if plan.total_files > 0 {
        let mut detail = format!(
            "{} files ({}) passed every safety check. Nothing has been removed yet. Review the sample below, then decide.",
            format::count(plan.total_files),
            format::bytes(plan.total_bytes)
        );
        if plan.truncated {
            detail.push_str(
                " The preview reached its file limit; narrow the selection to review the rest.",
            );
        }
        view.cleanup_status = "PREVIEW READY".into();
        view.cleanup_headline = "Review, then remove".into();
        view.cleanup_detail = detail;
    } else {
        view.cleanup_status = "NOTHING TO REMOVE".into();
        view.cleanup_headline = "No eligible files found".into();
        view.cleanup_detail =
            "No files in the selected categories passed the safety checks. Nothing will be removed."
                .into();
    }
}

fn apply_cleanup_progress(view: &mut CleanupView, progress: &CleanupProgress) {
    view.cleanup_running = true;
    view.cleanup_progress = progress.progress;
    view.cleanup_total = format::bytes(progress.bytes);
    view.cleanup_files = format::count(progress.files);
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    view.cleanup_current_path = location;
    view.cleanup_category_progress = format!(
        "{} of {} candidates processed",
        format::count(progress.processed),
        format::count(progress.total_files)
    );
    if progress.skipped > 0 {
        view.cleanup_skipped_text = format!(
            "{} items skipped so far; they are left untouched.",
            format::count(progress.skipped)
        );
    }
}

pub(crate) fn cleanup_journal_record(
    title: &str,
    detail: String,
    report: &CleanupReport,
) -> OperationRecord {
    let mut record = OperationRecord::new(
        OperationKind::Cleanup,
        title,
        detail,
        if report.dry_run { 0 } else { report.files },
        if report.dry_run { 0 } else { report.bytes },
        !report.cancelled,
    );
    record.cancelled = report.cancelled;
    record.dry_run = report.dry_run;
    record
}

// ---------------------------------------------------------------------------
// Localization
// ---------------------------------------------------------------------------

impl AppState {
    /// Produce the wire view in the active interface language. Formatted prose
    /// and table labels pass through the shared translation catalog exactly as
    /// Slint's `Tr.tr` did at render time.
    pub fn localized_cleanup(&self) -> CleanupView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.cleanup.clone();
        view.confirm_before_delete = self.settings.behavior.confirm_before_delete;
        view.dry_run_default = self.settings.behavior.dry_run_by_default;

        view.scan_status = tr(&view.scan_status);
        view.scan_headline = tr(&view.scan_headline);
        view.scan_detail = tr(&view.scan_detail);
        view.scan_current_category = tr(&view.scan_current_category);
        view.scan_current_path = tr(&view.scan_current_path);
        view.scan_category_progress = tr(&view.scan_category_progress);
        view.scan_total = tr(&view.scan_total);
        view.scan_files = tr(&view.scan_files);
        view.scan_duration = tr(&view.scan_duration);
        view.scan_last_completed = tr(&view.scan_last_completed);

        view.cleanup_status = tr(&view.cleanup_status);
        view.cleanup_headline = tr(&view.cleanup_headline);
        view.cleanup_detail = tr(&view.cleanup_detail);
        view.cleanup_current_path = tr(&view.cleanup_current_path);
        view.cleanup_category_progress = tr(&view.cleanup_category_progress);
        view.cleanup_total = tr(&view.cleanup_total);
        view.cleanup_files = tr(&view.cleanup_files);
        view.cleanup_total_label = tr(&view.cleanup_total_label);
        view.cleanup_files_label = tr(&view.cleanup_files_label);
        view.cleanup_duration = tr(&view.cleanup_duration);
        view.cleanup_selection = tr(&view.cleanup_selection);
        view.cleanup_sensitive_note = tr(&view.cleanup_sensitive_note);
        view.cleanup_skipped_text = tr(&view.cleanup_skipped_text);
        view.cleanup_sample_caption = tr(&view.cleanup_sample_caption);
        view.cleanup_selected_total = tr(&view.cleanup_selected_total);
        view.cleanup_selected_files = tr(&view.cleanup_selected_files);

        for row in &mut view.categories {
            row.title = tr(&row.title);
            row.description = tr(&row.description);
            row.note = tr(&row.note);
            row.safety = tr(&row.safety);
            row.size = tr(&row.size);
            row.files = tr(&row.files);
            row.skipped = tr(&row.skipped);
        }
        for row in &mut view.summary {
            row.title = tr(&row.title);
            row.files = tr(&row.files);
            row.size = tr(&row.size);
            row.note = tr(&row.note);
            row.safety = tr(&row.safety);
        }
        for sample in &mut view.samples {
            *sample = tr(sample);
        }
        view.revision = self.cleanup_revision;
        view
    }
}

pub fn emit_cleanup(app: &AppHandle, state: &AppState) {
    let view = state.localized_cleanup();
    emit(app, "cleanup-updated", &view);
}

fn bump_cleanup_revision(state: &mut AppState) {
    state.cleanup_revision = state.cleanup_revision.wrapping_add(1);
    state.cleanup.revision = state.cleanup_revision;
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn start_scan(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.scan_running {
            return ack();
        }
        if guard.scan_running {
            return ack();
        }
        if guard.cleanup_busy || guard.cleanup.cleanup_confirming {
            report_error(
                &app,
                &mut guard,
                "Finish or cancel the cleanup preview before starting a scan.",
            );
            return ack();
        }
        guard.scan_running = true;
        guard.cancel.store(false, Ordering::SeqCst);
        // A new scan invalidates any preview or completed cleanup summary that
        // belonged to the previous measurements.
        guard.cleanup_plan = None;

        let total_categories = guard.categories.len();
        {
            let view = &mut guard.cleanup;
            view.scanning = true;
            view.scan_has_result = false;
            view.scan_last_cancelled = false;
            view.scan_progress = 0.0;
            view.scan_status = "SCANNING".into();
            view.scan_headline = "Measuring approved locations".into();
            view.scan_detail =
                "Only approved temporary folders and caches are read. You can cancel at any time."
                    .into();
            view.scan_current_category = String::new();
            view.scan_current_path = String::new();
            view.scan_category_progress = format!("0 of {total_categories} categories finished");
            view.scan_total = format::bytes(0);
            view.scan_files = "0".into();
            view.scan_duration = "—".into();
            reset_cleanup_to_idle(view);
        }
        bump_cleanup_revision(&mut guard);
        let view = guard.localized_cleanup();
        (
            view,
            guard.categories.clone(),
            guard.policy.clone(),
            Arc::clone(&guard.cancel),
        )
    };
    let (view, categories, policy, cancel) = prepared;
    emit(&app, "cleanup-updated", &view);
    spawn_scan(app, Arc::clone(state.inner()), categories, policy, cancel);
    ack()
}

#[tauri::command]
pub fn cancel_scan(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.scan_running {
            return ack();
        }
        guard.cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.cleanup;
            view.scan_status = "CANCELLING".into();
            view.scan_headline = "Stopping the scan…".into();
            view.scan_detail =
                "Finishing the current file, then keeping every measurement taken so far.".into();
        }
        bump_cleanup_revision(&mut guard);
        guard.localized_cleanup()
    };
    emit(&app, "cleanup-updated", &view);
    ack()
}

#[tauri::command]
pub fn cleanup_toggle(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.cleanup_busy || guard.cleanup.cleanup_confirming {
            report_error(
                &app,
                &mut guard,
                "Wait for the current preview or cleanup to finish.",
            );
            return ack();
        }
        if !guard.categories.iter().any(|category| category.id == id) {
            return ack();
        }
        if !guard.cleanup_selected.insert(id.clone()) {
            guard.cleanup_selected.remove(&id);
        }
        // A preview is only valid for the selection that produced it.
        guard.cleanup_plan = None;
        let categories = guard.categories.clone();
        let scan = guard.last_scan.clone();
        let selected = guard.cleanup_selected.clone();
        apply_cleanup_categories(&mut guard.cleanup, &categories, scan.as_ref(), &selected);
        reset_cleanup_to_idle(&mut guard.cleanup);
        let message =
            guard.tr("Category selection changed. Build a new preview before removing anything.");
        guard.bump_status(message, false);
        bump_cleanup_revision(&mut guard);
        (guard.localized_cleanup(), guard.status.clone())
    };
    emit(&app, "cleanup-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn cleanup_preview(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.cleanup_busy || guard.cleanup.cleanup_confirming {
            if guard.cleanup_running {
                report_error(&app, &mut guard, "A cleanup is already running.");
            }
            return ack();
        }
        if guard.scan_running {
            report_error(
                &app,
                &mut guard,
                "Wait for the scan to finish before building a preview.",
            );
            return ack();
        }
        let selected: Vec<CleanupCategory> = guard
            .categories
            .iter()
            .filter(|category| guard.cleanup_selected.contains(&category.id))
            .cloned()
            .collect();
        if selected.is_empty() {
            report_error(
                &app,
                &mut guard,
                "Select at least one cleanup category first.",
            );
            return ack();
        }
        guard.cleanup_busy = true;
        guard.cleanup_running = false;
        guard.cleanup_plan = None;
        guard.cleanup_cancel.store(false, Ordering::SeqCst);
        {
            let view = &mut guard.cleanup;
            view.cleanup_planning = true;
            view.cleanup_running = false;
            view.cleanup_has_plan = false;
            view.cleanup_confirming = false;
            view.cleanup_has_report = false;
            view.cleanup_last_cancelled = false;
            view.cleanup_dry_run = false;
            view.cleanup_can_remove = false;
            view.cleanup_progress = 0.0;
            view.cleanup_status = "BUILDING PREVIEW".into();
            view.cleanup_headline = "Checking every selected file".into();
            view.cleanup_detail =
                "Each candidate is validated with delete access. Nothing is removed during a preview."
                    .into();
            view.cleanup_total = "0 B".into();
            view.cleanup_files = "0".into();
            view.cleanup_total_label = "Validated so far".into();
            view.cleanup_files_label = "Files so far".into();
            view.cleanup_duration = "—".into();
            view.cleanup_current_path = String::new();
            view.cleanup_category_progress = String::new();
            view.summary = Vec::new();
            view.samples = Vec::new();
            view.cleanup_sample_caption = String::new();
            view.cleanup_skipped_text = String::new();
        }
        let message = guard.tr("Building a cleanup preview. No files are being deleted.");
        guard.bump_status(message, false);
        bump_cleanup_revision(&mut guard);
        (
            guard.localized_cleanup(),
            guard.status.clone(),
            selected,
            guard.policy.clone(),
            Arc::clone(&guard.cleanup_cancel),
        )
    };
    let (view, status, selected, policy, cancel) = prepared;
    emit(&app, "cleanup-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_plan(app, Arc::clone(state.inner()), selected, policy, cancel);
    ack()
}

#[tauri::command]
pub fn cleanup_cancel_preview(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.cleanup_busy && guard.cleanup_running {
            return ack();
        }
        if guard.cleanup_busy {
            guard.cleanup_cancel.store(true, Ordering::SeqCst);
            {
                let view = &mut guard.cleanup;
                view.cleanup_status = "CANCELLING PREVIEW".into();
                view.cleanup_headline = "Stopping the preview…".into();
                view.cleanup_detail =
                    "Finishing the current file. Nothing has been removed.".into();
            }
            bump_cleanup_revision(&mut guard);
            Some((guard.localized_cleanup(), None))
        } else {
            let was_confirming = guard.cleanup.cleanup_confirming;
            guard.cleanup_plan = None;
            let categories = guard.categories.clone();
            let scan = guard.last_scan.clone();
            let selected = guard.cleanup_selected.clone();
            apply_cleanup_categories(&mut guard.cleanup, &categories, scan.as_ref(), &selected);
            reset_cleanup_to_idle(&mut guard.cleanup);
            let message = guard.tr(if was_confirming {
                "Deletion cancelled. Nothing was removed."
            } else {
                "Preview discarded. Nothing was removed."
            });
            guard.bump_status(message, false);
            bump_cleanup_revision(&mut guard);
            Some((guard.localized_cleanup(), Some(guard.status.clone())))
        }
    };
    if let Some((view, status)) = emitted {
        emit(&app, "cleanup-updated", &view);
        if let Some(status) = status {
            emit(&app, "status-updated", &status);
        }
    }
    ack()
}

#[tauri::command]
pub fn cleanup_request_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    enum Outcome {
        Updated(Box<CleanupView>, crate::dto::StatusView),
        Start(Box<CleanupStart>),
    }

    let outcome = {
        let mut guard = lock_state(&state);
        if guard.cleanup_busy || guard.scan_running {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        if guard.cleanup.cleanup_confirming {
            return ack();
        }
        let Some(plan) = guard.cleanup_plan.as_ref() else {
            report_error(&app, &mut guard, "Build a cleanup preview first.");
            return ack();
        };
        if plan.total_files == 0 {
            report_error(
                &app,
                &mut guard,
                "No eligible files were found in the preview.",
            );
            return ack();
        }
        let files = plan.total_files;
        let bytes = plan.total_bytes;
        let categories = plan.categories.len();
        let dry_run = guard.settings.behavior.dry_run_by_default;
        let confirm = guard.settings.behavior.confirm_before_delete;
        if dry_run || !confirm {
            match begin_cleanup_locked(&mut guard, false) {
                Ok(start) => Outcome::Start(Box::new(start)),
                Err(message) => {
                    report_error(&app, &mut guard, message);
                    return ack();
                }
            }
        } else {
            {
                let view = &mut guard.cleanup;
                view.cleanup_confirming = true;
                view.cleanup_can_remove = false;
                view.cleanup_status = "CONFIRM".into();
                view.cleanup_headline =
                    format!("Remove {} files permanently?", format::count(files));
                view.cleanup_detail = format!(
                    "{} from {} categories. This cannot be undone and files are not moved to the Recycle Bin.",
                    format::bytes(bytes),
                    categories
                );
            }
            let message =
                guard.tr("Review the confirmation. Nothing is removed until you approve it.");
            guard.bump_status(message, false);
            bump_cleanup_revision(&mut guard);
            Outcome::Updated(Box::new(guard.localized_cleanup()), guard.status.clone())
        }
    };

    match outcome {
        Outcome::Updated(view, status) => {
            emit(&app, "cleanup-updated", &view);
            emit(&app, "status-updated", &status);
        }
        Outcome::Start(start) => finish_cleanup_start(&app, Arc::clone(state.inner()), *start),
    }
    ack()
}

#[tauri::command]
pub fn cleanup_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    start_cleanup(app, Arc::clone(state.inner()), true);
    ack()
}

#[tauri::command]
pub fn cleanup_cancel_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if !guard.cleanup.cleanup_confirming {
            return ack();
        }
        let plan = guard.cleanup_plan.clone();
        if let Some(plan) = plan {
            apply_plan_ui(&mut guard.cleanup, &plan);
        } else {
            let categories = guard.categories.clone();
            let scan = guard.last_scan.clone();
            let selected = guard.cleanup_selected.clone();
            apply_cleanup_categories(&mut guard.cleanup, &categories, scan.as_ref(), &selected);
            reset_cleanup_to_idle(&mut guard.cleanup);
        }
        let message = guard.tr("Deletion cancelled. Nothing was removed.");
        guard.bump_status(message, false);
        bump_cleanup_revision(&mut guard);
        (guard.localized_cleanup(), guard.status.clone())
    };
    emit(&app, "cleanup-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn cleanup_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.cleanup_running {
            return ack();
        }
        guard.cleanup_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.cleanup;
            view.cleanup_status = "CANCELLING".into();
            view.cleanup_headline = "Stopping cleanup…".into();
            view.cleanup_detail =
                "Finishing the current file. Files already removed stay removed.".into();
        }
        bump_cleanup_revision(&mut guard);
        guard.localized_cleanup()
    };
    emit(&app, "cleanup-updated", &view);
    ack()
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

/// State transition shared by the real scan worker and the regression test
/// below. `scanning` belongs to the view, so it must be cleared here before
/// the finished report is applied; otherwise the UI keeps showing the running
/// scan state after the worker has completed.
fn apply_scan_finished(
    guard: &mut AppState,
    report: ScanReport,
) -> (
    CleanupView,
    crate::dto::DashboardView,
    crate::dto::StatusView,
) {
    guard.scan_running = false;
    guard.cancel.store(false, Ordering::SeqCst);
    guard.last_scan = Some(report.clone());
    guard.rescan_needed = false;
    let categories = guard.categories.clone();
    let selected = guard.cleanup_selected.clone();
    guard.cleanup.scanning = false;
    apply_scan_report(&mut guard.cleanup, &report, true);
    apply_cleanup_categories(&mut guard.cleanup, &categories, Some(&report), &selected);
    bump_cleanup_revision(guard);
    guard.rebuild_dashboard();
    let raw_status = if report.cancelled {
        format!(
            "Scan cancelled. Kept {} in {} files already measured.",
            format::bytes(report.total_bytes()),
            format::count(report.total_files())
        )
    } else {
        format!(
            "Scan complete: {} in {} files across {} categories.",
            format::bytes(report.total_bytes()),
            format::count(report.total_files()),
            report.scanned_category_count()
        )
    };
    let message = guard.tr(&raw_status);
    guard.bump_status(message, false);
    (
        guard.localized_cleanup(),
        guard.dashboard.clone(),
        guard.status.clone(),
    )
}

fn spawn_scan(
    app: AppHandle,
    state: SharedState,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let report = scanner::scan(&categories, &policy, &cancel, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_scan_progress(&mut guard.cleanup, progress);
                    bump_cleanup_revision(&mut guard);
                    guard.localized_cleanup()
                };
                emit(&app, "cleanup-updated", &view);
            });

            // Persist the summary and append the journal entry away from the UI
            // thread. Both are local files; nothing is uploaded.
            let (data_dir, history_file) = {
                let guard = lock_state(&state);
                (
                    guard.paths.data_dir.clone(),
                    guard.paths.history_file.clone(),
                )
            };
            let store = ScanStore::new(data_dir.join("last_scan.json"));
            if let Err(error) = store.save(&report) {
                warn!(%error, "could not persist the last scan");
            }

            let detail = if report.cancelled {
                "Cancelled by the user; partial measurements kept".to_string()
            } else {
                format!(
                    "Measured {} of {} categories",
                    report.scanned_category_count(),
                    report.categories_total()
                )
            };
            let mut record = OperationRecord::new(
                OperationKind::Scan,
                "Cleanup scan",
                detail,
                report.total_files(),
                report.total_bytes(),
                !report.cancelled,
            );
            record.cancelled = report.cancelled;
            if let Err(error) = HistoryStore::new(history_file).append(&record) {
                warn!(%error, "could not append the scan journal entry");
            }

            let (view, dashboard, status) = {
                let mut guard = lock_state(&state);
                apply_scan_finished(&mut guard, report.clone())
            };
            emit(&app, "cleanup-updated", &view);
            emit(&app, "dashboard-updated", &dashboard);
            emit(&app, "status-updated", &status);

            info!(
                bytes = report.total_bytes(),
                files = report.total_files(),
                duration_ms = report.duration_ms,
                cancelled = report.cancelled,
                "smart scan finished"
            );
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.scan_running = false;
                guard.cancel.store(false, Ordering::SeqCst);
                guard.cleanup.scanning = false;
                let message = guard.tr("The scan stopped unexpectedly. Try again.");
                guard.bump_status(message, true);
                bump_cleanup_revision(&mut guard);
                (guard.localized_cleanup(), guard.status.clone())
            };
            emit(&app, "cleanup-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

fn spawn_plan(
    app: AppHandle,
    state: SharedState,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let plan = cleaner::plan(&categories, &policy, &cancel, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_plan_progress(&mut guard.cleanup, progress);
                    bump_cleanup_revision(&mut guard);
                    guard.localized_cleanup()
                };
                emit(&app, "cleanup-updated", &view);
            });

            let emitted = {
                let mut guard = lock_state(&state);
                guard.cleanup_busy = false;
                guard.cleanup_running = false;
                guard.cleanup_cancel.store(false, Ordering::SeqCst);
                guard.cleanup_plan = None;

                if plan.cancelled {
                    {
                        let view = &mut guard.cleanup;
                        view.cleanup_planning = false;
                        view.cleanup_running = false;
                        view.cleanup_has_plan = false;
                        view.cleanup_can_remove = false;
                        view.cleanup_status = "PREVIEW CANCELLED".into();
                        view.cleanup_headline = "Preview stopped".into();
                        view.cleanup_detail =
                        "You cancelled the preview. No files were removed; every measurement kept is real."
                            .into();
                        view.cleanup_total = format::bytes(plan.total_bytes);
                        view.cleanup_files = format::count(plan.total_files);
                        view.cleanup_total_label = "Measured before cancel".into();
                        view.cleanup_files_label = "Files found".into();
                        view.cleanup_duration = format_duration(plan.duration_ms);
                        view.cleanup_current_path = String::new();
                        view.cleanup_category_progress = format!(
                            "{} of {} categories checked",
                            plan.categories.len(),
                            plan.categories_planned
                        );
                        view.summary = build_plan_summary(&plan.categories);
                        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
                        view.cleanup_sample_caption =
                            plan_sample_caption(plan.total_files, samples.len());
                        view.samples = samples;
                        view.cleanup_skipped_text = plan_skip_text(&plan);
                    }
                    let message = guard.tr("Preview cancelled. Nothing was removed.");
                    guard.bump_status(message, false);
                    bump_cleanup_revision(&mut guard);
                    Some((guard.localized_cleanup(), guard.status.clone()))
                } else {
                    apply_plan_ui(&mut guard.cleanup, &plan);
                    let raw_status = if plan.total_files > 0 {
                        format!(
                            "Preview ready: {} files, {}. Nothing has been removed.",
                            format::count(plan.total_files),
                            format::bytes(plan.total_bytes)
                        )
                    } else {
                        "Preview finished. No eligible files were found.".to_string()
                    };
                    let message = guard.tr(&raw_status);
                    guard.bump_status(message, false);
                    let files = plan.total_files;
                    let bytes = plan.total_bytes;
                    let skipped = plan.skipped_total();
                    let duration_ms = plan.duration_ms;
                    guard.cleanup_plan = Some(plan);
                    bump_cleanup_revision(&mut guard);
                    info!(files, bytes, skipped, duration_ms, "cleanup preview built");
                    Some((guard.localized_cleanup(), guard.status.clone()))
                }
            };
            if let Some((view, status)) = emitted {
                emit(&app, "cleanup-updated", &view);
                emit(&app, "status-updated", &status);
            }
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.cleanup_busy = false;
                guard.cleanup_running = false;
                guard.cleanup_plan = None;
                guard.cleanup_cancel.store(false, Ordering::SeqCst);
                {
                    let view = &mut guard.cleanup;
                    view.cleanup_planning = false;
                    view.cleanup_running = false;
                    view.cleanup_has_plan = false;
                    view.cleanup_confirming = false;
                    view.cleanup_can_remove = false;
                }
                let message = guard.tr("The preview stopped unexpectedly. Nothing was removed.");
                guard.bump_status(message, true);
                bump_cleanup_revision(&mut guard);
                (guard.localized_cleanup(), guard.status.clone())
            };
            emit(&app, "cleanup-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

struct CleanupStart {
    view: CleanupView,
    status: crate::dto::StatusView,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    dry_run: bool,
}

/// Validate the request, consume the plan, and enter the executing state under
/// one state lock. Emitting and spawning happen only after the lock is dropped.
fn begin_cleanup_locked(
    guard: &mut AppState,
    require_confirming: bool,
) -> Result<CleanupStart, &'static str> {
    if guard.cleanup_busy || guard.scan_running {
        return Err("Wait for the current operation to finish.");
    }
    let Some(plan_ref) = guard.cleanup_plan.as_ref() else {
        return Err("Build a cleanup preview first.");
    };
    if require_confirming && !guard.cleanup.cleanup_confirming {
        return Err("Review the confirmation before starting cleanup.");
    }
    if plan_ref.total_files == 0 {
        return Err("No eligible files were found in the preview.");
    }
    let plan = guard.cleanup_plan.take().expect("plan checked above");
    guard.cleanup_busy = true;
    guard.cleanup_running = true;
    guard.cleanup_cancel.store(false, Ordering::SeqCst);
    let dry_run = guard.settings.behavior.dry_run_by_default;
    {
        let view = &mut guard.cleanup;
        view.cleanup_planning = false;
        view.cleanup_running = true;
        view.cleanup_has_plan = false;
        view.cleanup_confirming = false;
        view.cleanup_has_report = false;
        view.cleanup_last_cancelled = false;
        view.cleanup_dry_run = dry_run;
        view.cleanup_can_remove = false;
        view.cleanup_progress = 0.0;
        view.cleanup_total = format::bytes(0);
        view.cleanup_files = "0".into();
        view.cleanup_total_label = if dry_run {
            "Would reclaim".into()
        } else {
            "Removed so far".into()
        };
        view.cleanup_files_label = if dry_run {
            "Would remove so far".into()
        } else {
            "Removed so far".into()
        };
        view.cleanup_duration = "—".into();
        view.cleanup_current_path = String::new();
        view.cleanup_category_progress = format!(
            "0 of {} candidates processed",
            format::count(plan.total_files)
        );
        view.summary = build_plan_summary(&plan.categories);
        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
        view.cleanup_sample_caption = plan_sample_caption(plan.total_files, samples.len());
        view.samples = samples;
        view.cleanup_skipped_text = plan_skip_text(&plan);

        view.cleanup_status = if dry_run { "DRY RUN" } else { "REMOVING" }.into();
        view.cleanup_headline = if dry_run {
            "Validating without deleting"
        } else {
            "Removing reviewed files"
        }
        .into();
        view.cleanup_detail = if dry_run {
            "Every file is rechecked through an open handle. This is a dry run: nothing will be deleted."
        } else {
            "Every file is rechecked through an open handle immediately before permanent deletion. Locked or changed files are skipped."
        }
        .into();
    }
    let message = guard.tr(if dry_run {
        "Dry run started. Files are validated but not deleted."
    } else {
        "Cleanup started. Files that changed or are in use are skipped."
    });
    guard.bump_status(message, false);
    bump_cleanup_revision(guard);
    Ok(CleanupStart {
        view: guard.localized_cleanup(),
        status: guard.status.clone(),
        plan,
        policy: guard.policy.clone(),
        cancel: Arc::clone(&guard.cleanup_cancel),
        dry_run,
    })
}

fn finish_cleanup_start(app: &AppHandle, state: SharedState, start: CleanupStart) {
    emit(app, "cleanup-updated", &start.view);
    emit(app, "status-updated", &start.status);
    spawn_cleanup(
        app.clone(),
        state,
        start.plan,
        start.policy,
        start.cancel,
        CleanupOptions {
            dry_run: start.dry_run,
        },
    );
}

fn start_cleanup(app: AppHandle, state: SharedState, require_confirming: bool) {
    let prepared = {
        let mut guard = lock_state(&state);
        match begin_cleanup_locked(&mut guard, require_confirming) {
            Ok(start) => Ok(start),
            Err(message) => {
                report_error(&app, &mut guard, message);
                Err(())
            }
        }
    };
    if let Ok(start) = prepared {
        finish_cleanup_start(&app, Arc::clone(&state), start);
    }
}

fn spawn_cleanup(
    app: AppHandle,
    state: SharedState,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    options: CleanupOptions,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_cleanup_progress(&mut guard.cleanup, progress);
                    bump_cleanup_revision(&mut guard);
                    guard.localized_cleanup()
                };
                emit(&app, "cleanup-updated", &view);
            });

            let (data_dir, history_file) = {
                let guard = lock_state(&state);
                (
                    guard.paths.data_dir.clone(),
                    guard.paths.history_file.clone(),
                )
            };
            let store = CleanupStore::new(data_dir.join("last_cleanup.json"));
            if let Err(error) = store.save(&report) {
                warn!(%error, "could not persist the last cleanup");
            }

            let detail = if report.dry_run {
                format!(
                    "Dry run: validated {} files ({}); nothing was deleted",
                    format::count(report.files),
                    format::bytes(report.bytes)
                )
            } else if report.cancelled {
                format!(
                    "Cancelled by the user after removing {} files ({})",
                    format::count(report.files),
                    format::bytes(report.bytes)
                )
            } else {
                format!(
                    "Permanently removed files from {} categories; {} skipped",
                    report.categories.len(),
                    format::count(report.skipped_total())
                )
            };
            let record = cleanup_journal_record(
                if report.dry_run {
                    "Cleanup preview (dry run)"
                } else {
                    "Cleanup"
                },
                detail,
                &report,
            );
            if let Err(error) = HistoryStore::new(history_file).append(&record) {
                warn!(%error, "could not append the cleanup journal entry");
            }

            let files = format::count(report.files);
            let bytes = format::bytes(report.bytes);
            let skipped = report.skipped_total();

            let (view, status, dashboard) = {
                let mut guard = lock_state(&state);
                guard.cleanup_busy = false;
                guard.cleanup_running = false;
                guard.cleanup_cancel.store(false, Ordering::SeqCst);
                guard.cleanup_plan = None;
                let invalidate_scan = !report.dry_run && report.files > 0;
                if invalidate_scan {
                    // The measurements on disk changed. Never show a stale
                    // recoverable total after a permanent removal.
                    guard.last_scan = None;
                    guard.rescan_needed = true;
                }
                let categories = guard.categories.clone();
                let selected = guard.cleanup_selected.clone();

                {
                    let view = &mut guard.cleanup;
                    view.cleanup_planning = false;
                    view.cleanup_running = false;
                    view.cleanup_has_plan = false;
                    view.cleanup_confirming = false;
                    view.cleanup_has_report = true;
                    view.cleanup_last_cancelled = report.cancelled;
                    view.cleanup_dry_run = report.dry_run;
                    view.cleanup_can_remove = false;
                    view.cleanup_progress = if report.cancelled && report.planned_files > 0 {
                        report.processed_files as f32 / report.planned_files as f32
                    } else {
                        1.0
                    };
                    view.cleanup_total = bytes.clone();
                    view.cleanup_files = files.clone();
                    view.cleanup_total_label = if report.dry_run {
                        "Would reclaim".into()
                    } else {
                        "Actually removed".into()
                    };
                    view.cleanup_files_label = if report.dry_run {
                        "Would remove".into()
                    } else {
                        "Removed".into()
                    };
                    view.cleanup_duration = format_duration(report.duration_ms);
                    view.cleanup_current_path = String::new();
                    view.cleanup_category_progress = format!(
                        "{} of {} candidates processed",
                        format::count(report.processed_files),
                        format::count(report.planned_files)
                    );
                    view.summary = build_report_summary(&report.categories);
                    let samples: Vec<String> = report
                        .skipped_samples
                        .iter()
                        .take(SAMPLE_PATH_LIMIT)
                        .map(|item| format!("{} — {}", item.path, item.reason.label()))
                        .collect();
                    view.cleanup_sample_caption = if samples.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "Skipped items (showing {} of {}):",
                            samples.len(),
                            format::count(skipped)
                        )
                    };
                    view.samples = samples;
                    view.cleanup_skipped_text = skip_text("Cleanup", &report.skipped);

                    if report.cancelled {
                        view.cleanup_status = "CLEANUP CANCELLED".into();
                        view.cleanup_headline = "Cleanup stopped".into();
                        view.cleanup_detail = if report.dry_run {
                            format!(
                                "Stopped after validating {} of {} files. This was a dry run; nothing was deleted.",
                                format::count(report.processed_files),
                                format::count(report.planned_files)
                            )
                        } else if report.files > 0 {
                            format!(
                                "Stopped after permanently removing {files} files ({bytes}). {} of {} planned files were processed; the rest were not touched.",
                                format::count(report.processed_files),
                                format::count(report.planned_files)
                            )
                        } else {
                            "Stopped before any file was removed. Nothing changed.".to_string()
                        };
                    } else if report.dry_run {
                        view.cleanup_status = "DRY RUN COMPLETE".into();
                        view.cleanup_headline = "Nothing was deleted".into();
                        view.cleanup_detail = format!(
                            "Validated {files} files ({bytes}) that would be removed from {} categories. This was preview mode; every file is untouched.",
                            report.categories.len()
                        );
                    } else if report.files == 0 {
                        view.cleanup_status = "CLEANUP COMPLETE".into();
                        view.cleanup_headline = "No files were removed".into();
                        view.cleanup_detail =
                        "Every planned file was skipped by the final safety checks. Nothing changed."
                            .into();
                    } else {
                        view.cleanup_status = "CLEANUP COMPLETE".into();
                        view.cleanup_headline = "Files removed".into();
                        view.cleanup_detail = format!(
                            "Permanently removed {files} files ({bytes}) from {} categories. The Recycle Bin was not used.",
                            report.categories.len()
                        );
                    }
                }

                let raw_status = if report.cancelled {
                    if report.dry_run {
                        format!(
                            "Dry run cancelled after validating {files} files. Nothing was deleted."
                        )
                    } else {
                        format!("Cleanup cancelled after removing {files} files ({bytes}).")
                    }
                } else if report.dry_run {
                    format!(
                        "Dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
                    )
                } else if report.files == 0 {
                    "Cleanup finished. No files were removed.".to_string()
                } else if skipped > 0 {
                    format!("Cleanup complete: removed {files} files ({bytes}); {skipped} skipped.")
                } else {
                    format!("Cleanup complete: removed {files} files ({bytes}).")
                };
                let message = guard.tr(&raw_status);
                guard.bump_status(message, false);

                if invalidate_scan {
                    if let Err(error) = ScanStore::new(data_dir.join("last_scan.json")).clear() {
                        warn!(%error, "could not clear the stale scan summary");
                    }
                    reset_scan_after_cleanup(&mut guard.cleanup);
                    apply_cleanup_categories(&mut guard.cleanup, &categories, None, &selected);
                }
                bump_cleanup_revision(&mut guard);
                guard.rebuild_dashboard();
                (
                    guard.localized_cleanup(),
                    guard.status.clone(),
                    guard.dashboard.clone(),
                )
            };
            emit(&app, "cleanup-updated", &view);
            emit(&app, "status-updated", &status);
            emit(&app, "dashboard-updated", &dashboard);

            info!(
                files = report.files,
                bytes = report.bytes,
                skipped,
                dry_run = report.dry_run,
                cancelled = report.cancelled,
                duration_ms = report.duration_ms,
                "cleanup finished"
            );
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.cleanup_busy = false;
                guard.cleanup_running = false;
                guard.cleanup_plan = None;
                guard.cleanup_cancel.store(false, Ordering::SeqCst);
                {
                    let view = &mut guard.cleanup;
                    view.cleanup_planning = false;
                    view.cleanup_running = false;
                    view.cleanup_has_plan = false;
                    view.cleanup_confirming = false;
                    view.cleanup_can_remove = false;
                }
                let message = guard.tr(
                    "Cleanup stopped unexpectedly. Review what was removed before trying again.",
                );
                guard.bump_status(message, true);
                bump_cleanup_revision(&mut guard);
                (guard.localized_cleanup(), guard.status.clone())
            };
            emit(&app, "cleanup-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

/// Test-facing helper: build a view from a settings/category baseline.
pub fn default_selection(categories: &[CleanupCategory]) -> HashSet<String> {
    categories
        .iter()
        .filter(|category| category.safety == CategorySafety::Safe)
        .map(|category| category.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::cleaner::SkipReason;
    use clearwin_core::scanner::CategoryFilter;

    fn category(id: &str, safety: CategorySafety) -> CleanupCategory {
        CleanupCategory {
            id: id.to_string(),
            title: id.to_string(),
            description: format!("{id} description"),
            note: String::new(),
            safety,
            filter: CategoryFilter::Everything,
            roots: Vec::new(),
        }
    }

    #[test]
    fn initial_view_selects_safe_categories_and_formats_placeholders() {
        let settings = Settings::default();
        let categories = vec![
            category("temp", CategorySafety::Safe),
            category("cookies", CategorySafety::Sensitive),
        ];
        let selected = default_selection(&categories);
        let view = initial_view(&settings, &categories, &selected, None);
        assert!(view.categories[0].selected);
        assert!(!view.categories[1].selected);
        assert!(!view.categories[0].measured);
        assert_eq!(view.categories[0].size, "Not measured");
        assert_eq!(view.categories[0].files, "Preview measures live");
        assert_eq!(view.scan_status, "READY");
        assert_eq!(view.cleanup_status, "READY");
        assert_eq!(view.cleanup_selected_total, "—");
        assert!(
            view.cleanup_selection
                .contains("1 of 2 categories selected")
        );
    }

    #[test]
    fn duration_formatting_matches_the_bridge() {
        assert_eq!(format_duration(999), "999 ms");
        assert_eq!(format_duration(1_500), "1.5 s");
        assert_eq!(format_duration(65_000), "1m 5s");
    }

    #[test]
    fn skip_text_and_sample_caption_match_the_bridge() {
        let counts = vec![
            SkipCount {
                reason: SkipReason::ReadOnly,
                count: 1,
            },
            SkipCount {
                reason: SkipReason::InUse,
                count: 2,
            },
        ];
        let text = skip_text("Cleanup", &counts);
        assert!(text.starts_with("Cleanup skipped 3 items:"));
        assert!(text.contains("1 read-only"));
        assert_eq!(plan_sample_caption(0, 0), "");
        assert_eq!(plan_sample_caption(1, 1), "All 1 file in this preview:");
        assert_eq!(
            plan_sample_caption(10, 8),
            "Showing 8 of 10 files in this preview:"
        );
    }

    #[test]
    fn localized_view_translates_formatted_progress() {
        let categories = vec![category("temp", CategorySafety::Safe)];
        let selected = default_selection(&categories);
        let root = std::env::temp_dir().join(format!(
            "clearwin-tauri-cleanup-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::create_dir_all(root.join("reports")).unwrap();
        let paths = clearwin_core::AppPaths {
            config_file: root.join("clearwin.toml"),
            log_dir: root.join("logs"),
            reports_dir: root.join("reports"),
            history_file: root.join("history.jsonl"),
            data_dir: root.clone(),
            portable: true,
        };
        let mut russian = Settings::default();
        russian.appearance.language = clearwin_core::config::Language::Russian;
        let mut state = AppState::new(paths, russian, None, None, None);
        state.cleanup = initial_view(&state.settings, &categories, &selected, None);
        state.cleanup.cleanup_status = "PREVIEW READY".into();
        state.cleanup.cleanup_detail =
            "Preview ready: 3 files, 1.2 MB. Nothing has been removed.".to_string();
        let localized = state.localized_cleanup();
        let expected_status = clearwin_i18n::translate("ru", "PREVIEW READY");
        assert_eq!(localized.cleanup_status, expected_status);
        assert_ne!(localized.cleanup_detail, state.cleanup.cleanup_detail);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn completed_scan_clears_running_flags_before_emitting_view() {
        let root = std::env::temp_dir().join(format!(
            "clearwin-tauri-cleanup-finish-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::create_dir_all(root.join("reports")).unwrap();
        let paths = clearwin_core::AppPaths {
            config_file: root.join("clearwin.toml"),
            log_dir: root.join("logs"),
            reports_dir: root.join("reports"),
            history_file: root.join("history.jsonl"),
            data_dir: root.clone(),
            portable: true,
        };
        let mut settings = Settings::default();
        settings.appearance.language = clearwin_core::config::Language::English;
        let mut state = AppState::new(paths, settings, None, None, None);
        state.scan_running = true;
        state.cleanup.scanning = true;
        state.cleanup.scan_status = "SCANNING".into();

        let report = ScanReport {
            started_at_unix: 100,
            finished_at_unix: 110,
            duration_ms: 10,
            cancelled: false,
            categories: vec![clearwin_core::scanner::CategoryResult {
                id: "temp".into(),
                title: "Temporary files".into(),
                description: String::new(),
                note: String::new(),
                safety: CategorySafety::Safe,
                bytes: 2048,
                files: 2,
                skipped: 0,
                roots_scanned: 1,
            }],
            categories_planned: 1,
            skipped_files: 0,
            skipped_roots: 0,
        };
        let expected_size = format::bytes(2048);

        let (view, dashboard, status) = apply_scan_finished(&mut state, report);

        assert!(!state.scan_running);
        assert!(!state.cleanup.scanning);
        assert!(
            !view.scanning,
            "a finished scan must not keep the live scanning state in the emitted view"
        );
        assert_eq!(view.scan_status, "SCAN COMPLETE");
        assert_eq!(view.scan_total, expected_size);
        assert_eq!(dashboard.reclaimable_text, expected_size);
        assert!(!status.is_error);
        assert!(status.message.starts_with("Scan complete:"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn report_summary_marks_present_and_skipped() {
        let rows = build_report_summary(&[CleanupCategoryResult {
            id: "temp".into(),
            title: "Temporary files".into(),
            safety: CategorySafety::Safe,
            files: 2,
            bytes: 2048,
            skipped: 1,
        }]);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].present);
        assert_eq!(rows[0].note, "1 skipped");
        assert_eq!(rows[0].files, "2 files");
    }
}
