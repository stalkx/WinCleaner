//! Browser cache cleaner domain: detection, cache-only measurement, preview,
//! confirmation, and execution.
//!
//! Logic, safety checks, and formatting mirror `crates/clearwin/src/bridge.rs`.
//! The module deliberately only handles rebuildable cache folders; personal
//! browser data is never part of any category.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use clearwin_core::browsers::{self, BrowserInstall};
use clearwin_core::cleaner::{
    self, CleanupOptions, CleanupPlan, CleanupProgress, CleanupReport, CleanupStore, PlanProgress,
    SAMPLE_PATH_LIMIT,
};
use clearwin_core::config::Settings;
use clearwin_core::format;
use clearwin_core::history::{HistoryStore, OperationKind, OperationRecord};
use clearwin_core::safety::SafetyPolicy;
use clearwin_core::scanner::{self, CleanupCategory, ScanProgress, ScanReport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tracing::{info, warn};

use crate::cleanup::{
    CleanupSummaryRowView, build_plan_summary, build_report_summary, cleanup_journal_record,
    files_text, format_duration, plan_sample_caption, plan_skip_text, skip_text,
};
use crate::commands::{SharedState, emit, lock_state, report_error};
use crate::dto::{ApiError, CommandAck};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRowView {
    pub name: String,
    pub status: String,
    pub detail: String,
    pub installed: bool,
    pub running: bool,
    pub profiles: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfileRowView {
    pub id: String,
    pub browser: String,
    pub title: String,
    pub folders: String,
    pub size: String,
    pub files: String,
    pub measured: bool,
    pub selected: bool,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserView {
    pub detecting: bool,
    pub detected: bool,
    pub measuring: bool,
    pub measured: bool,
    pub measuring_cancelled: bool,
    pub planning: bool,
    pub executing: bool,
    pub has_plan: bool,
    pub confirming: bool,
    pub has_report: bool,
    pub last_cancelled: bool,
    pub dry_run: bool,
    pub can_remove: bool,
    pub progress: f32,
    pub status: String,
    pub headline: String,
    pub detail: String,
    pub current_path: String,
    pub category_progress: String,
    pub total: String,
    pub files: String,
    pub total_label: String,
    pub files_label: String,
    pub duration: String,
    pub selection: String,
    pub selected_count: i32,
    pub running_note: String,
    pub skipped_text: String,
    pub sample_caption: String,
    pub confirm_side_text: String,
    pub browsers: Vec<BrowserRowView>,
    pub profiles: Vec<BrowserProfileRowView>,
    pub summary: Vec<CleanupSummaryRowView>,
    pub samples: Vec<String>,
    pub confirm_before_delete: bool,
    pub dry_run_default: bool,
    pub revision: u64,
}

impl BrowserView {
    pub fn base(settings: &Settings) -> Self {
        Self {
            detecting: false,
            detected: false,
            measuring: false,
            measured: false,
            measuring_cancelled: false,
            planning: false,
            executing: false,
            has_plan: false,
            confirming: false,
            has_report: false,
            last_cancelled: false,
            dry_run: false,
            can_remove: false,
            progress: 0.0,
            status: "READY".into(),
            headline: "Nothing has been removed".into(),
            detail: "Cache-only cleanup for Chrome, Edge, and Firefox. Cookies, history, passwords, bookmarks, and sign-in data are never part of a preview.".into(),
            current_path: String::new(),
            category_progress: String::new(),
            total: "—".into(),
            files: "—".into(),
            total_label: "Measured".into(),
            files_label: "Cache files".into(),
            duration: "—".into(),
            selection: String::new(),
            selected_count: 0,
            running_note: String::new(),
            skipped_text: String::new(),
            sample_caption: String::new(),
            confirm_side_text: String::new(),
            browsers: Vec::new(),
            profiles: Vec::new(),
            summary: Vec::new(),
            samples: Vec::new(),
            confirm_before_delete: settings.behavior.confirm_before_delete,
            dry_run_default: settings.behavior.dry_run_by_default,
            revision: 0,
        }
    }
}

pub fn initial_view(
    settings: &Settings,
    installs: &[BrowserInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) -> BrowserView {
    let mut view = BrowserView::base(settings);
    reset_browser_to_idle(&mut view);
    apply_browser_overview(&mut view, installs, measured, selected);
    view
}

// ---------------------------------------------------------------------------
// Formatting helpers identical to the Slint bridge
// ---------------------------------------------------------------------------

pub(crate) fn profile_count_text(count: usize) -> String {
    match count {
        1 => "1 profile".to_string(),
        count => format!("{count} profiles"),
    }
}

pub(crate) fn browser_count_text(count: usize) -> String {
    match count {
        1 => "1 browser".to_string(),
        count => format!("{count} browsers"),
    }
}

fn browser_categories(
    installs: &[BrowserInstall],
    selected: Option<&HashSet<String>>,
) -> Vec<CleanupCategory> {
    installs
        .iter()
        .flat_map(BrowserInstall::cleanup_categories)
        .filter(|category| selected.is_none_or(|selected| selected.contains(&category.id)))
        .collect()
}

fn selected_running_browsers(
    installs: &[BrowserInstall],
    selected: &HashSet<String>,
    running: &HashSet<String>,
) -> Vec<&'static str> {
    installs
        .iter()
        .filter(|install| {
            install
                .profiles
                .iter()
                .any(|profile| selected.contains(&profile.id))
                && install
                    .browser
                    .process_names()
                    .iter()
                    .any(|name| running.contains(*name))
        })
        .map(|install| install.browser.short_name())
        .collect()
}

fn browser_row(install: &BrowserInstall) -> BrowserRowView {
    let status = if !install.installed {
        "NOT FOUND"
    } else if install.running {
        "RUNNING"
    } else if install.profiles.is_empty() {
        "NO CACHE"
    } else {
        "READY"
    };
    let detail = if !install.installed {
        "No profile data in the standard per-user location.".to_string()
    } else if install.running {
        "Close it before removing cache files.".to_string()
    } else if install.profiles.is_empty() {
        "No supported cache folders were found.".to_string()
    } else {
        format!(
            "{} · {} cache folders",
            profile_count_text(install.profiles.len()),
            install
                .profiles
                .iter()
                .map(|profile| profile.cache_roots.len())
                .sum::<usize>()
        )
    };
    let profiles = match install.profiles.len() {
        0 => "No cache profiles".to_string(),
        1 => "1 profile".to_string(),
        count => format!("{count} profiles"),
    };
    BrowserRowView {
        name: install.browser.name().to_string(),
        status: status.to_string(),
        detail,
        installed: install.installed,
        running: install.running,
        profiles,
    }
}

fn browser_selection_text(selected: usize, total_profiles: usize) -> String {
    if selected == 0 {
        if total_profiles == 0 {
            "No browser cache profiles detected".to_string()
        } else {
            "No cache folders selected".to_string()
        }
    } else {
        format!("{selected} of {total_profiles} detected profiles selected · cache only")
    }
}

fn browser_running_note(installs: &[BrowserInstall]) -> String {
    let running: Vec<&str> = installs
        .iter()
        .filter(|install| install.running && !install.profiles.is_empty())
        .map(|install| install.browser.short_name())
        .collect();
    if running.is_empty() {
        String::new()
    } else {
        format!(
            "Running now: {}. Their profiles stay unselectable until the browser is closed.",
            running.join(", ")
        )
    }
}

fn apply_browser_rows(
    view: &mut BrowserView,
    installs: &[BrowserInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    view.browsers = installs.iter().map(browser_row).collect();

    view.profiles = installs
        .iter()
        .flat_map(|install| {
            install.profiles.iter().map(move |profile| {
                let result = measured.and_then(|report| {
                    report
                        .categories
                        .iter()
                        .find(|category| category.id == profile.id)
                });
                let (size, files) = match result {
                    Some(category)
                        if category.roots_scanned > 0
                            || category.files > 0
                            || category.bytes > 0 =>
                    {
                        (format::bytes(category.bytes), files_text(category.files))
                    }
                    Some(_) => ("No cache files".to_string(), "0 files".to_string()),
                    None => (
                        "Not measured".to_string(),
                        "Measure to see size".to_string(),
                    ),
                };
                BrowserProfileRowView {
                    id: profile.id.clone(),
                    browser: install.browser.short_name().to_string(),
                    title: profile.name.clone(),
                    folders: profile.folder_names().join(" · "),
                    size,
                    files,
                    measured: result.is_some(),
                    selected: selected.contains(&profile.id),
                    running: install.running,
                }
            })
        })
        .collect();

    let total_profiles: usize = installs.iter().map(|install| install.profiles.len()).sum();
    view.selection = browser_selection_text(selected.len(), total_profiles);
    view.selected_count = selected.len() as i32;
    view.running_note = browser_running_note(installs);
}

fn apply_browser_overview(
    view: &mut BrowserView,
    installs: &[BrowserInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    apply_browser_rows(view, installs, measured, selected);

    let (bytes, files) = measured
        .map(|report| {
            let bytes: u64 = report
                .categories
                .iter()
                .filter(|category| selected.contains(&category.id))
                .map(|category| category.bytes)
                .sum();
            let files: u64 = report
                .categories
                .iter()
                .filter(|category| selected.contains(&category.id))
                .map(|category| category.files)
                .sum();
            (bytes, files)
        })
        .unwrap_or((0, 0));

    view.total = if measured.is_some() {
        format::bytes(bytes)
    } else {
        "—".to_string()
    };
    view.files = if measured.is_some() {
        format::count(files)
    } else {
        "—".to_string()
    };
    view.total_label = "Measured".into();
    view.files_label = "Cache files".into();
    view.duration = "—".into();
    view.progress = 0.0;
    view.current_path.clear();
    view.category_progress.clear();
}

fn reset_browser_to_idle(view: &mut BrowserView) {
    view.planning = false;
    view.executing = false;
    view.has_plan = false;
    view.confirming = false;
    view.has_report = false;
    view.last_cancelled = false;
    view.dry_run = false;
    view.can_remove = false;
    view.progress = 0.0;
    view.status = "READY".into();
    view.headline = "Nothing has been removed".into();
    view.detail = "Cache-only cleanup for Chrome, Edge, and Firefox. Cookies, history, passwords, bookmarks, and sign-in data are never part of a preview.".into();
    view.total = "—".into();
    view.files = "—".into();
    view.total_label = "Measured".into();
    view.files_label = "Cache files".into();
    view.duration = "—".into();
    view.current_path.clear();
    view.category_progress.clear();
    view.summary.clear();
    view.samples.clear();
    view.sample_caption.clear();
    view.skipped_text.clear();
}

fn apply_browser_measure_progress(view: &mut BrowserView, progress: &ScanProgress) {
    view.measuring = true;
    view.progress = progress.progress;
    view.total = format::bytes(progress.bytes);
    view.files = format::count(progress.files);
    view.total_label = "Measured so far".into();
    view.files_label = "Files so far".into();
    view.current_path = progress.current_path.clone();
    view.category_progress = format!(
        "{} of {} cache profiles finished",
        progress.completed.len(),
        progress.categories_total
    );
}

fn apply_browser_plan_progress(view: &mut BrowserView, progress: &PlanProgress) {
    view.planning = true;
    view.progress = progress.progress;
    view.total = format::bytes(progress.bytes);
    view.files = format::count(progress.files);
    view.total_label = "Validated so far".into();
    view.files_label = "Files so far".into();
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    view.current_path = location;
    view.category_progress = format!(
        "{} of {} profiles checked",
        progress.categories_done, progress.categories_total
    );
    if progress.skipped > 0 {
        view.skipped_text = format!(
            "{} items skipped so far; they are left untouched.",
            format::count(progress.skipped)
        );
    }
}

fn apply_browser_cleanup_progress(view: &mut BrowserView, progress: &CleanupProgress) {
    let dry_run = view.dry_run;
    view.executing = true;
    view.progress = progress.progress;
    view.total = format::bytes(progress.bytes);
    view.files = format::count(progress.files);
    view.total_label = if dry_run {
        "Would reclaim".into()
    } else {
        "Removed so far".into()
    };
    view.files_label = if dry_run {
        "Would remove so far".into()
    } else {
        "Removed so far".into()
    };
    view.current_path = progress.current_path.clone();
    view.category_progress = format!(
        "{} of {} candidates processed",
        format::count(progress.processed),
        format::count(progress.total_files)
    );
    if progress.skipped > 0 {
        view.skipped_text = format!(
            "{} items skipped so far; they are left untouched.",
            format::count(progress.skipped)
        );
    }
}

fn apply_browser_plan_ui(view: &mut BrowserView, plan: &CleanupPlan) {
    view.planning = false;
    view.executing = false;
    view.has_plan = true;
    view.confirming = false;
    view.has_report = false;
    view.last_cancelled = false;
    view.dry_run = false;
    view.progress = 1.0;
    view.total = format::bytes(plan.total_bytes);
    view.files = format::count(plan.total_files);
    view.total_label = "Ready to remove".into();
    view.files_label = "Files in preview".into();
    view.duration = format_duration(plan.duration_ms);
    view.current_path.clear();
    view.category_progress = format!(
        "{} of {} profiles checked",
        plan.categories.len(),
        plan.categories_planned
    );
    view.summary = build_plan_summary(&plan.categories);
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    view.sample_caption = plan_sample_caption(plan.total_files, samples.len());
    view.samples = samples;
    view.skipped_text = plan_skip_text(plan);
    view.can_remove = plan.total_files > 0;

    if plan.total_files > 0 {
        let mut detail = format!(
            "{} cache files ({}) passed every safety check. Cookies, history, passwords, bookmarks, and sign-in data are not in this preview. Nothing has been removed yet.",
            format::count(plan.total_files),
            format::bytes(plan.total_bytes)
        );
        if plan.truncated {
            detail.push_str(
                " The preview reached its file limit; narrow the selection to review the rest.",
            );
        }
        view.status = "PREVIEW READY".into();
        view.headline = "Review, then remove cache".into();
        view.detail = detail;
    } else {
        view.status = "NOTHING TO REMOVE".into();
        view.headline = "No eligible cache files found".into();
        view.detail =
            "No files in the selected browser profiles passed the safety checks. Nothing will be removed."
                .into();
    }
}

fn preview_status_message(plan: &CleanupPlan) -> String {
    if plan.total_files > 0 {
        format!(
            "Browser preview ready: {} files, {}. Nothing has been removed.",
            format::count(plan.total_files),
            format::bytes(plan.total_bytes)
        )
    } else {
        "Browser preview finished. No eligible cache files were found.".to_string()
    }
}

// ---------------------------------------------------------------------------
// Localization and emission
// ---------------------------------------------------------------------------

impl AppState {
    pub fn localized_browsers(&self) -> BrowserView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.browser.clone();
        view.confirm_before_delete = self.settings.behavior.confirm_before_delete;
        view.dry_run_default = self.settings.behavior.dry_run_by_default;

        // Slint composed this sentence from the raw plan figures and then
        // translated the whole sentence, so templates with placeholders apply.
        view.confirm_side_text = tr(&format!(
            "This permanently removes {} cache files ({}). Files are not moved to the Recycle Bin.",
            view.files, view.total
        ));

        view.status = tr(&view.status);
        view.headline = tr(&view.headline);
        view.detail = tr(&view.detail);
        view.current_path = tr(&view.current_path);
        view.category_progress = tr(&view.category_progress);
        view.total = tr(&view.total);
        view.files = tr(&view.files);
        view.total_label = tr(&view.total_label);
        view.files_label = tr(&view.files_label);
        view.duration = tr(&view.duration);
        view.selection = tr(&view.selection);
        view.running_note = tr(&view.running_note);
        view.skipped_text = tr(&view.skipped_text);
        view.sample_caption = tr(&view.sample_caption);

        for row in &mut view.browsers {
            row.name = tr(&row.name);
            row.status = tr(&row.status);
            row.detail = tr(&row.detail);
            row.profiles = tr(&row.profiles);
        }
        for row in &mut view.profiles {
            row.browser = tr(&row.browser);
            row.title = tr(&row.title);
            row.folders = tr(&row.folders);
            row.size = tr(&row.size);
            row.files = tr(&row.files);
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
        view.revision = self.browser_revision;
        view
    }
}

pub fn emit_browsers(app: &AppHandle, state: &AppState) {
    emit(app, "browsers-updated", &state.localized_browsers());
}

fn bump_browser_revision(state: &mut AppState) {
    state.browser_revision = state.browser_revision.wrapping_add(1);
    state.browser.revision = state.browser_revision;
}

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

// ---------------------------------------------------------------------------
// Detection (also started at application startup)
// ---------------------------------------------------------------------------

pub fn spawn_browser_detect(app: AppHandle, state: SharedState) {
    let view = {
        let mut guard = lock_state(&state);
        if guard.browser_detecting {
            return;
        }
        guard.browser_detecting = true;
        guard.browser.detecting = true;
        bump_browser_revision(&mut guard);
        guard.localized_browsers()
    };
    emit(&app, "browsers-updated", &view);
    spawn_browser_detect_worker(app, state);
}

fn spawn_browser_detect_worker(app: AppHandle, state: SharedState) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let installs = browsers::detect_browsers();
            finish_browser_detect(&app, &state, installs);
        }));
        if outcome.is_err() {
            let view = {
                let mut guard = lock_state(&state);
                guard.browser_detecting = false;
                guard.browser.detecting = false;
                let message = guard.tr("Browser detection failed. Try refreshing again.");
                guard.bump_status(message, true);
                bump_browser_revision(&mut guard);
                (guard.localized_browsers(), guard.status.clone())
            };
            emit(&app, "browsers-updated", &view.0);
            emit(&app, "status-updated", &view.1);
        }
    });
}

