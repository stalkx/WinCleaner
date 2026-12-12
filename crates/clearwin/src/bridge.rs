use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use clearwin_core::AppPaths;
use clearwin_core::apps::{
    self, AppFilter, AppInstall, AppSort, Application, LeftoverReport, RgbaIcon, load_icon,
    uninstall_launch,
};
use clearwin_core::browsers::{self, BrowserInstall};
use clearwin_core::cleaner::{
    self, CleanupCategoryResult, CleanupOptions, CleanupPlan, CleanupProgress, CleanupReport,
    CleanupStore, PlanProgress, PlannedCategory, SAMPLE_PATH_LIMIT, SkipCount,
};
use clearwin_core::config::{Language, LogLevel, Settings, Theme};
use clearwin_core::disk::{self, AnalyzeProgress, AnalyzeReport};
use clearwin_core::format;
use clearwin_core::history::{HistoryStore, OperationKind, OperationRecord};
use clearwin_core::report::{
    self, MAX_REPORT_RECORDS, REPORT_PREFIX, ReportFile, ReportFormat, ReportInput, ReportStore,
    ReportSummary, coverage_text,
};
use clearwin_core::safety::SafetyPolicy;
use clearwin_core::scanner::{
    self, CategoryResult, CategorySafety, CleanupCategory, ScanProgress, ScanReport, ScanStore,
};
use clearwin_core::startup::{self, StartupEntry, StartupReport};
use clearwin_core::system::SystemSnapshot;
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use tracing::{error, info, warn};

use crate::{
    ActivityRow, AnalyzerFileRow, AnalyzerFolderRow, AnalyzerShortcutRow, AppLeftoverRow, AppRow,
    AppWindow, ApplicationDetail, ApplicationRow, BrowserProfileRow, BrowserRow,
    CleanupCategoryRow, CleanupSummaryRow, DiskRow, ReportRow, ScanCategoryRow, StartupRow, Tr,
};

struct AppState {
    paths: AppPaths,
    settings: Settings,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    scan_running: bool,
    last_scan: Option<ScanReport>,
    cleanup_selected: HashSet<String>,
    cleanup_plan: Option<CleanupPlan>,
    cleanup_busy: bool,
    cleanup_running: bool,
    cleanup_cancel: Arc<AtomicBool>,
    browser_installs: Vec<BrowserInstall>,
    browser_selected: HashSet<String>,
    browser_selection_touched: bool,
    browser_plan: Option<CleanupPlan>,
    browser_busy: bool,
    browser_executing: bool,
    browser_detecting: bool,
    browser_measuring: bool,
    browser_detected: bool,
    browser_measured: Option<ScanReport>,
    browser_cancel: Arc<AtomicBool>,
    app_installs: Vec<AppInstall>,
    app_selected: HashSet<String>,
    app_selection_touched: bool,
    app_plan: Option<CleanupPlan>,
    app_busy: bool,
    app_executing: bool,
    app_detecting: bool,
    app_measuring: bool,
    app_measured: Option<ScanReport>,
    app_cancel: Arc<AtomicBool>,
    app_catalog: Vec<Application>,
    app_icon_cache: HashMap<String, Option<RgbaIcon>>,
    app_catalog_ready: bool,
    app_catalog_detecting: bool,
    app_search: String,
    app_filter: AppFilter,
    app_sort: AppSort,
    app_detail_id: Option<String>,
    app_leftovers: Option<LeftoverReport>,
    app_leftovers_busy: bool,
    app_leftovers_cancel: Arc<AtomicBool>,
    app_uninstall_pending: Option<String>,
    app_uninstall_running: bool,
    analyzer_root: Option<PathBuf>,
    analyzer_report: Option<AnalyzeReport>,
    analyzer_running: bool,
    analyzer_cancel: Arc<AtomicBool>,
    startup_entries: Vec<StartupEntry>,
    startup_warnings: Vec<String>,
    startup_loading: bool,
    startup_busy: bool,
    startup_pending: Option<String>,
    report_format: ReportFormat,
    report_busy: bool,
}

fn lock_state(state: &Arc<Mutex<AppState>>) -> MutexGuard<'_, AppState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn build_ui(
    paths: AppPaths,
    settings: Settings,
    startup_warning: Option<String>,
) -> anyhow::Result<AppWindow> {
    let ui = AppWindow::new()?;

    // Translation is resolved at display time so every binding re-evaluates
    // when the language changes, including strings produced by Rust.
    {
        let tr = ui.global::<Tr>();
        tr.on_tr(|ru, text| {
            let lang = if ru { "ru" } else { "en" };
            crate::i18n::translate(lang, text.as_str())
        });
        tr.set_ru(settings.appearance.language == Language::Russian);
    }

    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    ui.set_build_profile(if cfg!(debug_assertions) {
        "Debug".into()
    } else {
        "Release".into()
    });
    ui.set_portable(paths.portable);
    ui.set_config_file(paths.config_file.display().to_string().into());
    ui.set_data_dir(paths.data_dir.display().to_string().into());
    ui.set_log_dir(paths.log_dir.display().to_string().into());

    apply_settings(&ui, &settings);
    apply_activity(&ui, &paths, 6);
    ui.set_refreshing(true);

    if let Some(warning) = startup_warning {
        ui.set_status_is_error(true);
        ui.set_status_message(warning.into());
    }

    // Show the last persisted scan before anything new is requested. The file
    // is written only after a real measurement completes.
    let scan_store = ScanStore::new(paths.data_dir.join("last_scan.json"));
    let restored_scan = scan_store.load();
    if let Some(report) = &restored_scan {
        apply_scan_report(&ui, report, false);
    }

    let categories = CleanupCategory::windows_defaults();
    let cleanup_selected: HashSet<String> = categories
        .iter()
        .filter(|category| category.safety == CategorySafety::Safe)
        .map(|category| category.id.to_string())
        .collect();

    let state = Arc::new(Mutex::new(AppState {
        paths,
        settings,
        categories,
        policy: SafetyPolicy::windows_default(),
        cancel: Arc::new(AtomicBool::new(false)),
        scan_running: false,
        last_scan: restored_scan,
        cleanup_selected,
        cleanup_plan: None,
        cleanup_busy: false,
        cleanup_running: false,
        cleanup_cancel: Arc::new(AtomicBool::new(false)),
        browser_installs: Vec::new(),
        browser_selected: HashSet::new(),
        browser_selection_touched: false,
        browser_plan: None,
        browser_busy: false,
        browser_executing: false,
        browser_detecting: false,
        browser_measuring: false,
        browser_detected: false,
        browser_measured: None,
        browser_cancel: Arc::new(AtomicBool::new(false)),
        app_installs: Vec::new(),
        app_selected: HashSet::new(),
        app_selection_touched: false,
        app_plan: None,
        app_busy: false,
        app_executing: false,
        app_detecting: false,
        app_measuring: false,
        app_measured: None,
        app_cancel: Arc::new(AtomicBool::new(false)),
        app_catalog: Vec::new(),
        app_icon_cache: HashMap::new(),
        app_catalog_ready: false,
        app_catalog_detecting: false,
        app_search: String::new(),
        app_filter: AppFilter::All,
        app_sort: AppSort::Name,
        app_detail_id: None,
        app_leftovers: None,
        app_leftovers_busy: false,
        app_leftovers_cancel: Arc::new(AtomicBool::new(false)),
        app_uninstall_pending: None,
        app_uninstall_running: false,
        analyzer_root: None,
        analyzer_report: None,
        analyzer_running: false,
        analyzer_cancel: Arc::new(AtomicBool::new(false)),
        startup_entries: Vec::new(),
        startup_warnings: Vec::new(),
        startup_loading: false,
        startup_busy: false,
        startup_pending: None,
        report_format: ReportFormat::Markdown,
        report_busy: false,
    }));

    {
        let state = lock_state(&state);
        apply_cleanup_categories(
            &ui,
            &state.categories,
            state.last_scan.as_ref(),
            &state.cleanup_selected,
        );
        reset_browser_to_idle(&ui);
        apply_browser_overview(
            &ui,
            &state.browser_installs,
            state.browser_measured.as_ref(),
            &state.browser_selected,
        );
        reset_app_to_idle(&ui);
        apply_app_overview(
            &ui,
            &state.app_installs,
            state.app_measured.as_ref(),
            &state.app_selected,
        );
        reset_analyzer_to_idle(&ui);
        apply_analyzer_shortcuts(&ui);
        reset_startup_to_idle(&ui);
        apply_startup_overview(&ui, &state.startup_entries, &state.startup_warnings, false);
        apply_reports_overview(&ui, &state);
    }
    wire_callbacks(&ui, Arc::clone(&state));
    ui.set_catalog_detecting(true);
    ui.set_catalog_status("SCANNING".into());
    ui.set_catalog_detail(
        "Reading installed applications from Windows and loading icons. This is read-only.".into(),
    );

    // Show the window immediately; system enumeration and browser discovery
    // happen in the background.
    spawn_refresh(ui.as_weak());
    spawn_browser_detect(ui.as_weak(), Arc::clone(&state));
    spawn_app_detect(ui.as_weak(), Arc::clone(&state));
    spawn_startup_detect(ui.as_weak(), Arc::clone(&state));

    info!("ClearWin UI initialized");
    Ok(ui)
}

fn apply_settings(ui: &AppWindow, settings: &Settings) {
    ui.set_dark_theme(settings.appearance.theme.is_dark());
    ui.set_confirm_before_delete(settings.behavior.confirm_before_delete);
    ui.set_dry_run_default(settings.behavior.dry_run_by_default);
    ui.set_log_level(settings.diagnostics.log_level.as_str().into());
    ui.set_language(settings.appearance.language.locale().into());
}

fn apply_snapshot(ui: &AppWindow, snapshot: &SystemSnapshot) {
    ui.set_host_name(snapshot.host_name.clone().into());
    ui.set_os_name(snapshot.os_name.clone().into());
    ui.set_os_version(snapshot.os_version.clone().into());
    ui.set_cpu_name(snapshot.cpu_brand.clone().into());

    let cores = if snapshot.physical_cores > 0 {
        format!(
            "{} physical · {} logical",
            snapshot.physical_cores, snapshot.logical_cores
        )
    } else {
        format!("{} logical", snapshot.logical_cores)
    };
    ui.set_cores_text(cores.into());

    ui.set_memory_text(
        format!(
            "{} of {} used",
            format::bytes(snapshot.used_memory_bytes),
            format::bytes(snapshot.total_memory_bytes)
        )
        .into(),
    );
    ui.set_memory_percent(snapshot.memory_used_percent());
    ui.set_uptime_text(format::uptime(snapshot.uptime_seconds).into());

    let fixed_total = snapshot.total_fixed_bytes();
    let fixed_available = snapshot.available_fixed_bytes();
    ui.set_fixed_storage_text(
        format!(
            "{} free of {}",
            format::bytes(fixed_available),
            format::bytes(fixed_total)
        )
        .into(),
    );
    ui.set_fixed_storage_percent(format::percent(
        fixed_total.saturating_sub(fixed_available),
        fixed_total,
    ));

    let disks: Vec<DiskRow> = snapshot
        .volumes
        .iter()
        .map(|volume| DiskRow {
            name: volume.name.clone().into(),
            mount: volume.mount_point.clone().into(),
            file_system: volume.file_system.clone().into(),
            kind: volume.kind.clone().into(),
            total: volume.total_text().into(),
            free: volume.available_text().into(),
            used_percent: volume.used_percent(),
            removable: volume.is_removable,
        })
        .collect();
    ui.set_disks(ModelRc::new(VecModel::from(disks)));
}

fn apply_activity(ui: &AppWindow, paths: &AppPaths, limit: usize) {
    let store = HistoryStore::new(paths.history_file.clone());
    let now = Utc::now().timestamp();

    let rows: Vec<ActivityRow> = store
        .recent(limit)
        .into_iter()
        .map(|record| {
            let detail = if record.files > 0 || record.bytes > 0 {
                let status = if record.success {
                    "completed"
                } else if record.cancelled {
                    // A cancelled scan or cleanup kept whatever it completed.
                    "cancelled"
                } else {
                    "failed"
                };
                format!(
                    "{} files · {} · {}",
                    format::count(record.files),
                    format::bytes(record.bytes),
                    status
                )
            } else {
                record.detail
            };
            ActivityRow {
                title: record.title.into(),
                detail: detail.into(),
                when: format::relative_time(record.timestamp_unix, now).into(),
                success: record.success,
            }
        })
        .collect();

    ui.set_activity(ModelRc::new(VecModel::from(rows)));
}

fn spawn_refresh(weak: slint::Weak<AppWindow>) {
    if let Some(ui) = weak.upgrade() {
        ui.set_refreshing(true);
    }

    thread::spawn(move || {
        let snapshot = SystemSnapshot::capture();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                apply_snapshot(&ui, &snapshot);
                ui.set_refreshing(false);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver refreshed system data");
        }
    });
}

