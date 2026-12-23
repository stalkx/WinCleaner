//! Local activity reports domain: summary overview, on-demand generation of
//! Markdown/HTML reports from the operation journal, listing, and validated
//! opening of saved reports.
//!
//! Logic, strings, and path validation mirror `crates/clearwin/src/bridge.rs`.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use chrono::Utc;
use clearwin_core::AppPaths;
use clearwin_core::cleaner::{CleanupReport, CleanupStore};
use clearwin_core::format;
use clearwin_core::history::HistoryStore;
use clearwin_core::report::{
    self, MAX_REPORT_RECORDS, REPORT_PREFIX, ReportFile, ReportFormat, ReportInput, ReportStore,
    ReportSummary, coverage_text,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tracing::{info, warn};

use crate::commands::{SharedState, emit, lock_state, report_error, spawn_explorer_folder};
use crate::dto::{ApiError, CommandAck};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRowView {
    pub name: String,
    pub format: String,
    pub size: String,
    pub when: String,
    pub path: String,
}

/// Complete reports view stored in canonical English and localized on
/// emission so a language change re-renders every string immediately.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsView {
    pub generating: bool,
    pub status: String,
    pub headline: String,
    pub detail: String,
    pub records_text: String,
    pub scans_text: String,
    pub removed_text: String,
    pub removed_known: bool,
    pub last_cleanup_text: String,
    pub saved_text: String,
    pub coverage_text: String,
    pub format: String,
    pub reports_dir: String,
    pub last_generated: String,
    pub has_reports: bool,
    pub rows: Vec<ReportRowView>,
    pub revision: u64,
}

impl ReportsView {
    pub fn base() -> Self {
        Self {
            generating: false,
            status: "READY".into(),
            headline: "Local activity reports".into(),
            detail: "Generate a Markdown or HTML report from the operation journal stored on this computer. Nothing is uploaded.".into(),
            records_text: "—".into(),
            scans_text: "—".into(),
            removed_text: "—".into(),
            removed_known: false,
            last_cleanup_text: "None yet".into(),
            saved_text: "0".into(),
            coverage_text: String::new(),
            format: "markdown".into(),
            reports_dir: String::new(),
            last_generated: String::new(),
            has_reports: false,
            rows: Vec::new(),
            revision: 0,
        }
    }
}

pub fn initial_view(paths: &AppPaths) -> ReportsView {
    let mut view = ReportsView::base();
    apply_reports_overview(&mut view, paths, ReportFormat::Markdown);
    view
}

// ---------------------------------------------------------------------------
// Helpers identical to the Slint bridge
// ---------------------------------------------------------------------------

fn report_format_id(format: ReportFormat) -> &'static str {
    match format {
        ReportFormat::Markdown => "markdown",
        ReportFormat::Html => "html",
    }
}

fn build_report_rows(files: &[ReportFile]) -> Vec<ReportRowView> {
    files
        .iter()
        .map(|file| ReportRowView {
            name: file.name.clone(),
            format: file.format.label().to_string(),
            size: format::bytes(file.bytes),
            when: format::local_datetime(file.modified_unix),
            path: file.path.display().to_string(),
        })
        .collect()
}

/// The Reports page shows bytes actually removed by the last cleanup. A dry run
/// validates bytes but removes none, so it must never be presented as space
/// reclaimed.
fn last_cleanup_removed_text(cleanup: Option<&CleanupReport>) -> (String, bool) {
    match cleanup {
        Some(report) if report.dry_run => ("0 B".to_string(), true),
        Some(report) => (format::bytes(report.bytes), true),
        None => ("—".to_string(), false),
    }
}

/// Refresh the report summary and list from the real journal, last cleanup
/// report, and reports folder. Nothing here is estimated.
fn apply_reports_overview(view: &mut ReportsView, paths: &AppPaths, format: ReportFormat) {
    let history = HistoryStore::new(paths.history_file.clone());
    let total = history.count();
    let records = history.recent(MAX_REPORT_RECORDS);
    let summary = ReportSummary::from_records(&records);
    let last_cleanup = CleanupStore::new(paths.data_dir.join("last_cleanup.json")).load();
    let files = ReportStore::new(paths.reports_dir.clone()).list();
    let (removed_text, removed_known) = last_cleanup_removed_text(last_cleanup.as_ref());

    view.records_text = format::count(total as u64);
    view.scans_text = format::count(summary.scans);
    view.removed_known = removed_known;
    view.removed_text = removed_text;
    view.last_cleanup_text = last_cleanup
        .as_ref()
        .map(|cleanup| format::local_datetime(cleanup.finished_at_unix))
        .unwrap_or_else(|| "None yet".to_string());
    view.saved_text = format::count(files.len() as u64);
    view.coverage_text = coverage_text(total, records.len());
    view.reports_dir = paths.reports_dir.display().to_string();
    view.has_reports = !files.is_empty();
    view.format = report_format_id(format).to_string();
    view.rows = build_report_rows(&files);
}