fn finish_browser_detect(app: &AppHandle, state: &SharedState, installs: Vec<BrowserInstall>) {
    let (view, browser_count, profile_count) = {
        let mut guard = lock_state(state);
        guard.browser_detecting = false;
        guard.browser.detecting = false;
        if guard.browser_busy || guard.browser_measuring {
            // A preview or measurement started while detection was running.
            // Keep its state instead of replacing it with older detection data.
            bump_browser_revision(&mut guard);
            let view = guard.localized_browsers();
            drop(guard);
            emit(app, "browsers-updated", &view);
            return;
        }
        guard.browser_detected = true;

        let selectable: HashSet<String> = installs
            .iter()
            .filter(|install| !install.running)
            .flat_map(|install| install.profiles.iter().map(|profile| profile.id.clone()))
            .collect();
        guard.browser_selected.retain(|id| selectable.contains(id));
        if !guard.browser_selection_touched {
            guard.browser_selected = selectable;
        }

        guard.browser_installs = installs;
        guard.browser_measured = None;
        guard.browser_plan = None;

        let installs = guard.browser_installs.clone();
        let measured = guard.browser_measured.clone();
        let selected = guard.browser_selected.clone();
        let detected_any = installs.iter().any(|install| install.installed);
        let profile_count: usize = installs.iter().map(|install| install.profiles.len()).sum();
        let browser_count = installs
            .iter()
            .filter(|install| !install.profiles.is_empty())
            .count();

        guard.browser.detected = true;
        guard.browser.measured = false;
        apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);

        let running: Vec<&str> = installs
            .iter()
            .filter(|install| install.running && !install.profiles.is_empty())
            .map(|install| install.browser.short_name())
            .collect();

        if !detected_any {
            guard.browser.status = "NO BROWSERS FOUND".into();
            guard.browser.headline = "No supported browser data found".into();
            guard.browser.detail = "ClearWin looked for Chrome, Edge, and Firefox profile folders in the standard per-user locations. Nothing is invented when a browser is missing.".into();
        } else if profile_count == 0 {
            guard.browser.status = "NO CACHE FOLDERS".into();
            guard.browser.headline = "Browsers found, but no cache folders".into();
            guard.browser.detail = "The browser data folder exists, but none of the supported cache folders were present. Open the browser once, then refresh.".into();
        } else {
            guard.browser.status = "BROWSERS FOUND".into();
            guard.browser.headline = "Choose cache folders to review".into();
            let mut detail = format!(
                "{} with cache folders across {}. Cache only: cookies, history, passwords, bookmarks, and sign-in data are never selected.",
                profile_count_text(profile_count),
                browser_count_text(browser_count)
            );
            if !running.is_empty() {
                detail.push_str(&format!(
                    " {} is running, so its profiles stay unselectable.",
                    running.join(" and ")
                ));
            }
            guard.browser.detail = detail;
        }
        bump_browser_revision(&mut guard);
        (guard.localized_browsers(), browser_count, profile_count)
    };

    emit(app, "browsers-updated", &view);
    info!(
        browsers = browser_count,
        profiles = profile_count,
        "browser detection finished"
    );
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn browser_refresh(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        let blocked = guard.browser_busy
            || guard.browser_measuring
            || guard.browser_detecting
            || guard.browser.confirming
            || guard.cleanup_busy
            || guard.scan_running;
        if blocked {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        guard.browser_plan = None;
        reset_browser_to_idle(&mut guard.browser);
        guard.browser.status = "DETECTING".into();
        guard.browser.headline = "Looking for supported browsers".into();
        guard.browser.detail = "Reading profile folders and checking for running browser processes. This is read-only.".into();
        guard.browser_detecting = true;
        guard.browser.detecting = true;
        bump_browser_revision(&mut guard);
        guard.localized_browsers()
    };
    emit(&app, "browsers-updated", &view);
    spawn_browser_detect_worker(app, Arc::clone(state.inner()));
    ack()
}

