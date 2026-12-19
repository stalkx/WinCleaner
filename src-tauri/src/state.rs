//! Authoritative adapter state. Every destructive operation, selection, plan,
//! confirmation stage, and busy flag is owned here on the Rust side. The
//! webview only sends validated intent.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use clearwin_core::AppPaths;
use clearwin_core::apps::{AppFilter, AppInstall, AppSort, Application, LeftoverReport, RgbaIcon};
use clearwin_core::browsers::BrowserInstall;
use clearwin_core::cleaner::CleanupPlan;
use clearwin_core::config::Settings;
use clearwin_core::disk::AnalyzeReport;
use clearwin_core::logging::LogGuard;
use clearwin_core::report::ReportFormat;
use clearwin_core::scanner::ScanReport;
use clearwin_core::startup::StartupEntry;
use clearwin_core::system::SystemSnapshot;

use crate::analyzer::AnalyzerView;
use crate::apps::AppsView;
use crate::browsers::BrowserView;
use crate::cleanup::CleanupView;
use crate::dto::{ActivityRowView, DashboardView, StatusView};
use crate::reports::ReportsView;
use crate::startup::StartupView;

pub struct AppState {
    pub paths: AppPaths,
    pub settings: Settings,
    pub log_guard: Option<LogGuard>,
    pub translations: BTreeMap<String, String>,
    pub status: StatusView,
    pub log_guard_note: Option<String>,

    // Dashboard / shell
    pub snapshot: Option<SystemSnapshot>,
    pub dashboard: DashboardView,
    pub dashboard_revision: u64,
    pub refreshing: bool,
    pub background_started: bool,
    pub last_scan: Option<ScanReport>,
    pub last_scan_loaded: bool,
    pub rescan_needed: bool,

    // Shared scanner config
    pub categories: Vec<clearwin_core::CleanupCategory>,
    pub policy: clearwin_core::safety::SafetyPolicy,
    pub cancel: Arc<AtomicBool>,
    pub scan_running: bool,

    // Cleanup
    pub cleanup: CleanupView,
    pub cleanup_revision: u64,
    pub cleanup_selected: HashSet<String>,
    pub cleanup_plan: Option<CleanupPlan>,
    pub cleanup_busy: bool,
    pub cleanup_running: bool,
    pub cleanup_cancel: Arc<AtomicBool>,

    // Browsers
    pub browser: BrowserView,
    pub browser_revision: u64,
    pub browser_installs: Vec<BrowserInstall>,
    pub browser_selected: HashSet<String>,
    pub browser_selection_touched: bool,
    pub browser_plan: Option<CleanupPlan>,
    pub browser_busy: bool,
    pub browser_executing: bool,
    pub browser_detecting: bool,
    pub browser_measuring: bool,
    pub browser_detected: bool,
    pub browser_measured: Option<ScanReport>,
    pub browser_cancel: Arc<AtomicBool>,

    // Applications (cache cleanup + catalog)
    pub app: AppsView,
    pub app_revision: u64,
    pub app_installs: Vec<AppInstall>,
    pub app_selected: HashSet<String>,
    pub app_selection_touched: bool,
    pub app_plan: Option<CleanupPlan>,
    pub app_busy: bool,
    pub app_executing: bool,
    pub app_detecting: bool,
    pub app_measuring: bool,
    pub app_measured: Option<ScanReport>,
    pub app_cancel: Arc<AtomicBool>,
    pub app_catalog: Vec<Application>,
    pub app_icon_cache: std::collections::HashMap<String, Option<RgbaIcon>>,
    pub app_catalog_ready: bool,
    pub app_catalog_detecting: bool,
    pub app_detail_id: Option<String>,
    pub app_leftovers: Option<LeftoverReport>,
    pub app_leftovers_busy: bool,
    pub app_leftovers_cancel: Arc<AtomicBool>,
    pub app_search: String,
    pub app_filter: AppFilter,
    pub app_sort: AppSort,
    pub app_uninstall_running: bool,
    pub app_uninstall_pending: Option<String>,

    // Disk analyzer (read-only)
    pub analyzer: AnalyzerView,
    pub analyzer_revision: u64,
    pub analyzer_root: Option<PathBuf>,
    pub analyzer_report: Option<AnalyzeReport>,
    pub analyzer_running: bool,
    pub analyzer_cancel: Arc<AtomicBool>,

    // Startup inspection and explicit enable/disable
    pub startup: StartupView,
    pub startup_revision: u64,
    pub startup_entries: Vec<StartupEntry>,
    pub startup_warnings: Vec<String>,
    pub startup_loading: bool,
    pub startup_busy: bool,
    pub startup_pending: Option<String>,

    // Local activity reports
    pub report: ReportsView,
    pub report_revision: u64,
    pub report_format: ReportFormat,
    pub report_busy: bool,
}