// ---------------------------------------------------------------------------
// Localization and emission
// ---------------------------------------------------------------------------

impl AppState {
    pub fn localized_reports(&self) -> ReportsView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.report.clone();

        view.status = tr(&view.status);
        view.headline = tr(&view.headline);
        view.detail = tr(&view.detail);
        view.records_text = tr(&view.records_text);
        view.scans_text = tr(&view.scans_text);
        view.removed_text = tr(&view.removed_text);
        view.last_cleanup_text = tr(&view.last_cleanup_text);
        view.coverage_text = tr(&view.coverage_text);
        view.last_generated = tr(&view.last_generated);
        for row in &mut view.rows {
            row.name = tr(&row.name);
            row.format = tr(&row.format);
            row.size = tr(&row.size);
            row.when = tr(&row.when);
            row.path = tr(&row.path);
        }

        view.revision = self.report_revision;
        view
    }
}

pub fn emit_reports(app: &AppHandle, state: &AppState) {
    emit(app, "reports-updated", &state.localized_reports());
}

fn bump_report_revision(state: &mut AppState) {
    state.report_revision = state.report_revision.wrapping_add(1);
    state.report.revision = state.report_revision;
}

// ---------------------------------------------------------------------------
// Generation worker
// ---------------------------------------------------------------------------

struct ReportJob {
    format: ReportFormat,
    app_version: String,
    portable: bool,
    data_dir: std::path::PathBuf,
    history_file: std::path::PathBuf,
    reports_dir: std::path::PathBuf,
}

fn spawn_report_generate(app: AppHandle, state: SharedState, job: ReportJob) {
    thread::spawn(move || {
        let job = std::sync::Arc::new(job);
        let worker_job = Arc::clone(&job);
        let worker_state = Arc::clone(&state);
        let worker_app = app.clone();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let ReportJob {
                format,
                app_version,
                portable,
                data_dir,
                history_file,
                reports_dir,
            } = &*worker_job;

            let history = HistoryStore::new(history_file.clone());
            let total_records = history.count();
            let records = history.recent(MAX_REPORT_RECORDS);
            let last_cleanup = CleanupStore::new(data_dir.join("last_cleanup.json")).load();
            let generated_at_unix = Utc::now().timestamp();

            let input = ReportInput {
                app_version,
                portable: *portable,
                generated_at_unix,
                total_records,
                records: &records,
                last_cleanup: last_cleanup.as_ref(),
            };
            let contents = report::render(*format, &input);
            let result =
                ReportStore::new(reports_dir.clone()).write(*format, &contents, generated_at_unix);

            let (pending_view, abs_paths, selected_format) = {
                let mut guard = lock_state(&worker_state);
                guard.report.generating = false;

                match result {
                    Ok(file) => {
                        {
                            let view = &mut guard.report;
                            view.status = "READY".into();
                            view.last_generated =
                                format!("Saved {} ({}).", file.name, file.format.label());
                        }
                        let message = guard.tr(&format!("Report saved to {}", file.path.display()));
                        guard.bump_status(message, false);
                        info!(path = %file.path.display(), "report generated");
                    }
                    Err(error) => {
                        {
                            let view = &mut guard.report;
                            view.status = "ERROR".into();
                            view.last_generated = String::new();
                        }
                        let message = guard.tr(&format!("Could not generate the report: {error}"));
                        guard.bump_status(message, true);
                        warn!(%error, "report generation failed");
                    }
                }

                // Keep report_busy set while the overview is rebuilt outside
                // the lock so a second generation cannot overtake this one.
                (
                    guard.report.clone(),
                    guard.paths.clone(),
                    guard.report_format,
                )
            };
            let mut overview = pending_view;
            apply_reports_overview(&mut overview, &abs_paths, selected_format);

            let (view, status) = {
                let mut guard = lock_state(&worker_state);
                guard.report = overview;
                guard.report_busy = false;
                bump_report_revision(&mut guard);
                (guard.localized_reports(), guard.status.clone())
            };
            emit(&worker_app, "reports-updated", &view);
            emit(&worker_app, "status-updated", &status);
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.report_busy = false;
                guard.report.generating = false;
                guard.report.status = "ERROR".into();
                let message = guard.tr("Report generation stopped unexpectedly. Try again.");
                guard.bump_status(message, true);
                bump_report_revision(&mut guard);
                (guard.localized_reports(), guard.status.clone())
            };
            emit(&app, "reports-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn report_generate(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.report_busy {
            let message = guard.tr("A report is already being generated.");
            guard.bump_status(message, false);
            Err(guard.status.clone())
        } else {
            guard.report_busy = true;
            let format = guard.report_format;
            {
                let view = &mut guard.report;
                view.generating = true;
                view.status = "GENERATING".into();
                view.last_generated =
                    "Reading the operation journal and writing the report…".into();
            }
            let message = guard.tr("Generating a local report…");
            guard.bump_status(message, false);
            bump_report_revision(&mut guard);
            Ok((
                format,
                guard.paths.portable,
                guard.paths.data_dir.clone(),
                guard.paths.history_file.clone(),
                guard.paths.reports_dir.clone(),
                guard.localized_reports(),
                guard.status.clone(),
            ))
        }
    };

    match prepared {
        Err(status) => emit(&app, "status-updated", &status),
        Ok((format, portable, data_dir, history_file, reports_dir, view, status)) => {
            emit(&app, "reports-updated", &view);
            emit(&app, "status-updated", &status);
            spawn_report_generate(
                app,
                Arc::clone(state.inner()),
                ReportJob {
                    format,
                    app_version: env!("CARGO_PKG_VERSION").to_string(),
                    portable,
                    data_dir,
                    history_file,
                    reports_dir,
                },
            );
        }
    }
    ack()
}