#[tauri::command]
pub fn browser_measure(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.browser_busy
            || guard.browser_measuring
            || guard.browser_detecting
            || guard.browser.confirming
            || guard.cleanup_busy
            || guard.scan_running
        {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        let categories = browser_categories(&guard.browser_installs, None);
        if categories.is_empty() {
            report_error(&app, &mut guard, "No browser cache folders were detected.");
            return ack();
        }
        guard.browser_measuring = true;
        guard.browser_plan = None;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        {
            let view = &mut guard.browser;
            view.measuring = true;
            view.measuring_cancelled = false;
            view.measured = false;
            view.has_plan = false;
            view.confirming = false;
            view.has_report = false;
            view.progress = 0.0;
            view.status = "MEASURING".into();
            view.headline = "Measuring cache folders".into();
            view.detail = "Only cache folders are read. Cookies, history, passwords, bookmarks, and sign-in data are never opened.".into();
            view.current_path.clear();
            view.category_progress.clear();
        }
        let message = guard.tr("Measuring browser caches. Nothing is being deleted.");
        guard.bump_status(message, false);
        bump_browser_revision(&mut guard);
        (
            guard.localized_browsers(),
            guard.status.clone(),
            categories,
            guard.policy.clone(),
            Arc::clone(&guard.browser_cancel),
        )
    };
    let (view, status, categories, policy, cancel) = prepared;
    emit(&app, "browsers-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_browser_measure(app, Arc::clone(state.inner()), categories, policy, cancel);
    ack()
}

#[tauri::command]
pub fn browser_cancel_measure(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.browser_measuring {
            return ack();
        }
        guard.browser_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.browser;
            view.status = "CANCELLING MEASUREMENT".into();
            view.headline = "Stopping the measurement…".into();
            view.detail = "Finishing the current file. Nothing is being deleted.".into();
        }
        bump_browser_revision(&mut guard);
        guard.localized_browsers()
    };
    emit(&app, "browsers-updated", &view);
    ack()
}