fn wire_callbacks(ui: &AppWindow, state: Arc<Mutex<AppState>>) {
    // Refresh real system data on a worker thread so the UI never blocks.
    {
        let weak = ui.as_weak();
        ui.on_refresh_requested(move || {
            spawn_refresh(weak.clone());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_theme_changed(move |dark| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = lock_state(&state);
            state.settings.appearance.theme = Theme::from_dark(dark);
            ui.set_dark_theme(dark);
            crate::platform::apply_window_theme(dark);
            persist(&ui, &state, "Theme saved.");
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_language_changed(move |code| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(language) = Language::parse(code.as_str()) else {
                report_error(&ui, &format!("Unknown language: {code}"));
                return;
            };
            let mut state = lock_state(&state);
            state.settings.appearance.language = language;
            ui.set_language(language.locale().into());
            ui.global::<Tr>().set_ru(language == Language::Russian);
            persist(&ui, &state, "Language saved.");
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_confirm_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = lock_state(&state);
            state.settings.behavior.confirm_before_delete = value;
            ui.set_confirm_before_delete(value);
            persist(&ui, &state, "Confirmation preference saved.");
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_dry_run_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = lock_state(&state);
            state.settings.behavior.dry_run_by_default = value;
            ui.set_dry_run_default(value);
            persist(&ui, &state, "Preview preference saved.");
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_log_level_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(level) = LogLevel::parse(value.as_str()) else {
                ui.set_status_is_error(true);
                ui.set_status_message(format!("Unknown log level: {value}").into());
                return;
            };

            let mut state = lock_state(&state);
            state.settings.diagnostics.log_level = level;
            ui.set_log_level(level.as_str().into());
            persist(&ui, &state, "Log level saved. Restart to apply.");
        });
    }

    {
        let weak = ui.as_weak();
        let config_file = lock_state(&state).paths.config_file.clone();
        ui.on_open_config_folder(move || {
            let Some(ui) = weak.upgrade() else { return };
            match config_file.parent() {
                Some(folder) => open_folder(&ui, folder),
                None => report_error(&ui, "Configuration folder is unavailable."),
            }
        });
    }

    {
        let weak = ui.as_weak();
        let data_dir = lock_state(&state).paths.data_dir.clone();
        ui.on_open_data_folder(move || {
            let Some(ui) = weak.upgrade() else { return };
            open_folder(&ui, &data_dir);
        });
    }

    {
        let weak = ui.as_weak();
        let log_dir = lock_state(&state).paths.log_dir.clone();
        ui.on_open_log_folder(move || {
            let Some(ui) = weak.upgrade() else { return };
            open_folder(&ui, &log_dir);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_reset_settings(move || {
            let Some(ui) = weak.upgrade() else { return };
            let defaults = Settings::default();
            {
                let mut state = lock_state(&state);
                state.settings = defaults.clone();
            }
            apply_settings(&ui, &defaults);
            crate::platform::apply_window_theme(defaults.appearance.theme.is_dark());
            persist(&ui, &lock_state(&state), "Settings reset to safe defaults.");
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_start_scan(move || {
            let Some(ui) = weak.upgrade() else { return };

            let prepared = {
                let mut state = lock_state(&state);
                if state.scan_running {
                    return;
                }
                if state.cleanup_busy {
                    drop(state);
                    report_error(
                        &ui,
                        "Finish or cancel the cleanup preview before starting a scan.",
                    );
                    return;
                }
                state.scan_running = true;
                state.cancel.store(false, Ordering::SeqCst);
                // A new scan invalidates any preview or completed cleanup
                // summary that belonged to the previous measurements.
                state.cleanup_plan = None;
                (
                    state.categories.clone(),
                    state.policy.clone(),
                    Arc::clone(&state.cancel),
                )
            };
            let (categories, policy, cancel) = prepared;
            let total_categories = categories.len();

            ui.set_scanning(true);
            ui.set_scan_has_result(false);
            ui.set_scan_last_cancelled(false);
            ui.set_scan_progress(0.0);
            ui.set_scan_status("SCANNING".into());
            ui.set_scan_headline("Measuring approved locations".into());
            ui.set_scan_detail(
                "Only approved temporary folders and caches are read. You can cancel at any time."
                    .into(),
            );
            ui.set_scan_current_category(String::new().into());
            ui.set_scan_current_path(String::new().into());
            ui.set_scan_category_progress(
                format!("0 of {total_categories} categories finished").into(),
            );
            ui.set_scan_total(format::bytes(0).into());
            ui.set_scan_files("0".into());
            ui.set_scan_duration("—".into());
            ui.set_scan_categories(ModelRc::new(VecModel::from(Vec::new())));
            reset_cleanup_to_idle(&ui);

            spawn_scan(ui.as_weak(), Arc::clone(&state), categories, policy, cancel);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cancel_scan(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.scan_running {
                    return;
                }
                state.cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_scan_status("CANCELLING".into());
                ui.set_scan_headline("Stopping the scan…".into());
                ui.set_scan_detail(
                    "Finishing the current file, then keeping every measurement taken so far."
                        .into(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_toggle(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            let (categories, scan, selected) = {
                let mut state = lock_state(&state);
                if state.cleanup_busy {
                    drop(state);
                    report_error(&ui, "Wait for the current preview or cleanup to finish.");
                    return;
                }
                if !state.categories.iter().any(|category| category.id == id) {
                    return;
                }
                if !state.cleanup_selected.insert(id.clone()) {
                    state.cleanup_selected.remove(&id);
                }
                // A preview is only valid for the selection that produced it.
                state.cleanup_plan = None;
                (
                    state.categories.clone(),
                    state.last_scan.clone(),
                    state.cleanup_selected.clone(),
                )
            };

            apply_cleanup_categories(&ui, &categories, scan.as_ref(), &selected);
            reset_cleanup_to_idle(&ui);
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Category selection changed. Build a new preview before removing anything.".into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let mut state = lock_state(&state);
                if state.cleanup_busy {
                    if state.cleanup_running {
                        drop(state);
                        report_error(&ui, "A cleanup is already running.");
                    }
                    return;
                }
                if state.scan_running {
                    drop(state);
                    report_error(&ui, "Wait for the scan to finish before building a preview.");
                    return;
                }
                let selected: Vec<CleanupCategory> = state
                    .categories
                    .iter()
                    .filter(|category| state.cleanup_selected.contains(&category.id))
                    .cloned()
                    .collect();
                if selected.is_empty() {
                    drop(state);
                    report_error(&ui, "Select at least one cleanup category first.");
                    return;
                }
                state.cleanup_busy = true;
                state.cleanup_running = false;
                state.cleanup_plan = None;
                state.cleanup_cancel.store(false, Ordering::SeqCst);
                (
                    selected,
                    state.policy.clone(),
                    Arc::clone(&state.cleanup_cancel),
                )
            };
            let (selected, policy, cancel) = prepared;

            ui.set_cleanup_planning(true);
            ui.set_cleanup_running(false);
            ui.set_cleanup_has_plan(false);
            ui.set_cleanup_confirming(false);
            ui.set_cleanup_has_report(false);
            ui.set_cleanup_last_cancelled(false);
            ui.set_cleanup_dry_run(false);
            ui.set_cleanup_can_remove(false);
            ui.set_cleanup_progress(0.0);
            ui.set_cleanup_status("BUILDING PREVIEW".into());
            ui.set_cleanup_headline("Checking every selected file".into());
            ui.set_cleanup_detail(
                "Each candidate is validated with delete access. Nothing is removed during a preview."
                    .into(),
            );
            ui.set_cleanup_total("0 B".into());
            ui.set_cleanup_files("0".into());
            ui.set_cleanup_total_label("Validated so far".into());
            ui.set_cleanup_files_label("Files so far".into());
            ui.set_cleanup_duration("—".into());
            ui.set_cleanup_current_path(String::new().into());
            ui.set_cleanup_category_progress(String::new().into());
            ui.set_cleanup_summary(ModelRc::new(VecModel::from(Vec::new())));
            ui.set_cleanup_samples(samples_model(Vec::new()));
            ui.set_cleanup_sample_caption(String::new().into());
            ui.set_cleanup_skipped_text(String::new().into());

            ui.set_status_is_error(false);
            ui.set_status_message(
                "Building a cleanup preview. No files are being deleted.".into(),
            );
            spawn_plan(
                ui.as_weak(),
                Arc::clone(&state),
                selected,
                policy,
                cancel,
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_cancel_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let planning = {
                let state = lock_state(&state);
                if state.cleanup_busy && state.cleanup_running {
                    return;
                }
                if state.cleanup_busy {
                    state.cleanup_cancel.store(true, Ordering::SeqCst);
                    true
                } else {
                    false
                }
            };

            if planning {
                ui.set_cleanup_status("CANCELLING PREVIEW".into());
                ui.set_cleanup_headline("Stopping the preview…".into());
                ui.set_cleanup_detail(
                    "Finishing the current file. Nothing has been removed.".into(),
                );
                return;
            }

            {
                let mut state = lock_state(&state);
                state.cleanup_plan = None;
            }
            let (categories, scan, selected) = {
                let state = lock_state(&state);
                (
                    state.categories.clone(),
                    state.last_scan.clone(),
                    state.cleanup_selected.clone(),
                )
            };
            apply_cleanup_categories(&ui, &categories, scan.as_ref(), &selected);
            reset_cleanup_to_idle(&ui);
            ui.set_status_is_error(false);
            ui.set_status_message("Preview discarded. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_request_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let state = lock_state(&state);
                if state.cleanup_busy || state.scan_running {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let Some(plan) = state.cleanup_plan.as_ref() else {
                    drop(state);
                    report_error(&ui, "Build a cleanup preview first.");
                    return;
                };
                if plan.total_files == 0 {
                    drop(state);
                    report_error(&ui, "No eligible files were found in the preview.");
                    return;
                }
                (
                    plan.total_files,
                    plan.total_bytes,
                    plan.categories.len(),
                    state.settings.behavior.dry_run_by_default,
                    state.settings.behavior.confirm_before_delete,
                )
            };
            let (files, bytes, categories, dry_run, confirm) = prepared;

            if dry_run || !confirm {
                start_cleanup(&ui, &state);
                return;
            }

            ui.set_cleanup_confirming(true);
            ui.set_cleanup_can_remove(false);
            ui.set_cleanup_status("CONFIRM".into());
            ui.set_cleanup_headline(
                format!("Remove {} files permanently?", format::count(files)).into(),
            );
            ui.set_cleanup_detail(
                format!(
                    "{} from {} categories. This cannot be undone and files are not moved to the Recycle Bin.",
                    format::bytes(bytes),
                    categories
                )
                .into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Review the confirmation. Nothing is removed until you approve it.".into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            start_cleanup(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_cancel_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let plan = {
                let state = lock_state(&state);
                state.cleanup_plan.clone()
            };
            let Some(plan) = plan else { return };
            apply_plan_ui(&ui, &plan);
            ui.set_status_is_error(false);
            ui.set_status_message("Deletion cancelled. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_cleanup_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.cleanup_running {
                    return;
                }
                state.cleanup_cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_cleanup_status("CANCELLING".into());
                ui.set_cleanup_headline("Stopping cleanup…".into());
                ui.set_cleanup_detail(
                    "Finishing the current file. Files already removed stay removed.".into(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            let blocked = {
                let state = lock_state(&state);
                state.browser_busy
                    || state.browser_measuring
                    || state.browser_detecting
                    || state.cleanup_busy
                    || state.scan_running
            };
            if blocked {
                report_error(&ui, "Wait for the current operation to finish.");
                return;
            }
            reset_browser_to_idle(&ui);
            ui.set_browser_status("DETECTING".into());
            ui.set_browser_headline("Looking for supported browsers".into());
            ui.set_browser_detail(
                "Reading profile folders and checking for running browser processes. This is read-only."
                    .into(),
            );
            ui.set_browser_detecting(true);
            spawn_browser_detect(ui.as_weak(), Arc::clone(&state));
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_measure(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let mut state = lock_state(&state);
                if state.browser_busy
                    || state.browser_measuring
                    || state.browser_detecting
                    || state.cleanup_busy
                    || state.scan_running
                {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let categories = browser_categories(&state.browser_installs, None);
                if categories.is_empty() {
                    drop(state);
                    report_error(&ui, "No browser cache folders were detected.");
                    return;
                }
                state.browser_measuring = true;
                state.browser_plan = None;
                state.browser_cancel.store(false, Ordering::SeqCst);
                (
                    categories,
                    state.policy.clone(),
                    Arc::clone(&state.browser_cancel),
                )
            };
            let (categories, policy, cancel) = prepared;

            ui.set_browser_measuring(true);
            ui.set_browser_measuring_cancelled(false);
            ui.set_browser_measured(false);
            ui.set_browser_has_plan(false);
            ui.set_browser_confirming(false);
            ui.set_browser_has_report(false);
            ui.set_browser_progress(0.0);
            ui.set_browser_status("MEASURING".into());
            ui.set_browser_headline("Measuring cache folders".into());
            ui.set_browser_detail(
                "Only cache folders are read. Cookies, history, passwords, bookmarks, and sign-in data are never opened."
                    .into(),
            );
            ui.set_browser_current_path(String::new().into());
            ui.set_browser_category_progress(String::new().into());
            ui.set_status_is_error(false);
            ui.set_status_message("Measuring browser caches. Nothing is being deleted.".into());

            spawn_browser_measure(ui.as_weak(), Arc::clone(&state), categories, policy, cancel);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_cancel_measure(move || {
            let Some(ui) = weak.upgrade() else { return };
            let measuring = {
                let state = lock_state(&state);
                if !state.browser_measuring {
                    return;
                }
                state.browser_cancel.store(true, Ordering::SeqCst);
                true
            };
            if measuring {
                ui.set_browser_status("CANCELLING MEASUREMENT".into());
                ui.set_browser_headline("Stopping the measurement…".into());
                ui.set_browser_detail(
                    "Finishing the current file. Nothing is being deleted.".into(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_toggle(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            let (installs, measured, selected) = {
                let mut state = lock_state(&state);
                if state.browser_busy
                    || state.browser_measuring
                    || state.browser_detecting
                    || state.cleanup_busy
                    || state.scan_running
                {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let running = state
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
                    drop(state);
                    report_error(
                        &ui,
                        &format!("Close {name} before selecting its cache for cleanup."),
                    );
                    return;
                }
                let exists = state
                    .browser_installs
                    .iter()
                    .any(|install| install.profiles.iter().any(|profile| profile.id == id));
                if !exists {
                    return;
                }
                state.browser_selection_touched = true;
                if !state.browser_selected.insert(id.clone()) {
                    state.browser_selected.remove(&id);
                }
                // A preview is only valid for the selection that produced it.
                state.browser_plan = None;
                (
                    state.browser_installs.clone(),
                    state.browser_measured.clone(),
                    state.browser_selected.clone(),
                )
            };

            reset_browser_to_idle(&ui);
            apply_browser_overview(&ui, &installs, measured.as_ref(), &selected);
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Browser selection changed. Build a new preview before removing anything.".into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let mut state = lock_state(&state);
                if state.browser_busy {
                    if state.browser_executing {
                        drop(state);
                        report_error(&ui, "A browser cleanup is already running.");
                    }
                    return;
                }
                if state.browser_detecting || state.browser_measuring {
                    drop(state);
                    report_error(&ui, "Wait for browser detection or measurement to finish.");
                    return;
                }
                if state.scan_running || state.cleanup_busy {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let selected: Vec<CleanupCategory> =
                    browser_categories(&state.browser_installs, Some(&state.browser_selected));
                if selected.is_empty() {
                    drop(state);
                    report_error(&ui, "Select at least one browser profile with cache folders.");
                    return;
                }
                state.browser_busy = true;
                state.browser_executing = false;
                state.browser_plan = None;
                state.browser_cancel.store(false, Ordering::SeqCst);
                (
                    state.browser_installs.clone(),
                    state.browser_selected.clone(),
                    state.policy.clone(),
                    Arc::clone(&state.browser_cancel),
                    selected,
                )
            };
            let (installs, selected, policy, cancel, categories) = prepared;

            ui.set_browser_planning(true);
            ui.set_browser_executing(false);
            ui.set_browser_has_plan(false);
            ui.set_browser_confirming(false);
            ui.set_browser_has_report(false);
            ui.set_browser_last_cancelled(false);
            ui.set_browser_dry_run(false);
            ui.set_browser_can_remove(false);
            ui.set_browser_progress(0.0);
            ui.set_browser_status("BUILDING PREVIEW".into());
            ui.set_browser_headline("Checking every cache file".into());
            ui.set_browser_detail(
                "Each candidate is validated with delete access. Nothing is removed during a preview."
                    .into(),
            );
            ui.set_browser_current_path(String::new().into());
            ui.set_browser_category_progress(String::new().into());
            ui.set_browser_summary(ModelRc::new(VecModel::from(Vec::new())));
            ui.set_browser_samples(samples_model(Vec::new()));
            ui.set_browser_sample_caption(String::new().into());
            ui.set_browser_skipped_text(String::new().into());
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Building a browser cache preview. No files are being deleted.".into(),
            );

            spawn_browser_plan(
                ui.as_weak(),
                Arc::clone(&state),
                installs,
                selected,
                categories,
                policy,
                cancel,
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_cancel_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let planning = {
                let state = lock_state(&state);
                if state.browser_busy && state.browser_executing {
                    return;
                }
                if state.browser_busy {
                    state.browser_cancel.store(true, Ordering::SeqCst);
                    true
                } else {
                    false
                }
            };
            if planning {
                ui.set_browser_status("CANCELLING PREVIEW".into());
                ui.set_browser_headline("Stopping the preview…".into());
                ui.set_browser_detail(
                    "Finishing the current file. Nothing has been removed.".into(),
                );
                return;
            }

            {
                let mut state = lock_state(&state);
                state.browser_plan = None;
            }
            let (installs, measured, selected) = {
                let state = lock_state(&state);
                (
                    state.browser_installs.clone(),
                    state.browser_measured.clone(),
                    state.browser_selected.clone(),
                )
            };
            reset_browser_to_idle(&ui);
            apply_browser_overview(&ui, &installs, measured.as_ref(), &selected);
            ui.set_status_is_error(false);
            ui.set_status_message("Browser preview discarded. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_request_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let state = lock_state(&state);
                if state.browser_busy || state.browser_detecting || state.browser_measuring {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let Some(plan) = state.browser_plan.as_ref() else {
                    drop(state);
                    report_error(&ui, "Build a browser cache preview first.");
                    return;
                };
                if plan.total_files == 0 {
                    drop(state);
                    report_error(&ui, "No eligible cache files were found in the preview.");
                    return;
                }
                (
                    plan.total_files,
                    plan.total_bytes,
                    plan.categories.len(),
                    state.settings.behavior.dry_run_by_default,
                    state.settings.behavior.confirm_before_delete,
                )
            };
            let (files, bytes, categories, dry_run, confirm) = prepared;

            if dry_run || !confirm {
                start_browser_cleanup(&ui, &state);
                return;
            }

            ui.set_browser_confirming(true);
            ui.set_browser_can_remove(false);
            ui.set_browser_status("CONFIRM".into());
            ui.set_browser_headline(
                format!("Remove {} cache files permanently?", format::count(files)).into(),
            );
            ui.set_browser_detail(
                format!(
                    "{} from {}. Cookies, history, passwords, and sign-in data are not part of this preview. Files are not moved to the Recycle Bin.",
                    format::bytes(bytes),
                    profile_count_text(categories)
                )
                .into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Review the browser cache confirmation. Nothing is removed until you approve it."
                    .into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            start_browser_cleanup(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_cancel_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let plan = {
                let state = lock_state(&state);
                state.browser_plan.clone()
            };
            let Some(plan) = plan else { return };
            apply_browser_plan_ui(&ui, &plan);
            ui.set_status_is_error(false);
            ui.set_status_message("Browser deletion cancelled. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_browser_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.browser_executing {
                    return;
                }
                state.browser_cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_browser_status("CANCELLING".into());
                ui.set_browser_headline("Stopping browser cleanup…".into());
                ui.set_browser_detail(
                    "Finishing the current file. Cache files already removed stay removed.".into(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            let blocked = {
                let state = lock_state(&state);
                state.app_busy
                    || state.app_measuring
                    || state.app_detecting
                    || state.browser_busy
                    || state.browser_measuring
                    || state.browser_detecting
                    || state.cleanup_busy
                    || state.scan_running
            };
            if blocked {
                report_error(&ui, "Wait for the current operation to finish.");
                return;
            }
            reset_app_to_idle(&ui);
            ui.set_app_status("DETECTING".into());
            ui.set_app_headline("Looking for supported applications".into());
            ui.set_app_detail(
                "Reading the standard per-user and program-files folders and checking for running processes. This is read-only."
                    .into(),
            );
            ui.set_app_detecting(true);
            {
                let mut state = lock_state(&state);
                state.app_catalog_detecting = true;
            }
            ui.set_catalog_detecting(true);
            ui.set_catalog_status("SCANNING".into());
            ui.set_catalog_detail(
                "Refreshing installed applications from Windows and loading icons. This is read-only."
                    .into(),
            );
            spawn_app_detect(ui.as_weak(), Arc::clone(&state));
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_measure(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let mut state = lock_state(&state);
                if state.app_busy
                    || state.app_measuring
                    || state.app_detecting
                    || state.browser_busy
                    || state.browser_measuring
                    || state.cleanup_busy
                    || state.scan_running
                {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let categories = app_categories(&state.app_installs, None);
                if categories.is_empty() {
                    drop(state);
                    report_error(&ui, "No application cache folders were detected.");
                    return;
                }
                state.app_measuring = true;
                state.app_plan = None;
                state.app_cancel.store(false, Ordering::SeqCst);
                (
                    categories,
                    state.policy.clone(),
                    Arc::clone(&state.app_cancel),
                )
            };
            let (categories, policy, cancel) = prepared;

            ui.set_app_measuring(true);
            ui.set_app_measuring_cancelled(false);
            ui.set_app_measured(false);
            ui.set_app_has_plan(false);
            ui.set_app_confirming(false);
            ui.set_app_has_report(false);
            ui.set_app_progress(0.0);
            ui.set_app_status("MEASURING".into());
            ui.set_app_headline("Measuring application caches".into());
            ui.set_app_detail(
                "Only cache folders are read. Messages, accounts, settings, saves, and installed games are never opened."
                    .into(),
            );
            ui.set_app_current_path(String::new().into());
            ui.set_app_category_progress(String::new().into());
            ui.set_status_is_error(false);
            ui.set_status_message("Measuring application caches. Nothing is being deleted.".into());

            spawn_app_measure(ui.as_weak(), Arc::clone(&state), categories, policy, cancel);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_cancel_measure(move || {
            let Some(ui) = weak.upgrade() else { return };
            let measuring = {
                let state = lock_state(&state);
                if !state.app_measuring {
                    return;
                }
                state.app_cancel.store(true, Ordering::SeqCst);
                true
            };
            if measuring {
                ui.set_app_status("CANCELLING MEASUREMENT".into());
                ui.set_app_headline("Stopping the measurement…".into());
                ui.set_app_detail("Finishing the current file. Nothing is being deleted.".into());
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_toggle(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            let (installs, measured, selected) = {
                let mut state = lock_state(&state);
                if state.app_busy
                    || state.app_measuring
                    || state.app_detecting
                    || state.browser_busy
                    || state.browser_measuring
                    || state.cleanup_busy
                    || state.scan_running
                {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let Some(install) = state
                    .app_installs
                    .iter()
                    .find(|install| format!("app:{}", install.app.id()) == id)
                else {
                    return;
                };
                if install.running {
                    let name = install.app.name();
                    drop(state);
                    report_error(
                        &ui,
                        &format!("Close {name} before selecting its cache for cleanup."),
                    );
                    return;
                }
                if !install.installed || install.cache_roots.is_empty() {
                    return;
                }
                state.app_selection_touched = true;
                if !state.app_selected.insert(id.clone()) {
                    state.app_selected.remove(&id);
                }
                // A preview is only valid for the selection that produced it.
                state.app_plan = None;
                (
                    state.app_installs.clone(),
                    state.app_measured.clone(),
                    state.app_selected.clone(),
                )
            };

            reset_app_to_idle(&ui);
            apply_app_overview(&ui, &installs, measured.as_ref(), &selected);
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Application selection changed. Build a new preview before removing anything."
                    .into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let mut state = lock_state(&state);
                if state.app_busy {
                    if state.app_executing {
                        drop(state);
                        report_error(&ui, "An application cleanup is already running.");
                    }
                    return;
                }
                if state.app_detecting || state.app_measuring {
                    drop(state);
                    report_error(&ui, "Wait for application detection or measurement to finish.");
                    return;
                }
                if state.scan_running || state.cleanup_busy {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let selected: Vec<CleanupCategory> =
                    app_categories(&state.app_installs, Some(&state.app_selected));
                if selected.is_empty() {
                    drop(state);
                    report_error(&ui, "Select at least one application with cache folders.");
                    return;
                }
                state.app_busy = true;
                state.app_executing = false;
                state.app_plan = None;
                state.app_cancel.store(false, Ordering::SeqCst);
                (
                    state.app_installs.clone(),
                    state.app_selected.clone(),
                    state.policy.clone(),
                    Arc::clone(&state.app_cancel),
                    selected,
                )
            };
            let (installs, selected, policy, cancel, categories) = prepared;

            ui.set_app_planning(true);
            ui.set_app_executing(false);
            ui.set_app_has_plan(false);
            ui.set_app_confirming(false);
            ui.set_app_has_report(false);
            ui.set_app_last_cancelled(false);
            ui.set_app_dry_run(false);
            ui.set_app_can_remove(false);
            ui.set_app_progress(0.0);
            ui.set_app_status("BUILDING PREVIEW".into());
            ui.set_app_headline("Checking every cache file".into());
            ui.set_app_detail(
                "Each candidate is validated with delete access. Nothing is removed during a preview."
                    .into(),
            );
            ui.set_app_current_path(String::new().into());
            ui.set_app_category_progress(String::new().into());
            ui.set_app_summary(ModelRc::new(VecModel::from(Vec::new())));
            ui.set_app_samples(samples_model(Vec::new()));
            ui.set_app_sample_caption(String::new().into());
            ui.set_app_skipped_text(String::new().into());
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Building an application cache preview. No files are being deleted.".into(),
            );

            spawn_app_plan(
                ui.as_weak(),
                Arc::clone(&state),
                installs,
                selected,
                categories,
                policy,
                cancel,
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_cancel_preview(move || {
            let Some(ui) = weak.upgrade() else { return };
            let planning = {
                let state = lock_state(&state);
                if state.app_busy && state.app_executing {
                    return;
                }
                if state.app_busy {
                    state.app_cancel.store(true, Ordering::SeqCst);
                    true
                } else {
                    false
                }
            };
            if planning {
                ui.set_app_status("CANCELLING PREVIEW".into());
                ui.set_app_headline("Stopping the preview…".into());
                ui.set_app_detail("Finishing the current file. Nothing has been removed.".into());
                return;
            }

            {
                let mut state = lock_state(&state);
                state.app_plan = None;
            }
            let (installs, measured, selected) = {
                let state = lock_state(&state);
                (
                    state.app_installs.clone(),
                    state.app_measured.clone(),
                    state.app_selected.clone(),
                )
            };
            reset_app_to_idle(&ui);
            apply_app_overview(&ui, &installs, measured.as_ref(), &selected);
            ui.set_status_is_error(false);
            ui.set_status_message("Application preview discarded. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_request_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let prepared = {
                let state = lock_state(&state);
                if state.app_busy || state.app_detecting || state.app_measuring {
                    drop(state);
                    report_error(&ui, "Wait for the current operation to finish.");
                    return;
                }
                let Some(plan) = state.app_plan.as_ref() else {
                    drop(state);
                    report_error(&ui, "Build an application cache preview first.");
                    return;
                };
                if plan.total_files == 0 {
                    drop(state);
                    report_error(&ui, "No eligible cache files were found in the preview.");
                    return;
                }
                (
                    plan.total_files,
                    plan.total_bytes,
                    plan.categories.len(),
                    state.settings.behavior.dry_run_by_default,
                    state.settings.behavior.confirm_before_delete,
                )
            };
            let (files, bytes, categories, dry_run, confirm) = prepared;

            if dry_run || !confirm {
                start_app_cleanup(&ui, &state);
                return;
            }

            ui.set_app_confirming(true);
            ui.set_app_can_remove(false);
            ui.set_app_status("CONFIRM".into());
            ui.set_app_headline(
                format!("Remove {} cache files permanently?", format::count(files)).into(),
            );
            ui.set_app_detail(
                format!(
                    "{} from {}. Messages, accounts, settings, saves, and installed games are not part of this preview. Files are not moved to the Recycle Bin.",
                    format::bytes(bytes),
                    app_count_text(categories)
                )
                .into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message(
                "Review the application cache confirmation. Nothing is removed until you approve it."
                    .into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            start_app_cleanup(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_cancel_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let plan = {
                let state = lock_state(&state);
                state.app_plan.clone()
            };
            let Some(plan) = plan else { return };
            apply_app_plan_ui(&ui, &plan);
            ui.set_status_is_error(false);
            ui.set_status_message("Application deletion cancelled. Nothing was removed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_app_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.app_executing {
                    return;
                }
                state.app_cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_app_status("CANCELLING".into());
                ui.set_app_headline("Stopping application cleanup…".into());
                ui.set_app_detail(
                    "Finishing the current file. Cache files already removed stay removed.".into(),
                );
            }
        });
    }

    // ---------------------------------------------------------------------
    // Application management: search, details, uninstall, leftovers
    // ---------------------------------------------------------------------

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_search_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            lock_state(&state).app_search = value.to_string();
            apply_catalog(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_filter_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            lock_state(&state).app_filter = AppFilter::from_id(value.as_str());
            apply_catalog(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_sort_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            lock_state(&state).app_sort = AppSort::from_id(value.as_str());
            apply_catalog(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_select(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            {
                let mut state = lock_state(&state);
                if !state
                    .app_catalog
                    .iter()
                    .any(|application| application.id == id)
                {
                    return;
                }
                state.app_detail_id = Some(id);
                state.app_leftovers = None;
                state.app_uninstall_pending = None;
            }
            apply_catalog(&ui, &state);
            clear_leftovers_ui(&ui);
            ui.set_catalog_uninstall_confirming(false);
            ui.set_catalog_uninstall_running(false);
            ui.set_catalog_uninstall_status(String::new().into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_close(move || {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut state = lock_state(&state);
                state.app_detail_id = None;
                state.app_leftovers = None;
                state.app_uninstall_pending = None;
            }
            apply_catalog(&ui, &state);
            clear_leftovers_ui(&ui);
            ui.set_catalog_uninstall_confirming(false);
            ui.set_catalog_uninstall_running(false);
            ui.set_catalog_uninstall_status(String::new().into());
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_catalog_open_folder(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let path = PathBuf::from(path.as_str());
            if path.as_os_str().is_empty() {
                report_error(&ui, "This application does not record an install folder.");
            } else {
                open_folder(&ui, &path);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_uninstall_request(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            let prepared = {
                let state = lock_state(&state);
                let Some(application) = state
                    .app_catalog
                    .iter()
                    .find(|application| application.id == id)
                else {
                    return;
                };
                let Some(uninstall) = application.uninstall.as_ref() else {
                    drop(state);
                    report_error(&ui, "Windows does not record an uninstall command for this application.");
                    return;
                };
                if !uninstall.usable() {
                    drop(state);
                    report_error(&ui, "The recorded uninstall command is incomplete.");
                    return;
                }
                if state.app_uninstall_running {
                    drop(state);
                    report_error(&ui, "An uninstall is already running.");
                    return;
                }
                (
                    application.name.clone(),
                    uninstall.kind.clone(),
                )
            };
            let (name, kind) = prepared;
            {
                let mut state = lock_state(&state);
                state.app_uninstall_pending = Some(id);
            }
            ui.set_catalog_uninstall_confirming(true);
            ui.set_catalog_uninstall_running(false);
            ui.set_catalog_uninstall_status(
                format!(
                    "Uninstall {name}? ClearWin will start the official {} mechanism. The application may close. ClearWin will verify whether Windows still lists it afterwards.",
                    match kind {
                        apps::UninstallKind::Msi { .. } => "Windows Installer",
                        apps::UninstallKind::Store { .. } => "Microsoft Store package",
                        apps::UninstallKind::Command => "application uninstaller",
                    }
                )
                .into(),
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_uninstall_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            lock_state(&state).app_uninstall_pending = None;
            ui.set_catalog_uninstall_confirming(false);
            ui.set_catalog_uninstall_status("Uninstall cancelled. Nothing was started.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_catalog_uninstall_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            let pending = lock_state(&state).app_uninstall_pending.take();
            let Some(id) = pending else {
                report_error(&ui, "Choose an application to uninstall first.");
                return;
            };
            start_uninstall(ui.as_weak(), Arc::clone(&state), id);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_leftovers_scan(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let id = id.to_string();
            let prepared = {
                let mut state = lock_state(&state);
                if state.app_leftovers_busy {
                    drop(state);
                    report_error(&ui, "A leftover scan is already running.");
                    return;
                }
                let Some(application) = state
                    .app_catalog
                    .iter()
                    .find(|application| application.id == id)
                    .cloned()
                else {
                    return;
                };
                state.app_leftovers = None;
                state.app_leftovers_busy = true;
                state.app_leftovers_cancel.store(false, Ordering::SeqCst);
                (
                    application,
                    Arc::clone(&state.app_leftovers_cancel),
                    state.app_detail_id.clone(),
                )
            };
            let (application, cancel, detail_id) = prepared;
            if detail_id.as_deref() != Some(application.id.as_str()) {
                let mut state = lock_state(&state);
                state.app_leftovers_busy = false;
                return;
            }
            ui.set_leftovers_scanning(true);
            ui.set_leftovers_ready(false);
            ui.set_leftovers_rows(ModelRc::new(VecModel::from(Vec::new())));
            ui.set_leftovers_summary(String::new().into());
            ui.set_leftovers_status(
                format!(
                    "Scanning AppData, ProgramData, and the install location for {} leftovers…",
                    application.name
                )
                .into(),
            );
            spawn_leftover_scan(ui.as_weak(), Arc::clone(&state), application, cancel);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_leftovers_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.app_leftovers_busy {
                    return;
                }
                state.app_leftovers_cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_leftovers_status("Cancelling the leftover scan…".into());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_leftovers_open(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let path = PathBuf::from(path.as_str());
            open_folder(&ui, &path);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_analyzer_start(move |key| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(root) = analyzer_root_for_key(key.as_str()) else {
                report_error(&ui, "That folder is not available on this computer.");
                return;
            };
            start_analyzer(&ui, &state, root);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_analyzer_open(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let path = PathBuf::from(path.as_str());
            if path.as_os_str().is_empty() {
                report_error(&ui, "The selected folder is unavailable.");
                return;
            }
            start_analyzer(&ui, &state, path);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_analyzer_up(move || {
            let Some(ui) = weak.upgrade() else { return };
            let current = {
                let state = lock_state(&state);
                state
                    .analyzer_report
                    .as_ref()
                    .map(|report| report.root.clone())
                    .or_else(|| state.analyzer_root.clone())
            };
            let Some(current) = current else {
                report_error(&ui, "Analyze a folder before going up.");
                return;
            };
            match current.parent() {
                Some(parent) if parent != current => {
                    start_analyzer(&ui, &state, parent.to_path_buf())
                }
                _ => report_error(&ui, "This is already a drive root."),
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_analyzer_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            let root = {
                let state = lock_state(&state);
                state
                    .analyzer_report
                    .as_ref()
                    .map(|report| report.root.clone())
                    .or_else(|| state.analyzer_root.clone())
            };
            match root {
                Some(root) => start_analyzer(&ui, &state, root),
                None => report_error(&ui, "Choose a folder to analyze first."),
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_analyzer_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            let running = {
                let state = lock_state(&state);
                if !state.analyzer_running {
                    return;
                }
                state.analyzer_cancel.store(true, Ordering::SeqCst);
                true
            };
            if running {
                ui.set_analyzer_status("CANCELLING".into());
                ui.set_analyzer_headline("Stopping the analysis…".into());
                ui.set_analyzer_detail(
                    "Finishing the current file, then keeping every measurement already taken."
                        .into(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_analyzer_reveal(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let path = PathBuf::from(path.as_str());
            match path.parent() {
                Some(parent) if parent.is_dir() => open_folder(&ui, parent),
                _ => report_error(&ui, "That file's folder is unavailable."),
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_startup_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            let allowed = {
                let state = lock_state(&state);
                !state.startup_loading && !state.startup_busy
            };
            if !allowed {
                return;
            }
            ui.set_status_is_error(false);
            ui.set_status_message("Reading startup entries from Windows…".into());
            spawn_startup_detect(ui.as_weak(), Arc::clone(&state));
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_startup_toggle(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            request_startup_toggle(&ui, &state, id.as_str());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_startup_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            start_startup_change(&ui, &state);
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_startup_cancel_confirm(move || {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut state = lock_state(&state);
                state.startup_pending = None;
            }
            ui.set_startup_confirming(false);
            ui.set_startup_pending_title(String::new().into());
            ui.set_startup_pending_detail(String::new().into());
            ui.set_startup_pending_action("Disable".into());
            ui.set_status_is_error(false);
            ui.set_status_message("Startup change cancelled. Nothing was modified.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_report_generate(move || {
            let Some(ui) = weak.upgrade() else { return };

            let prepared = {
                let mut state = lock_state(&state);
                if state.report_busy {
                    None
                } else {
                    state.report_busy = true;
                    Some((
                        state.report_format,
                        state.paths.portable,
                        state.paths.data_dir.clone(),
                        state.paths.history_file.clone(),
                        state.paths.reports_dir.clone(),
                    ))
                }
            };
            let Some((format, portable, data_dir, history_file, reports_dir)) = prepared else {
                ui.set_status_is_error(false);
                ui.set_status_message("A report is already being generated.".into());
                return;
            };

            ui.set_report_generating(true);
            ui.set_report_status("GENERATING".into());
            ui.set_report_last_generated(
                "Reading the operation journal and writing the report…".into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message("Generating a local report…".into());

            spawn_report_generate(
                weak.clone(),
                Arc::clone(&state),
                ReportJob {
                    format,
                    app_version: env!("CARGO_PKG_VERSION").to_string(),
                    portable,
                    data_dir,
                    history_file,
                    reports_dir,
                },
            );
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_report_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            if lock_state(&state).report_busy {
                ui.set_status_is_error(false);
                ui.set_status_message("A report is still being generated.".into());
                return;
            }

            let state = lock_state(&state);
            apply_reports_overview(&ui, &state);
            ui.set_report_status("READY".into());
            ui.set_status_is_error(false);
            ui.set_status_message("Report list refreshed.".into());
        });
    }

    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.on_report_format_changed(move |value| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(format) = ReportFormat::parse(value.as_str()) else {
                report_error(&ui, &format!("Unknown report format: {value}"));
                return;
            };

            {
                let mut state = lock_state(&state);
                state.report_format = format;
            }
            ui.set_report_format(report_format_id(format).into());
            ui.set_status_is_error(false);
            ui.set_status_message(format!("{} report selected.", format.label()).into());
        });
    }

    {
        let weak = ui.as_weak();
        let reports_dir = lock_state(&state).paths.reports_dir.clone();
        ui.on_report_open_folder(move || {
            let Some(ui) = weak.upgrade() else { return };
            open_folder(&ui, &reports_dir);
        });
    }

    {
        let weak = ui.as_weak();
        let reports_dir = lock_state(&state).paths.reports_dir.clone();
        ui.on_report_open(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            open_report_file(&ui, &reports_dir, path.as_str());
        });
    }
}

/// Build the journal record for a finished cleanup. A dry run never contributes
/// removed files or bytes, and the flag is recorded so reports can label it as a
/// preview instead of a real removal.
fn cleanup_journal_record(title: &str, detail: String, report: &CleanupReport) -> OperationRecord {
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

fn spawn_scan(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let report = scanner::scan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_scan_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver scan progress");
            }
        });

        // Persist the summary and append the journal entry away from the UI
        // thread. Both are local files; nothing is uploaded.
        let (data_dir, history_file) = {
            let state = lock_state(&state);
            (
                state.paths.data_dir.clone(),
                state.paths.history_file.clone(),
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

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_scan(&ui, &state, &report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished scan");
        }
    });
}

fn apply_scan_progress(ui: &AppWindow, progress: &ScanProgress) {
    ui.set_scanning(true);
    ui.set_scan_progress(progress.progress);
    ui.set_scan_total(format::bytes(progress.bytes).into());
    ui.set_scan_files(format::count(progress.files).into());
    ui.set_scan_current_category(progress.category_title.clone().into());
    ui.set_scan_current_path(progress.current_path.clone().into());
    ui.set_scan_category_progress(
        format!(
            "{} of {} categories finished",
            progress.completed.len(),
            progress.categories_total
        )
        .into(),
    );
    ui.set_scan_has_result(!progress.completed.is_empty());
    ui.set_scan_categories(ModelRc::new(VecModel::from(build_scan_rows(
        &progress.completed,
    ))));
}

fn finish_scan(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: &ScanReport) {
    {
        let mut state = lock_state(state);
        state.scan_running = false;
        state.cancel.store(false, Ordering::SeqCst);
    }

    ui.set_scanning(false);
    apply_scan_report(ui, report, true);

    let (categories, selected) = {
        let mut state = lock_state(state);
        state.last_scan = Some(report.clone());
        (state.categories.clone(), state.cleanup_selected.clone())
    };
    apply_cleanup_categories(ui, &categories, Some(report), &selected);

    let paths = lock_state(state).paths.clone();
    apply_activity(ui, &paths, 6);

    ui.set_status_is_error(false);
    if report.cancelled {
        ui.set_status_message(
            format!(
                "Scan cancelled. Kept {} in {} files already measured.",
                format::bytes(report.total_bytes()),
                format::count(report.total_files())
            )
            .into(),
        );
    } else {
        ui.set_status_message(
            format!(
                "Scan complete: {} in {} files across {} categories.",
                format::bytes(report.total_bytes()),
                format::count(report.total_files()),
                report.scanned_category_count()
            )
            .into(),
        );
    }

    info!(
        bytes = report.total_bytes(),
        files = report.total_files(),
        duration_ms = report.duration_ms,
        cancelled = report.cancelled,
        "smart scan finished"
    );
}

fn spawn_plan(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let plan = cleaner::plan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_plan_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver cleanup preview progress");
            }
        });

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_plan(&ui, &state, plan);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished cleanup preview");
        }
    });
}

fn apply_plan_progress(ui: &AppWindow, progress: &PlanProgress) {
    ui.set_cleanup_planning(true);
    ui.set_cleanup_progress(progress.progress);
    ui.set_cleanup_total(format::bytes(progress.bytes).into());
    ui.set_cleanup_files(format::count(progress.files).into());
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    ui.set_cleanup_current_path(location.into());
    ui.set_cleanup_category_progress(
        format!(
            "{} of {} categories checked",
            progress.categories_done, progress.categories_total
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_cleanup_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_plan(ui: &AppWindow, state: &Arc<Mutex<AppState>>, plan: CleanupPlan) {
    {
        let mut state = lock_state(state);
        state.cleanup_busy = false;
        state.cleanup_running = false;
        state.cleanup_cancel.store(false, Ordering::SeqCst);
        state.cleanup_plan = None;
    }

    if plan.cancelled {
        ui.set_cleanup_planning(false);
        ui.set_cleanup_running(false);
        ui.set_cleanup_has_plan(false);
        ui.set_cleanup_can_remove(false);
        ui.set_cleanup_status("PREVIEW CANCELLED".into());
        ui.set_cleanup_headline("Preview stopped".into());
        ui.set_cleanup_detail(
            "You cancelled the preview. No files were removed; every measurement kept is real."
                .into(),
        );
        ui.set_cleanup_total(format::bytes(plan.total_bytes).into());
        ui.set_cleanup_files(format::count(plan.total_files).into());
        ui.set_cleanup_total_label("Measured before cancel".into());
        ui.set_cleanup_files_label("Files found".into());
        ui.set_cleanup_duration(format_duration(plan.duration_ms).into());
        ui.set_cleanup_current_path(String::new().into());
        ui.set_cleanup_category_progress(
            format!(
                "{} of {} categories checked",
                plan.categories.len(),
                plan.categories_planned
            )
            .into(),
        );
        ui.set_cleanup_summary(ModelRc::new(VecModel::from(build_plan_summary(
            &plan.categories,
        ))));
        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
        ui.set_cleanup_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
        ui.set_cleanup_samples(samples_model(samples));
        ui.set_cleanup_skipped_text(plan_skip_text(&plan).into());
        ui.set_status_is_error(false);
        ui.set_status_message("Preview cancelled. Nothing was removed.".into());
        return;
    }

    apply_plan_ui(ui, &plan);
    lock_state(state).cleanup_plan = Some(plan);
    info!("cleanup preview ready");
}

fn apply_plan_ui(ui: &AppWindow, plan: &CleanupPlan) {
    ui.set_cleanup_planning(false);
    ui.set_cleanup_running(false);
    ui.set_cleanup_has_plan(true);
    ui.set_cleanup_confirming(false);
    ui.set_cleanup_has_report(false);
    ui.set_cleanup_last_cancelled(false);
    ui.set_cleanup_dry_run(false);
    ui.set_cleanup_progress(1.0);
    ui.set_cleanup_total(format::bytes(plan.total_bytes).into());
    ui.set_cleanup_files(format::count(plan.total_files).into());
    ui.set_cleanup_total_label("Ready to remove".into());
    ui.set_cleanup_files_label("Files in preview".into());
    ui.set_cleanup_duration(format_duration(plan.duration_ms).into());
    ui.set_cleanup_current_path(String::new().into());
    ui.set_cleanup_category_progress(
        format!(
            "{} of {} categories checked",
            plan.categories.len(),
            plan.categories_planned
        )
        .into(),
    );
    ui.set_cleanup_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));

    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_cleanup_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_cleanup_samples(samples_model(samples));
    ui.set_cleanup_skipped_text(plan_skip_text(plan).into());
    ui.set_cleanup_can_remove(plan.total_files > 0);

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
        ui.set_cleanup_status("PREVIEW READY".into());
        ui.set_cleanup_headline("Review, then remove".into());
        ui.set_cleanup_detail(detail.into());
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Preview ready: {} files, {}. Nothing has been removed.",
                format::count(plan.total_files),
                format::bytes(plan.total_bytes)
            )
            .into(),
        );
    } else {
        ui.set_cleanup_status("NOTHING TO REMOVE".into());
        ui.set_cleanup_headline("No eligible files found".into());
        ui.set_cleanup_detail(
            "No files in the selected categories passed the safety checks. Nothing will be removed."
                .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message("Preview finished. No eligible files were found.".into());
    }

    info!(
        files = plan.total_files,
        bytes = plan.total_bytes,
        skipped = plan.skipped_total(),
        duration_ms = plan.duration_ms,
        "cleanup preview built"
    );
}

fn start_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>) {
    {
        let state = lock_state(state);
        if state.cleanup_busy || state.scan_running {
            drop(state);
            report_error(ui, "Wait for the current operation to finish.");
            return;
        }
        if state.cleanup_plan.is_none() {
            drop(state);
            report_error(ui, "Build a cleanup preview first.");
            return;
        }
    }

    let (plan, policy, cancel, dry_run) = {
        let mut state = lock_state(state);
        let plan = state.cleanup_plan.take().expect("plan checked above");
        state.cleanup_busy = true;
        state.cleanup_running = true;
        state.cleanup_cancel.store(false, Ordering::SeqCst);
        (
            plan,
            state.policy.clone(),
            Arc::clone(&state.cleanup_cancel),
            state.settings.behavior.dry_run_by_default,
        )
    };

    ui.set_cleanup_planning(false);
    ui.set_cleanup_running(true);
    ui.set_cleanup_has_plan(false);
    ui.set_cleanup_confirming(false);
    ui.set_cleanup_has_report(false);
    ui.set_cleanup_last_cancelled(false);
    ui.set_cleanup_dry_run(dry_run);
    ui.set_cleanup_can_remove(false);
    ui.set_cleanup_progress(0.0);
    ui.set_cleanup_total(format::bytes(0).into());
    ui.set_cleanup_files("0".into());
    ui.set_cleanup_total_label(
        if dry_run {
            "Would reclaim"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_cleanup_files_label(
        if dry_run {
            "Would remove so far"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_cleanup_duration("—".into());
    ui.set_cleanup_current_path(String::new().into());
    ui.set_cleanup_category_progress(
        format!(
            "0 of {} candidates processed",
            format::count(plan.total_files)
        )
        .into(),
    );
    ui.set_cleanup_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_cleanup_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_cleanup_samples(samples_model(samples));
    ui.set_cleanup_skipped_text(plan_skip_text(&plan).into());

    ui.set_cleanup_status(if dry_run { "DRY RUN" } else { "REMOVING" }.into());
    ui.set_cleanup_headline(
        if dry_run {
            "Validating without deleting"
        } else {
            "Removing reviewed files"
        }
        .into(),
    );
    ui.set_cleanup_detail(
        if dry_run {
            "Every file is rechecked through an open handle. This is a dry run: nothing will be deleted."
        } else {
            "Every file is rechecked through an open handle immediately before permanent deletion. Locked or changed files are skipped."
        }
        .into(),
    );
    ui.set_status_is_error(false);
    ui.set_status_message(
        if dry_run {
            "Dry run started. Files are validated but not deleted."
        } else {
            "Cleanup started. Files that changed or are in use are skipped."
        }
        .into(),
    );

    spawn_cleanup(
        ui.as_weak(),
        Arc::clone(state),
        plan,
        policy,
        cancel,
        CleanupOptions { dry_run },
    );
}

fn spawn_cleanup(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    options: CleanupOptions,
) {
    thread::spawn(move || {
        let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_cleanup_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver cleanup progress");
            }
        });

        let (data_dir, history_file) = {
            let state = lock_state(&state);
            (
                state.paths.data_dir.clone(),
                state.paths.history_file.clone(),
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

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_cleanup(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished cleanup");
        }
    });
}

fn apply_cleanup_progress(ui: &AppWindow, progress: &CleanupProgress) {
    ui.set_cleanup_running(true);
    ui.set_cleanup_progress(progress.progress);
    ui.set_cleanup_total(format::bytes(progress.bytes).into());
    ui.set_cleanup_files(format::count(progress.files).into());
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    ui.set_cleanup_current_path(location.into());
    ui.set_cleanup_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(progress.processed),
            format::count(progress.total_files)
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_cleanup_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: CleanupReport) {
    let (invalidate_scan, categories, selected, data_dir) = {
        let mut state = lock_state(state);
        state.cleanup_busy = false;
        state.cleanup_running = false;
        state.cleanup_cancel.store(false, Ordering::SeqCst);
        state.cleanup_plan = None;
        let invalidate_scan = !report.dry_run && report.files > 0;
        if invalidate_scan {
            // The measurements on disk changed. Never show a stale recoverable
            // total after a permanent removal.
            state.last_scan = None;
        }
        (
            invalidate_scan,
            state.categories.clone(),
            state.cleanup_selected.clone(),
            state.paths.data_dir.clone(),
        )
    };

    let files = format::count(report.files);
    let bytes = format::bytes(report.bytes);
    let skipped = report.skipped_total();

    ui.set_cleanup_planning(false);
    ui.set_cleanup_running(false);
    ui.set_cleanup_has_plan(false);
    ui.set_cleanup_confirming(false);
    ui.set_cleanup_has_report(true);
    ui.set_cleanup_last_cancelled(report.cancelled);
    ui.set_cleanup_dry_run(report.dry_run);
    ui.set_cleanup_can_remove(false);
    ui.set_cleanup_progress(if report.cancelled && report.planned_files > 0 {
        report.processed_files as f32 / report.planned_files as f32
    } else {
        1.0
    });
    ui.set_cleanup_total(bytes.clone().into());
    ui.set_cleanup_files(files.clone().into());
    ui.set_cleanup_total_label(
        if report.dry_run {
            "Would reclaim"
        } else {
            "Actually removed"
        }
        .into(),
    );
    ui.set_cleanup_files_label(
        if report.dry_run {
            "Would remove"
        } else {
            "Removed"
        }
        .into(),
    );
    ui.set_cleanup_duration(format_duration(report.duration_ms).into());
    ui.set_cleanup_current_path(String::new().into());
    ui.set_cleanup_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(report.processed_files),
            format::count(report.planned_files)
        )
        .into(),
    );
    ui.set_cleanup_summary(ModelRc::new(VecModel::from(build_report_summary(
        &report.categories,
    ))));
    let samples: Vec<String> = report
        .skipped_samples
        .iter()
        .take(SAMPLE_PATH_LIMIT)
        .map(|item| format!("{} — {}", item.path, item.reason.label()))
        .collect();
    ui.set_cleanup_sample_caption(
        if samples.is_empty() {
            String::new()
        } else {
            format!(
                "Skipped items (showing {} of {}):",
                samples.len(),
                format::count(skipped)
            )
        }
        .into(),
    );
    ui.set_cleanup_samples(samples_model(samples));
    ui.set_cleanup_skipped_text(skip_text("Cleanup", &report.skipped).into());

    if report.cancelled {
        ui.set_cleanup_status("CLEANUP CANCELLED".into());
        ui.set_cleanup_headline("Cleanup stopped".into());
        ui.set_cleanup_detail(
            if report.dry_run {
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
            }
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if report.dry_run {
                format!("Dry run cancelled after validating {files} files. Nothing was deleted.")
            } else {
                format!("Cleanup cancelled after removing {files} files ({bytes}).")
            }
            .into(),
        );
    } else if report.dry_run {
        ui.set_cleanup_status("DRY RUN COMPLETE".into());
        ui.set_cleanup_headline("Nothing was deleted".into());
        ui.set_cleanup_detail(
            format!(
                "Validated {files} files ({bytes}) that would be removed from {} categories. This was preview mode; every file is untouched.",
                report.categories.len()
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
            )
            .into(),
        );
    } else if report.files == 0 {
        ui.set_cleanup_status("CLEANUP COMPLETE".into());
        ui.set_cleanup_headline("No files were removed".into());
        ui.set_cleanup_detail(
            "Every planned file was skipped by the final safety checks. Nothing changed.".into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message("Cleanup finished. No files were removed.".into());
    } else {
        ui.set_cleanup_status("CLEANUP COMPLETE".into());
        ui.set_cleanup_headline("Files removed".into());
        ui.set_cleanup_detail(
            format!(
                "Permanently removed {files} files ({bytes}) from {} categories. The Recycle Bin was not used.",
                report.categories.len()
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if skipped > 0 {
                format!("Cleanup complete: removed {files} files ({bytes}); {skipped} skipped.")
            } else {
                format!("Cleanup complete: removed {files} files ({bytes}).")
            }
            .into(),
        );
    }

    let paths = lock_state(state).paths.clone();
    apply_activity(ui, &paths, 6);

    if invalidate_scan {
        if let Err(error) = ScanStore::new(data_dir.join("last_scan.json")).clear() {
            warn!(%error, "could not clear the stale scan summary");
        }
        reset_scan_after_cleanup(ui);
        apply_cleanup_categories(ui, &categories, None, &selected);
    }

    info!(
        files = report.files,
        bytes = report.bytes,
        skipped,
        dry_run = report.dry_run,
        cancelled = report.cancelled,
        duration_ms = report.duration_ms,
        "cleanup finished"
    );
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

fn spawn_browser_detect(weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>) {
    {
        let mut state = lock_state(&state);
        if state.browser_detecting {
            return;
        }
        state.browser_detecting = true;
    }
    if let Some(ui) = weak.upgrade() {
        ui.set_browser_detecting(true);
    }

    thread::spawn(move || {
        let installs = browsers::detect_browsers();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_browser_detect(&ui, &state, installs);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver browser detection");
        }
    });
}

fn finish_browser_detect(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    installs: Vec<BrowserInstall>,
) {
    let (installs, measured, selected, detected_any, profile_count, browser_count) = {
        let mut state = lock_state(state);
        state.browser_detecting = false;
        if state.browser_busy || state.browser_measuring {
            // A preview or measurement started while detection was running.
            // Keep its state instead of replacing it with older detection data.
            drop(state);
            ui.set_browser_detecting(false);
            return;
        }
        state.browser_detected = true;

        let selectable: HashSet<String> = installs
            .iter()
            .filter(|install| !install.running)
            .flat_map(|install| install.profiles.iter().map(|profile| profile.id.clone()))
            .collect();
        state.browser_selected.retain(|id| selectable.contains(id));
        if !state.browser_selection_touched {
            state.browser_selected = selectable;
        }

        state.browser_installs = installs;
        state.browser_measured = None;
        state.browser_plan = None;

        let installs = state.browser_installs.clone();
        let measured = state.browser_measured.clone();
        let selected = state.browser_selected.clone();
        let detected_any = installs.iter().any(|install| install.installed);
        let profile_count: usize = installs.iter().map(|install| install.profiles.len()).sum();
        let browser_count = installs
            .iter()
            .filter(|install| !install.profiles.is_empty())
            .count();
        (
            installs,
            measured,
            selected,
            detected_any,
            profile_count,
            browser_count,
        )
    };

    ui.set_browser_detecting(false);
    ui.set_browser_measured(false);
    apply_browser_overview(ui, &installs, measured.as_ref(), &selected);

    let running: Vec<&str> = installs
        .iter()
        .filter(|install| install.running && !install.profiles.is_empty())
        .map(|install| install.browser.short_name())
        .collect();

    if !detected_any {
        ui.set_browser_status("NO BROWSERS FOUND".into());
        ui.set_browser_headline("No supported browser data found".into());
        ui.set_browser_detail(
            "ClearWin looked for Chrome, Edge, and Firefox profile folders in the standard per-user locations. Nothing is invented when a browser is missing."
                .into(),
        );
    } else if profile_count == 0 {
        ui.set_browser_status("NO CACHE FOLDERS".into());
        ui.set_browser_headline("Browsers found, but no cache folders".into());
        ui.set_browser_detail(
            "The browser data folder exists, but none of the supported cache folders were present. Open the browser once, then refresh."
                .into(),
        );
    } else {
        ui.set_browser_status("BROWSERS FOUND".into());
        ui.set_browser_headline("Choose cache folders to review".into());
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
        ui.set_browser_detail(detail.into());
    }

    info!(
        browsers = browser_count,
        profiles = profile_count,
        "browser detection finished"
    );
}

fn spawn_browser_measure(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let roots: Vec<_> = categories
            .iter()
            .flat_map(|category| category.roots.iter().cloned())
            .collect();
        let policy = policy.with_extra_approved(roots);
        let report = scanner::scan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_browser_measure_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver browser cache measurement progress");
            }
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

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_browser_measure(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished browser cache measurement");
        }
    });
}

fn apply_browser_measure_progress(ui: &AppWindow, progress: &ScanProgress) {
    ui.set_browser_measuring(true);
    ui.set_browser_progress(progress.progress);
    ui.set_browser_total(format::bytes(progress.bytes).into());
    ui.set_browser_files(format::count(progress.files).into());
    ui.set_browser_total_label("Measured so far".into());
    ui.set_browser_files_label("Files so far".into());
    ui.set_browser_current_path(progress.current_path.clone().into());
    ui.set_browser_category_progress(
        format!(
            "{} of {} cache profiles finished",
            progress.completed.len(),
            progress.categories_total
        )
        .into(),
    );
}

fn finish_browser_measure(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: ScanReport) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.browser_measuring = false;
        state.browser_cancel.store(false, Ordering::SeqCst);
        state.browser_measured = Some(report.clone());
        (
            state.browser_installs.clone(),
            state.browser_measured.clone(),
            state.browser_selected.clone(),
        )
    };

    ui.set_browser_measuring(false);
    ui.set_browser_measured(true);
    apply_browser_overview(ui, &installs, measured.as_ref(), &selected);
    ui.set_browser_progress(1.0);
    ui.set_browser_current_path(String::new().into());

    if report.cancelled {
        ui.set_browser_measuring_cancelled(true);
        ui.set_browser_status("MEASUREMENT CANCELLED".into());
        ui.set_browser_headline("Partial cache sizes kept".into());
        ui.set_browser_detail(
            format!(
                "Stopped after measuring {} cache files ({}). Nothing was deleted.",
                format::count(report.total_files()),
                format::bytes(report.total_bytes())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Browser cache measurement cancelled. Kept {} files already measured.",
                format::count(report.total_files())
            )
            .into(),
        );
    } else {
        ui.set_browser_status("CACHES MEASURED".into());
        ui.set_browser_headline("Cache sizes measured".into());
        ui.set_browser_detail(
            format!(
                "{} across {} cache files in {} profiles. Select the folders you want to review, then build a preview.",
                format::bytes(report.total_bytes()),
                format::count(report.total_files()),
                report.scanned_category_count()
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Measured {} of browser cache. Nothing was deleted.",
                format::bytes(report.total_bytes())
            )
            .into(),
        );
    }

    info!(
        files = report.total_files(),
        bytes = report.total_bytes(),
        cancelled = report.cancelled,
        "browser cache measurement finished"
    );
}

fn spawn_browser_plan(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    installs: Vec<BrowserInstall>,
    selected: HashSet<String>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        // Running browsers can lock cache files and would receive writes while
        // their cache is deleted. Refuse before touching anything.
        let running = browsers::running_processes();
        let blocked = selected_running_browsers(&installs, &selected, &running);
        if !blocked.is_empty() {
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    finish_browser_plan_blocked(&ui, &state, &blocked);
                }
            });
            if let Err(error) = dispatch {
                error!(%error, "could not deliver the browser running refusal");
            }
            return;
        }

        let roots: Vec<_> = categories
            .iter()
            .flat_map(|category| category.roots.iter().cloned())
            .collect();
        let policy = policy.with_extra_approved(roots);
        let plan = cleaner::plan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_browser_plan_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver browser preview progress");
            }
        });

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_browser_plan(&ui, &state, plan);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished browser preview");
        }
    });
}

fn finish_browser_plan_blocked(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    blocked: &[&'static str],
) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.browser_busy = false;
        state.browser_executing = false;
        state.browser_plan = None;
        state.browser_cancel.store(false, Ordering::SeqCst);
        for install in &mut state.browser_installs {
            if blocked.contains(&install.browser.short_name()) {
                install.running = true;
            }
        }
        (
            state.browser_installs.clone(),
            state.browser_measured.clone(),
            state.browser_selected.clone(),
        )
    };

    ui.set_browser_planning(false);
    ui.set_browser_executing(false);
    ui.set_browser_has_plan(false);
    ui.set_browser_can_remove(false);
    ui.set_browser_status("BROWSER RUNNING".into());
    ui.set_browser_headline("Close the browser first".into());
    ui.set_browser_detail(
        format!(
            "{} is running. Cache files are locked and must not be changed while the browser is open. Close it, refresh detection, then build the preview again.",
            blocked.join(" and ")
        )
        .into(),
    );
    apply_browser_overview(ui, &installs, measured.as_ref(), &selected);
    ui.set_status_is_error(true);
    ui.set_status_message(
        format!(
            "{} is running. Nothing was previewed or removed.",
            blocked.join(" and ")
        )
        .into(),
    );
}

fn apply_browser_plan_progress(ui: &AppWindow, progress: &PlanProgress) {
    ui.set_browser_planning(true);
    ui.set_browser_progress(progress.progress);
    ui.set_browser_total(format::bytes(progress.bytes).into());
    ui.set_browser_files(format::count(progress.files).into());
    ui.set_browser_total_label("Validated so far".into());
    ui.set_browser_files_label("Files so far".into());
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    ui.set_browser_current_path(location.into());
    ui.set_browser_category_progress(
        format!(
            "{} of {} profiles checked",
            progress.categories_done, progress.categories_total
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_browser_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_browser_plan(ui: &AppWindow, state: &Arc<Mutex<AppState>>, plan: CleanupPlan) {
    {
        let mut state = lock_state(state);
        state.browser_busy = false;
        state.browser_executing = false;
        state.browser_cancel.store(false, Ordering::SeqCst);
        state.browser_plan = None;
    }

    if plan.cancelled {
        ui.set_browser_planning(false);
        ui.set_browser_executing(false);
        ui.set_browser_has_plan(false);
        ui.set_browser_can_remove(false);
        ui.set_browser_status("PREVIEW CANCELLED".into());
        ui.set_browser_headline("Browser preview stopped".into());
        ui.set_browser_detail(
            "You cancelled the preview. No cache files were removed; every measurement kept is real."
                .into(),
        );
        ui.set_browser_total(format::bytes(plan.total_bytes).into());
        ui.set_browser_files(format::count(plan.total_files).into());
        ui.set_browser_total_label("Measured before cancel".into());
        ui.set_browser_files_label("Files found".into());
        ui.set_browser_duration(format_duration(plan.duration_ms).into());
        ui.set_browser_current_path(String::new().into());
        ui.set_browser_category_progress(
            format!(
                "{} of {} profiles checked",
                plan.categories.len(),
                plan.categories_planned
            )
            .into(),
        );
        ui.set_browser_summary(ModelRc::new(VecModel::from(build_plan_summary(
            &plan.categories,
        ))));
        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
        ui.set_browser_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
        ui.set_browser_samples(samples_model(samples));
        ui.set_browser_skipped_text(plan_skip_text(&plan).into());
        ui.set_status_is_error(false);
        ui.set_status_message("Browser preview cancelled. Nothing was removed.".into());
        return;
    }

    apply_browser_plan_ui(ui, &plan);
    lock_state(state).browser_plan = Some(plan);
    info!("browser cache preview ready");
}

fn apply_browser_plan_ui(ui: &AppWindow, plan: &CleanupPlan) {
    ui.set_browser_planning(false);
    ui.set_browser_executing(false);
    ui.set_browser_has_plan(true);
    ui.set_browser_confirming(false);
    ui.set_browser_has_report(false);
    ui.set_browser_last_cancelled(false);
    ui.set_browser_dry_run(false);
    ui.set_browser_progress(1.0);
    ui.set_browser_total(format::bytes(plan.total_bytes).into());
    ui.set_browser_files(format::count(plan.total_files).into());
    ui.set_browser_total_label("Ready to remove".into());
    ui.set_browser_files_label("Files in preview".into());
    ui.set_browser_duration(format_duration(plan.duration_ms).into());
    ui.set_browser_current_path(String::new().into());
    ui.set_browser_category_progress(
        format!(
            "{} of {} profiles checked",
            plan.categories.len(),
            plan.categories_planned
        )
        .into(),
    );
    ui.set_browser_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_browser_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_browser_samples(samples_model(samples));
    ui.set_browser_skipped_text(plan_skip_text(plan).into());
    ui.set_browser_can_remove(plan.total_files > 0);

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
        ui.set_browser_status("PREVIEW READY".into());
        ui.set_browser_headline("Review, then remove cache".into());
        ui.set_browser_detail(detail.into());
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Browser preview ready: {} files, {}. Nothing has been removed.",
                format::count(plan.total_files),
                format::bytes(plan.total_bytes)
            )
            .into(),
        );
    } else {
        ui.set_browser_status("NOTHING TO REMOVE".into());
        ui.set_browser_headline("No eligible cache files found".into());
        ui.set_browser_detail(
            "No files in the selected browser profiles passed the safety checks. Nothing will be removed."
                .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            "Browser preview finished. No eligible cache files were found.".into(),
        );
    }

    info!(
        files = plan.total_files,
        bytes = plan.total_bytes,
        skipped = plan.skipped_total(),
        duration_ms = plan.duration_ms,
        "browser cache preview built"
    );
}

fn start_browser_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>) {
    let prepared = {
        let mut state = lock_state(state);
        if state.browser_busy
            || state.browser_detecting
            || state.browser_measuring
            || state.scan_running
            || state.cleanup_busy
        {
            drop(state);
            report_error(ui, "Wait for the current operation to finish.");
            return;
        }
        let Some(plan) = state.browser_plan.take() else {
            drop(state);
            report_error(ui, "Build a browser cache preview first.");
            return;
        };
        if plan.total_files == 0 {
            state.browser_plan = Some(plan);
            drop(state);
            report_error(ui, "No eligible cache files were found in the preview.");
            return;
        }
        let categories = browser_categories(&state.browser_installs, Some(&state.browser_selected));
        let policy = state.policy.clone().with_extra_approved(
            categories
                .iter()
                .flat_map(|category| category.roots.clone()),
        );
        state.browser_busy = true;
        state.browser_executing = true;
        state.browser_cancel.store(false, Ordering::SeqCst);
        (
            plan,
            policy,
            Arc::clone(&state.browser_cancel),
            state.settings.behavior.dry_run_by_default,
            state.browser_installs.clone(),
            state.browser_selected.clone(),
        )
    };
    let (plan, policy, cancel, dry_run, installs, selected) = prepared;

    ui.set_browser_planning(false);
    ui.set_browser_executing(true);
    ui.set_browser_has_plan(false);
    ui.set_browser_confirming(false);
    ui.set_browser_has_report(false);
    ui.set_browser_last_cancelled(false);
    ui.set_browser_dry_run(dry_run);
    ui.set_browser_can_remove(false);
    ui.set_browser_progress(0.0);
    ui.set_browser_total(format::bytes(0).into());
    ui.set_browser_files("0".into());
    ui.set_browser_total_label(
        if dry_run {
            "Would reclaim"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_browser_files_label(
        if dry_run {
            "Would remove so far"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_browser_duration("—".into());
    ui.set_browser_current_path(String::new().into());
    ui.set_browser_category_progress(
        format!(
            "0 of {} candidates processed",
            format::count(plan.total_files)
        )
        .into(),
    );
    ui.set_browser_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_browser_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_browser_samples(samples_model(samples));
    ui.set_browser_skipped_text(plan_skip_text(&plan).into());

    ui.set_browser_status(if dry_run { "DRY RUN" } else { "REMOVING" }.into());
    ui.set_browser_headline(
        if dry_run {
            "Validating cache without deleting"
        } else {
            "Removing reviewed cache files"
        }
        .into(),
    );
    ui.set_browser_detail(
        if dry_run {
            "Every cache file is rechecked through an open handle. This is a dry run: nothing will be deleted."
        } else {
            "Every cache file is rechecked through an open handle immediately before permanent deletion. Locked or changed files are skipped."
        }
        .into(),
    );
    ui.set_status_is_error(false);
    ui.set_status_message(
        if dry_run {
            "Browser cache dry run started. Files are validated but not deleted."
        } else {
            "Browser cache cleanup started. Cookies and sign-in data are not included."
        }
        .into(),
    );

    spawn_browser_cleanup(
        ui.as_weak(),
        Arc::clone(state),
        plan,
        policy,
        cancel,
        installs,
        selected,
        CleanupOptions { dry_run },
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_browser_cleanup(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    installs: Vec<BrowserInstall>,
    selected: HashSet<String>,
    options: CleanupOptions,
) {
    thread::spawn(move || {
        let running = browsers::running_processes();
        let blocked = selected_running_browsers(&installs, &selected, &running);
        if !blocked.is_empty() {
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    finish_browser_cleanup_blocked(&ui, &state, plan, &blocked);
                }
            });
            if let Err(error) = dispatch {
                error!(%error, "could not deliver the browser running refusal");
            }
            return;
        }

        let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_browser_cleanup_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver browser cleanup progress");
            }
        });

        let (data_dir, history_file) = {
            let state = lock_state(&state);
            (
                state.paths.data_dir.clone(),
                state.paths.history_file.clone(),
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

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_browser_cleanup(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished browser cleanup");
        }
    });
}

fn finish_browser_cleanup_blocked(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    plan: CleanupPlan,
    blocked: &[&'static str],
) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.browser_busy = false;
        state.browser_executing = false;
        state.browser_cancel.store(false, Ordering::SeqCst);
        state.browser_plan = Some(plan.clone());
        for install in &mut state.browser_installs {
            if blocked.contains(&install.browser.short_name()) {
                install.running = true;
            }
        }
        (
            state.browser_installs.clone(),
            state.browser_measured.clone(),
            state.browser_selected.clone(),
        )
    };

    apply_browser_plan_ui(ui, &plan);
    apply_browser_rows(ui, &installs, measured.as_ref(), &selected);
    ui.set_browser_status("BROWSER RUNNING".into());
    ui.set_browser_headline("Close the browser first".into());
    ui.set_browser_detail(
        format!(
            "{} is running. Cache files must not be changed while the browser is open. Close it, refresh detection, then build the preview again.",
            blocked.join(" and ")
        )
        .into(),
    );
    ui.set_status_is_error(true);
    ui.set_status_message(
        format!(
            "{} is running. Nothing was removed; the preview is still available.",
            blocked.join(" and ")
        )
        .into(),
    );
}

fn apply_browser_cleanup_progress(ui: &AppWindow, progress: &CleanupProgress) {
    let dry_run = ui.get_browser_dry_run();
    ui.set_browser_executing(true);
    ui.set_browser_progress(progress.progress);
    ui.set_browser_total(format::bytes(progress.bytes).into());
    ui.set_browser_files(format::count(progress.files).into());
    ui.set_browser_total_label(
        if dry_run {
            "Would reclaim"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_browser_files_label(
        if dry_run {
            "Would remove so far"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_browser_current_path(progress.current_path.clone().into());
    ui.set_browser_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(progress.processed),
            format::count(progress.total_files)
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_browser_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_browser_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: CleanupReport) {
    let (installs, measured, selected, history_paths) = {
        let mut state = lock_state(state);
        state.browser_busy = false;
        state.browser_executing = false;
        state.browser_cancel.store(false, Ordering::SeqCst);
        state.browser_plan = None;
        // Cache sizes measured before a real removal are stale. Never show a
        // size that no longer reflects the disk.
        if !report.dry_run && report.files > 0 {
            state.browser_measured = None;
        }
        (
            state.browser_installs.clone(),
            state.browser_measured.clone(),
            state.browser_selected.clone(),
            state.paths.clone(),
        )
    };

    let files = format::count(report.files);
    let bytes = format::bytes(report.bytes);
    let skipped = report.skipped_total();

    ui.set_browser_planning(false);
    ui.set_browser_executing(false);
    ui.set_browser_has_plan(false);
    ui.set_browser_confirming(false);
    ui.set_browser_has_report(true);
    ui.set_browser_last_cancelled(report.cancelled);
    ui.set_browser_dry_run(report.dry_run);
    ui.set_browser_can_remove(false);
    ui.set_browser_progress(if report.cancelled && report.planned_files > 0 {
        report.processed_files as f32 / report.planned_files as f32
    } else {
        1.0
    });
    ui.set_browser_total(bytes.clone().into());
    ui.set_browser_files(files.clone().into());
    ui.set_browser_total_label(
        if report.dry_run {
            "Would reclaim"
        } else {
            "Actually removed"
        }
        .into(),
    );
    ui.set_browser_files_label(
        if report.dry_run {
            "Would remove"
        } else {
            "Removed"
        }
        .into(),
    );
    ui.set_browser_duration(format_duration(report.duration_ms).into());
    ui.set_browser_current_path(String::new().into());
    ui.set_browser_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(report.processed_files),
            format::count(report.planned_files)
        )
        .into(),
    );
    ui.set_browser_summary(ModelRc::new(VecModel::from(build_report_summary(
        &report.categories,
    ))));
    let samples: Vec<String> = report
        .skipped_samples
        .iter()
        .take(SAMPLE_PATH_LIMIT)
        .map(|item| format!("{} — {}", item.path, item.reason.label()))
        .collect();
    ui.set_browser_sample_caption(
        if samples.is_empty() {
            String::new()
        } else {
            format!(
                "Skipped items (showing {} of {}):",
                samples.len(),
                format::count(skipped)
            )
        }
        .into(),
    );
    ui.set_browser_samples(samples_model(samples));
    ui.set_browser_skipped_text(skip_text("Cleanup", &report.skipped).into());

    if report.cancelled {
        ui.set_browser_status("CLEANUP CANCELLED".into());
        ui.set_browser_headline("Browser cleanup stopped".into());
        ui.set_browser_detail(
            if report.dry_run {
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
            }
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if report.dry_run {
                format!(
                    "Browser dry run cancelled after validating {files} files. Nothing was deleted."
                )
            } else {
                format!("Browser cleanup cancelled after removing {files} files ({bytes}).")
            }
            .into(),
        );
    } else if report.dry_run {
        ui.set_browser_status("DRY RUN COMPLETE".into());
        ui.set_browser_headline("No cache files were deleted".into());
        ui.set_browser_detail(
            format!(
                "Validated {files} cache files ({bytes}) that would be removed from {}. This was preview mode; every file is untouched.",
                profile_count_text(report.categories.len())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Browser dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
            )
            .into(),
        );
    } else if report.files == 0 {
        ui.set_browser_status("CLEANUP COMPLETE".into());
        ui.set_browser_headline("No cache files were removed".into());
        ui.set_browser_detail(
            "Every planned cache file was skipped by the final safety checks. Nothing changed."
                .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message("Browser cleanup finished. No files were removed.".into());
    } else {
        ui.set_browser_status("CLEANUP COMPLETE".into());
        ui.set_browser_headline("Browser cache removed".into());
        ui.set_browser_detail(
            format!(
                "Permanently removed {files} cache files ({bytes}) from {}. Cookies, history, passwords, bookmarks, and sign-in data were not touched.",
                profile_count_text(report.categories.len())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if skipped > 0 {
                format!(
                    "Browser cleanup complete: removed {files} files ({bytes}); {skipped} skipped."
                )
            } else {
                format!("Browser cleanup complete: removed {files} files ({bytes}).")
            }
            .into(),
        );
    }

    apply_browser_rows(ui, &installs, measured.as_ref(), &selected);
    if !report.dry_run && report.files > 0 {
        ui.set_browser_measured(false);
    }
    apply_activity(ui, &history_paths, 6);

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

fn apply_browser_overview(
    ui: &AppWindow,
    installs: &[BrowserInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    apply_browser_rows(ui, installs, measured, selected);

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

    ui.set_browser_total(
        if measured.is_some() {
            format::bytes(bytes)
        } else {
            "—".to_string()
        }
        .into(),
    );
    ui.set_browser_files(
        if measured.is_some() {
            format::count(files)
        } else {
            "—".to_string()
        }
        .into(),
    );
    ui.set_browser_total_label("Measured".into());
    ui.set_browser_files_label("Cache files".into());
    ui.set_browser_duration("—".into());
    ui.set_browser_progress(0.0);
    ui.set_browser_current_path(String::new().into());
    ui.set_browser_category_progress(String::new().into());
}

fn apply_browser_rows(
    ui: &AppWindow,
    installs: &[BrowserInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    let rows: Vec<BrowserRow> = installs.iter().map(browser_row).collect();
    ui.set_browser_rows(ModelRc::new(VecModel::from(rows)));

    let profile_rows: Vec<BrowserProfileRow> = installs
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
                BrowserProfileRow {
                    id: profile.id.clone().into(),
                    browser: install.browser.short_name().into(),
                    title: profile.name.clone().into(),
                    folders: profile.folder_names().join(" · ").into(),
                    size: size.into(),
                    files: files.into(),
                    measured: result.is_some(),
                    selected: selected.contains(&profile.id),
                    running: install.running,
                }
            })
        })
        .collect();
    ui.set_browser_profiles(ModelRc::new(VecModel::from(profile_rows)));

    let total_profiles: usize = installs.iter().map(|install| install.profiles.len()).sum();
    ui.set_browser_selection(browser_selection_text(selected.len(), total_profiles).into());
    ui.set_browser_selected_count(selected.len() as i32);

    ui.set_browser_running_note(browser_running_note(installs).into());
}

fn browser_row(install: &BrowserInstall) -> BrowserRow {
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
    BrowserRow {
        name: install.browser.name().into(),
        status: status.into(),
        detail: detail.into(),
        installed: install.installed,
        running: install.running,
        profiles: profiles.into(),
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

fn reset_browser_to_idle(ui: &AppWindow) {
    ui.set_browser_planning(false);
    ui.set_browser_executing(false);
    ui.set_browser_has_plan(false);
    ui.set_browser_confirming(false);
    ui.set_browser_has_report(false);
    ui.set_browser_last_cancelled(false);
    ui.set_browser_dry_run(false);
    ui.set_browser_can_remove(false);
    ui.set_browser_progress(0.0);
    ui.set_browser_status("READY".into());
    ui.set_browser_headline("Nothing has been removed".into());
    ui.set_browser_detail(
        "Cache-only cleanup for Chrome, Edge, and Firefox. Cookies, history, passwords, bookmarks, and sign-in data are never part of a preview."
            .into(),
    );
    ui.set_browser_total("—".into());
    ui.set_browser_files("—".into());
    ui.set_browser_total_label("Measured".into());
    ui.set_browser_files_label("Cache files".into());
    ui.set_browser_duration("—".into());
    ui.set_browser_current_path(String::new().into());
    ui.set_browser_category_progress(String::new().into());
    ui.set_browser_summary(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_browser_samples(samples_model(Vec::new()));
    ui.set_browser_sample_caption(String::new().into());
    ui.set_browser_skipped_text(String::new().into());
}

fn spawn_app_detect(weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>) {
    thread::spawn(move || {
        let installs = apps::detect_apps();
        let discovery = apps::discover();
        let icons = load_application_icons(&discovery.applications);
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_app_detect(&ui, &state, installs, discovery, icons);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished application detection");
        }
    });
}

/// Extract icons on the discovery thread so the interface thread never blocks.
/// Only real executable/icon files are opened; package images stay a placeholder
/// when GDI cannot read them.
fn load_application_icons(applications: &[Application]) -> HashMap<String, Option<RgbaIcon>> {
    let mut icons = HashMap::new();
    for application in applications {
        let Some(source) = &application.icon_source else {
            continue;
        };
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "exe" | "dll" | "ico") {
            continue;
        }
        icons.insert(application.id.clone(), load_icon(source));
    }
    icons
}

fn finish_app_detect(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    installs: Vec<AppInstall>,
    discovery: apps::DiscoveryReport,
    icons: HashMap<String, Option<RgbaIcon>>,
) {
    let catalog_count = discovery.applications.len();
    let warnings = discovery.warnings.clone();
    {
        let mut state = lock_state(state);
        state.app_catalog = discovery.applications;
        state.app_icon_cache = icons;
        state.app_catalog_ready = true;
        state.app_catalog_detecting = false;
        if state
            .app_detail_id
            .as_ref()
            .is_some_and(|id| !state.app_catalog.iter().any(|app| &app.id == id))
        {
            state.app_detail_id = None;
            state.app_leftovers = None;
        }
    }
    apply_catalog(ui, state);
    if !warnings.is_empty() {
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "{} application records found; {} source warning{}.",
                format::count(catalog_count as u64),
                warnings.len(),
                if warnings.len() == 1 { "" } else { "s" }
            )
            .into(),
        );
    }

    let (installs, measured, selected, detected_any, cache_app_count, running) = {
        let mut state = lock_state(state);
        state.app_detecting = false;
        if state.app_busy || state.app_measuring {
            // A preview or measurement started while detection was running.
            // Keep its state instead of replacing it with older detection data.
            drop(state);
            ui.set_app_detecting(false);
            return;
        }

        let selectable: HashSet<String> = installs
            .iter()
            .filter(|install| {
                install.installed && !install.running && !install.cache_roots.is_empty()
            })
            .map(|install| format!("app:{}", install.app.id()))
            .collect();
        state.app_selected.retain(|id| selectable.contains(id));
        if !state.app_selection_touched {
            state.app_selected = selectable;
        }

        state.app_installs = installs;
        state.app_measured = None;
        state.app_plan = None;

        let detected_any = state.app_installs.iter().any(|install| install.installed);
        let cache_app_count = state
            .app_installs
            .iter()
            .filter(|install| !install.cache_roots.is_empty())
            .count();
        let running: Vec<&'static str> = state
            .app_installs
            .iter()
            .filter(|install| install.running && !install.cache_roots.is_empty())
            .map(|install| install.app.name())
            .collect();
        (
            state.app_installs.clone(),
            state.app_measured.clone(),
            state.app_selected.clone(),
            detected_any,
            cache_app_count,
            running,
        )
    };

    ui.set_app_detecting(false);
    ui.set_app_measured(false);
    apply_app_overview(ui, &installs, measured.as_ref(), &selected);

    if !detected_any {
        ui.set_app_status("NO APPLICATIONS FOUND".into());
        ui.set_app_headline("No supported application data found".into());
        ui.set_app_detail(
            "ClearWin looked for Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, and Telegram in their standard locations. Nothing is invented when an application is missing."
                .into(),
        );
    } else if cache_app_count == 0 {
        ui.set_app_status("NO CACHE FOLDERS".into());
        ui.set_app_headline("Applications found, but no cache folders".into());
        ui.set_app_detail(
            "The application data folder exists, but none of the supported cache folders were present. Open the application once, then refresh."
                .into(),
        );
    } else {
        ui.set_app_status("APPLICATIONS FOUND".into());
        ui.set_app_headline("Choose application caches to review".into());
        let mut detail = format!(
            "{} with supported cache folders. Cache only: messages, accounts, settings, saves, and installed games are never selected.",
            app_count_text(cache_app_count)
        );
        if !running.is_empty() {
            detail.push_str(&format!(
                " {} is running, so its cache stays unselectable.",
                running.join(" and ")
            ));
        }
        ui.set_app_detail(detail.into());
    }

    info!(
        applications = cache_app_count,
        "application detection finished"
    );
}

fn spawn_app_measure(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let roots: Vec<_> = categories
            .iter()
            .flat_map(|category| category.roots.iter().cloned())
            .collect();
        let policy = policy.with_extra_approved(roots);
        let report = scanner::scan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_app_measure_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver application cache measurement progress");
            }
        });

        let history_file = lock_state(&state).paths.history_file.clone();
        let detail = if report.cancelled {
            "Cancelled by the user; partial application cache measurements kept".to_string()
        } else {
            format!(
                "Measured {} application cache {}",
                report.scanned_category_count(),
                if report.scanned_category_count() == 1 {
                    "category"
                } else {
                    "categories"
                }
            )
        };
        let mut record = OperationRecord::new(
            OperationKind::Scan,
            "Application cache scan",
            detail,
            report.total_files(),
            report.total_bytes(),
            !report.cancelled,
        );
        record.cancelled = report.cancelled;
        if let Err(error) = HistoryStore::new(history_file).append(&record) {
            warn!(%error, "could not append the application cache scan journal entry");
        }

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_app_measure(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished application cache measurement");
        }
    });
}

fn apply_app_measure_progress(ui: &AppWindow, progress: &ScanProgress) {
    ui.set_app_measuring(true);
    ui.set_app_progress(progress.progress);
    ui.set_app_total(format::bytes(progress.bytes).into());
    ui.set_app_files(format::count(progress.files).into());
    ui.set_app_total_label("Measured so far".into());
    ui.set_app_files_label("Files so far".into());
    ui.set_app_current_path(progress.current_path.clone().into());
    ui.set_app_category_progress(
        format!(
            "{} of {} application caches finished",
            progress.completed.len(),
            progress.categories_total
        )
        .into(),
    );
}

fn finish_app_measure(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: ScanReport) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.app_measuring = false;
        state.app_cancel.store(false, Ordering::SeqCst);
        state.app_measured = Some(report.clone());
        (
            state.app_installs.clone(),
            state.app_measured.clone(),
            state.app_selected.clone(),
        )
    };

    ui.set_app_measuring(false);
    ui.set_app_measured(true);
    apply_app_overview(ui, &installs, measured.as_ref(), &selected);
    apply_catalog(ui, state);
    ui.set_app_progress(1.0);
    ui.set_app_current_path(String::new().into());

    if report.cancelled {
        ui.set_app_measuring_cancelled(true);
        ui.set_app_status("MEASUREMENT CANCELLED".into());
        ui.set_app_headline("Partial cache sizes kept".into());
        ui.set_app_detail(
            format!(
                "Stopped after measuring {} cache files ({}). Nothing was deleted.",
                format::count(report.total_files()),
                format::bytes(report.total_bytes())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Application cache measurement cancelled. Kept {} files already measured.",
                format::count(report.total_files())
            )
            .into(),
        );
    } else {
        ui.set_app_status("CACHES MEASURED".into());
        ui.set_app_headline("Cache sizes measured".into());
        ui.set_app_detail(
            format!(
                "{} across {} cache files in {}. Select the applications you want to review, then build a preview.",
                format::bytes(report.total_bytes()),
                format::count(report.total_files()),
                app_count_text(report.scanned_category_count())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Measured {} of application cache. Nothing was deleted.",
                format::bytes(report.total_bytes())
            )
            .into(),
        );
    }

    info!(
        files = report.total_files(),
        bytes = report.total_bytes(),
        cancelled = report.cancelled,
        "application cache measurement finished"
    );
}

fn spawn_app_plan(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    installs: Vec<AppInstall>,
    selected: HashSet<String>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        // Running applications can lock cache files and would receive writes
        // while their cache is deleted. Refuse before touching anything.
        let running = browsers::running_processes();
        let blocked = selected_running_apps(&installs, &selected, &running);
        if !blocked.is_empty() {
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    finish_app_plan_blocked(&ui, &state, &blocked);
                }
            });
            if let Err(error) = dispatch {
                error!(%error, "could not deliver the application running refusal");
            }
            return;
        }

        let roots: Vec<_> = categories
            .iter()
            .flat_map(|category| category.roots.iter().cloned())
            .collect();
        let policy = policy.with_extra_approved(roots);
        let plan = cleaner::plan(&categories, &policy, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_app_plan_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver application preview progress");
            }
        });

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_app_plan(&ui, &state, plan);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished application preview");
        }
    });
}

fn finish_app_plan_blocked(ui: &AppWindow, state: &Arc<Mutex<AppState>>, blocked: &[&'static str]) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.app_busy = false;
        state.app_executing = false;
        state.app_plan = None;
        state.app_cancel.store(false, Ordering::SeqCst);
        for install in &mut state.app_installs {
            if blocked.contains(&install.app.name()) {
                install.running = true;
            }
        }
        (
            state.app_installs.clone(),
            state.app_measured.clone(),
            state.app_selected.clone(),
        )
    };

    ui.set_app_planning(false);
    ui.set_app_executing(false);
    ui.set_app_has_plan(false);
    ui.set_app_can_remove(false);
    ui.set_app_status("APPLICATION RUNNING".into());
    ui.set_app_headline("Close the application first".into());
    ui.set_app_detail(
        format!(
            "{} is running. Cache files are locked and must not be changed while the application is open. Close it, refresh detection, then build the preview again.",
            blocked.join(" and ")
        )
        .into(),
    );
    apply_app_overview(ui, &installs, measured.as_ref(), &selected);
    ui.set_status_is_error(true);
    ui.set_status_message(
        format!(
            "{} is running. Nothing was previewed or removed.",
            blocked.join(" and ")
        )
        .into(),
    );
}

fn apply_app_plan_progress(ui: &AppWindow, progress: &PlanProgress) {
    ui.set_app_planning(true);
    ui.set_app_progress(progress.progress);
    ui.set_app_total(format::bytes(progress.bytes).into());
    ui.set_app_files(format::count(progress.files).into());
    ui.set_app_total_label("Validated so far".into());
    ui.set_app_files_label("Files so far".into());
    let location = if progress.category_title.is_empty() {
        progress.current_path.clone()
    } else if progress.current_path.is_empty() {
        progress.category_title.clone()
    } else {
        format!("{} · {}", progress.category_title, progress.current_path)
    };
    ui.set_app_current_path(location.into());
    ui.set_app_category_progress(
        format!(
            "{} of {} application caches checked",
            progress.categories_done, progress.categories_total
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_app_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_app_plan(ui: &AppWindow, state: &Arc<Mutex<AppState>>, plan: CleanupPlan) {
    {
        let mut state = lock_state(state);
        state.app_busy = false;
        state.app_executing = false;
        state.app_cancel.store(false, Ordering::SeqCst);
        state.app_plan = None;
    }

    if plan.cancelled {
        ui.set_app_planning(false);
        ui.set_app_executing(false);
        ui.set_app_has_plan(false);
        ui.set_app_can_remove(false);
        ui.set_app_status("PREVIEW CANCELLED".into());
        ui.set_app_headline("Application preview stopped".into());
        ui.set_app_detail(
            "You cancelled the preview. No cache files were removed; every measurement kept is real."
                .into(),
        );
        ui.set_app_total(format::bytes(plan.total_bytes).into());
        ui.set_app_files(format::count(plan.total_files).into());
        ui.set_app_total_label("Measured before cancel".into());
        ui.set_app_files_label("Files found".into());
        ui.set_app_duration(format_duration(plan.duration_ms).into());
        ui.set_app_current_path(String::new().into());
        ui.set_app_category_progress(
            format!(
                "{} of {} application caches checked",
                plan.categories.len(),
                plan.categories_planned
            )
            .into(),
        );
        ui.set_app_summary(ModelRc::new(VecModel::from(build_plan_summary(
            &plan.categories,
        ))));
        let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
        ui.set_app_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
        ui.set_app_samples(samples_model(samples));
        ui.set_app_skipped_text(plan_skip_text(&plan).into());
        ui.set_status_is_error(false);
        ui.set_status_message("Application preview cancelled. Nothing was removed.".into());
        return;
    }

    apply_app_plan_ui(ui, &plan);
    lock_state(state).app_plan = Some(plan);
    info!("application cache preview ready");
}

fn apply_app_plan_ui(ui: &AppWindow, plan: &CleanupPlan) {
    ui.set_app_planning(false);
    ui.set_app_executing(false);
    ui.set_app_has_plan(true);
    ui.set_app_confirming(false);
    ui.set_app_has_report(false);
    ui.set_app_last_cancelled(false);
    ui.set_app_dry_run(false);
    ui.set_app_progress(1.0);
    ui.set_app_total(format::bytes(plan.total_bytes).into());
    ui.set_app_files(format::count(plan.total_files).into());
    ui.set_app_total_label("Ready to remove".into());
    ui.set_app_files_label("Files in preview".into());
    ui.set_app_duration(format_duration(plan.duration_ms).into());
    ui.set_app_current_path(String::new().into());
    ui.set_app_category_progress(
        format!(
            "{} of {} application caches checked",
            plan.categories.len(),
            plan.categories_planned
        )
        .into(),
    );
    ui.set_app_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_app_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_app_samples(samples_model(samples));
    ui.set_app_skipped_text(plan_skip_text(plan).into());
    ui.set_app_can_remove(plan.total_files > 0);

    if plan.total_files > 0 {
        let mut detail = format!(
            "{} cache files ({}) passed every safety check. Messages, accounts, settings, saves, and installed games are not in this preview. Nothing has been removed yet.",
            format::count(plan.total_files),
            format::bytes(plan.total_bytes)
        );
        if plan.truncated {
            detail.push_str(
                " The preview reached its file limit; narrow the selection to review the rest.",
            );
        }
        ui.set_app_status("PREVIEW READY".into());
        ui.set_app_headline("Review, then remove cache".into());
        ui.set_app_detail(detail.into());
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Application preview ready: {} files, {}. Nothing has been removed.",
                format::count(plan.total_files),
                format::bytes(plan.total_bytes)
            )
            .into(),
        );
    } else {
        ui.set_app_status("NOTHING TO REMOVE".into());
        ui.set_app_headline("No eligible cache files found".into());
        ui.set_app_detail(
            "No files in the selected applications passed the safety checks. Nothing will be removed."
                .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            "Application preview finished. No eligible cache files were found.".into(),
        );
    }

    info!(
        files = plan.total_files,
        bytes = plan.total_bytes,
        skipped = plan.skipped_total(),
        duration_ms = plan.duration_ms,
        "application cache preview built"
    );
}

fn start_app_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>) {
    let prepared = {
        let mut state = lock_state(state);
        if state.app_busy
            || state.app_detecting
            || state.app_measuring
            || state.scan_running
            || state.cleanup_busy
        {
            drop(state);
            report_error(ui, "Wait for the current operation to finish.");
            return;
        }
        let Some(plan) = state.app_plan.take() else {
            drop(state);
            report_error(ui, "Build an application cache preview first.");
            return;
        };
        if plan.total_files == 0 {
            state.app_plan = Some(plan);
            drop(state);
            report_error(ui, "No eligible cache files were found in the preview.");
            return;
        }
        let categories = app_categories(&state.app_installs, Some(&state.app_selected));
        let policy = state.policy.clone().with_extra_approved(
            categories
                .iter()
                .flat_map(|category| category.roots.clone()),
        );
        state.app_busy = true;
        state.app_executing = true;
        state.app_cancel.store(false, Ordering::SeqCst);
        (
            plan,
            policy,
            Arc::clone(&state.app_cancel),
            state.settings.behavior.dry_run_by_default,
            state.app_installs.clone(),
            state.app_selected.clone(),
        )
    };
    let (plan, policy, cancel, dry_run, installs, selected) = prepared;

    ui.set_app_planning(false);
    ui.set_app_executing(true);
    ui.set_app_has_plan(false);
    ui.set_app_confirming(false);
    ui.set_app_has_report(false);
    ui.set_app_last_cancelled(false);
    ui.set_app_dry_run(dry_run);
    ui.set_app_can_remove(false);
    ui.set_app_progress(0.0);
    ui.set_app_total(format::bytes(0).into());
    ui.set_app_files("0".into());
    ui.set_app_total_label(
        if dry_run {
            "Would reclaim"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_app_files_label(
        if dry_run {
            "Would remove so far"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_app_duration("—".into());
    ui.set_app_current_path(String::new().into());
    ui.set_app_category_progress(
        format!(
            "0 of {} candidates processed",
            format::count(plan.total_files)
        )
        .into(),
    );
    ui.set_app_summary(ModelRc::new(VecModel::from(build_plan_summary(
        &plan.categories,
    ))));
    let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
    ui.set_app_sample_caption(plan_sample_caption(plan.total_files, samples.len()).into());
    ui.set_app_samples(samples_model(samples));
    ui.set_app_skipped_text(plan_skip_text(&plan).into());

    ui.set_app_status(if dry_run { "DRY RUN" } else { "REMOVING" }.into());
    ui.set_app_headline(
        if dry_run {
            "Validating cache without deleting"
        } else {
            "Removing reviewed cache files"
        }
        .into(),
    );
    ui.set_app_detail(
        if dry_run {
            "Every cache file is rechecked through an open handle. This is a dry run: nothing will be deleted."
        } else {
            "Every cache file is rechecked through an open handle immediately before permanent deletion. Locked or changed files are skipped."
        }
        .into(),
    );
    ui.set_status_is_error(false);
    ui.set_status_message(
        if dry_run {
            "Application cache dry run started. Files are validated but not deleted."
        } else {
            "Application cache cleanup started. Messages, accounts, and saves are not included."
        }
        .into(),
    );

    spawn_app_cleanup(
        ui.as_weak(),
        Arc::clone(state),
        plan,
        policy,
        cancel,
        installs,
        selected,
        CleanupOptions { dry_run },
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_app_cleanup(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    plan: CleanupPlan,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
    installs: Vec<AppInstall>,
    selected: HashSet<String>,
    options: CleanupOptions,
) {
    thread::spawn(move || {
        let running = browsers::running_processes();
        let blocked = selected_running_apps(&installs, &selected, &running);
        if !blocked.is_empty() {
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    finish_app_cleanup_blocked(&ui, &state, plan, &blocked);
                }
            });
            if let Err(error) = dispatch {
                error!(%error, "could not deliver the application running refusal");
            }
            return;
        }

        let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dry_run = options.dry_run;
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_app_cleanup_progress(&ui, &progress, dry_run);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver application cleanup progress");
            }
        });

        let (data_dir, history_file) = {
            let state = lock_state(&state);
            (
                state.paths.data_dir.clone(),
                state.paths.history_file.clone(),
            )
        };
        let store = CleanupStore::new(data_dir.join("last_cleanup.json"));
        if let Err(error) = store.save(&report) {
            warn!(%error, "could not persist the last application cleanup");
        }

        let detail = if report.dry_run {
            format!(
                "Dry run: validated {} application cache files ({}); nothing was deleted",
                format::count(report.files),
                format::bytes(report.bytes)
            )
        } else if report.cancelled {
            format!(
                "Cancelled by the user after removing {} application cache files ({})",
                format::count(report.files),
                format::bytes(report.bytes)
            )
        } else {
            format!(
                "Permanently removed application cache from {}; {} skipped",
                app_count_text(report.categories.len()),
                format::count(report.skipped_total())
            )
        };
        let record = cleanup_journal_record(
            if report.dry_run {
                "Application cache dry run"
            } else {
                "Application cache cleanup"
            },
            detail,
            &report,
        );
        if let Err(error) = HistoryStore::new(history_file).append(&record) {
            warn!(%error, "could not append the application cleanup journal entry");
        }

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_app_cleanup(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished application cleanup");
        }
    });
}

fn finish_app_cleanup_blocked(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    plan: CleanupPlan,
    blocked: &[&'static str],
) {
    let (installs, measured, selected) = {
        let mut state = lock_state(state);
        state.app_busy = false;
        state.app_executing = false;
        state.app_cancel.store(false, Ordering::SeqCst);
        state.app_plan = Some(plan.clone());
        for install in &mut state.app_installs {
            if blocked.contains(&install.app.name()) {
                install.running = true;
            }
        }
        (
            state.app_installs.clone(),
            state.app_measured.clone(),
            state.app_selected.clone(),
        )
    };

    apply_app_plan_ui(ui, &plan);
    apply_app_rows(ui, &installs, measured.as_ref(), &selected);
    ui.set_app_status("APPLICATION RUNNING".into());
    ui.set_app_headline("Close the application first".into());
    ui.set_app_detail(
        format!(
            "{} started while the cleanup was about to run. Cache files must not be changed while the application is open. Close it, refresh detection, then build the preview again.",
            blocked.join(" and ")
        )
        .into(),
    );
    ui.set_app_can_remove(false);
    ui.set_status_is_error(true);
    ui.set_status_message(
        format!("{} is running. Nothing was removed.", blocked.join(" and ")).into(),
    );
}

fn apply_app_cleanup_progress(ui: &AppWindow, progress: &CleanupProgress, dry_run: bool) {
    ui.set_app_executing(true);
    ui.set_app_progress(progress.progress);
    ui.set_app_total(format::bytes(progress.bytes).into());
    ui.set_app_files(format::count(progress.files).into());
    ui.set_app_total_label(
        if dry_run {
            "Would reclaim"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_app_files_label(
        if dry_run {
            "Would remove so far"
        } else {
            "Removed so far"
        }
        .into(),
    );
    ui.set_app_current_path(progress.current_path.clone().into());
    ui.set_app_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(progress.processed),
            format::count(progress.total_files)
        )
        .into(),
    );
    if progress.skipped > 0 {
        ui.set_app_skipped_text(
            format!(
                "{} items skipped so far; they are left untouched.",
                format::count(progress.skipped)
            )
            .into(),
        );
    }
}

fn finish_app_cleanup(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: CleanupReport) {
    let (installs, measured, selected, history_paths) = {
        let mut state = lock_state(state);
        state.app_busy = false;
        state.app_executing = false;
        state.app_cancel.store(false, Ordering::SeqCst);
        state.app_plan = None;
        // Cache sizes measured before a real removal are stale. Never show a
        // size that no longer reflects the disk.
        if !report.dry_run && report.files > 0 {
            state.app_measured = None;
        }
        (
            state.app_installs.clone(),
            state.app_measured.clone(),
            state.app_selected.clone(),
            state.paths.clone(),
        )
    };

    let files = format::count(report.files);
    let bytes = format::bytes(report.bytes);
    let skipped = report.skipped_total();

    ui.set_app_planning(false);
    ui.set_app_executing(false);
    ui.set_app_has_plan(false);
    ui.set_app_confirming(false);
    ui.set_app_has_report(true);
    ui.set_app_last_cancelled(report.cancelled);
    ui.set_app_dry_run(report.dry_run);
    ui.set_app_can_remove(false);
    ui.set_app_progress(if report.cancelled && report.planned_files > 0 {
        report.processed_files as f32 / report.planned_files as f32
    } else {
        1.0
    });
    ui.set_app_total(bytes.clone().into());
    ui.set_app_files(files.clone().into());
    ui.set_app_total_label(
        if report.dry_run {
            "Would reclaim"
        } else {
            "Actually removed"
        }
        .into(),
    );
    ui.set_app_files_label(
        if report.dry_run {
            "Would remove"
        } else {
            "Removed"
        }
        .into(),
    );
    ui.set_app_duration(format_duration(report.duration_ms).into());
    ui.set_app_current_path(String::new().into());
    ui.set_app_category_progress(
        format!(
            "{} of {} candidates processed",
            format::count(report.processed_files),
            format::count(report.planned_files)
        )
        .into(),
    );
    ui.set_app_summary(ModelRc::new(VecModel::from(build_report_summary(
        &report.categories,
    ))));
    let samples: Vec<String> = report
        .skipped_samples
        .iter()
        .take(SAMPLE_PATH_LIMIT)
        .map(|item| format!("{} — {}", item.path, item.reason.label()))
        .collect();
    ui.set_app_sample_caption(
        if samples.is_empty() {
            String::new()
        } else {
            format!(
                "Skipped items (showing {} of {}):",
                samples.len(),
                format::count(skipped)
            )
        }
        .into(),
    );
    ui.set_app_samples(samples_model(samples));
    ui.set_app_skipped_text(skip_text("Cleanup", &report.skipped).into());

    if report.cancelled {
        ui.set_app_status("CLEANUP CANCELLED".into());
        ui.set_app_headline("Application cleanup stopped".into());
        ui.set_app_detail(
            if report.dry_run {
                format!(
                    "Stopped after validating {} of {} cache files. This was a dry run; nothing was deleted.",
                    format::count(report.processed_files),
                    format::count(report.planned_files)
                )
            } else if report.files > 0 {
                format!(
                    "Stopped after removing {files} cache files ({bytes}). Files already removed stay removed."
                )
            } else {
                "Stopped before any cache file was removed. Nothing changed.".to_string()
            }
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if report.dry_run {
                format!(
                    "Application dry run cancelled after validating {files} files. Nothing was deleted."
                )
            } else {
                format!("Application cleanup cancelled after removing {files} files ({bytes}).")
            }
            .into(),
        );
    } else if report.dry_run {
        ui.set_app_status("DRY RUN COMPLETE".into());
        ui.set_app_headline("No cache files were deleted".into());
        ui.set_app_detail(
            format!(
                "Validated {files} cache files ({bytes}) that would be removed from {}. This was preview mode; every file is untouched.",
                app_count_text(report.categories.len())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Application dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
            )
            .into(),
        );
    } else if report.files == 0 {
        ui.set_app_status("CLEANUP COMPLETE".into());
        ui.set_app_headline("No cache files were removed".into());
        ui.set_app_detail(
            "Every planned cache file was skipped by the final safety checks. Nothing changed."
                .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message("Application cleanup finished. No files were removed.".into());
    } else {
        ui.set_app_status("CLEANUP COMPLETE".into());
        ui.set_app_headline("Application cache removed".into());
        ui.set_app_detail(
            format!(
                "Permanently removed {files} cache files ({bytes}) from {}. Messages, accounts, settings, saves, and installed games were not touched.",
                app_count_text(report.categories.len())
            )
            .into(),
        );
        ui.set_status_is_error(false);
        ui.set_status_message(
            if skipped > 0 {
                format!(
                    "Application cleanup complete: removed {files} files ({bytes}); {skipped} skipped."
                )
            } else {
                format!("Application cleanup complete: removed {files} files ({bytes}).")
            }
            .into(),
        );
    }

    apply_app_rows(ui, &installs, measured.as_ref(), &selected);
    apply_catalog(ui, state);
    if !report.dry_run && report.files > 0 {
        ui.set_app_measured(false);
    }
    apply_activity(ui, &history_paths, 6);

    info!(
        files = report.files,
        bytes = report.bytes,
        skipped,
        dry_run = report.dry_run,
        cancelled = report.cancelled,
        duration_ms = report.duration_ms,
        "application cleanup finished"
    );
}

fn apply_app_overview(
    ui: &AppWindow,
    installs: &[AppInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    apply_app_rows(ui, installs, measured, selected);

    let total_with_cache = installs
        .iter()
        .filter(|install| !install.cache_roots.is_empty())
        .count();
    ui.set_app_selection(app_selection_text(selected.len(), total_with_cache).into());
    ui.set_app_selected_count(selected.len() as i32);
    ui.set_app_cache_app_count(total_with_cache as i32);
    ui.set_app_running_note(app_running_note(installs).into());
}

fn apply_app_rows(
    ui: &AppWindow,
    installs: &[AppInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    let rows: Vec<AppRow> = installs
        .iter()
        .map(|install| app_row(install, measured, selected))
        .collect();
    ui.set_app_rows(ModelRc::new(VecModel::from(rows)));
}

fn app_row(
    install: &AppInstall,
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) -> AppRow {
    let id = format!("app:{}", install.app.id());
    let status = if !install.installed {
        "NOT FOUND"
    } else if install.running {
        "RUNNING"
    } else if install.cache_roots.is_empty() {
        "NO CACHE"
    } else {
        "READY"
    };
    let detail = if !install.installed {
        "No data in the standard location.".to_string()
    } else if install.running {
        "Close it before removing cache files.".to_string()
    } else if install.cache_roots.is_empty() {
        "No supported cache folders were found.".to_string()
    } else {
        format!(
            "{} · {}",
            app_cache_count_text(install.cache_roots.len()),
            install.folder_names().join(" · ")
        )
    };
    let result =
        measured.and_then(|report| report.categories.iter().find(|category| category.id == id));
    let (size, files) = if !install.installed {
        ("—".to_string(), "Not installed".to_string())
    } else if install.cache_roots.is_empty() {
        ("—".to_string(), "No cache folders".to_string())
    } else {
        match result {
            Some(category)
                if category.roots_scanned > 0 || category.files > 0 || category.bytes > 0 =>
            {
                (format::bytes(category.bytes), files_text(category.files))
            }
            Some(_) => ("No cache files".to_string(), "0 files".to_string()),
            None if install.running => {
                ("Not measured".to_string(), "Close app to clean".to_string())
            }
            None => (
                "Not measured".to_string(),
                "Measure to see size".to_string(),
            ),
        }
    };
    AppRow {
        id: id.into(),
        name: install.app.name().into(),
        status: status.into(),
        detail: detail.into(),
        installed: install.installed,
        running: install.running,
        selected: selected.contains(&format!("app:{}", install.app.id())),
        measured: result.is_some(),
        size: size.into(),
        files: files.into(),
    }
}

// -------------------------------------------------------------------------
// Application management catalog
// -------------------------------------------------------------------------

fn apply_catalog(ui: &AppWindow, state: &Arc<Mutex<AppState>>) {
    let (rows, grid_a, grid_b, total, shown, ready, detecting, selected, detail_note) = {
        let state = lock_state(state);
        let applications = &state.app_catalog;
        let indices = apps::filter_sort(
            applications,
            &state.app_search,
            state.app_filter,
            state.app_sort,
        );
        let rows: Vec<ApplicationRow> = indices
            .iter()
            .map(|index| {
                let application = &applications[*index];
                let icon = state
                    .app_icon_cache
                    .get(&application.id)
                    .and_then(|icon| icon.as_ref());
                application_row(
                    application,
                    state.app_measured.as_ref(),
                    icon,
                    state.app_detail_id.as_deref() == Some(application.id.as_str()),
                )
            })
            .collect();
        // Balanced two-column grid: alternate rows so both columns stay full.
        let mut grid_a = Vec::with_capacity(rows.len().div_ceil(2));
        let mut grid_b = Vec::with_capacity(rows.len() / 2);
        for (index, row) in rows.iter().enumerate() {
            if index % 2 == 0 {
                grid_a.push(row.clone());
            } else {
                grid_b.push(row.clone());
            }
        }
        let selected = state
            .app_detail_id
            .as_ref()
            .and_then(|id| {
                applications
                    .iter()
                    .find(|application| &application.id == id)
            })
            .map(|application| {
                let icon = state
                    .app_icon_cache
                    .get(&application.id)
                    .and_then(|icon| icon.as_ref());
                application_detail(application, state.app_measured.as_ref(), icon)
            })
            .unwrap_or_else(empty_detail);
        let detail_note = if state.app_catalog.is_empty() {
            "Windows did not report any installed applications.".to_string()
        } else {
            format!(
                "{} application records read from the registry, Microsoft Store, and per-user program folders. No application is inferred.",
                format::count(state.app_catalog.len() as u64)
            )
        };
        (
            rows,
            grid_a,
            grid_b,
            applications.len(),
            indices.len(),
            state.app_catalog_ready,
            state.app_catalog_detecting,
            selected,
            detail_note,
        )
    };

    ui.set_catalog_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_catalog_grid_a(ModelRc::new(VecModel::from(grid_a)));
    ui.set_catalog_grid_b(ModelRc::new(VecModel::from(grid_b)));
    ui.set_catalog_count(shown as i32);
    ui.set_catalog_count_text(
        format!(
            "{} of {} applications",
            format::count(shown as u64),
            format::count(total as u64)
        )
        .into(),
    );
    ui.set_catalog_ready(ready);
    ui.set_catalog_detecting(detecting);
    ui.set_catalog_status(
        if detecting {
            "SCANNING"
        } else if ready {
            "READY"
        } else {
            "IDLE"
        }
        .into(),
    );
    ui.set_catalog_detail(detail_note.into());
    let has_detail = !selected.id.is_empty();
    ui.set_catalog_selected(selected);
    ui.set_catalog_detail_open(has_detail);
}

fn application_row(
    application: &Application,
    measured: Option<&ScanReport>,
    icon: Option<&RgbaIcon>,
    selected: bool,
) -> ApplicationRow {
    let cleanup_id = application
        .supported
        .map(|kind| format!("app:{}", kind.id()))
        .unwrap_or_default();
    let cleanup_size = if cleanup_id.is_empty() {
        "—".to_string()
    } else {
        measured
            .and_then(|report| {
                report
                    .categories
                    .iter()
                    .find(|category| category.id == cleanup_id)
            })
            .map(|category| format::bytes(category.bytes))
            .unwrap_or_else(|| "Not measured".to_string())
    };
    ApplicationRow {
        id: application.id.clone().into(),
        name: application.name.clone().into(),
        publisher: application
            .publisher
            .clone()
            .unwrap_or_else(|| "Publisher not recorded".to_string())
            .into(),
        version: application
            .version
            .clone()
            .unwrap_or_else(|| "Version not recorded".to_string())
            .into(),
        kind: application.kind.label().into(),
        size: application
            .size_bytes()
            .map(format::bytes)
            .unwrap_or_else(|| "Size not recorded".to_string())
            .into(),
        install_date: application
            .install_date
            .clone()
            .unwrap_or_else(|| "Install date not recorded".to_string())
            .into(),
        location: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Install location not recorded".to_string())
            .into(),
        status: application.status.label().into(),
        status_note: application.status_explanation().unwrap_or_default().into(),
        source: application.source.clone().into(),
        architecture: application.architecture.clone().unwrap_or_default().into(),
        running: application.running,
        cleanup: !cleanup_id.is_empty() && !application.cache_roots.is_empty(),
        cleanup_id: cleanup_id.into(),
        cleanup_size: cleanup_size.into(),
        supported: application.supported.is_some(),
        selected,
        icon: icon_image(icon),
        has_icon: icon.is_some(),
    }
}

fn application_detail(
    application: &Application,
    measured: Option<&ScanReport>,
    icon: Option<&RgbaIcon>,
) -> ApplicationDetail {
    let uninstall = application.uninstall.as_ref();
    let mut status_note = application.status_explanation().unwrap_or_default();
    if application.running {
        if !status_note.is_empty() {
            status_note.push(' ');
        }
        status_note.push_str(
            "The application is running right now. Cache stays unselectable until it is closed.",
        );
    }
    if is_browser_managed(&application.name) {
        if !status_note.is_empty() {
            status_note.push(' ');
        }
        status_note.push_str("Browser cache is reviewed on the Browsers page, where profiles are handled separately.");
    }
    ApplicationDetail {
        id: application.id.clone().into(),
        name: application.name.clone().into(),
        publisher: application
            .publisher
            .clone()
            .unwrap_or_else(|| "Publisher not recorded".to_string())
            .into(),
        version: application
            .version
            .clone()
            .unwrap_or_else(|| "Version not recorded".to_string())
            .into(),
        kind: application.kind.label().into(),
        scope: application.scope.label().into(),
        architecture: application.architecture.clone().unwrap_or_default().into(),
        install_location: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Install location not recorded".to_string())
            .into(),
        install_date: application
            .install_date
            .clone()
            .unwrap_or_else(|| "Install date not recorded".to_string())
            .into(),
        size: application
            .size_bytes()
            .map(format::bytes)
            .unwrap_or_else(|| "Size not recorded".to_string())
            .into(),
        source: application.source.clone().into(),
        status: application.status.label().into(),
        status_note: status_note.into(),
        uninstall_kind: match uninstall.map(|info| &info.kind) {
            Some(apps::UninstallKind::Msi { .. }) => "Windows Installer",
            Some(apps::UninstallKind::Store { .. }) => "Microsoft Store",
            Some(apps::UninstallKind::Command) => "Application uninstaller",
            None => "Not recorded",
        }
        .into(),
        uninstall_command: uninstall
            .map(|info| info.display.clone())
            .unwrap_or_else(|| {
                "Windows does not record an uninstall command for this entry.".to_string()
            })
            .into(),
        uninstall_enabled: uninstall.is_some_and(|info| info.usable()),
        cleanup_supported: !application.cache_roots.is_empty() && application.supported.is_some(),
        cleanup_folders: if application.cache_roots.is_empty() {
            "No documented cache folders were found.".to_string()
        } else {
            application
                .cache_roots
                .iter()
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" · ")
        }
        .into(),
        cleanup_size: if application.cache_roots.is_empty() {
            String::new()
        } else {
            measured
                .and_then(|report| {
                    let id = format!("app:{}", application.supported?.id());
                    report.categories.iter().find(|category| category.id == id)
                })
                .map(|category| format::bytes(category.bytes))
                .unwrap_or_else(|| "Not measured".to_string())
        }
        .into(),
        running: application.running,
        address: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default()
            .into(),
        has_address: application
            .install_location
            .as_ref()
            .is_some_and(|path| path.is_dir()),
        icon: icon_image(icon),
        has_icon: icon.is_some(),
    }
}

fn empty_detail() -> ApplicationDetail {
    ApplicationDetail {
        id: "".into(),
        name: "".into(),
        publisher: "".into(),
        version: "".into(),
        kind: "".into(),
        scope: "".into(),
        architecture: "".into(),
        install_location: "".into(),
        install_date: "".into(),
        size: "".into(),
        source: "".into(),
        status: "".into(),
        status_note: "".into(),
        uninstall_kind: "".into(),
        uninstall_command: "".into(),
        uninstall_enabled: false,
        cleanup_supported: false,
        cleanup_folders: "".into(),
        cleanup_size: "".into(),
        running: false,
        address: "".into(),
        has_address: false,
        icon: Image::default(),
        has_icon: false,
    }
}

fn icon_image(icon: Option<&RgbaIcon>) -> Image {
    let Some(icon) = icon else {
        return Image::default();
    };
    if icon.width == 0 || icon.height == 0 || icon.pixels.len() < 4 {
        return Image::default();
    }
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(icon.width, icon.height);
    let bytes = buffer.make_mut_bytes();
    let length = bytes.len().min(icon.pixels.len());
    bytes[..length].copy_from_slice(&icon.pixels[..length]);
    Image::from_rgba8(buffer)
}

fn is_browser_managed(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("google chrome")
        || name == "chrome"
        || name.contains("microsoft edge")
        || name.contains("mozilla firefox")
}

fn leftover_rows(report: &LeftoverReport) -> Vec<AppLeftoverRow> {
    report
        .candidates
        .iter()
        .map(|candidate| AppLeftoverRow {
            id: candidate.id.clone().into(),
            name: candidate.name.clone().into(),
            path: candidate.path.display().to_string().into(),
            origin: candidate.origin.clone().into(),
            size: format::bytes(candidate.bytes).into(),
            files: files_text(candidate.files).into(),
            confidence: candidate.confidence.label().into(),
            note: candidate.note.clone().into(),
        })
        .collect()
}

fn leftovers_status(report: &LeftoverReport) -> String {
    if report.cancelled {
        return format!(
            "Scan cancelled. Reviewable folders found so far: {}; nothing was removed.",
            format::count(report.candidates.len() as u64)
        );
    }
    if report.candidates.is_empty() {
        return "No leftover folders were found in AppData, ProgramData, or the install location. Nothing was removed.".to_string();
    }
    format!(
        "Reviewable folders: {} ({}). Nothing is selected or removed automatically; review each folder first.",
        format::count(report.candidates.len() as u64),
        format::bytes(report.total_bytes())
    )
}

fn clear_leftovers_ui(ui: &AppWindow) {
    ui.set_leftovers_scanning(false);
    ui.set_leftovers_ready(false);
    ui.set_leftovers_rows(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_leftovers_summary(String::new().into());
    ui.set_leftovers_status(String::new().into());
}

fn start_uninstall(weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>, id: String) {
    let (name, info) = {
        let state = lock_state(&state);
        let Some(application) = state
            .app_catalog
            .iter()
            .find(|application| application.id == id)
        else {
            return;
        };
        let Some(info) = application.uninstall.clone() else {
            return;
        };
        (application.name.clone(), info)
    };
    let Some(launch) = uninstall_launch(&info) else {
        return;
    };
    {
        let mut state = lock_state(&state);
        state.app_uninstall_running = true;
        state.app_uninstall_pending = None;
    }

    if let Some(ui) = weak.upgrade() {
        ui.set_catalog_uninstall_confirming(false);
        ui.set_catalog_uninstall_running(true);
        ui.set_catalog_uninstall_status(format!("Started: {}", launch.display()).into());
        ui.set_status_is_error(false);
        ui.set_status_message(format!("Running the official uninstaller for {name}…").into());
    }

    thread::spawn(move || {
        let mut command = std::process::Command::new(&launch.program);
        command.args(&launch.args);
        let outcome = match command.spawn() {
            Err(error) => Err(format!(
                "Could not start {}: {error}. Nothing was removed by ClearWin.",
                launch.program
            )),
            Ok(mut child) => {
                let started = Instant::now();
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            if status.success() {
                                break Ok(());
                            }
                            break Err(format!(
                                "The uninstaller exited with status {status}. Windows may still list the application."
                            ));
                        }
                        Ok(None) => {
                            if started.elapsed() > Duration::from_secs(180) {
                                break Err("The uninstaller is still running after 3 minutes. Finish it in Windows, then refresh.".to_string());
                            }
                            thread::sleep(Duration::from_millis(400));
                        }
                        Err(error) => {
                            break Err(format!("Could not read the uninstaller result: {error}"));
                        }
                    }
                }
            }
        };

        let discovery = apps::discover();
        let icons = load_application_icons(&discovery.applications);
        let still_listed = discovery.applications.iter().any(|application| {
            application.id == id || application.name.eq_ignore_ascii_case(&name)
        });
        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_uninstall(
                    &ui,
                    &state,
                    &id,
                    &name,
                    outcome,
                    still_listed,
                    discovery,
                    icons,
                );
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished application uninstall");
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn finish_uninstall(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    id: &str,
    name: &str,
    outcome: Result<(), String>,
    still_listed: bool,
    discovery: apps::DiscoveryReport,
    icons: HashMap<String, Option<RgbaIcon>>,
) {
    {
        let mut state = lock_state(state);
        state.app_uninstall_running = false;
        state.app_uninstall_pending = None;
        state.app_catalog = discovery.applications;
        state.app_icon_cache = icons;
        state.app_catalog_ready = true;
        state.app_catalog_detecting = false;
        if !still_listed && state.app_detail_id.as_deref() == Some(id) {
            state.app_detail_id = None;
            state.app_leftovers = None;
        }
    }
    apply_catalog(ui, state);
    ui.set_catalog_uninstall_running(false);
    ui.set_catalog_uninstall_confirming(false);

    match outcome {
        Ok(()) if !still_listed => {
            clear_leftovers_ui(ui);
            ui.set_catalog_uninstall_status(
                format!("{name} is no longer listed by Windows. The list was refreshed from real records.")
                    .into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message(
                format!("{name} was uninstalled. ClearWin verified the removal.").into(),
            );
        }
        Ok(()) => {
            ui.set_catalog_uninstall_status(
                format!("The uninstaller finished, but Windows still lists {name}. Review its remaining entry, then refresh.")
                    .into(),
            );
            ui.set_status_is_error(true);
            ui.set_status_message(
                format!("{name} is still listed by Windows after the uninstaller finished.").into(),
            );
        }
        Err(error) => {
            ui.set_catalog_uninstall_status(error.clone().into());
            ui.set_status_is_error(true);
            ui.set_status_message(error.into());
        }
    }
}

fn spawn_leftover_scan(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    application: Application,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let roots = apps::AppRoots::from_env();
        let report = apps::find_leftovers(&application, &roots, &cancel);
        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_leftover_scan(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished leftover scan");
        }
    });
}

fn finish_leftover_scan(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: LeftoverReport) {
    let current = {
        let mut state = lock_state(state);
        state.app_leftovers_busy = false;
        state.app_leftovers_cancel.store(false, Ordering::SeqCst);
        if state.app_detail_id.as_deref() != Some(report.app_id.as_str()) {
            // The user selected another application while the scan was running.
            return;
        }
        state.app_leftovers = Some(report.clone());
        true
    };
    if !current {
        return;
    }
    ui.set_leftovers_scanning(false);
    ui.set_leftovers_ready(true);
    ui.set_leftovers_status(leftovers_status(&report).into());
    let summary = if report.candidates.is_empty() {
        String::new()
    } else {
        format!(
            "{} · {} folders",
            format::bytes(report.total_bytes()),
            format::count(report.candidates.len() as u64)
        )
    };
    ui.set_leftovers_summary(summary.into());
    ui.set_leftovers_rows(ModelRc::new(VecModel::from(leftover_rows(&report))));
    if !report.warnings.is_empty() {
        ui.set_status_is_error(false);
        ui.set_status_message(report.warnings.join(" · ").into());
    } else {
        ui.set_status_is_error(false);
        ui.set_status_message("Leftover scan finished. Nothing was removed.".into());
    }
}

fn app_categories(
    installs: &[AppInstall],
    selected: Option<&HashSet<String>>,
) -> Vec<CleanupCategory> {
    installs
        .iter()
        .filter(|install| {
            selected.is_none_or(|selected| selected.contains(&format!("app:{}", install.app.id())))
        })
        .filter_map(AppInstall::cleanup_category)
        .collect()
}

fn selected_running_apps(
    installs: &[AppInstall],
    selected: &HashSet<String>,
    running_processes: &HashSet<String>,
) -> Vec<&'static str> {
    let running: HashSet<String> = running_processes
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    installs
        .iter()
        .filter(|install| selected.contains(&format!("app:{}", install.app.id())))
        .filter(|install| {
            install
                .app
                .process_names()
                .iter()
                .any(|name| running.contains(*name))
        })
        .map(|install| install.app.name())
        .collect()
}

fn app_selection_text(selected: usize, total_with_cache: usize) -> String {
    if selected == 0 {
        if total_with_cache == 0 {
            "No application cache folders detected".to_string()
        } else {
            "No application caches selected".to_string()
        }
    } else {
        format!("{selected} of {total_with_cache} detected applications selected · cache only")
    }
}

fn app_running_note(installs: &[AppInstall]) -> String {
    let running: Vec<&str> = installs
        .iter()
        .filter(|install| install.running && !install.cache_roots.is_empty())
        .map(|install| install.app.name())
        .collect();
    if running.is_empty() {
        String::new()
    } else {
        format!(
            "Running now: {}. {} cache stays unselectable until the application is closed.",
            running.join(", "),
            if running.len() == 1 { "Its" } else { "Their" }
        )
    }
}

fn app_cache_count_text(count: usize) -> String {
    match count {
        1 => "1 cache folder".to_string(),
        count => format!("{count} cache folders"),
    }
}

fn app_count_text(count: usize) -> String {
    match count {
        1 => "1 application".to_string(),
        count => format!("{count} applications"),
    }
}

fn reset_app_to_idle(ui: &AppWindow) {
    ui.set_app_planning(false);
    ui.set_app_executing(false);
    ui.set_app_has_plan(false);
    ui.set_app_confirming(false);
    ui.set_app_has_report(false);
    ui.set_app_last_cancelled(false);
    ui.set_app_dry_run(false);
    ui.set_app_can_remove(false);
    ui.set_app_progress(0.0);
    ui.set_app_status("READY".into());
    ui.set_app_headline("Nothing has been removed".into());
    ui.set_app_detail(
        "Cache-only cleanup for supported desktop applications. Messages, accounts, settings, saves, and installed games are never part of a preview."
            .into(),
    );
    ui.set_app_total("—".into());
    ui.set_app_files("—".into());
    ui.set_app_total_label("Measured".into());
    ui.set_app_files_label("Cache files".into());
    ui.set_app_duration("—".into());
    ui.set_app_current_path(String::new().into());
    ui.set_app_category_progress(String::new().into());
    ui.set_app_summary(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_app_samples(samples_model(Vec::new()));
    ui.set_app_sample_caption(String::new().into());
    ui.set_app_skipped_text(String::new().into());
}

fn build_plan_summary(categories: &[PlannedCategory]) -> Vec<CleanupSummaryRow> {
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
            CleanupSummaryRow {
                title: category.title.clone().into(),
                files: files_text(category.files).into(),
                size: if present {
                    format::bytes(category.bytes)
                } else {
                    "—".to_string()
                }
                .into(),
                note: note.into(),
                safety: category.safety.label().into(),
                sensitive: category.safety == CategorySafety::Sensitive,
                present,
            }
        })
        .collect()
}

fn build_report_summary(categories: &[CleanupCategoryResult]) -> Vec<CleanupSummaryRow> {
    categories
        .iter()
        .map(|category| CleanupSummaryRow {
            title: category.title.clone().into(),
            files: files_text(category.files).into(),
            size: format::bytes(category.bytes).into(),
            note: if category.skipped > 0 {
                format!("{} skipped", format::count(category.skipped))
            } else {
                String::new()
            }
            .into(),
            safety: category.safety.label().into(),
            sensitive: category.safety == CategorySafety::Sensitive,
            present: category.files > 0 || category.skipped > 0,
        })
        .collect()
}

fn files_text(count: u64) -> String {
    match count {
        0 => "0 files".to_string(),
        1 => "1 file".to_string(),
        count => format!("{} files", format::count(count)),
    }
}

fn profile_count_text(count: usize) -> String {
    match count {
        1 => "1 profile".to_string(),
        count => format!("{count} profiles"),
    }
}

fn browser_count_text(count: usize) -> String {
    match count {
        1 => "1 browser".to_string(),
        count => format!("{count} browsers"),
    }
}

fn skip_text(prefix: &str, counts: &[SkipCount]) -> String {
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

fn plan_skip_text(plan: &CleanupPlan) -> String {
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

fn plan_sample_caption(total: u64, shown: usize) -> String {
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

fn reset_cleanup_to_idle(ui: &AppWindow) {
    ui.set_cleanup_planning(false);
    ui.set_cleanup_running(false);
    ui.set_cleanup_has_plan(false);
    ui.set_cleanup_confirming(false);
    ui.set_cleanup_has_report(false);
    ui.set_cleanup_last_cancelled(false);
    ui.set_cleanup_dry_run(false);
    ui.set_cleanup_can_remove(false);
    ui.set_cleanup_progress(0.0);
    ui.set_cleanup_status("READY".into());
    ui.set_cleanup_headline("Nothing has been removed".into());
    ui.set_cleanup_detail(
        "Select categories and build a preview. ClearWin validates every file before asking for approval."
            .into(),
    );
    ui.set_cleanup_total("—".into());
    ui.set_cleanup_files("—".into());
    ui.set_cleanup_total_label("Selected".into());
    ui.set_cleanup_files_label("Files".into());
    ui.set_cleanup_duration("—".into());
    ui.set_cleanup_current_path(String::new().into());
    ui.set_cleanup_category_progress(String::new().into());
    ui.set_cleanup_summary(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_cleanup_samples(samples_model(Vec::new()));
    ui.set_cleanup_sample_caption(String::new().into());
    ui.set_cleanup_skipped_text(String::new().into());
}

fn apply_cleanup_categories(
    ui: &AppWindow,
    categories: &[CleanupCategory],
    scan: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    let rows: Vec<CleanupCategoryRow> = categories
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
            CleanupCategoryRow {
                id: category.id.clone().into(),
                title: category.title.clone().into(),
                description: category.description.clone().into(),
                note: result
                    .map(|item| item.note.clone())
                    .unwrap_or_default()
                    .into(),
                safety: category.safety.label().into(),
                size: size.into(),
                files: files.into(),
                skipped: skipped.into(),
                measured: result.is_some(),
                selected: selected.contains(&category.id),
                present,
                sensitive: category.safety == CategorySafety::Sensitive,
            }
        })
        .collect();
    ui.set_cleanup_categories(ModelRc::new(VecModel::from(rows)));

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
    ui.set_cleanup_selection(selection_text.into());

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
    ui.set_cleanup_selected_count(selected_present);
    ui.set_cleanup_selected_total(
        if scan.is_some() {
            format::bytes(selected_bytes)
        } else {
            "—".to_string()
        }
        .into(),
    );
    ui.set_cleanup_selected_files(files_text(selected_files).into());

    let sensitive: Vec<&str> = categories
        .iter()
        .filter(|category| {
            selected.contains(&category.id) && category.safety == CategorySafety::Sensitive
        })
        .map(|category| category.title.as_str())
        .collect();
    let note = if sensitive.is_empty() {
        String::new()
    } else {
        format!(
            "Includes sensitive categories: {}. They can contain private data; review them separately.",
            sensitive.join(", ")
        )
    };
    ui.set_cleanup_sensitive_note(note.into());
}

fn reset_scan_after_cleanup(ui: &AppWindow) {
    ui.set_scan_has_result(false);
    ui.set_scan_last_cancelled(false);
    ui.set_scan_progress(0.0);
    ui.set_scan_status("READY".into());
    ui.set_scan_headline("Ready to scan".into());
    ui.set_scan_detail(
        "Cleanup changed files on disk. Run a new scan to measure the current recoverable space."
            .into(),
    );
    ui.set_scan_total("—".into());
    ui.set_scan_files("—".into());
    ui.set_scan_duration("—".into());
    ui.set_scan_current_category(String::new().into());
    ui.set_scan_current_path(String::new().into());
    ui.set_scan_category_progress(String::new().into());
    ui.set_scan_last_completed("Never".into());
    ui.set_scan_categories(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_reclaimable_text("—".into());
    ui.set_detected_files_text("—".into());
    ui.set_last_scan_text("Rescan needed".into());
}

/// Apply a complete report to both the cleanup workspace and the dashboard.
/// `just_finished` distinguishes a fresh result from one restored at startup.
fn apply_scan_report(ui: &AppWindow, report: &ScanReport, just_finished: bool) {
    let rows = build_scan_rows(&report.categories);
    let measured_anything = !report.categories.is_empty();

    ui.set_scan_categories(ModelRc::new(VecModel::from(rows)));
    ui.set_scan_has_result(report.started_at_unix > 0);
    ui.set_scan_last_cancelled(report.cancelled);
    ui.set_scan_progress(1.0);
    let total_text = if report.cancelled && !measured_anything {
        "—".to_string()
    } else {
        format::bytes(report.total_bytes())
    };
    ui.set_scan_total(total_text.into());
    let files_text = if report.cancelled && !measured_anything {
        "—".to_string()
    } else {
        format::count(report.total_files())
    };
    ui.set_scan_files(files_text.into());
    ui.set_scan_duration(format_duration(report.duration_ms).into());
    ui.set_scan_current_category(String::new().into());
    ui.set_scan_current_path(String::new().into());
    ui.set_scan_category_progress(
        if report.cancelled {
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
        }
        .into(),
    );

    let completed_at = format::local_datetime(report.finished_at_unix);
    ui.set_scan_last_completed(completed_at.clone().into());

    if report.cancelled {
        ui.set_scan_status("SCAN CANCELLED".into());
        ui.set_scan_headline("Scan cancelled".into());
        ui.set_scan_detail(
            if just_finished {
                "You stopped this scan. Every measurement already taken is shown and saved."
            } else {
                "The last scan was cancelled before it finished. Run it again for a complete preview."
            }
            .into(),
        );
    } else {
        ui.set_scan_status("SCAN COMPLETE".into());
        ui.set_scan_headline(
            if just_finished {
                "Scan complete"
            } else {
                "Last scan complete"
            }
            .into(),
        );
        ui.set_scan_detail(
            format!(
                "Measured {} categories at {completed_at}. Review the breakdown below.",
                report.scanned_category_count()
            )
            .into(),
        );
    }

    // Dashboard metrics are only ever real, complete scan results. A cancelled
    // scan keeps its partial measurements in the cleanup workspace, but the
    // dashboard does not present them as the current recoverable total.
    ui.set_reclaimable_text(
        if report.cancelled {
            "—".to_string()
        } else {
            format::bytes(report.total_bytes())
        }
        .into(),
    );
    ui.set_detected_files_text(
        if report.cancelled {
            "—".to_string()
        } else {
            format::count(report.total_files())
        }
        .into(),
    );
    ui.set_last_scan_text(
        if report.started_at_unix == 0 {
            "Never".to_string()
        } else if report.cancelled {
            "Cancelled".to_string()
        } else {
            format::relative_time(report.finished_at_unix, Utc::now().timestamp())
        }
        .into(),
    );
}

fn build_scan_rows(categories: &[CategoryResult]) -> Vec<ScanCategoryRow> {
    categories
        .iter()
        .map(|category| {
            // A root that was interrupted still reports real measurements, so
            // it must not be presented as missing.
            let present = category.roots_scanned > 0 || category.files > 0 || category.bytes > 0;
            let files = match category.files {
                0 => "0 files".to_string(),
                1 => "1 file".to_string(),
                count => format!("{} files", format::count(count)),
            };
            let skipped = if category.skipped > 0 {
                format!(
                    "{} items could not be read and are excluded from the total.",
                    format::count(category.skipped)
                )
            } else {
                String::new()
            };
            ScanCategoryRow {
                title: category.title.clone().into(),
                description: category.description.clone().into(),
                note: category.note.clone().into(),
                safety: category.safety.label().into(),
                size: if present {
                    format::bytes(category.bytes)
                } else {
                    "Not on this PC".to_string()
                }
                .into(),
                files: files.into(),
                skipped: skipped.into(),
                present,
                sensitive: category.safety == CategorySafety::Sensitive,
            }
        })
        .collect()
}

fn samples_model(samples: Vec<String>) -> ModelRc<slint::SharedString> {
    ModelRc::new(VecModel::from(
        samples
            .into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

fn format_duration(milliseconds: u64) -> String {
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

fn persist(ui: &AppWindow, state: &AppState, success_message: &str) {
    match state.settings.save(&state.paths.config_file) {
        Ok(()) => {
            info!(path = %state.paths.config_file.display(), "settings saved");
            ui.set_status_is_error(false);
            ui.set_status_message(success_message.into());
        }
        Err(error) => {
            error!(%error, "failed to save settings");
            report_error(ui, &format!("Could not save settings: {error}"));
        }
    }
}

fn report_error(ui: &AppWindow, message: &str) {
    ui.set_status_is_error(true);
    ui.set_status_message(message.into());
}

fn open_folder(ui: &AppWindow, path: &Path) {
    if !path.is_dir() {
        report_error(ui, &format!("Folder is unavailable: {}", path.display()));
        return;
    }

    match std::process::Command::new("explorer.exe").arg(path).spawn() {
        Ok(_) => info!(path = %path.display(), "opened folder"),
        Err(error) => {
            warn!(path = %path.display(), %error, "could not open folder");
            report_error(ui, &format!("Could not open {}: {error}", path.display()));
        }
    }
}

// -------------------------------------------------------------------------
// Reports
// -------------------------------------------------------------------------

fn report_format_id(format: ReportFormat) -> &'static str {
    match format {
        ReportFormat::Markdown => "markdown",
        ReportFormat::Html => "html",
    }
}

fn build_report_rows(files: &[ReportFile]) -> Vec<ReportRow> {
    files
        .iter()
        .map(|file| ReportRow {
            name: file.name.clone().into(),
            format: file.format.label().into(),
            size: format::bytes(file.bytes).into(),
            when: format::local_datetime(file.modified_unix).into(),
            path: file.path.display().to_string().into(),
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
fn apply_reports_overview(ui: &AppWindow, state: &AppState) {
    let history = HistoryStore::new(state.paths.history_file.clone());
    let total = history.count();
    let records = history.recent(MAX_REPORT_RECORDS);
    let summary = ReportSummary::from_records(&records);
    let last_cleanup = CleanupStore::new(state.paths.data_dir.join("last_cleanup.json")).load();
    let files = ReportStore::new(state.paths.reports_dir.clone()).list();
    let (removed_text, removed_known) = last_cleanup_removed_text(last_cleanup.as_ref());

    ui.set_report_records_text(format::count(total as u64).into());
    ui.set_report_scans_text(format::count(summary.scans).into());
    ui.set_report_removed_known(removed_known);
    ui.set_report_removed_text(removed_text.into());
    ui.set_report_last_cleanup_text(
        last_cleanup
            .as_ref()
            .map(|cleanup| format::local_datetime(cleanup.finished_at_unix))
            .unwrap_or_else(|| "None yet".to_string())
            .into(),
    );
    ui.set_report_saved_text(format::count(files.len() as u64).into());
    ui.set_report_coverage_text(coverage_text(total, records.len()).into());
    ui.set_report_reports_dir(state.paths.reports_dir.display().to_string().into());
    ui.set_report_has_reports(!files.is_empty());
    ui.set_report_format(report_format_id(state.report_format).into());
    ui.set_report_rows(ModelRc::new(VecModel::from(build_report_rows(&files))));
}

struct ReportJob {
    format: ReportFormat,
    app_version: String,
    portable: bool,
    data_dir: PathBuf,
    history_file: PathBuf,
    reports_dir: PathBuf,
}

fn spawn_report_generate(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    job: ReportJob,
) {
    thread::spawn(move || {
        let ReportJob {
            format,
            app_version,
            portable,
            data_dir,
            history_file,
            reports_dir,
        } = job;

        let history = HistoryStore::new(history_file);
        let total_records = history.count();
        let records = history.recent(MAX_REPORT_RECORDS);
        let last_cleanup = CleanupStore::new(data_dir.join("last_cleanup.json")).load();
        let generated_at_unix = Utc::now().timestamp();

        let input = ReportInput {
            app_version: &app_version,
            portable,
            generated_at_unix,
            total_records,
            records: &records,
            last_cleanup: last_cleanup.as_ref(),
        };
        let contents = report::render(format, &input);
        let result = ReportStore::new(reports_dir).write(format, &contents, generated_at_unix);

        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                {
                    let mut state = lock_state(&state);
                    state.report_busy = false;
                }
                ui.set_report_generating(false);

                match result {
                    Ok(file) => {
                        ui.set_report_status("READY".into());
                        ui.set_report_last_generated(
                            format!("Saved {} ({}).", file.name, file.format.label()).into(),
                        );
                        ui.set_status_is_error(false);
                        ui.set_status_message(
                            format!("Report saved to {}", file.path.display()).into(),
                        );
                        info!(path = %file.path.display(), "report generated");
                    }
                    Err(error) => {
                        ui.set_report_status("ERROR".into());
                        ui.set_report_last_generated(String::new().into());
                        report_error(&ui, &format!("Could not generate the report: {error}"));
                        warn!(%error, "report generation failed");
                    }
                }

                let state = lock_state(&state);
                apply_reports_overview(&ui, &state);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the generated report");
        }
    });
}

/// Open a report through its file association, but only when the resolved path
/// is a ClearWin report inside the reports folder.
fn open_report_file(ui: &AppWindow, reports_dir: &Path, requested: &str) {
    let canonical_dir = match fs::canonicalize(reports_dir) {
        Ok(path) => path,
        Err(error) => {
            warn!(path = %reports_dir.display(), %error, "reports folder is unavailable");
            report_error(
                ui,
                &format!("Reports folder is unavailable: {}", reports_dir.display()),
            );
            return;
        }
    };

    let canonical = match fs::canonicalize(Path::new(requested)) {
        Ok(path) => path,
        Err(error) => {
            warn!(path = requested, %error, "could not resolve report path");
            report_error(ui, "That report is no longer available. Refresh the list.");
            return;
        }
    };

    let name = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !canonical.starts_with(&canonical_dir)
        || !name.starts_with(REPORT_PREFIX)
        || !canonical.is_file()
    {
        report_error(ui, "That file is not a ClearWin report.");
        return;
    }

    match std::process::Command::new("cmd")
        .arg("/C")
        .arg("start")
        .arg("")
        .arg(&canonical)
        .spawn()
    {
        Ok(_) => {
            info!(path = %canonical.display(), "opened report");
            ui.set_status_is_error(false);
            ui.set_status_message(format!("Opened {}", canonical.display()).into());
        }
        Err(error) => {
            warn!(path = %canonical.display(), %error, "could not open report");
            report_error(ui, &format!("Could not open the report: {error}"));
        }
    }
}

// -------------------------------------------------------------------------
// Disk analyzer
// -------------------------------------------------------------------------

fn analyzer_shortcuts() -> Vec<AnalyzerShortcutRow> {
    let mut rows = Vec::new();
    let profile = env::var_os("USERPROFILE").map(PathBuf::from);

    if let Some(profile) = &profile {
        rows.push(analyzer_shortcut("home", "Home folder", profile.clone()));
        rows.push(analyzer_shortcut(
            "desktop",
            "Desktop",
            profile.join("Desktop"),
        ));
        rows.push(analyzer_shortcut(
            "documents",
            "Documents",
            profile.join("Documents"),
        ));
        rows.push(analyzer_shortcut(
            "downloads",
            "Downloads",
            profile.join("Downloads"),
        ));
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        rows.push(analyzer_shortcut(
            "local",
            "Local application data",
            PathBuf::from(local),
        ));
    }
    if let Some(program_files) = env::var_os("ProgramFiles") {
        rows.push(analyzer_shortcut(
            "program-files",
            "Program Files",
            PathBuf::from(program_files),
        ));
    }
    if let Some(windows) = env::var_os("SystemRoot") {
        rows.push(analyzer_shortcut(
            "windows",
            "Windows",
            PathBuf::from(windows),
        ));
    }

    rows
}

fn analyzer_shortcut(key: &str, label: &str, path: PathBuf) -> AnalyzerShortcutRow {
    let available = path.is_dir();
    AnalyzerShortcutRow {
        key: key.into(),
        label: label.into(),
        path: scanner::display_path(&path).into(),
        available,
    }
}

fn apply_analyzer_shortcuts(ui: &AppWindow) {
    ui.set_analyzer_shortcuts(ModelRc::new(VecModel::from(analyzer_shortcuts())));
}

fn reset_analyzer_to_idle(ui: &AppWindow) {
    ui.set_analyzer_running(false);
    ui.set_analyzer_has_report(false);
    ui.set_analyzer_cancelled(false);
    ui.set_analyzer_can_up(false);
    ui.set_analyzer_status("READY".into());
    ui.set_analyzer_headline("See what is using your disk".into());
    ui.set_analyzer_detail(
        "Choose a starting folder. ClearWin measures real file sizes and never changes anything."
            .into(),
    );
    ui.set_analyzer_root_path("—".into());
    ui.set_analyzer_current_path(String::new().into());
    ui.set_analyzer_total("—".into());
    ui.set_analyzer_file_total("—".into());
    ui.set_analyzer_skipped("—".into());
    ui.set_analyzer_duration("—".into());
    ui.set_analyzer_loose_text(String::new().into());
    ui.set_analyzer_folder_note(String::new().into());
    ui.set_analyzer_skipped_text(String::new().into());
    ui.set_analyzer_folders(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_analyzer_files(ModelRc::new(VecModel::from(Vec::new())));
}

fn analyzer_root_for_key(key: &str) -> Option<PathBuf> {
    if let Some(mount) = key.strip_prefix("volume:") {
        return (!mount.trim().is_empty()).then(|| PathBuf::from(mount));
    }

    let profile = env::var_os("USERPROFILE").map(PathBuf::from);
    match key {
        "home" => profile,
        "desktop" => profile.map(|path| path.join("Desktop")),
        "documents" => profile.map(|path| path.join("Documents")),
        "downloads" => profile.map(|path| path.join("Downloads")),
        "local" => env::var_os("LOCALAPPDATA").map(PathBuf::from),
        "program-files" => env::var_os("ProgramFiles").map(PathBuf::from),
        "windows" => env::var_os("SystemRoot").map(PathBuf::from),
        _ => None,
    }
}

fn start_analyzer(ui: &AppWindow, state: &Arc<Mutex<AppState>>, root: PathBuf) {
    let prepared = {
        let mut state = lock_state(state);
        if state.analyzer_running {
            return;
        }
        if state.scan_running || state.cleanup_busy || state.browser_busy || state.app_busy {
            drop(state);
            report_error(
                ui,
                "Wait for the current scan, preview, or cleanup to finish before analyzing a folder.",
            );
            return;
        }
        state.analyzer_running = true;
        state.analyzer_cancel.store(false, Ordering::SeqCst);
        state.analyzer_root = Some(root.clone());
        Arc::clone(&state.analyzer_cancel)
    };

    ui.set_analyzer_running(true);
    ui.set_analyzer_has_report(false);
    ui.set_analyzer_cancelled(false);
    ui.set_analyzer_can_up(false);
    ui.set_analyzer_status("MEASURING".into());
    ui.set_analyzer_headline(format!("Measuring {}", analyzer_display_name(&root)).into());
    ui.set_analyzer_detail(
        "Read-only traversal. Junctions and symbolic links are not followed. You can cancel at any time."
            .into(),
    );
    ui.set_analyzer_root_path(scanner::display_path(&root).into());
    ui.set_analyzer_current_path(String::new().into());
    ui.set_analyzer_total(format::bytes(0).into());
    ui.set_analyzer_file_total("0".into());
    ui.set_analyzer_skipped("0".into());
    ui.set_analyzer_duration("—".into());
    ui.set_analyzer_loose_text(String::new().into());
    ui.set_analyzer_folder_note(String::new().into());
    ui.set_analyzer_skipped_text(String::new().into());
    ui.set_analyzer_folders(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_analyzer_files(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_status_is_error(false);
    ui.set_status_message("Analyzing a folder. Nothing is being modified.".into());

    spawn_analyzer(ui.as_weak(), Arc::clone(state), root, prepared);
}

fn analyzer_display_name(root: &Path) -> String {
    match root.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => scanner::display_path(root),
    }
}

fn spawn_analyzer(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    root: PathBuf,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let result = disk::analyze(&root, &cancel, |progress| {
            let progress = progress.clone();
            let weak = weak.clone();
            let dispatch = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_analyzer_progress(&ui, &progress);
                }
            });
            if let Err(error) = dispatch {
                warn!(%error, "could not deliver disk analysis progress");
            }
        })
        .map_err(|error| error.to_string());

        let weak = weak.clone();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_analyzer(&ui, &state, result);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the finished disk analysis");
        }
    });
}

fn apply_analyzer_progress(ui: &AppWindow, progress: &AnalyzeProgress) {
    ui.set_analyzer_running(true);
    ui.set_analyzer_total(format::bytes(progress.bytes).into());
    ui.set_analyzer_file_total(format::count(progress.files).into());
    ui.set_analyzer_current_path(progress.current_path.clone().into());
}

fn finish_analyzer(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    result: std::result::Result<AnalyzeReport, String>,
) {
    {
        let mut state = lock_state(state);
        state.analyzer_running = false;
        state.analyzer_cancel.store(false, Ordering::SeqCst);
        if let Ok(report) = &result {
            state.analyzer_report = Some(report.clone());
        }
    }

    ui.set_analyzer_running(false);
    match result {
        Ok(report) => {
            apply_analyzer_report(ui, &report);
            ui.set_analyzer_status(if report.cancelled {
                "CANCELLED".into()
            } else {
                "COMPLETE".into()
            });
            ui.set_analyzer_headline(
                if report.cancelled {
                    format!(
                        "Analysis stopped after {}",
                        format::bytes(report.total_bytes)
                    )
                } else {
                    format!("{} measured", format::bytes(report.total_bytes))
                }
                .into(),
            );
            ui.set_analyzer_detail(
                if report.cancelled {
                    "The partial result below contains only files that were actually measured. Nothing was modified."
                } else {
                    "Every value came from readable files. Click a folder to analyze it, or a large file to open its containing folder."
                }
                .into(),
            );
            ui.set_status_is_error(false);
            if report.cancelled {
                ui.set_status_message(
                    format!(
                        "Analysis cancelled. Kept {} from {} files.",
                        format::bytes(report.total_bytes),
                        format::count(report.total_files)
                    )
                    .into(),
                );
            } else {
                ui.set_status_message(
                    format!(
                        "Analysis complete: {} in {} files.",
                        format::bytes(report.total_bytes),
                        format::count(report.total_files)
                    )
                    .into(),
                );
            }
            info!(
                root = %report.root.display(),
                bytes = report.total_bytes,
                files = report.total_files,
                skipped = report.skipped,
                cancelled = report.cancelled,
                duration_ms = report.duration_ms,
                "disk analysis finished"
            );
        }
        Err(error) => {
            {
                let mut state = lock_state(state);
                state.analyzer_report = None;
            }
            ui.set_analyzer_has_report(false);
            ui.set_analyzer_can_up(false);
            ui.set_analyzer_status("ERROR".into());
            ui.set_analyzer_headline("Analysis failed".into());
            ui.set_analyzer_detail(error.clone().into());
            ui.set_analyzer_folders(ModelRc::new(VecModel::from(Vec::new())));
            ui.set_analyzer_files(ModelRc::new(VecModel::from(Vec::new())));
            report_error(ui, &error);
        }
    }
}

fn apply_analyzer_report(ui: &AppWindow, report: &AnalyzeReport) {
    ui.set_analyzer_has_report(true);
    ui.set_analyzer_cancelled(report.cancelled);
    ui.set_analyzer_can_up(report.root.parent().is_some());
    ui.set_analyzer_root_path(report.root_text().into());
    ui.set_analyzer_current_path(String::new().into());
    ui.set_analyzer_total(format::bytes(report.total_bytes).into());
    ui.set_analyzer_file_total(format::count(report.total_files).into());
    ui.set_analyzer_skipped(format::count(report.skipped).into());
    ui.set_analyzer_duration(report.duration_text().into());

    let loose = if report.loose_files > 0 {
        format!("{} directly in this folder", files_text(report.loose_files))
    } else {
        String::new()
    };
    ui.set_analyzer_loose_text(loose.into());

    let folder_note = if report.folder_count > report.folders.len() {
        format!(
            "Showing the largest {} of {} folders. Analyze a folder to see its own contents.",
            report.folders.len(),
            report.folder_count
        )
    } else {
        String::new()
    };
    ui.set_analyzer_folder_note(folder_note.into());

    let skipped_text = match report.skipped {
        0 => String::new(),
        1 => "1 item could not be read and is excluded from the totals. It was left untouched."
            .to_string(),
        skipped => format!(
            "{} items could not be read and are excluded from the totals. They were left untouched.",
            format::count(skipped)
        ),
    };
    ui.set_analyzer_skipped_text(skipped_text.into());

    ui.set_analyzer_folders(ModelRc::new(VecModel::from(build_analyzer_folders(report))));
    ui.set_analyzer_files(ModelRc::new(VecModel::from(build_analyzer_files(report))));
}

fn build_analyzer_folders(report: &AnalyzeReport) -> Vec<AnalyzerFolderRow> {
    report
        .folders
        .iter()
        .map(|folder| {
            let percent = format::percent(folder.bytes, report.total_bytes);
            AnalyzerFolderRow {
                name: folder.name.clone().into(),
                path: scanner::display_path(&folder.path).into(),
                size: format::bytes(folder.bytes).into(),
                files: files_text(folder.files).into(),
                share: (percent / 100.0).clamp(0.0, 1.0),
                share_text: format!("{percent:.1}% of measured").into(),
            }
        })
        .collect()
}

fn build_analyzer_files(report: &AnalyzeReport) -> Vec<AnalyzerFileRow> {
    report
        .large_files
        .iter()
        .map(|file| AnalyzerFileRow {
            path: scanner::display_path(&file.path).into(),
            name: file
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| scanner::display_path(&file.path))
                .into(),
            folder: file
                .path
                .parent()
                .map(scanner::display_path)
                .unwrap_or_default()
                .into(),
            size: format::bytes(file.bytes).into(),
            modified: file
                .modified_unix
                .map(format::local_datetime)
                .unwrap_or_else(|| "—".to_string())
                .into(),
        })
        .collect()
}

// -------------------------------------------------------------------------
// Startup inspection and explicit enable/disable
// -------------------------------------------------------------------------

fn reset_startup_to_idle(ui: &AppWindow) {
    ui.set_startup_loading(false);
    ui.set_startup_loaded(false);
    ui.set_startup_busy(false);
    ui.set_startup_confirming(false);
    ui.set_startup_status("READY".into());
    ui.set_startup_detail(
        "Review what starts with Windows. ClearWin never removes an entry.".into(),
    );
    ui.set_startup_headline("Reading startup entries".into());
    ui.set_startup_entry_count(0);
    ui.set_startup_enabled_count(0);
    ui.set_startup_disabled_count(0);
    ui.set_startup_entry_total("—".into());
    ui.set_startup_enabled_total("—".into());
    ui.set_startup_disabled_total("—".into());
    ui.set_startup_summary(String::new().into());
    ui.set_startup_warning(String::new().into());
    ui.set_startup_pending_title(String::new().into());
    ui.set_startup_pending_detail(String::new().into());
    ui.set_startup_pending_action("Disable".into());
    ui.set_startup_rows(ModelRc::new(VecModel::from(Vec::new())));
}

fn spawn_startup_detect(weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>) {
    {
        let mut state = lock_state(&state);
        if state.startup_loading || state.startup_busy {
            return;
        }
        state.startup_loading = true;
    }

    if let Some(ui) = weak.upgrade() {
        ui.set_startup_loading(true);
        ui.set_startup_status("READING".into());
        ui.set_startup_headline("Reading startup entries".into());
        ui.set_startup_detail(
            "Reading both Run keys and both Startup folders. Nothing is changed.".into(),
        );
    }

    thread::spawn(move || {
        let report = startup::detect();
        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_startup_detect(&ui, &state, report);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver startup entries");
        }
    });
}

fn finish_startup_detect(ui: &AppWindow, state: &Arc<Mutex<AppState>>, report: StartupReport) {
    {
        let mut state = lock_state(state);
        state.startup_loading = false;
        state.startup_entries = report.entries.clone();
        state.startup_warnings = report.warnings.clone();
    }

    ui.set_startup_loading(false);
    apply_startup_overview(ui, &report.entries, &report.warnings, true);
    ui.set_startup_status("READY".into());
    ui.set_startup_headline(startup_headline(report.entries.len()).into());
    ui.set_startup_detail(
        format!(
            "{} enabled and {} disabled. Changes take effect the next time you sign in.",
            format::count(report.enabled_count() as u64),
            format::count(report.disabled_count() as u64)
        )
        .into(),
    );

    if report.warnings.is_empty() {
        ui.set_status_is_error(false);
        ui.set_status_message(
            format!(
                "Startup inspection complete: {} entries.",
                format::count(report.entries.len() as u64)
            )
            .into(),
        );
    } else {
        ui.set_status_is_error(false);
        ui.set_status_message("Startup entries loaded with warnings. See the Startup page.".into());
    }

    info!(
        entries = report.entries.len(),
        enabled = report.enabled_count(),
        warnings = report.warnings.len(),
        "startup inspection finished"
    );
}

fn apply_startup_overview(
    ui: &AppWindow,
    entries: &[StartupEntry],
    warnings: &[String],
    loaded: bool,
) {
    let enabled = entries.iter().filter(|entry| entry.enabled).count();
    let disabled = entries.len().saturating_sub(enabled);

    ui.set_startup_entry_count(entries.len() as i32);
    ui.set_startup_enabled_count(enabled as i32);
    ui.set_startup_disabled_count(disabled as i32);
    ui.set_startup_entry_total(format::count(entries.len() as u64).into());
    ui.set_startup_enabled_total(format::count(enabled as u64).into());
    ui.set_startup_disabled_total(format::count(disabled as u64).into());
    ui.set_startup_summary(
        format!(
            "{} enabled · {} disabled · Run keys and Startup folders only",
            format::count(enabled as u64),
            format::count(disabled as u64)
        )
        .into(),
    );
    ui.set_startup_warning(warnings.join(" ").into());
    ui.set_startup_loaded(loaded);
    ui.set_startup_rows(ModelRc::new(VecModel::from(
        entries.iter().map(startup_row).collect::<Vec<_>>(),
    )));
}

fn startup_headline(count: usize) -> String {
    match count {
        0 => "No startup entries found".to_string(),
        1 => "1 startup entry found".to_string(),
        count => format!("{} startup entries found", format::count(count as u64)),
    }
}

fn startup_row(entry: &StartupEntry) -> StartupRow {
    StartupRow {
        id: entry.id.clone().into(),
        name: entry.name.clone().into(),
        publisher: entry.publisher.clone().unwrap_or_default().into(),
        description: entry.description.clone().unwrap_or_default().into(),
        location: entry.location.clone().into(),
        command: entry.command.clone().into(),
        source: entry.source.label().into(),
        scope: entry.source.scope().into(),
        status: if entry.enabled { "ENABLED" } else { "DISABLED" }.into(),
        enabled: entry.enabled,
        note: entry.note.clone().unwrap_or_default().into(),
    }
}

fn request_startup_toggle(ui: &AppWindow, state: &Arc<Mutex<AppState>>, id: &str) {
    let entry = {
        let state = lock_state(state);
        if state.startup_loading || state.startup_busy {
            return;
        }
        state
            .startup_entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
    };
    let Some(entry) = entry else {
        report_error(
            ui,
            "That startup entry is no longer available. Refresh the list.",
        );
        return;
    };

    {
        let mut state = lock_state(state);
        state.startup_pending = Some(entry.id.clone());
    }

    let action = if entry.enabled { "Disable" } else { "Enable" };
    let pending_detail = if entry.source.scope() == "MACHINE" {
        "This is a machine-wide entry, so Windows may require administrator permission. ClearWin writes only the StartupApproved status that Windows Task Manager uses. The startup entry itself is not removed. The change takes effect the next time you sign in."
    } else {
        "ClearWin writes only the StartupApproved status that Windows Task Manager uses. The startup entry itself is not removed. The change takes effect the next time you sign in."
    };
    ui.set_startup_confirming(true);
    ui.set_startup_pending_title(format!("{action} “{}”?", entry.name).into());
    ui.set_startup_pending_action(action.into());
    ui.set_startup_pending_detail(pending_detail.into());
    ui.set_status_is_error(false);
    ui.set_status_message(
        "Review the startup change. Nothing is modified until you approve it.".into(),
    );
}

fn start_startup_change(ui: &AppWindow, state: &Arc<Mutex<AppState>>) {
    let entry = {
        let mut state = lock_state(state);
        if state.startup_busy {
            return;
        }
        let Some(id) = state.startup_pending.clone() else {
            drop(state);
            report_error(ui, "Choose a startup entry to change first.");
            return;
        };
        let Some(entry) = state
            .startup_entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
        else {
            drop(state);
            report_error(
                ui,
                "That startup entry is no longer available. Refresh the list.",
            );
            return;
        };
        state.startup_busy = true;
        entry
    };

    let action = if entry.enabled {
        "Disabling"
    } else {
        "Enabling"
    };
    ui.set_startup_busy(true);
    ui.set_startup_confirming(false);
    ui.set_startup_status("APPLYING".into());
    ui.set_startup_headline(format!("{action} “{}”…", entry.name).into());
    ui.set_startup_detail(
        "Writing only the StartupApproved status, then reading it back to confirm.".into(),
    );
    ui.set_status_is_error(false);
    ui.set_status_message("Applying the startup change. No startup entry is being removed.".into());

    spawn_startup_change(ui.as_weak(), Arc::clone(state), entry);
}

fn spawn_startup_change(
    weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    entry: StartupEntry,
) {
    thread::spawn(move || {
        let enable = !entry.enabled;
        let outcome = startup::set_enabled(&entry, enable).map_err(|error| error.to_string());
        let report = startup::detect();

        let (history_file, paths) = {
            let state = lock_state(&state);
            (state.paths.history_file.clone(), state.paths.clone())
        };

        let detail = match &outcome {
            Ok(()) => format!("{} · {}", entry.name, entry.source.label()),
            Err(error) => format!("{} · {} · {error}", entry.name, entry.source.label()),
        };
        let mut record = OperationRecord::new(
            OperationKind::StartupChange,
            if enable {
                "Startup entry enabled"
            } else {
                "Startup entry disabled"
            },
            detail,
            0,
            0,
            outcome.is_ok(),
        );
        record.cancelled = false;
        if let Err(error) = HistoryStore::new(history_file).append(&record) {
            warn!(%error, "could not append the startup change journal entry");
        }

        let dispatch = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                finish_startup_change(&ui, &state, &entry, enable, outcome, report, &paths);
            }
        });
        if let Err(error) = dispatch {
            error!(%error, "could not deliver the startup change result");
        }
    });
}

fn finish_startup_change(
    ui: &AppWindow,
    state: &Arc<Mutex<AppState>>,
    entry: &StartupEntry,
    enabled: bool,
    outcome: std::result::Result<(), String>,
    report: StartupReport,
    paths: &AppPaths,
) {
    {
        let mut state = lock_state(state);
        state.startup_busy = false;
        state.startup_pending = None;
        state.startup_entries = report.entries.clone();
        state.startup_warnings = report.warnings.clone();
    }

    ui.set_startup_busy(false);
    ui.set_startup_confirming(false);
    ui.set_startup_pending_title(String::new().into());
    ui.set_startup_pending_detail(String::new().into());
    ui.set_startup_pending_action("Disable".into());
    apply_startup_overview(ui, &report.entries, &report.warnings, true);
    apply_activity(ui, paths, 6);

    match outcome {
        Ok(()) => {
            ui.set_startup_status("READY".into());
            ui.set_startup_headline(startup_headline(report.entries.len()).into());
            ui.set_startup_detail(
                format!(
                    "“{}” was {}. The change takes effect the next time you sign in.",
                    entry.name,
                    if enabled { "enabled" } else { "disabled" }
                )
                .into(),
            );
            ui.set_status_is_error(false);
            ui.set_status_message(
                format!(
                    "Startup entry {}: {}",
                    if enabled { "enabled" } else { "disabled" },
                    entry.name
                )
                .into(),
            );
            info!(
                entry = %entry.name,
                enabled,
                "startup entry status changed"
            );
        }
        Err(error) => {
            ui.set_startup_status("CHANGE FAILED".into());
            ui.set_startup_headline(startup_headline(report.entries.len()).into());
            ui.set_startup_detail(
                "The startup status was not changed. The list below was read again from Windows."
                    .into(),
            );
            let warning = if report.warnings.is_empty() {
                error.clone()
            } else {
                format!("{error} {}", report.warnings.join(" "))
            };
            ui.set_startup_warning(warning.into());
            report_error(ui, &error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::apps::AppKind;
    use clearwin_core::browsers::{BrowserKind, BrowserProfile};
    use clearwin_core::cleaner::SkipReason;
    use clearwin_core::disk::{FolderUsage, LargeFile};
    use clearwin_core::startup::StartupSource;

    fn browser_install(browser: BrowserKind, running: bool, profiles: &[&str]) -> BrowserInstall {
        BrowserInstall {
            browser,
            installed: true,
            running,
            profiles: profiles
                .iter()
                .map(|id| BrowserProfile {
                    id: (*id).to_string(),
                    browser,
                    name: (*id).to_string(),
                    directory: (*id).to_string(),
                    cache_roots: vec![Path::new("C:\\fixture").join(id).join("Cache")],
                })
                .collect(),
        }
    }

    fn app_install(app: AppKind, running: bool, roots: &[&str]) -> AppInstall {
        AppInstall {
            app,
            installed: true,
            running,
            cache_roots: roots
                .iter()
                .map(|root| Path::new("C:\\fixture").join(root))
                .collect(),
        }
    }

    fn category(roots_scanned: u64, files: u64, bytes: u64) -> CategoryResult {
        CategoryResult {
            id: "test".into(),
            title: "Test category".into(),
            description: String::new(),
            note: String::new(),
            safety: CategorySafety::Safe,
            bytes,
            files,
            skipped: 0,
            roots_scanned,
        }
    }

    fn planned(
        title: &str,
        safety: CategorySafety,
        roots_scanned: u64,
        files: u64,
        bytes: u64,
        skipped: u64,
    ) -> PlannedCategory {
        PlannedCategory {
            id: title.to_lowercase(),
            title: title.into(),
            safety,
            roots_scanned,
            roots_skipped: 0,
            files,
            bytes,
            skipped,
        }
    }

    #[test]
    fn interrupted_category_keeps_its_measurements() {
        let rows = build_scan_rows(&[category(0, 10, 20)]);
        assert!(rows[0].present);
        assert_eq!(rows[0].size.to_string(), "20 B");
        assert_eq!(rows[0].files.to_string(), "10 files");
    }

    #[test]
    fn missing_category_is_explained() {
        let rows = build_scan_rows(&[category(0, 0, 0)]);
        assert!(!rows[0].present);
        assert_eq!(rows[0].size.to_string(), "Not on this PC");
        assert_eq!(rows[0].files.to_string(), "0 files");
    }

    #[test]
    fn formats_scan_durations() {
        assert_eq!(format_duration(84), "84 ms");
        assert_eq!(format_duration(1_500), "1.5 s");
        assert_eq!(format_duration(65_000), "1m 5s");
    }

    #[test]
    fn plan_summary_distinguishes_missing_and_skipped_categories() {
        let rows = build_plan_summary(&[
            planned("Missing", CategorySafety::Safe, 0, 0, 0, 0),
            planned(
                "Your temporary files",
                CategorySafety::Safe,
                1,
                3,
                2 * 1024 * 1024,
                2,
            ),
            planned("Crash dumps", CategorySafety::Sensitive, 1, 0, 0, 0),
        ]);

        assert!(!rows[0].present);
        assert_eq!(rows[0].size.to_string(), "—");
        assert_eq!(rows[0].note.to_string(), "Not on this PC");
        assert_eq!(rows[0].files.to_string(), "0 files");

        assert!(rows[1].present);
        assert_eq!(rows[1].size.to_string(), "2.00 MB");
        assert_eq!(rows[1].files.to_string(), "3 files");
        assert_eq!(rows[1].note.to_string(), "2 skipped");
        assert!(!rows[1].sensitive);

        assert!(rows[2].present);
        assert!(rows[2].sensitive);
        assert_eq!(rows[2].safety.to_string(), "SENSITIVE");
        assert_eq!(rows[2].note.to_string(), "");
    }

    #[test]
    fn report_summary_marks_skipped_categories_present() {
        let rows = build_report_summary(&[CleanupCategoryResult {
            id: "user-temp".into(),
            title: "Your temporary files".into(),
            safety: CategorySafety::Safe,
            files: 0,
            bytes: 0,
            skipped: 6,
        }]);

        assert!(rows[0].present);
        assert_eq!(rows[0].files.to_string(), "0 files");
        assert_eq!(rows[0].size.to_string(), "0 B");
        assert_eq!(rows[0].note.to_string(), "6 skipped");
    }

    #[test]
    fn skip_text_lists_real_reasons_and_omits_empty_counts() {
        let counts = [
            SkipCount {
                reason: SkipReason::ReadOnly,
                count: 1,
            },
            SkipCount {
                reason: SkipReason::InUse,
                count: 2,
            },
            SkipCount {
                reason: SkipReason::Changed,
                count: 0,
            },
        ];
        assert_eq!(
            skip_text("Preview", &counts),
            "Preview skipped 3 items: 1 read-only, 2 in use by another app."
        );
        assert_eq!(skip_text("Cleanup", &[]), "");
    }

    #[test]
    fn sample_captions_reflect_real_counts() {
        assert_eq!(plan_sample_caption(0, 0), "");
        assert_eq!(plan_sample_caption(1, 1), "All 1 file in this preview:");
        assert_eq!(plan_sample_caption(5, 5), "All 5 files in this preview:");
        assert_eq!(
            plan_sample_caption(1_260, 8),
            "Showing 8 of 1,260 files in this preview:"
        );
        assert_eq!(files_text(0), "0 files");
        assert_eq!(files_text(1), "1 file");
        assert_eq!(files_text(12_345), "12,345 files");
    }

    #[test]
    fn browser_categories_only_include_selected_profiles() {
        let installs = vec![
            browser_install(
                BrowserKind::Chrome,
                false,
                &["chrome:Default", "chrome:Work"],
            ),
            browser_install(BrowserKind::Edge, false, &["edge:Default"]),
        ];

        let all = browser_categories(&installs, None);
        assert_eq!(
            all.iter()
                .map(|category| category.id.as_str())
                .collect::<Vec<_>>(),
            vec!["chrome:Default", "chrome:Work", "edge:Default"]
        );
        assert!(
            all.iter()
                .all(|category| category.safety == CategorySafety::Safe)
        );
        assert!(all.iter().all(|category| !category.roots.is_empty()));

        let selected = HashSet::from(["chrome:Work".to_string()]);
        let only_selected = browser_categories(&installs, Some(&selected));
        assert_eq!(only_selected.len(), 1);
        assert_eq!(only_selected[0].id, "chrome:Work");
        assert_eq!(only_selected[0].title, "Chrome · chrome:Work");
    }

    #[test]
    fn running_browsers_are_reported_only_for_selected_profiles() {
        let installs = vec![
            browser_install(BrowserKind::Chrome, true, &["chrome:Default"]),
            browser_install(BrowserKind::Edge, true, &["edge:Default"]),
            browser_install(BrowserKind::Firefox, false, &["firefox:default"]),
        ];
        let running = HashSet::from([
            "chrome.exe".to_string(),
            "msedge.exe".to_string(),
            "firefox.exe".to_string(),
        ]);

        let both = HashSet::from(["chrome:Default".to_string(), "edge:Default".to_string()]);
        assert_eq!(
            selected_running_browsers(&installs, &both, &running),
            vec!["Chrome", "Edge"]
        );

        let only_chrome = HashSet::from(["chrome:Default".to_string()]);
        assert_eq!(
            selected_running_browsers(&installs, &only_chrome, &running),
            vec!["Chrome"]
        );

        let none = HashSet::new();
        assert!(selected_running_browsers(&installs, &none, &running).is_empty());
    }

    #[test]
    fn browser_rows_describe_real_detection_state() {
        let ready = browser_install(BrowserKind::Chrome, false, &["chrome:Default"]);
        let row = browser_row(&ready);
        assert_eq!(row.name, "Google Chrome");
        assert_eq!(row.status, "READY");
        assert_eq!(row.profiles, "1 profile");
        assert!(row.detail.starts_with("1 profile · "));
        assert!(row.detail.ends_with("cache folders"));
        assert!(row.installed && !row.running);

        let running = browser_install(BrowserKind::Edge, true, &["edge:Default"]);
        let row = browser_row(&running);
        assert_eq!(row.status, "RUNNING");
        assert_eq!(row.detail, "Close it before removing cache files.");
        assert!(row.running);

        let no_cache = browser_install(BrowserKind::Firefox, false, &[]);
        let row = browser_row(&no_cache);
        assert_eq!(row.status, "NO CACHE");
        assert_eq!(row.profiles, "No cache profiles");
        assert_eq!(row.detail, "No supported cache folders were found.");

        let missing = BrowserInstall {
            browser: BrowserKind::Chrome,
            installed: false,
            running: false,
            profiles: Vec::new(),
        };
        let row = browser_row(&missing);
        assert_eq!(row.status, "NOT FOUND");
        assert_eq!(
            row.detail,
            "No profile data in the standard per-user location."
        );
        assert!(!row.installed);
    }

    #[test]
    fn browser_selection_text_reports_real_counts() {
        assert_eq!(
            browser_selection_text(0, 0),
            "No browser cache profiles detected"
        );
        assert_eq!(browser_selection_text(0, 3), "No cache folders selected");
        assert_eq!(
            browser_selection_text(2, 3),
            "2 of 3 detected profiles selected · cache only"
        );
        assert_eq!(
            browser_selection_text(1, 1),
            "1 of 1 detected profiles selected · cache only"
        );
    }

    #[test]
    fn running_browser_note_names_only_browsers_with_cache_profiles() {
        let installs = vec![
            browser_install(BrowserKind::Chrome, true, &["chrome:Default"]),
            browser_install(BrowserKind::Edge, false, &["edge:Default"]),
            browser_install(BrowserKind::Firefox, true, &[]),
        ];
        assert_eq!(
            browser_running_note(&installs),
            "Running now: Chrome. Their profiles stay unselectable until the browser is closed."
        );

        let idle = vec![browser_install(
            BrowserKind::Chrome,
            false,
            &["chrome:Default"],
        )];
        assert_eq!(browser_running_note(&idle), "");
    }

    #[test]
    fn app_categories_only_include_selected_applications() {
        let installs = vec![
            app_install(AppKind::Discord, false, &["Cache", "GPUCache"]),
            app_install(AppKind::Steam, false, &["appcache/httpcache"]),
            app_install(AppKind::Telegram, false, &[]),
        ];

        let all = app_categories(&installs, None);
        assert_eq!(
            all.iter()
                .map(|category| category.id.as_str())
                .collect::<Vec<_>>(),
            vec!["app:discord", "app:steam"]
        );
        assert!(
            all.iter()
                .all(|category| category.safety == CategorySafety::Safe)
        );
        assert!(all.iter().all(|category| !category.roots.is_empty()));

        let selected = HashSet::from(["app:steam".to_string()]);
        let only_selected = app_categories(&installs, Some(&selected));
        assert_eq!(only_selected.len(), 1);
        assert_eq!(only_selected[0].id, "app:steam");
        assert_eq!(only_selected[0].title, "Steam");
    }

    #[test]
    fn running_apps_are_reported_only_for_selected_applications() {
        let installs = vec![
            app_install(AppKind::Discord, true, &["Cache"]),
            app_install(AppKind::Steam, true, &["appcache/httpcache"]),
            app_install(AppKind::Telegram, false, &["tdata/user_data/cache"]),
        ];
        let running = HashSet::from([
            "discord.exe".to_string(),
            "steamwebhelper.exe".to_string(),
            "telegram.exe".to_string(),
        ]);

        let both = HashSet::from(["app:discord".to_string(), "app:steam".to_string()]);
        assert_eq!(
            selected_running_apps(&installs, &both, &running),
            vec!["Discord", "Steam"]
        );

        let only_discord = HashSet::from(["app:discord".to_string()]);
        assert_eq!(
            selected_running_apps(&installs, &only_discord, &running),
            vec!["Discord"]
        );

        let none = HashSet::new();
        assert!(selected_running_apps(&installs, &none, &running).is_empty());
    }

    #[test]
    fn app_rows_describe_real_detection_state() {
        let selected = HashSet::from(["app:discord".to_string()]);
        let ready = app_install(AppKind::Discord, false, &["Cache", "GPUCache"]);
        let row = app_row(&ready, None, &selected);
        assert_eq!(row.name, "Discord");
        assert_eq!(row.status, "READY");
        assert_eq!(row.detail, "2 cache folders · Cache · GPUCache");
        assert_eq!(row.size, "Not measured");
        assert!(row.installed && row.selected && !row.running && !row.measured);

        let running = app_install(AppKind::Steam, true, &["appcache/httpcache"]);
        let row = app_row(&running, None, &selected);
        assert_eq!(row.status, "RUNNING");
        assert_eq!(row.detail, "Close it before removing cache files.");
        assert!(row.running);

        let no_cache = app_install(AppKind::Telegram, false, &[]);
        let row = app_row(&no_cache, None, &selected);
        assert_eq!(row.status, "NO CACHE");
        assert_eq!(row.detail, "No supported cache folders were found.");
        assert_eq!(row.size, "—");
        assert_eq!(row.files, "No cache folders");

        let missing = AppInstall {
            app: AppKind::EpicGames,
            installed: false,
            running: false,
            cache_roots: Vec::new(),
        };
        let row = app_row(&missing, None, &selected);
        assert_eq!(row.status, "NOT FOUND");
        assert_eq!(row.detail, "No data in the standard location.");
        assert_eq!(row.size, "—");
        assert_eq!(row.files, "Not installed");
        assert!(!row.installed);
    }

    #[test]
    fn app_rows_use_measured_cache_totals() {
        let install = app_install(AppKind::Discord, false, &["Cache"]);
        let report = ScanReport {
            started_at_unix: 0,
            finished_at_unix: 0,
            duration_ms: 10,
            cancelled: false,
            categories: vec![CategoryResult {
                id: "app:discord".into(),
                title: "Discord".into(),
                description: String::new(),
                note: String::new(),
                safety: CategorySafety::Safe,
                bytes: 10_240,
                files: 4,
                skipped: 0,
                roots_scanned: 1,
            }],
            categories_planned: 1,
            skipped_files: 0,
            skipped_roots: 0,
        };
        let row = app_row(&install, Some(&report), &HashSet::new());
        assert!(row.measured);
        assert_eq!(row.size, "10.0 KB");
        assert_eq!(row.files, "4 files");
    }

    #[test]
    fn app_selection_text_reports_real_counts() {
        assert_eq!(
            app_selection_text(0, 0),
            "No application cache folders detected"
        );
        assert_eq!(app_selection_text(0, 3), "No application caches selected");
        assert_eq!(
            app_selection_text(2, 3),
            "2 of 3 detected applications selected · cache only"
        );
        assert_eq!(
            app_selection_text(1, 1),
            "1 of 1 detected applications selected · cache only"
        );
    }

    #[test]
    fn running_app_note_names_only_apps_with_cache_folders() {
        let installs = vec![
            app_install(AppKind::Discord, true, &["Cache"]),
            app_install(AppKind::Steam, false, &["appcache/httpcache"]),
            app_install(AppKind::Telegram, true, &[]),
        ];
        assert_eq!(
            app_running_note(&installs),
            "Running now: Discord. Its cache stays unselectable until the application is closed."
        );

        let idle = vec![app_install(AppKind::Discord, false, &["Cache"])];
        assert_eq!(app_running_note(&idle), "");
    }

    fn analysis_report() -> AnalyzeReport {
        AnalyzeReport {
            root: PathBuf::from(r"C:\Users\Example\Downloads"),
            started_at_unix: 0,
            finished_at_unix: 0,
            duration_ms: 1_500,
            cancelled: false,
            total_bytes: 4_000,
            total_files: 3,
            skipped: 2,
            loose_bytes: 500,
            loose_files: 1,
            folders: vec![
                FolderUsage {
                    name: "Archive".into(),
                    path: PathBuf::from(r"C:\Users\Example\Downloads\Archive"),
                    bytes: 3_000,
                    files: 2,
                },
                FolderUsage {
                    name: "Empty".into(),
                    path: PathBuf::from(r"C:\Users\Example\Downloads\Empty"),
                    bytes: 0,
                    files: 0,
                },
            ],
            folder_count: 2,
            large_files: vec![LargeFile {
                path: PathBuf::from(r"C:\Users\Example\Downloads\Archive\backup.zip"),
                bytes: 3_000,
                modified_unix: None,
            }],
        }
    }

    #[test]
    fn analyzer_rows_use_measured_sizes_and_shares() {
        let report = analysis_report();
        let folders = build_analyzer_folders(&report);
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].name, "Archive");
        assert_eq!(folders[0].size, "2.93 KB");
        assert_eq!(folders[0].files, "2 files");
        assert!((folders[0].share - 0.75).abs() < 0.001);
        assert_eq!(folders[0].share_text, "75.0% of measured");
        assert_eq!(folders[1].size, "0 B");
        assert_eq!(folders[1].files, "0 files");

        let files = build_analyzer_files(&report);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "backup.zip");
        assert_eq!(files[0].folder, r"C:\Users\Example\Downloads\Archive");
        assert_eq!(files[0].size, "2.93 KB");
        assert_eq!(files[0].modified, "—");
    }

    #[test]
    fn analyzer_shortcuts_never_resolve_unknown_keys() {
        assert!(analyzer_root_for_key("not-a-shortcut").is_none());
        assert!(analyzer_root_for_key("volume:").is_none());
        assert_eq!(
            analyzer_root_for_key("volume:D:\\"),
            Some(PathBuf::from("D:\\"))
        );
    }

    fn startup_entry(enabled: bool, publisher: Option<&str>) -> StartupEntry {
        StartupEntry {
            id: "run-user:Example".into(),
            name: "Example".into(),
            value_name: "Example".into(),
            command: r#""C:\Apps\example.exe" /background"#.into(),
            executable: Some(PathBuf::from(r"C:\Apps\example.exe")),
            publisher: publisher.map(str::to_string),
            description: None,
            source: StartupSource::RunUser,
            location: r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run".into(),
            enabled,
            target_exists: Some(true),
            note: None,
        }
    }

    #[test]
    fn startup_rows_report_real_status_and_missing_publisher() {
        let enabled = startup_row(&startup_entry(true, Some("Example Corp")));
        assert_eq!(enabled.status, "ENABLED");
        assert_eq!(enabled.publisher, "Example Corp");
        assert_eq!(enabled.scope, "USER");
        assert!(enabled.enabled);
        assert_eq!(enabled.note, "");

        let disabled = startup_row(&startup_entry(false, None));
        assert_eq!(disabled.status, "DISABLED");
        assert_eq!(disabled.publisher, "");
        assert!(!disabled.enabled);
        assert_eq!(startup_headline(0), "No startup entries found");
        assert_eq!(startup_headline(1), "1 startup entry found");
        assert_eq!(startup_headline(2), "2 startup entries found");
    }

    #[test]
    fn report_rows_use_real_file_metadata() {
        let file = ReportFile {
            name: "clearwin-report-20231114-221320.md".into(),
            path: PathBuf::from(r"C:\data\reports\clearwin-report-20231114-221320.md"),
            format: ReportFormat::Markdown,
            bytes: 1_536,
            modified_unix: 1_700_000_000,
        };

        let rows = build_report_rows(&[file]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "clearwin-report-20231114-221320.md");
        assert_eq!(rows[0].format, "Markdown");
        assert_eq!(rows[0].size, "1.50 KB");
        assert_eq!(
            rows[0].path,
            r"C:\data\reports\clearwin-report-20231114-221320.md"
        );
        assert!(!rows[0].when.is_empty());
    }

    #[test]
    fn report_format_ids_match_the_core_parser() {
        assert_eq!(report_format_id(ReportFormat::Markdown), "markdown");
        assert_eq!(report_format_id(ReportFormat::Html), "html");
        assert_eq!(
            ReportFormat::parse(report_format_id(ReportFormat::Html)),
            Some(ReportFormat::Html)
        );
    }

    fn cleanup_report(dry_run: bool, cancelled: bool) -> CleanupReport {
        CleanupReport {
            started_at_unix: 1_700_000_000,
            finished_at_unix: 1_700_000_001,
            duration_ms: 1_000,
            dry_run,
            cancelled,
            plan_truncated: false,
            planned_files: 7,
            planned_bytes: 2_048,
            processed_files: 7,
            files: 7,
            bytes: 2_048,
            categories: Vec::new(),
            skipped: Vec::new(),
            skipped_samples: Vec::new(),
        }
    }

    #[test]
    fn cleanup_journal_records_dry_runs_without_removed_bytes() {
        let report = cleanup_report(true, false);
        let record = cleanup_journal_record(
            "Cleanup preview (dry run)",
            "Dry run: validated 7 files".into(),
            &report,
        );

        assert!(record.dry_run);
        assert_eq!(record.kind, OperationKind::Cleanup);
        assert_eq!(record.files, 0);
        assert_eq!(record.bytes, 0);
        assert!(record.success);

        let report = cleanup_report(false, true);
        let record = cleanup_journal_record("Cleanup", "Cancelled by the user".into(), &report);

        assert!(!record.dry_run);
        assert!(record.cancelled);
        assert!(!record.success);
        assert_eq!(record.files, 7);
        assert_eq!(record.bytes, 2_048);
    }

    #[test]
    fn report_removed_metric_ignores_dry_run_validated_bytes() {
        let dry = cleanup_report(true, false);
        assert_eq!(
            last_cleanup_removed_text(Some(&dry)),
            ("0 B".to_string(), true)
        );

        let real = cleanup_report(false, false);
        assert_eq!(
            last_cleanup_removed_text(Some(&real)),
            ("2.00 KB".to_string(), true)
        );

        assert_eq!(last_cleanup_removed_text(None), ("—".to_string(), false));
    }
}