#[tauri::command]
pub fn report_refresh(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let outcome = {
        let mut guard = lock_state(&state);
        if guard.report_busy {
            let message = guard.tr("A report is still being generated.");
            guard.bump_status(message, false);
            Err(guard.status.clone())
        } else {
            let format = guard.report_format;
            let paths = guard.paths.clone();
            Ok((format, paths, guard.report.clone()))
        }
    };
    match outcome {
        Err(status) => emit(&app, "status-updated", &status),
        Ok((format, paths, mut view)) => {
            apply_reports_overview(&mut view, &paths, format);
            view.status = "READY".into();
            let emitted = {
                let mut guard = lock_state(&state);
                if guard.report_busy {
                    None
                } else {
                    guard.report = view;
                    let message = guard.tr("Report list refreshed.");
                    guard.bump_status(message, false);
                    bump_report_revision(&mut guard);
                    Some((guard.localized_reports(), guard.status.clone()))
                }
            };
            if let Some((view, status)) = emitted {
                emit(&app, "reports-updated", &view);
                emit(&app, "status-updated", &status);
            }
        }
    }
    ack()
}

#[tauri::command]
pub fn report_format_changed(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: String,
) -> Result<CommandAck, ApiError> {
    let Some(format) = ReportFormat::parse(value.as_str()) else {
        let mut guard = lock_state(&state);
        report_error(&app, &mut guard, &format!("Unknown report format: {value}"));
        return ack();
    };
    let (view, status) = {
        let mut guard = lock_state(&state);
        if guard.report_busy {
            report_error(&app, &mut guard, "Wait for the current report to finish.");
            return ack();
        }
        guard.report_format = format;
        guard.report.format = report_format_id(format).into();
        let message = guard.tr(&format!("{} report selected.", format.label()));
        guard.bump_status(message, false);
        bump_report_revision(&mut guard);
        (guard.localized_reports(), guard.status.clone())
    };
    emit(&app, "reports-updated", &view);
    emit(&app, "status-updated", &status);
    ack()
}

#[tauri::command]
pub fn report_open_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let reports_dir = {
        let guard = lock_state(&state);
        guard.paths.reports_dir.clone()
    };
    if let Err(message) = spawn_explorer_folder(&reports_dir) {
        let mut guard = lock_state(&state);
        report_error(&app, &mut guard, &message);
    }
    ack()
}