#[tauri::command]
pub fn browser_toggle(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.browser_busy
            || guard.browser_measuring
            || guard.browser_detecting
            || guard.browser.confirming
            || guard.cleanup_busy
            || guard.scan_running
        {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        let running = guard
            .browser_installs
            .iter()
            .find(|install| {
                install
                    .profiles
                    .iter()
                    .any(|profile| profile.id == id && install.running)
            })
            .map(|install| install.browser.short_name());
        if let Some(name) = running {
            let message = format!("Close {name} before selecting its cache for cleanup.");
            report_error(&app, &mut guard, &message);
            return ack();
        }
        let exists = guard
            .browser_installs
            .iter()
            .any(|install| install.profiles.iter().any(|profile| profile.id == id));
        if !exists {
            return ack();
        }
        guard.browser_selection_touched = true;
        if !guard.browser_selected.insert(id.clone()) {
            guard.browser_selected.remove(&id);
        }
        // A preview is only valid for the selection that produced it.
        guard.browser_plan = None;
        let installs = guard.browser_installs.clone();
        let measured = guard.browser_measured.clone();
        let selected = guard.browser_selected.clone();
        reset_browser_to_idle(&mut guard.browser);
        apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);
        let message =
            guard.tr("Browser selection changed. Build a new preview before removing anything.");
        guard.bump_status(message, false);
        bump_browser_revision(&mut guard);
        (guard.localized_browsers(), guard.status.clone())
    };
    emit(&app, "browsers-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn browser_preview(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.browser_busy {
            if guard.browser_executing {
                report_error(&app, &mut guard, "A browser cleanup is already running.");
            }
            return ack();
        }
        if guard.browser.confirming {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        if guard.browser_detecting || guard.browser_measuring {
            report_error(
                &app,
                &mut guard,
                "Wait for browser detection or measurement to finish.",
            );
            return ack();
        }
        if guard.scan_running || guard.cleanup_busy {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        let selected = browser_categories(&guard.browser_installs, Some(&guard.browser_selected));
        if selected.is_empty() {
            report_error(
                &app,
                &mut guard,
                "Select at least one browser profile with cache folders.",
            );
            return ack();
        }
        guard.browser_busy = true;
        guard.browser_executing = false;
        guard.browser_plan = None;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        {
            let view = &mut guard.browser;
            view.planning = true;
            view.executing = false;
            view.has_plan = false;
            view.confirming = false;
            view.has_report = false;
            view.last_cancelled = false;
            view.dry_run = false;
            view.can_remove = false;
            view.progress = 0.0;
            view.status = "BUILDING PREVIEW".into();
            view.headline = "Checking every cache file".into();
            view.detail = "Each candidate is validated with delete access. Nothing is removed during a preview.".into();
            view.current_path.clear();
            view.category_progress.clear();
            view.summary.clear();
            view.samples.clear();
            view.sample_caption.clear();
            view.skipped_text.clear();
        }
        let message = guard.tr("Building a browser cache preview. No files are being deleted.");
        guard.bump_status(message, false);
        bump_browser_revision(&mut guard);
        (
            guard.localized_browsers(),
            guard.status.clone(),
            guard.browser_installs.clone(),
            guard.browser_selected.clone(),
            selected,
            guard.policy.clone(),
            Arc::clone(&guard.browser_cancel),
        )
    };
    let (view, status, installs, selected_profiles, categories, policy, cancel) = prepared;
    emit(&app, "browsers-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_browser_plan(
        app,
        Arc::clone(state.inner()),
        installs,
        selected_profiles,
        categories,
        policy,
        cancel,
    );
    ack()
}

#[tauri::command]
pub fn browser_cancel_preview(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.browser_busy && guard.browser_executing {
            return ack();
        }
        if guard.browser_busy {
            guard.browser_cancel.store(true, Ordering::SeqCst);
            {
                let view = &mut guard.browser;
                view.status = "CANCELLING PREVIEW".into();
                view.headline = "Stopping the preview…".into();
                view.detail = "Finishing the current file. Nothing has been removed.".into();
            }
            bump_browser_revision(&mut guard);
            (guard.localized_browsers(), None)
        } else {
            guard.browser_plan = None;
            let installs = guard.browser_installs.clone();
            let measured = guard.browser_measured.clone();
            let selected = guard.browser_selected.clone();
            reset_browser_to_idle(&mut guard.browser);
            apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);
            let message = guard.tr("Browser preview discarded. Nothing was removed.");
            guard.bump_status(message, false);
            bump_browser_revision(&mut guard);
            (guard.localized_browsers(), Some(guard.status.clone()))
        }
    };
    emit(&app, "browsers-updated", &emitted.0);
    if let Some(status) = emitted.1 {
        emit(&app, "status-updated", &status);
    }
    ack()
}

#[tauri::command]
pub fn browser_request_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    enum Outcome {
        Updated(Box<BrowserView>, crate::dto::StatusView),
        Start(Box<BrowserCleanupStart>),
    }

    let outcome = {
        let mut guard = lock_state(&state);
        if guard.browser_busy
            || guard.browser_detecting
            || guard.browser_measuring
            || guard.scan_running
            || guard.cleanup_busy
        {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        if guard.browser.confirming {
            return ack();
        }
        let Some(plan) = guard.browser_plan.as_ref() else {
            report_error(&app, &mut guard, "Build a browser cache preview first.");
            return ack();
        };
        if plan.total_files == 0 {
            report_error(
                &app,
                &mut guard,
                "No eligible cache files were found in the preview.",
            );
            return ack();
        }
        let files = plan.total_files;
        let bytes = plan.total_bytes;
        let categories = plan.categories.len();
        let dry_run = guard.settings.behavior.dry_run_by_default;
        let confirm = guard.settings.behavior.confirm_before_delete;
        if dry_run || !confirm {
            match begin_browser_cleanup_locked(&mut guard, false) {
                Ok(start) => Outcome::Start(Box::new(start)),
                Err(message) => {
                    report_error(&app, &mut guard, message);
                    return ack();
                }
            }
        } else {
            {
                let view = &mut guard.browser;
                view.confirming = true;
                view.can_remove = false;
                view.status = "CONFIRM".into();
                view.headline = format!("Remove {} cache files permanently?", format::count(files));
                view.detail = format!(
                    "{} from {}. Cookies, history, passwords, and sign-in data are not part of this preview. Files are not moved to the Recycle Bin.",
                    format::bytes(bytes),
                    profile_count_text(categories)
                );
            }
            let message = guard.tr(
                "Review the browser cache confirmation. Nothing is removed until you approve it.",
            );
            guard.bump_status(message, false);
            bump_browser_revision(&mut guard);
            Outcome::Updated(Box::new(guard.localized_browsers()), guard.status.clone())
        }
    };
    match outcome {
        Outcome::Updated(view, status) => {
            emit(&app, "browsers-updated", &view);
            emit(&app, "status-updated", &status);
        }
        Outcome::Start(start) => {
            finish_browser_cleanup_start(&app, Arc::clone(state.inner()), *start)
        }
    }
    ack()
}

