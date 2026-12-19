//! Thin Tauri commands and background workers for the shell, settings, and
//! dashboard domains. All business logic and formatting lives in
//! `clearwin-core`; this module only wires IPC to it.

use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use clearwin_core::config::{Language, LogLevel, Settings, Theme};
use clearwin_core::system::SystemSnapshot;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{info, warn};

use crate::dto::{ApiError, Bootstrap, CommandAck};
use crate::state::AppState;

pub type SharedState = Arc<Mutex<AppState>>;

pub fn lock_state(state: &SharedState) -> MutexGuard<'_, AppState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: &T) {
    if let Err(error) = app.emit(event, payload) {
        warn!(%error, event, "could not emit event to the webview");
    }
}

pub fn emit_status(app: &AppHandle, state: &AppState) {
    emit(app, "status-updated", &state.status);
}

pub fn emit_settings(app: &AppHandle, state: &AppState) {
    emit(app, "settings-updated", &state.settings_view());
}

pub fn emit_dashboard(app: &AppHandle, state: &AppState) {
    emit(app, "dashboard-updated", &state.dashboard);
}

pub fn apply_window_theme(app: &AppHandle, dark: bool) {
    if let Some(window) = app.get_webview_window("main") {
        let theme = if dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        };
        if let Err(error) = window.set_theme(Some(theme)) {
            warn!(%error, "could not apply native window theme");
        }
    }
}

/// Paint the native window and webview with the active theme background so
/// the hidden-until-painted launch never flashes white.
pub fn apply_window_background(window: &tauri::WebviewWindow, dark: bool) {
    let color = if dark {
        tauri::window::Color(13, 17, 21, 255)
    } else {
        tauri::window::Color(241, 240, 235, 255)
    };
    if let Err(error) = window.set_background_color(Some(color)) {
        warn!(%error, "could not apply window background color");
    }
}

/// Persist settings atomically and report the result through the status model.
pub fn persist(app: &AppHandle, state: &mut AppState, success_message: &str) -> bool {
    match state.settings.save(&state.paths.config_file) {
        Ok(()) => {
            info!(path = %state.paths.config_file.display(), "settings saved");
            let message = state.tr(success_message);
            state.bump_status(message, false);
            emit_status(app, state);
            true
        }
        Err(error) => {
            warn!(%error, "could not save settings");
            let message = state.tr(&format!("Could not save settings: {error}"));
            state.bump_status(message, true);
            emit_status(app, state);
            false
        }
    }
}

pub fn report_error(app: &AppHandle, state: &mut AppState, message: &str) {
    let translated = state.tr(message);
    state.bump_status(translated, true);
    emit_status(app, state);
}

#[allow(dead_code)]
fn report_status(app: &AppHandle, state: &mut AppState, message: &str) {
    let translated = state.tr(message);
    state.bump_status(translated, false);
    emit_status(app, state);
}