/// Resolve a requested report path to a canonical regular ClearWin report file
/// directly inside the reports folder. Returns a user-facing error otherwise.
fn resolve_report_path(reports_dir: &Path, requested: &str) -> Result<std::path::PathBuf, String> {
    let canonical_dir = fs::canonicalize(reports_dir).map_err(|error| {
        warn!(path = %reports_dir.display(), %error, "reports folder is unavailable");
        format!("Reports folder is unavailable: {}", reports_dir.display())
    })?;

    let canonical = fs::canonicalize(Path::new(requested)).map_err(|error| {
        warn!(path = %requested, %error, "could not resolve report path");
        "That report is no longer available. Refresh the list.".to_string()
    })?;

    let name = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let valid_extension = canonical
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(ReportFormat::from_extension)
        .is_some();
    let is_regular_file = fs::symlink_metadata(&canonical)
        .ok()
        .is_some_and(|metadata| metadata.file_type().is_file());
    if canonical.parent() != Some(canonical_dir.as_path())
        || !name.starts_with(REPORT_PREFIX)
        || !valid_extension
        || !is_regular_file
    {
        return Err("That file is not a ClearWin report.".to_string());
    }
    Ok(canonical)
}

/// Open a report through its file association, but only when the resolved path
/// is a direct ClearWin report child inside the reports folder and carries a
/// supported report extension.
#[tauri::command]
pub fn report_open(
    app: AppHandle,
    state: State<'_, SharedState>,
    path: String,
) -> Result<CommandAck, ApiError> {
    let reports_dir = {
        let guard = lock_state(&state);
        guard.paths.reports_dir.clone()
    };

    let canonical = match resolve_report_path(&reports_dir, &path) {
        Ok(canonical) => canonical,
        Err(message) => {
            let mut guard = lock_state(&state);
            report_error(&app, &mut guard, &message);
            return ack();
        }
    };

    let launch_result = std::process::Command::new("explorer.exe")
        .arg(&canonical)
        .spawn();

    let emitted = {
        let mut guard = lock_state(&state);
        match launch_result {
            Ok(_) => {
                info!(path = %canonical.display(), "opened report");
                let message = guard.tr(&format!("Opened {}", canonical.display()));
                guard.bump_status(message, false);
                bump_report_revision(&mut guard);
                Some((guard.localized_reports(), guard.status.clone()))
            }
            Err(error) => {
                warn!(path = %canonical.display(), %error, "could not open report");
                report_error(
                    &app,
                    &mut guard,
                    &format!("Could not open the report: {error}"),
                );
                None
            }
        }
    };
    if let Some((view, status)) = emitted {
        emit(&app, "reports-updated", &view);
        emit(&app, "status-updated", &status);
    }
    ack()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::history::{OperationKind, OperationRecord};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "clearwin-reports-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("data/reports")).unwrap();
            Self(root)
        }

        fn paths(&self) -> AppPaths {
            let data_dir = self.0.join("data");
            AppPaths {
                config_file: self.0.join("clearwin.toml"),
                log_dir: data_dir.join("logs"),
                reports_dir: data_dir.join("reports"),
                history_file: data_dir.join("history.jsonl"),
                data_dir,
                portable: true,
            }
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn initial_view_matches_idle_overview() {
        let root = TempRoot::new("idle");
        let view = initial_view(&root.paths());
        assert_eq!(view.status, "READY");
        assert_eq!(view.headline, "Local activity reports");
        assert_eq!(view.records_text, "0");
        assert_eq!(view.scans_text, "0");
        assert_eq!(view.removed_text, "—");
        assert!(!view.removed_known);
        assert_eq!(view.last_cleanup_text, "None yet");
        assert_eq!(view.saved_text, "0");
        assert_eq!(view.coverage_text, "No operations have been recorded yet.");
        assert_eq!(view.format, "markdown");
        assert!(!view.has_reports);
        assert!(view.rows.is_empty());
        assert!(view.reports_dir.ends_with("reports"));
    }

    #[test]
    fn overview_counts_journal_and_lists_real_reports() {
        let root = TempRoot::new("overview");
        let paths = root.paths();
        let store = HistoryStore::new(paths.history_file.clone());
        store
            .append(&OperationRecord::new(
                OperationKind::Scan,
                "Scan",
                "Scanned 3 categories",
                0,
                0,
                true,
            ))
            .unwrap();
        store
            .append(&OperationRecord::new(
                OperationKind::Cleanup,
                "Cleanup",
                "unused",
                4,
                1_024,
                true,
            ))
            .unwrap();
        // Files without the ClearWin prefix or with unknown extensions are ignored.
        fs::write(paths.reports_dir.join("other.md"), "x").unwrap();
        let report_file = paths.reports_dir.join("clearwin-report-20260101-120000.md");
        fs::write(&report_file, "# report").unwrap();

        let mut view = ReportsView::base();
        apply_reports_overview(&mut view, &paths, ReportFormat::Html);
        assert_eq!(view.records_text, "2");
        assert_eq!(view.scans_text, "1");
        assert_eq!(view.saved_text, "1");
        assert!(view.has_reports);
        assert_eq!(view.format, "html");
        assert_eq!(
            view.coverage_text,
            "All 2 recorded operations are included."
        );
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].name, "clearwin-report-20260101-120000.md");
        assert_eq!(view.rows[0].format, "Markdown");
    }

    fn cleanup_report(dry_run: bool, bytes: u64) -> CleanupReport {
        CleanupReport {
            started_at_unix: 0,
            finished_at_unix: 0,
            duration_ms: 0,
            dry_run,
            cancelled: false,
            plan_truncated: false,
            planned_files: 1,
            planned_bytes: bytes,
            processed_files: 1,
            files: 1,
            bytes,
            categories: Vec::new(),
            skipped: Vec::new(),
            skipped_samples: Vec::new(),
        }
    }

    #[test]
    fn removed_text_never_reports_dry_run_bytes_as_reclaimed() {
        assert_eq!(last_cleanup_removed_text(None), ("—".to_string(), false));
        let cleanup = cleanup_report(true, 2_048);
        assert_eq!(
            last_cleanup_removed_text(Some(&cleanup)),
            ("0 B".to_string(), true)
        );
        let cleanup = cleanup_report(false, 2_048);
        assert_eq!(
            last_cleanup_removed_text(Some(&cleanup)),
            (format::bytes(2_048), true)
        );
    }

    #[test]
    fn report_open_accepts_only_clearwin_reports_inside_the_reports_folder() {
        let root = TempRoot::new("open-validation");
        let paths = root.paths();
        let valid = paths
            .reports_dir
            .join("clearwin-report-20260101-120000.html");
        fs::write(&valid, "<html></html>").unwrap();
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &valid.display().to_string()),
            Ok(fs::canonicalize(&valid).unwrap())
        );

        let wrong_name = paths.reports_dir.join("other.html");
        fs::write(&wrong_name, "x").unwrap();
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &wrong_name.display().to_string()),
            Err("That file is not a ClearWin report.".to_string())
        );

        let wrong_extension = paths
            .reports_dir
            .join("clearwin-report-20260101-120000.txt");
        fs::write(&wrong_extension, "x").unwrap();
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &wrong_extension.display().to_string()),
            Err("That file is not a ClearWin report.".to_string())
        );

        let directory = paths.reports_dir.join("clearwin-report-20260101-120000.md");
        fs::create_dir_all(&directory).unwrap();
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &directory.display().to_string()),
            Err("That file is not a ClearWin report.".to_string())
        );

        let outside = root.0.join("clearwin-report-outside.md");
        fs::write(&outside, "x").unwrap();
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &outside.display().to_string()),
            Err("That file is not a ClearWin report.".to_string())
        );

        let missing = paths.reports_dir.join("clearwin-report-missing.md");
        assert_eq!(
            resolve_report_path(&paths.reports_dir, &missing.display().to_string()),
            Err("That report is no longer available. Refresh the list.".to_string())
        );
    }

    #[test]
    fn report_open_reports_an_unavailable_reports_folder() {
        let root = TempRoot::new("open-missing-folder");
        let paths = root.paths();
        fs::remove_dir_all(&paths.reports_dir).unwrap();
        let error = resolve_report_path(
            &paths.reports_dir,
            &paths
                .reports_dir
                .join("clearwin-report.md")
                .display()
                .to_string(),
        )
        .unwrap_err();
        assert!(error.starts_with("Reports folder is unavailable: "));
    }

    #[test]
    fn format_ids_round_trip() {
        assert_eq!(report_format_id(ReportFormat::Markdown), "markdown");
        assert_eq!(report_format_id(ReportFormat::Html), "html");
        assert_eq!(ReportFormat::parse("md"), Some(ReportFormat::Markdown));
        assert_eq!(ReportFormat::parse("html"), Some(ReportFormat::Html));
        assert_eq!(ReportFormat::parse("pdf"), None);
    }

    #[test]
    fn view_serializes_with_camel_case_keys() {
        let root = TempRoot::new("keys");
        let value = serde_json::to_value(initial_view(&root.paths())).unwrap();
        let names: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for expected in [
            "recordsText",
            "scansText",
            "removedText",
            "removedKnown",
            "lastCleanupText",
            "savedText",
            "coverageText",
            "reportsDir",
            "lastGenerated",
            "hasReports",
            "revision",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
        assert!(!names.iter().any(|key| key.contains('_')));
    }
}