#[tauri::command]
pub fn browser_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    start_browser_cleanup(app, Arc::clone(state.inner()), true);
    ack()
}

#[tauri::command]
pub fn browser_cancel_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if !guard.browser.confirming {
            return ack();
        }
        let plan = guard.browser_plan.clone();
        if let Some(plan) = plan {
            apply_browser_plan_ui(&mut guard.browser, &plan);
        } else {
            let installs = guard.browser_installs.clone();
            let measured = guard.browser_measured.clone();
            let selected = guard.browser_selected.clone();
            reset_browser_to_idle(&mut guard.browser);
            apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);
        }
        let message = guard.tr("Browser deletion cancelled. Nothing was removed.");
        guard.bump_status(message, false);
        bump_browser_revision(&mut guard);
        (guard.localized_browsers(), guard.status.clone())
    };
    emit(&app, "browsers-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn browser_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.browser_executing {
            return ack();
        }
        guard.browser_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.browser;
            view.status = "CANCELLING".into();
            view.headline = "Stopping browser cleanup…".into();
            view.detail =
                "Finishing the current file. Cache files already removed stay removed.".into();
        }
        bump_browser_revision(&mut guard);
        guard.localized_browsers()
    };
    emit(&app, "browsers-updated", &view);
    ack()
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

fn spawn_browser_measure(
    app: AppHandle,
    state: SharedState,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let roots: Vec<_> = categories
                .iter()
                .flat_map(|category| category.roots.iter().cloned())
                .collect();
            let policy = policy.with_extra_approved(roots);
            let report = scanner::scan(&categories, &policy, &cancel, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_browser_measure_progress(&mut guard.browser, progress);
                    bump_browser_revision(&mut guard);
                    guard.localized_browsers()
                };
                emit(&app, "browsers-updated", &view);
            });

            let history_file = lock_state(&state).paths.history_file.clone();
            let detail = if report.cancelled {
                "Cancelled by the user; partial browser cache measurements kept".to_string()
            } else {
                format!(
                    "Measured {} browser cache {}",
                    report.scanned_category_count(),
                    if report.scanned_category_count() == 1 {
                        "profile"
                    } else {
                        "profiles"
                    }
                )
            };
            let mut record = OperationRecord::new(
                OperationKind::Scan,
                "Browser cache scan",
                detail,
                report.total_files(),
                report.total_bytes(),
                !report.cancelled,
            );
            record.cancelled = report.cancelled;
            if let Err(error) = HistoryStore::new(history_file).append(&record) {
                warn!(%error, "could not append the browser cache scan journal entry");
            }

            let (view, status, dashboard) = {
                let mut guard = lock_state(&state);
                guard.browser_measuring = false;
                guard.browser_cancel.store(false, Ordering::SeqCst);
                guard.browser_measured = Some(report.clone());
                guard.browser.measuring = false;
                guard.browser.measured = true;
                let installs = guard.browser_installs.clone();
                let measured = guard.browser_measured.clone();
                let selected = guard.browser_selected.clone();
                apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);
                guard.browser.progress = 1.0;
                guard.browser.current_path.clear();

                if report.cancelled {
                    guard.browser.measuring_cancelled = true;
                    guard.browser.status = "MEASUREMENT CANCELLED".into();
                    guard.browser.headline = "Partial cache sizes kept".into();
                    guard.browser.detail = format!(
                        "Stopped after measuring {} cache files ({}). Nothing was deleted.",
                        format::count(report.total_files()),
                        format::bytes(report.total_bytes())
                    );
                    let message = guard.tr(&format!(
                        "Browser cache measurement cancelled. Kept {} files already measured.",
                        format::count(report.total_files())
                    ));
                    guard.bump_status(message, false);
                } else {
                    guard.browser.status = "CACHES MEASURED".into();
                    guard.browser.headline = "Cache sizes measured".into();
                    guard.browser.detail = format!(
                        "{} across {} cache files in {} profiles. Select the folders you want to review, then build a preview.",
                        format::bytes(report.total_bytes()),
                        format::count(report.total_files()),
                        report.scanned_category_count()
                    );
                    let message = guard.tr(&format!(
                        "Measured {} of browser cache. Nothing was deleted.",
                        format::bytes(report.total_bytes())
                    ));
                    guard.bump_status(message, false);
                }
                guard.rebuild_dashboard();
                bump_browser_revision(&mut guard);
                (
                    guard.localized_browsers(),
                    guard.status.clone(),
                    guard.dashboard.clone(),
                )
            };
            emit(&app, "browsers-updated", &view);
            emit(&app, "status-updated", &status);
            emit(&app, "dashboard-updated", &dashboard);

            info!(
                files = report.total_files(),
                bytes = report.total_bytes(),
                cancelled = report.cancelled,
                "browser cache measurement finished"
            );
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.browser_measuring = false;
                guard.browser_cancel.store(false, Ordering::SeqCst);
                guard.browser.measuring = false;
                let message =
                    guard.tr("Browser cache measurement stopped unexpectedly. Try again.");
                guard.bump_status(message, true);
                bump_browser_revision(&mut guard);
                (guard.localized_browsers(), guard.status.clone())
            };
            emit(&app, "browsers-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

fn spawn_browser_plan(
    app: AppHandle,
    state: SharedState,
    installs: Vec<BrowserInstall>,
    selected: HashSet<String>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Running browsers can lock cache files and would receive writes while
            // their cache is deleted. Refuse before touching anything.
            let running = browsers::running_processes();
            let blocked = selected_running_browsers(&installs, &selected, &running);
            if !blocked.is_empty() {
                finish_browser_plan_blocked(&app, &state, &blocked);
                return;
            }

            let roots: Vec<_> = categories
                .iter()
                .flat_map(|category| category.roots.iter().cloned())
                .collect();
            let policy = policy.with_extra_approved(roots);
            let plan = cleaner::plan(&categories, &policy, &cancel, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_browser_plan_progress(&mut guard.browser, progress);
                    bump_browser_revision(&mut guard);
                    guard.localized_browsers()
                };
                emit(&app, "browsers-updated", &view);
            });

            finish_browser_plan(&app, &state, plan);
        }));
        if outcome.is_err() {
            let (view, status) = {
                let mut guard = lock_state(&state);
                guard.browser_busy = false;
                guard.browser_executing = false;
                guard.browser_plan = None;
                guard.browser_cancel.store(false, Ordering::SeqCst);
                guard.browser.planning = false;
                guard.browser.executing = false;
                guard.browser.has_plan = false;
                guard.browser.can_remove = false;
                let message = guard.tr("Browser preview stopped unexpectedly. Build it again.");
                guard.bump_status(message, true);
                bump_browser_revision(&mut guard);
                (guard.localized_browsers(), guard.status.clone())
            };
            emit(&app, "browsers-updated", &view);
            emit(&app, "status-updated", &status);
        }
    });
}