// ---------------------------------------------------------------------------
// Bootstrap and dashboard
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn bootstrap(state: State<'_, SharedState>) -> Result<Bootstrap, ApiError> {
    let state = lock_state(&state);
    Ok(Bootstrap {
        version: env!("CARGO_PKG_VERSION").to_string(),
        build_profile: if cfg!(debug_assertions) {
            "Debug".into()
        } else {
            "Release".into()
        },
        portable: state.paths.portable,
        config_file: state.paths.config_file.display().to_string(),
        data_dir: state.paths.data_dir.display().to_string(),
        log_dir: state.paths.log_dir.display().to_string(),
        settings: state.settings_view(),
        status: state.status.clone(),
        translations: state.translations.clone(),
        dashboard: state.dashboard.clone(),
        cleanup: state.localized_cleanup(),
        browsers: state.localized_browsers(),
        apps: state.localized_apps(),
        analyzer: state.localized_analyzer(),
        startup: state.localized_startup(),
        reports: state.localized_reports(),
    })
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) -> Result<CommandAck, ApiError> {
    if let Some(window) = app.get_webview_window("main")
        && let Err(error) = window.show()
    {
        warn!(%error, "could not show main window");
    }
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn start_background_tasks(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let start_refresh = {
        let mut state = lock_state(&state);
        if state.background_started {
            false
        } else {
            state.background_started = true;
            true
        }
    };
    if start_refresh {
        spawn_refresh(app.clone(), Arc::clone(state.inner()));
        crate::browsers::spawn_browser_detect(app.clone(), Arc::clone(state.inner()));
        crate::apps::spawn_app_detect(app.clone(), Arc::clone(state.inner()));
        crate::startup::spawn_startup_detect(app, Arc::clone(state.inner()));
    }
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn refresh_dashboard(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    spawn_refresh(app, Arc::clone(state.inner()));
    Ok(CommandAck { ok: true })
}

/// Capture live system data on a worker thread. The webview never blocks on
/// system enumeration and the previous dashboard remains visible meanwhile.
pub fn spawn_refresh(app: AppHandle, state: SharedState) {
    {
        let mut guard = lock_state(&state);
        if guard.refreshing {
            return;
        }
        guard.refreshing = true;
        guard.dashboard.refreshing = true;
        guard.dashboard_revision = guard.dashboard_revision.wrapping_add(1);
        guard.dashboard.revision = guard.dashboard_revision;
        emit(&app, "dashboard-updated", &guard.dashboard);
    }

    thread::spawn(move || {
        let snapshot = SystemSnapshot::capture();
        {
            let mut guard = lock_state(&state);
            guard.snapshot = Some(snapshot);
            guard.refreshing = false;
            guard.rebuild_dashboard();
            emit_dashboard(&app, &guard);
        }
    });
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

fn emit_all_domain_views(app: &AppHandle, state: &AppState) {
    emit_settings(app, state);
    emit_dashboard(app, state);
    crate::cleanup::emit_cleanup(app, state);
    crate::browsers::emit_browsers(app, state);
    crate::apps::emit_apps(app, state);
    crate::analyzer::emit_analyzer(app, state);
    crate::startup::emit_startup(app, state);
    crate::reports::emit_reports(app, state);
}

fn validate_theme_language(app: &AppHandle, state: &mut AppState, success_message: &str) {
    emit_all_domain_views(app, state);
    persist(app, state, success_message);
}

#[tauri::command]
pub fn set_theme(
    app: AppHandle,
    state: State<'_, SharedState>,
    dark: bool,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    guard.settings.appearance.theme = Theme::from_dark(dark);
    apply_window_theme(&app, dark);
    if let Some(window) = app.get_webview_window("main") {
        apply_window_background(&window, dark);
    }
    validate_theme_language(&app, &mut guard, "Theme saved.");
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn set_language(
    app: AppHandle,
    state: State<'_, SharedState>,
    language: String,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    let Some(parsed) = Language::parse(&language) else {
        report_error(&app, &mut guard, &format!("Unknown language: {language}"));
        return Ok(CommandAck { ok: true });
    };
    guard.settings.appearance.language = parsed;
    guard.rebuild_dashboard();
    validate_theme_language(&app, &mut guard, "Language saved.");
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn set_confirm_before_delete(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: bool,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    guard.settings.behavior.confirm_before_delete = value;
    emit_settings(&app, &guard);
    crate::cleanup::emit_cleanup(&app, &guard);
    crate::browsers::emit_browsers(&app, &guard);
    crate::apps::emit_apps(&app, &guard);
    persist(&app, &mut guard, "Confirmation preference saved.");
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn set_dry_run_default(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: bool,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    guard.settings.behavior.dry_run_by_default = value;
    emit_settings(&app, &guard);
    crate::cleanup::emit_cleanup(&app, &guard);
    crate::browsers::emit_browsers(&app, &guard);
    crate::apps::emit_apps(&app, &guard);
    persist(&app, &mut guard, "Preview preference saved.");
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn set_log_level(
    app: AppHandle,
    state: State<'_, SharedState>,
    level: String,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    let Some(parsed) = LogLevel::parse(&level) else {
        report_error(&app, &mut guard, &format!("Unknown log level: {level}"));
        return Ok(CommandAck { ok: true });
    };
    guard.settings.diagnostics.log_level = parsed;
    emit_settings(&app, &guard);
    persist(&app, &mut guard, "Log level saved. Restart to apply.");
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn reset_settings(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    let defaults = Settings::default();
    let dark = defaults.appearance.theme.is_dark();
    guard.settings = defaults;
    apply_window_theme(&app, dark);
    if let Some(window) = app.get_webview_window("main") {
        apply_window_background(&window, dark);
    }
    guard.rebuild_dashboard();
    validate_theme_language(&app, &mut guard, "Settings reset to safe defaults.");
    Ok(CommandAck { ok: true })
}

#[derive(Debug, Clone, Copy)]
enum FolderLocation {
    Config,
    Data,
    Logs,
    Reports,
}

impl FolderLocation {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "config" => Some(Self::Config),
            "data" => Some(Self::Data),
            "logs" => Some(Self::Logs),
            "reports" => Some(Self::Reports),
            _ => None,
        }
    }
}

pub(crate) fn spawn_explorer_folder(path: &std::path::Path) -> Result<(), String> {
    if !path.is_dir() {
        return Err(format!("Folder is unavailable: {}", path.display()));
    }
    match std::process::Command::new("explorer.exe").arg(path).spawn() {
        Ok(_) => {
            info!(path = %path.display(), "opened folder");
            Ok(())
        }
        Err(error) => {
            warn!(path = %path.display(), %error, "could not open folder");
            Err(format!("Could not open {}: {error}", path.display()))
        }
    }
}

#[tauri::command]
pub fn open_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    location: String,
) -> Result<CommandAck, ApiError> {
    let Some(location) = FolderLocation::parse(&location) else {
        return Err(ApiError::new(
            "invalid-location",
            "Unknown folder location.",
        ));
    };
    let mut guard = lock_state(&state);
    let path = match location {
        FolderLocation::Config => guard.paths.config_file.parent().map(|p| p.to_path_buf()),
        FolderLocation::Data => Some(guard.paths.data_dir.clone()),
        FolderLocation::Logs => Some(guard.paths.log_dir.clone()),
        FolderLocation::Reports => Some(guard.paths.reports_dir.clone()),
    };
    let Some(path) = path else {
        report_error(&app, &mut guard, "Configuration folder is unavailable.");
        return Ok(CommandAck { ok: true });
    };
    if let Err(message) = spawn_explorer_folder(&path) {
        report_error(&app, &mut guard, &message);
    }
    Ok(CommandAck { ok: true })
}

// (Domain commands for Cleanup, Browsers, Applications, Analyzer, Startup, and
// Reports are added with their screens in Phase 4.)