impl AppState {
    pub fn new(
        paths: AppPaths,
        settings: Settings,
        config_warning: Option<String>,
        log_guard: Option<LogGuard>,
        log_guard_note: Option<String>,
    ) -> Self {
        let last_scan = clearwin_core::ScanStore::new(paths.data_dir.join("last_scan.json")).load();
        let categories = clearwin_core::CleanupCategory::windows_defaults();
        let translations = clearwin_i18n::exact_dictionary();
        let cleanup_selected = crate::cleanup::default_selection(&categories);
        let browser_selected: HashSet<String> = HashSet::new();
        let browser = crate::browsers::initial_view(&settings, &[], None, &browser_selected);
        let app_selected: HashSet<String> = HashSet::new();
        let app = crate::apps::initial_view(&settings, &[], None, &app_selected);
        let cleanup = crate::cleanup::initial_view(
            &settings,
            &categories,
            &cleanup_selected,
            last_scan.as_ref(),
        );
        let analyzer = crate::analyzer::initial_view();
        let startup = crate::startup::initial_view(&settings);
        let report = crate::reports::initial_view(&paths);

        let mut state = Self {
            paths,
            settings,
            log_guard,
            translations,
            status: StatusView {
                message: String::new(),
                is_error: false,
                revision: 0,
            },
            log_guard_note,
            snapshot: None,
            dashboard: DashboardView::initial(),
            dashboard_revision: 0,
            refreshing: false,
            background_started: false,
            last_scan,
            last_scan_loaded: false,
            rescan_needed: false,
            categories,
            policy: clearwin_core::safety::SafetyPolicy::windows_default(),
            cancel: Arc::new(AtomicBool::new(false)),
            scan_running: false,
            cleanup,
            cleanup_revision: 0,
            cleanup_selected,
            cleanup_plan: None,
            cleanup_busy: false,
            cleanup_running: false,
            cleanup_cancel: Arc::new(AtomicBool::new(false)),
            browser,
            browser_revision: 0,
            browser_installs: Vec::new(),
            browser_selected,
            browser_selection_touched: false,
            browser_plan: None,
            browser_busy: false,
            browser_executing: false,
            browser_detecting: false,
            browser_measuring: false,
            browser_detected: false,
            browser_measured: None,
            browser_cancel: Arc::new(AtomicBool::new(false)),
            app,
            app_revision: 0,
            app_installs: Vec::new(),
            app_selected,
            app_selection_touched: false,
            app_plan: None,
            app_busy: false,
            app_executing: false,
            app_detecting: false,
            app_measuring: false,
            app_measured: None,
            app_cancel: Arc::new(AtomicBool::new(false)),
            app_catalog: Vec::new(),
            app_icon_cache: std::collections::HashMap::new(),
            app_catalog_ready: false,
            app_catalog_detecting: false,
            app_detail_id: None,
            app_leftovers: None,
            app_leftovers_busy: false,
            app_leftovers_cancel: Arc::new(AtomicBool::new(false)),
            app_search: String::new(),
            app_filter: AppFilter::All,
            app_sort: AppSort::Name,
            app_uninstall_running: false,
            app_uninstall_pending: None,
            analyzer,
            analyzer_revision: 0,
            analyzer_root: None,
            analyzer_report: None,
            analyzer_running: false,
            analyzer_cancel: Arc::new(AtomicBool::new(false)),
            startup,
            startup_revision: 0,
            startup_entries: Vec::new(),
            startup_warnings: Vec::new(),
            startup_loading: false,
            startup_busy: false,
            startup_pending: None,
            report,
            report_revision: 0,
            report_format: ReportFormat::Markdown,
            report_busy: false,
        };

        // Populate initial dashboard metrics and activity from persisted data.
        state.last_scan_loaded = true;
        if let Some(warning) = config_warning {
            state.status.message = warning;
            state.status.is_error = true;
            state.status.revision = 1;
        }
        state.rebuild_dashboard();
        state
    }