fn finish_browser_plan_blocked(app: &AppHandle, state: &SharedState, blocked: &[&'static str]) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.browser_busy = false;
        guard.browser_executing = false;
        guard.browser_plan = None;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        for install in &mut guard.browser_installs {
            if blocked.contains(&install.browser.short_name()) {
                install.running = true;
            }
        }
        let installs = guard.browser_installs.clone();
        let measured = guard.browser_measured.clone();
        let selected = guard.browser_selected.clone();

        {
            let view = &mut guard.browser;
            view.planning = false;
            view.executing = false;
            view.has_plan = false;
            view.can_remove = false;
            view.status = "BROWSER RUNNING".into();
            view.headline = "Close the browser first".into();
            view.detail = format!(
                "{} is running. Cache files are locked and must not be changed while the browser is open. Close it, refresh detection, then build the preview again.",
                blocked.join(" and ")
            );
        }
        apply_browser_overview(&mut guard.browser, &installs, measured.as_ref(), &selected);
        let message = guard.tr(&format!(
            "{} is running. Nothing was previewed or removed.",
            blocked.join(" and ")
        ));
        guard.bump_status(message, true);
        bump_browser_revision(&mut guard);
        (guard.localized_browsers(), guard.status.clone())
    };
    emit(app, "browsers-updated", &view);
    emit(app, "status-updated", &status);
}

fn finish_browser_plan(app: &AppHandle, state: &SharedState, plan: CleanupPlan) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.browser_busy = false;
        guard.browser_executing = false;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        guard.browser_plan = None;

        if plan.cancelled {
            {
                let view = &mut guard.browser;
                view.planning = false;
                view.executing = false;
                view.has_plan = false;
                view.can_remove = false;
                view.status = "PREVIEW CANCELLED".into();
                view.headline = "Browser preview stopped".into();
                view.detail = "You cancelled the preview. No cache files were removed; every measurement kept is real.".into();
                view.total = format::bytes(plan.total_bytes);
                view.files = format::count(plan.total_files);
                view.total_label = "Measured before cancel".into();
                view.files_label = "Files found".into();
                view.duration = format_duration(plan.duration_ms);
                view.current_path.clear();
                view.category_progress = format!(
                    "{} of {} profiles checked",
                    plan.categories.len(),
                    plan.categories_planned
                );
                view.summary = build_plan_summary(&plan.categories);
                let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
                view.sample_caption = plan_sample_caption(plan.total_files, samples.len());
                view.samples = samples;
                view.skipped_text = plan_skip_text(&plan);
            }
            let message = guard.tr("Browser preview cancelled. Nothing was removed.");
            guard.bump_status(message, false);
            bump_browser_revision(&mut guard);
            (guard.localized_browsers(), guard.status.clone())
        } else {
            apply_browser_plan_ui(&mut guard.browser, &plan);
            let message = guard.tr(&preview_status_message(&plan));
            guard.bump_status(message, false);
            let files = plan.total_files;
            let bytes = plan.total_bytes;
            let skipped = plan.skipped_total();
            let duration_ms = plan.duration_ms;
            guard.browser_plan = Some(plan);
            bump_browser_revision(&mut guard);
            info!(
                files,
                bytes, skipped, duration_ms, "browser cache preview built"
            );
            (guard.localized_browsers(), guard.status.clone())
        }
    };
    emit(app, "browsers-updated", &view);
    emit(app, "status-updated", &status);
}

struct BrowserCleanupStart {
    view: BrowserView,
    status: crate::dto::StatusView,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    installs: Vec<BrowserInstall>,
    selected: HashSet<String>,
    dry_run: bool,
}

/// Validate the browser cleanup request, consume the preview, and mark the
/// domain executing under one state lock.
fn begin_browser_cleanup_locked(
    guard: &mut AppState,
    require_confirming: bool,
) -> Result<BrowserCleanupStart, &'static str> {
    if guard.browser_busy
        || guard.browser_detecting
        || guard.browser_measuring
        || guard.scan_running
        || guard.cleanup_busy
    {
        return Err("Wait for the current operation to finish.");
    }
    if require_confirming && !guard.browser.confirming {
        return Err("Review the confirmation before starting cleanup.");
    }
    if !require_confirming && guard.browser.confirming {
        return Err("Wait for the current operation to finish.");
    }
    let Some(plan_ref) = guard.browser_plan.as_ref() else {
        return Err("Build a browser cache preview first.");
    };
    if plan_ref.total_files == 0 {
        return Err("No eligible cache files were found in the preview.");
    }
    let plan = guard
        .browser_plan
        .take()
        .expect("plan checked immediately above");
    let categories = browser_categories(&guard.browser_installs, Some(&guard.browser_selected));
    let policy = guard.policy.clone().with_extra_approved(
        categories
            .iter()
            .flat_map(|category| category.roots.clone()),
    );
    guard.browser_busy = true;
    guard.browser_executing = true;
    guard.browser_cancel.store(false, Ordering::SeqCst);
    let dry_run = guard.settings.behavior.dry_run_by_default;
    {
        let view = &mut guard.browser;
        view.planning = false;
        view.executing = true;
        view.has_plan = false;
        view.confirming = false;
        view.has_report = false;
        view.last_cancelled = false;
        view.dry_run = dry_run;
        view.can_remove = false;
        view.progress = 0.0;
        view.total = format::bytes(0);
        view.files = "0".into();
        view.total_label = if dry_run {
            "Would reclaim".into()
        } else {
            "Removed so far".into()
        };
        view.files_label = if dry_run {
            "Would remove so far".into()
        } else {
            "Removed so far".into()
        };
        view.duration = "—".into();
        view.current_path.clear();
        view.category_progress = format!(
            "0 of {} candidates processed",
            format::count(plan.total_files)
        );
        view.summary = build_plan_summary(&plan.categories);
        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
        view.sample_caption = plan_sample_caption(plan.total_files, samples.len());
        view.samples = samples;
        view.skipped_text = plan_skip_text(&plan);
        view.status = if dry_run { "DRY RUN" } else { "REMOVING" }.into();
        view.headline = if dry_run {
            "Validating cache without deleting".into()
        } else {
            "Removing reviewed cache files".into()
        };
        view.detail = if dry_run {
            "Every cache file is rechecked through an open handle. This is a dry run: nothing will be deleted.".into()
        } else {
            "Every cache file is rechecked through an open handle immediately before permanent deletion. Locked or changed files are skipped.".into()
        };
    }
    let message = guard.tr(if dry_run {
        "Browser cache dry run started. Files are validated but not deleted."
    } else {
        "Browser cache cleanup started. Cookies and sign-in data are not included."
    });
    guard.bump_status(message, false);
    bump_browser_revision(guard);
    Ok(BrowserCleanupStart {
        view: guard.localized_browsers(),
        status: guard.status.clone(),
        plan,
        policy,
        cancel: Arc::clone(&guard.browser_cancel),
        installs: guard.browser_installs.clone(),
        selected: guard.browser_selected.clone(),
        dry_run,
    })
}

