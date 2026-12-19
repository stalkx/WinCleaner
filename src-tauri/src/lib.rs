//! ClearWin Tauri 2 adapter.
//!
//! Business logic, safety checks, persistence, and formatting remain in
//! `clearwin-core`. This crate owns only the desktop shell, typed IPC, managed
//! state, and worker orchestration.

pub mod analyzer;
pub mod apps;
pub mod browsers;
pub mod cleanup;
pub mod commands;
pub mod dto;
pub mod reports;
pub mod startup;
pub mod state;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use clearwin_core::config::Settings;
use clearwin_core::{AppPaths, logging};
use tauri::Manager;
use tracing::{info, warn};

use crate::commands::SharedState;
use crate::state::AppState;

pub fn run() -> anyhow::Result<()> {
    let started = Instant::now();

    tauri::Builder::default()
        .setup(move |app| {
            let paths = AppPaths::resolve()?;
            let (settings, config_warning) = Settings::load_or_default(&paths.config_file);

            let (log_guard, log_guard_note) =
                match logging::init(&paths.log_dir, settings.diagnostics.log_level) {
                    Ok(guard) => (Some(guard), None),
                    Err(error) => {
                        eprintln!("ClearWin logging unavailable: {error}");
                        (None, Some(error.to_string()))
                    }
                };

            info!(
                version = env!("CARGO_PKG_VERSION"),
                portable = paths.portable,
                config = %paths.config_file.display(),
                "starting ClearWin"
            );
            if let Some(warning) = &config_warning {
                warn!("{warning}");
            }

            let dark = settings.appearance.theme.is_dark();
            let state: SharedState = Arc::new(Mutex::new(AppState::new(
                paths,
                settings,
                config_warning.clone(),
                log_guard,
                log_guard_note,
            )));
            app.manage(state);
            commands::apply_window_theme(app.handle(), dark);
            if let Some(window) = app.get_webview_window("main") {
                commands::apply_window_background(&window, dark);
                // Start hidden so the first painted frame matches the saved
                // theme; show on page load, with a safety fallback.
                let fallback = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let _ = fallback.show();
                });
            }

            info!(elapsed_ms = started.elapsed().as_millis(), "window ready");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::show_main_window,
            commands::start_background_tasks,
            commands::refresh_dashboard,
            commands::set_theme,
            commands::set_language,
            commands::set_confirm_before_delete,
            commands::set_dry_run_default,
            commands::set_log_level,
            commands::reset_settings,
            commands::open_folder,
            cleanup::start_scan,
            cleanup::cancel_scan,
            cleanup::cleanup_toggle,
            cleanup::cleanup_preview,
            cleanup::cleanup_cancel_preview,
            cleanup::cleanup_request_confirm,
            cleanup::cleanup_confirm,
            cleanup::cleanup_cancel_confirm,
            cleanup::cleanup_cancel,
            browsers::browser_refresh,
            browsers::browser_measure,
            browsers::browser_cancel_measure,
            browsers::browser_toggle,
            browsers::browser_preview,
            browsers::browser_cancel_preview,
            browsers::browser_request_confirm,
            browsers::browser_confirm,
            browsers::browser_cancel_confirm,
            browsers::browser_cancel,
            apps::app_refresh,
            apps::app_measure,
            apps::app_cancel_measure,
            apps::app_toggle,
            apps::app_preview,
            apps::app_cancel_preview,
            apps::app_request_confirm,
            apps::app_confirm,
            apps::app_cancel_confirm,
            apps::app_cancel,
            apps::catalog_search_changed,
            apps::catalog_filter_changed,
            apps::catalog_sort_changed,
            apps::catalog_select,
            apps::catalog_close,
            apps::catalog_open_folder,
            apps::catalog_uninstall_request,
            apps::catalog_uninstall_cancel,
            apps::catalog_uninstall_confirm,
            apps::leftovers_scan,
            apps::leftovers_cancel,
            apps::leftovers_open,
            analyzer::analyzer_start,
            analyzer::analyzer_open,
            analyzer::analyzer_up,
            analyzer::analyzer_refresh,
            analyzer::analyzer_cancel,
            analyzer::analyzer_reveal,
            startup::startup_refresh,
            startup::startup_toggle,
            startup::startup_confirm,
            startup::startup_cancel_confirm,
            reports::report_generate,
            reports::report_refresh,
            reports::report_format_changed,
            reports::report_open_folder,
            reports::report_open,
        ])
        .run(tauri::generate_context!())?;

    info!("ClearWin exited normally");
    Ok(())
}