    pub fn lang(&self) -> &'static str {
        self.settings.appearance.language.locale()
    }

    pub fn tr(&self, text: &str) -> String {
        clearwin_i18n::translate(self.lang(), text)
    }

    pub fn activity_rows(&self, limit: usize) -> Vec<ActivityRowView> {
        use chrono::Utc;
        use clearwin_core::format;
        use clearwin_core::history::HistoryStore;

        let store = HistoryStore::new(self.paths.history_file.clone());
        let now = Utc::now().timestamp();
        store
            .recent(limit)
            .into_iter()
            .map(|record| {
                let detail = if record.files > 0 || record.bytes > 0 {
                    let status = if record.success {
                        "completed"
                    } else if record.cancelled {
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
                ActivityRowView {
                    title: self.tr(&record.title),
                    detail: self.tr(&detail),
                    when: self.tr(&format::relative_time(record.timestamp_unix, now)),
                    success: record.success,
                }
            })
            .collect()
    }

    /// Rebuild the complete dashboard view from real persisted/live data,
    /// translating every backend-formatted string into the active language.
    pub fn rebuild_dashboard(&mut self) {
        use clearwin_core::format;

        let mut view = DashboardView::initial();
        view.refreshing = self.refreshing;

        if let Some(snapshot) = self.snapshot.clone() {
            view.host_name = snapshot.host_name.clone();
            view.os_name = snapshot.os_name.clone();
            view.os_version = snapshot.os_version.clone();
            view.cpu_name = snapshot.cpu_brand.clone();
            let cores = if snapshot.physical_cores > 0 {
                format!(
                    "{} physical · {} logical",
                    snapshot.physical_cores, snapshot.logical_cores
                )
            } else {
                format!("{} logical", snapshot.logical_cores)
            };
            view.cores_text = self.tr(&cores);
            view.memory_text = self.tr(&format!(
                "{} of {} used",
                format::bytes(snapshot.used_memory_bytes),
                format::bytes(snapshot.total_memory_bytes)
            ));
            view.memory_percent = snapshot.memory_used_percent();
            view.uptime_text = self.tr(&format::uptime(snapshot.uptime_seconds));

            let fixed_total = snapshot.total_fixed_bytes();
            let fixed_available = snapshot.available_fixed_bytes();
            view.fixed_storage_text = self.tr(&format!(
                "{} free of {}",
                format::bytes(fixed_available),
                format::bytes(fixed_total)
            ));
            view.fixed_storage_percent =
                format::percent(fixed_total.saturating_sub(fixed_available), fixed_total);

            view.disks = snapshot
                .volumes
                .iter()
                .map(|volume| {
                    let total = volume.total_text();
                    let free = volume.available_text();
                    crate::dto::DiskRowView {
                        name: self.tr(&volume.name),
                        mount: self.tr(&volume.mount_point),
                        file_system: self.tr(if volume.file_system.is_empty() {
                            "Unknown filesystem"
                        } else {
                            &volume.file_system
                        }),
                        kind: self.tr(&volume.kind),
                        capacity_text: self.tr(&format!("{} free of {}", free, total)),
                        total,
                        free,
                        used_percent: volume.used_percent(),
                        removable: volume.is_removable,
                    }
                })
                .collect();
        }

        // Activity rows borrow `self` for translation; build without holding a
        // mutable borrow of the view.
        let activity = self.activity_rows(6);
        view.activity = activity;

        // Dashboard metrics reflect only complete scans. A cancelled scan keeps
        // partial measurements on the Cleanup page but is not shown as
        // reclaimable space.
        if let Some(report) = &self.last_scan {
            use chrono::Utc;

            view.reclaimable_text = if report.cancelled {
                "—".to_string()
            } else {
                format::bytes(report.total_bytes())
            };
            view.detected_files_text = if report.cancelled {
                "—".to_string()
            } else {
                format::count(report.total_files())
            };
            let key = if report.started_at_unix == 0 {
                "Never".to_string()
            } else if report.cancelled {
                "Cancelled".to_string()
            } else {
                format::relative_time(report.finished_at_unix, Utc::now().timestamp())
            };
            view.last_scan_text = self.tr(&key);
        } else {
            view.reclaimable_text = "—".to_string();
            view.detected_files_text = "—".to_string();
            view.last_scan_text = self.tr(if self.rescan_needed {
                "Rescan needed"
            } else {
                "Never"
            });
        }

        self.dashboard_revision = self.dashboard_revision.wrapping_add(1);
        view.revision = self.dashboard_revision;
        self.dashboard = view;
    }

    pub fn reset_scan_after_cleanup(&mut self) {
        self.last_scan = None;
        self.rescan_needed = true;
        self.rebuild_dashboard();
    }

    pub fn bump_status(&mut self, message: impl Into<String>, is_error: bool) {
        self.status.message = message.into();
        self.status.is_error = is_error;
        self.status.revision = self.status.revision.wrapping_add(1);
    }

    pub fn settings_view(&self) -> crate::dto::SettingsView {
        crate::dto::SettingsView {
            theme: self.settings.appearance.theme.as_str().to_string(),
            language: self.settings.appearance.language.locale().to_string(),
            confirm_before_delete: self.settings.behavior.confirm_before_delete,
            dry_run_default: self.settings.behavior.dry_run_by_default,
            log_level: self.settings.diagnostics.log_level.as_str().to_string(),
            portable: self.paths.portable,
            config_file: self.paths.config_file.display().to_string(),
            data_dir: self.paths.data_dir.display().to_string(),
            log_dir: self.paths.log_dir.display().to_string(),
            reports_dir: self.paths.reports_dir.display().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::config::{Language, Theme};
    use clearwin_core::format;
    use clearwin_core::history::{HistoryStore, OperationKind, OperationRecord};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "clearwin-tauri-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("data/logs")).unwrap();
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

    fn state_for(root: &TempRoot, settings: Settings) -> AppState {
        AppState::new(root.paths(), settings, None, None, None)
    }

    #[test]
    fn dashboard_starts_with_placeholders_and_translates_last_scan() {
        let root = TempRoot::new("placeholder");
        let mut settings = Settings::default();
        settings.appearance.language = Language::English;
        let mut state = state_for(&root, settings);

        assert_eq!(state.dashboard.reclaimable_text, "—");
        assert_eq!(state.dashboard.detected_files_text, "—");
        assert_eq!(state.dashboard.last_scan_text, "Never");
        assert!(state.dashboard.disks.is_empty());
        assert!(state.activity_rows(6).is_empty());
        assert_eq!(state.settings_view().language, "en");

        let expected_russian = clearwin_i18n::translate("ru", "Never");
        assert_ne!(expected_russian, "Never");
        state.settings.appearance.language = Language::Russian;
        state.rebuild_dashboard();
        assert_eq!(state.dashboard.last_scan_text, expected_russian);
        assert_eq!(state.settings_view().language, "ru");
    }

    #[test]
    fn activity_rows_format_and_translate_journal_records() {
        let root = TempRoot::new("activity");
        let mut settings = Settings::default();
        settings.appearance.language = Language::Russian;
        let state = state_for(&root, settings);

        let store = HistoryStore::new(state.paths.history_file.clone());
        let mut cleaned = OperationRecord::new(
            OperationKind::Cleanup,
            "Cleanup",
            "unused",
            1_234,
            2 * 1024 * 1024,
            true,
        );
        cleaned.timestamp_unix = 100;
        cleaned.cancelled = false;
        store.append(&cleaned).unwrap();
        let mut scan_record = OperationRecord::new(
            OperationKind::Scan,
            "Scan",
            "Scanned 3 categories",
            0,
            0,
            false,
        );
        scan_record.timestamp_unix = 200;
        store.append(&scan_record).unwrap();

        let rows = state.activity_rows(6);
        assert_eq!(rows.len(), 2);
        // Newest first.
        let scan = &rows[0];
        assert!(!scan.success);
        assert_eq!(scan.title, clearwin_i18n::translate("ru", "Scan"));
        assert_eq!(
            scan.detail,
            clearwin_i18n::translate("ru", "Scanned 3 categories")
        );

        let cleanup = &rows[1];
        assert!(cleanup.success);
        assert_eq!(cleanup.title, clearwin_i18n::translate("ru", "Cleanup"));
        let expected_detail = format!(
            "{} files · {} · {}",
            format::count(1_234),
            format::bytes(2 * 1024 * 1024),
            "completed"
        );
        assert_eq!(
            cleanup.detail,
            clearwin_i18n::translate("ru", &expected_detail)
        );
        assert!(!cleanup.when.is_empty());
    }

    #[test]
    fn config_warning_is_surfaced_as_error_status() {
        let root = TempRoot::new("warning");
        let state = AppState::new(
            root.paths(),
            Settings::default(),
            Some("Invalid config".into()),
            None,
            None,
        );
        assert!(state.status.is_error);
        assert_eq!(state.status.message, "Invalid config");
        assert_eq!(state.status.revision, 1);
    }

    #[test]
    fn settings_view_maps_every_persisted_field() {
        let root = TempRoot::new("settings");
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Light;
        settings.appearance.language = Language::Russian;
        settings.behavior.confirm_before_delete = false;
        settings.behavior.dry_run_by_default = true;
        settings.diagnostics.log_level = clearwin_core::config::LogLevel::Debug;
        let state = state_for(&root, settings);
        let view = state.settings_view();
        assert_eq!(view.theme, "light");
        assert_eq!(view.language, "ru");
        assert!(!view.confirm_before_delete);
        assert!(view.dry_run_default);
        assert_eq!(view.log_level, "debug");
        assert!(view.portable);
        assert!(view.config_file.ends_with("clearwin.toml"));
        assert_eq!(Path::new(&view.data_dir), state.paths.data_dir);
    }

    #[test]
    fn status_bumps_revision_and_replaces_message() {
        let root = TempRoot::new("status");
        let mut state = state_for(&root, Settings::default());
        state.bump_status("Theme saved.", false);
        assert_eq!(state.status.revision, 1);
        state.bump_status("Could not save settings: denied", true);
        assert_eq!(state.status.revision, 2);
        assert!(state.status.is_error);
        assert_eq!(state.status.message, "Could not save settings: denied");
    }
}