fn finish_browser_cleanup_start(app: &AppHandle, state: SharedState, start: BrowserCleanupStart) {
    emit(app, "browsers-updated", &start.view);
    emit(app, "status-updated", &start.status);
    spawn_browser_cleanup(
        app.clone(),
        state,
        start.plan,
        start.policy,
        start.cancel,
        start.installs,
        start.selected,
        CleanupOptions {
            dry_run: start.dry_run,
        },
    );
}

fn start_browser_cleanup(app: AppHandle, state: SharedState, require_confirming: bool) {
    let prepared = {
        let mut guard = lock_state(&state);
        match begin_browser_cleanup_locked(&mut guard, require_confirming) {
            Ok(start) => start,
            Err(message) => {
                report_error(&app, &mut guard, message);
                return;
            }
        }
    };
    finish_browser_cleanup_start(&app, Arc::clone(&state), prepared);
}

#[allow(clippy::too_many_arguments)]
fn spawn_browser_cleanup(
    app: AppHandle,
    state: SharedState,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    installs: Vec<BrowserInstall>,
    selected: HashSet<String>,
    options: CleanupOptions,
) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let running = browsers::running_processes();
            let blocked = selected_running_browsers(&installs, &selected, &running);
            if !blocked.is_empty() {
                finish_browser_cleanup_blocked(&app, &state, plan, &blocked);
                return;
            }

            let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
                let view = {
                    let mut guard = lock_state(&state);
                    apply_browser_cleanup_progress(&mut guard.browser, progress);
                    bump_browser_revision(&mut guard);
                    guard.localized_browsers()
                };
                emit(&app, "browsers-updated", &view);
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
                warn!(%error, "could not persist the last browser cleanup");
            }

            let detail = if report.dry_run {
                format!(
                    "Dry run: validated {} browser cache files ({}); nothing was deleted",
                    format::count(report.files),
                    format::bytes(report.bytes)
                )
            } else if report.cancelled {
                format!(
                    "Cancelled by the user after removing {} browser cache files ({})",
                    format::count(report.files),
                    format::bytes(report.bytes)
                )
            } else {
                format!(
                    "Permanently removed browser cache from {}; {} skipped",
                    profile_count_text(report.categories.len()),
                    format::count(report.skipped_total())
                )
            };
            let record = cleanup_journal_record(
                if report.dry_run {
                    "Browser cache dry run"
                } else {
                    "Browser cache cleanup"
                },
                detail,
                &report,
            );
            if let Err(error) = HistoryStore::new(history_file).append(&record) {
                warn!(%error, "could not append the browser cleanup journal entry");
            }

            finish_browser_cleanup(&app, &state, report);
        }));
        if outcome.is_err() {
            let (view, status, dashboard) = {
                let mut guard = lock_state(&state);
                guard.browser_busy = false;
                guard.browser_executing = false;
                guard.browser_cancel.store(false, Ordering::SeqCst);
                guard.browser.planning = false;
                guard.browser.executing = false;
                guard.browser.can_remove = false;
                let message = guard.tr(
                    "Browser cache cleanup stopped unexpectedly. Review what is already removed.",
                );
                guard.bump_status(message, true);
                guard.rebuild_dashboard();
                bump_browser_revision(&mut guard);
                (
                    guard.localized_browsers(),
                    guard.status.clone(),
                    guard.dashboard.clone(),
                )
            };
            emit(&app, "browsers-updated", &view);
            emit(&app, "status-updated", &status);
            emit(&app, "dashboard-updated", &dashboard);
        }
    });
}

fn finish_browser_cleanup_blocked(
    app: &AppHandle,
    state: &SharedState,
    plan: CleanupPlan,
    blocked: &[&'static str],
) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.browser_busy = false;
        guard.browser_executing = false;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        guard.browser_plan = Some(plan.clone());
        for install in &mut guard.browser_installs {
            if blocked.contains(&install.browser.short_name()) {
                install.running = true;
            }
        }
        let installs = guard.browser_installs.clone();
        let measured = guard.browser_measured.clone();
        let selected = guard.browser_selected.clone();

        apply_browser_plan_ui(&mut guard.browser, &plan);
        apply_browser_rows(&mut guard.browser, &installs, measured.as_ref(), &selected);
        guard.browser.status = "BROWSER RUNNING".into();
        guard.browser.headline = "Close the browser first".into();
        guard.browser.detail = format!(
            "{} is running. Cache files must not be changed while the browser is open. Close it, refresh detection, then build the preview again.",
            blocked.join(" and ")
        );
        let message = guard.tr(&format!(
            "{} is running. Nothing was removed; the preview is still available.",
            blocked.join(" and ")
        ));
        guard.bump_status(message, true);
        bump_browser_revision(&mut guard);
        (guard.localized_browsers(), guard.status.clone())
    };
    emit(app, "browsers-updated", &view);
    emit(app, "status-updated", &status);
}

