#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod i18n;
mod platform;

slint::include_modules!();

use std::time::Instant;

use clearwin_core::config::Settings;
use clearwin_core::{AppPaths, logging};

fn main() -> anyhow::Result<()> {
    let started = Instant::now();

    let paths = AppPaths::resolve()?;
    let (settings, config_warning) = Settings::load_or_default(&paths.config_file);

    let _log_guard = match logging::init(&paths.log_dir, settings.diagnostics.log_level) {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("ClearWin logging unavailable: {error}");
            None
        }
    };

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        portable = paths.portable,
        config = %paths.config_file.display(),
        "starting ClearWin"
    );
    if let Some(warning) = &config_warning {
        tracing::warn!("{warning}");
    }

    let dark = settings.appearance.theme.is_dark();
    let ui = bridge::build_ui(paths, settings, config_warning)?;
    ui.show()?;
    platform::apply_window_theme(dark);

    tracing::info!(elapsed_ms = started.elapsed().as_millis(), "window ready");
    ui.run()?;

    tracing::info!("ClearWin exited normally");
    Ok(())
}