fn finish_browser_cleanup(app: &AppHandle, state: &SharedState, report: CleanupReport) {
    let files = format::count(report.files);
    let bytes = format::bytes(report.bytes);
    let skipped = report.skipped_total();

    let (view, status, dashboard) = {
        let mut guard = lock_state(state);
        guard.browser_busy = false;
        guard.browser_executing = false;
        guard.browser_cancel.store(false, Ordering::SeqCst);
        guard.browser_plan = None;
        // Cache sizes measured before a real removal are stale. Never show a
        // size that no longer reflects the disk.
        if !report.dry_run && report.files > 0 {
            guard.browser_measured = None;
        }
        let installs = guard.browser_installs.clone();
        let measured = guard.browser_measured.clone();
        let selected = guard.browser_selected.clone();

        {
            let view = &mut guard.browser;
            view.planning = false;
            view.executing = false;
            view.has_plan = false;
            view.confirming = false;
            view.has_report = true;
            view.last_cancelled = report.cancelled;
            view.dry_run = report.dry_run;
            view.can_remove = false;
            view.progress = if report.cancelled && report.planned_files > 0 {
                report.processed_files as f32 / report.planned_files as f32
            } else {
                1.0
            };
            view.total = bytes.clone();
            view.files = files.clone();
            view.total_label = if report.dry_run {
                "Would reclaim".into()
            } else {
                "Actually removed".into()
            };
            view.files_label = if report.dry_run {
                "Would remove".into()
            } else {
                "Removed".into()
            };
            view.duration = format_duration(report.duration_ms);
            view.current_path.clear();
            view.category_progress = format!(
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
            view.sample_caption = if samples.is_empty() {
                String::new()
            } else {
                format!(
                    "Skipped items (showing {} of {}):",
                    samples.len(),
                    format::count(skipped)
                )
            };
            view.samples = samples;
            view.skipped_text = skip_text("Cleanup", &report.skipped);

            if report.cancelled {
                view.status = "CLEANUP CANCELLED".into();
                view.headline = "Browser cleanup stopped".into();
                view.detail = if report.dry_run {
                    format!(
                        "Stopped after validating {} of {} cache files. This was a dry run; nothing was deleted.",
                        format::count(report.processed_files),
                        format::count(report.planned_files)
                    )
                } else if report.files > 0 {
                    format!(
                        "Stopped after permanently removing {files} cache files ({bytes}). {} of {} planned files were processed; the rest were not touched.",
                        format::count(report.processed_files),
                        format::count(report.planned_files)
                    )
                } else {
                    "Stopped before any cache file was removed. Nothing changed.".to_string()
                };
            } else if report.dry_run {
                view.status = "DRY RUN COMPLETE".into();
                view.headline = "No cache files were deleted".into();
                view.detail = format!(
                    "Validated {files} cache files ({bytes}) that would be removed from {}. This was preview mode; every file is untouched.",
                    profile_count_text(report.categories.len())
                );
            } else if report.files == 0 {
                view.status = "CLEANUP COMPLETE".into();
                view.headline = "No cache files were removed".into();
                view.detail =
                    "Every planned cache file was skipped by the final safety checks. Nothing changed."
                        .into();
            } else {
                view.status = "CLEANUP COMPLETE".into();
                view.headline = "Browser cache removed".into();
                view.detail = format!(
                    "Permanently removed {files} cache files ({bytes}) from {}. Cookies, history, passwords, bookmarks, and sign-in data were not touched.",
                    profile_count_text(report.categories.len())
                );
            }
        }

        let raw_status = if report.cancelled {
            if report.dry_run {
                format!(
                    "Browser dry run cancelled after validating {files} files. Nothing was deleted."
                )
            } else {
                format!("Browser cleanup cancelled after removing {files} files ({bytes}).")
            }
        } else if report.dry_run {
            format!(
                "Browser dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
            )
        } else if report.files == 0 {
            "Browser cleanup finished. No files were removed.".to_string()
        } else if skipped > 0 {
            format!("Browser cleanup complete: removed {files} files ({bytes}); {skipped} skipped.")
        } else {
            format!("Browser cleanup complete: removed {files} files ({bytes}).")
        };
        let message = guard.tr(&raw_status);
        guard.bump_status(message, false);

        apply_browser_rows(&mut guard.browser, &installs, measured.as_ref(), &selected);
        if !report.dry_run && report.files > 0 {
            guard.browser.measured = false;
        }
        guard.rebuild_dashboard();
        bump_browser_revision(&mut guard);
        (
            guard.localized_browsers(),
            guard.status.clone(),
            guard.dashboard.clone(),
        )
    };
    emit(app, "browsers-updated", &view);
    emit(app, "status-updated", &status);
    emit(app, "dashboard-updated", &dashboard);

    info!(
        files = report.files,
        bytes = report.bytes,
        skipped,
        dry_run = report.dry_run,
        cancelled = report.cancelled,
        duration_ms = report.duration_ms,
        "browser cleanup finished"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::browsers::{BrowserKind, BrowserProfile};

    fn install(browser: BrowserKind, running: bool, profile_ids: &[&str]) -> BrowserInstall {
        BrowserInstall {
            browser,
            installed: true,
            running,
            profiles: profile_ids
                .iter()
                .map(|id| BrowserProfile {
                    id: (*id).to_string(),
                    browser,
                    name: (*id).to_string(),
                    directory: (*id).to_string(),
                    cache_roots: vec![std::path::PathBuf::from(format!(
                        "C:/fixture/{}/Cache",
                        id.replace(':', "-")
                    ))],
                })
                .collect(),
        }
    }

    #[test]
    fn browser_categories_only_include_selected_profiles() {
        let installs = vec![
            install(
                BrowserKind::Chrome,
                false,
                &["chrome:Default", "chrome:Work"],
            ),
            install(BrowserKind::Edge, false, &["edge:Default"]),
        ];
        let all = browser_categories(&installs, None);
        assert_eq!(all.len(), 3);
        let mut selected = HashSet::new();
        selected.insert("chrome:Default".to_string());
        let only_selected = browser_categories(&installs, Some(&selected));
        assert_eq!(only_selected.len(), 1);
        assert_eq!(only_selected[0].id, "chrome:Default");
    }

    #[test]
    fn browser_rows_describe_real_detection_state() {
        let missing = BrowserInstall {
            browser: BrowserKind::Firefox,
            installed: false,
            running: false,
            profiles: Vec::new(),
        };
        let row = browser_row(&missing);
        assert!(!row.installed);
        assert_eq!(row.status, "NOT FOUND");
        assert_eq!(row.profiles, "No cache profiles");

        let running = install(BrowserKind::Chrome, true, &["chrome:Default"]);
        let row = browser_row(&running);
        assert!(row.running);
        assert_eq!(row.status, "RUNNING");
        assert_eq!(row.profiles, "1 profile");

        let ready = install(BrowserKind::Edge, false, &["edge:Default", "edge:Work"]);
        let row = browser_row(&ready);
        assert_eq!(row.status, "READY");
        assert_eq!(row.profiles, "2 profiles");
        assert!(row.detail.contains("2 profiles"));
    }

    #[test]
    fn browser_selection_text_reports_real_counts() {
        assert_eq!(
            browser_selection_text(0, 0),
            "No browser cache profiles detected"
        );
        assert_eq!(browser_selection_text(0, 3), "No cache folders selected");
        assert_eq!(
            browser_selection_text(2, 5),
            "2 of 5 detected profiles selected · cache only"
        );
        assert_eq!(profile_count_text(1), "1 profile");
        assert_eq!(profile_count_text(3), "3 profiles");
        assert_eq!(browser_count_text(1), "1 browser");
        assert_eq!(browser_count_text(2), "2 browsers");
    }

    #[test]
    fn reset_and_overview_start_idle_with_measured_placeholders() {
        let settings = Settings::default();
        let installs = vec![install(
            BrowserKind::Chrome,
            false,
            &["chrome:Default", "chrome:Work"],
        )];
        let mut selected = HashSet::new();
        selected.insert("chrome:Default".to_string());
        let view = initial_view(&settings, &installs, None, &selected);
        assert_eq!(view.status, "READY");
        assert_eq!(view.total, "—");
        assert_eq!(view.files, "—");
        assert_eq!(view.selected_count, 1);
        assert_eq!(view.profiles.len(), 2);
        assert!(view.profiles[0].selected);
        assert_eq!(view.profiles[0].size, "Not measured");
        assert_eq!(view.profiles[0].files, "Measure to see size");
        assert!(view.selection.contains("1 of 2 detected profiles selected"));
    }

    #[test]
    fn localized_view_translates_fields_and_settings() {
        let root = std::env::temp_dir().join(format!(
            "clearwin-tauri-browsers-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data/logs")).unwrap();
        std::fs::create_dir_all(root.join("data/reports")).unwrap();
        let paths = clearwin_core::AppPaths {
            config_file: root.join("clearwin.toml"),
            log_dir: root.join("data/logs"),
            reports_dir: root.join("data/reports"),
            history_file: root.join("data/history.jsonl"),
            data_dir: root.join("data"),
            portable: true,
        };
        let mut settings = Settings::default();
        settings.appearance.language = clearwin_core::config::Language::Russian;
        settings.behavior.confirm_before_delete = false;
        let mut state = AppState::new(paths, settings, None, None, None);
        state.browser.status = "BROWSERS FOUND".into();
        state.browser.headline = "Choose cache folders to review".into();
        state.browser.detail = "1 profile with cache folders across 1 browser.".into();
        let localized = state.localized_browsers();
        assert_eq!(
            localized.status,
            clearwin_i18n::translate("ru", "BROWSERS FOUND")
        );
        assert_ne!(localized.headline, state.browser.headline);
        assert!(!localized.confirm_before_delete);
        let _ = std::fs::remove_dir_all(&root);
    }
}
