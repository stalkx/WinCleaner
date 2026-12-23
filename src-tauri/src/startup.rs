//! Startup inspection domain: read-only enumeration of Run keys and Startup
//! folders with explicit, reversible enable/disable through Windows'
//! StartupApproved status.
//!
//! Logic, strings, and journaling mirror `crates/clearwin/src/bridge.rs`.

use std::sync::Arc;
use std::thread;

use clearwin_core::config::Settings;
use clearwin_core::format;
use clearwin_core::history::{HistoryStore, OperationKind, OperationRecord};
use clearwin_core::startup::{self, StartupEntry, StartupReport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tracing::{info, warn};

use crate::commands::{SharedState, emit, lock_state, report_error};
use crate::dto::{ApiError, CommandAck};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupRowView {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub description: String,
    pub location: String,
    pub command: String,
    pub source: String,
    pub scope: String,
    pub status: String,
    pub enabled: bool,
    pub note: String,
}

/// Complete startup inspection view stored in canonical English and localized
/// on emission so a language change re-renders every string immediately.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupView {
    pub loading: bool,
    pub loaded: bool,
    pub busy: bool,
    pub confirming: bool,
    pub status: String,
    pub detail: String,
    pub headline: String,
    pub entry_count: i32,
    pub enabled_count: i32,
    pub disabled_count: i32,
    pub entry_total: String,
    pub enabled_total: String,
    pub disabled_total: String,
    pub summary: String,
    pub warning: String,
    pub pending_title: String,
    pub pending_detail: String,
    pub pending_action: String,
    pub entries: Vec<StartupRowView>,
    pub revision: u64,
}

impl StartupView {
    pub fn base(_settings: &Settings) -> Self {
        Self {
            loading: false,
            loaded: false,
            busy: false,
            confirming: false,
            status: "READY".into(),
            detail: "Review what starts with Windows. ClearWin never removes an entry.".into(),
            headline: "Reading startup entries".into(),
            entry_count: 0,
            enabled_count: 0,
            disabled_count: 0,
            entry_total: "—".into(),
            enabled_total: "—".into(),
            disabled_total: "—".into(),
            summary: String::new(),
            warning: String::new(),
            pending_title: String::new(),
            pending_detail: String::new(),
            pending_action: "Disable".into(),
            entries: Vec::new(),
            revision: 0,
        }
    }
}

pub fn initial_view(settings: &Settings) -> StartupView {
    let mut view = StartupView::base(settings);
    reset_startup_to_idle(&mut view);
    apply_startup_overview(&mut view, &[], &[], false);
    view
}

// ---------------------------------------------------------------------------
// Helpers identical to the Slint bridge
// ---------------------------------------------------------------------------

fn reset_startup_to_idle(view: &mut StartupView) {
    view.loading = false;
    view.loaded = false;
    view.busy = false;
    view.confirming = false;
    view.status = "READY".into();
    view.detail = "Review what starts with Windows. ClearWin never removes an entry.".into();
    view.headline = "Reading startup entries".into();
    view.entry_count = 0;
    view.enabled_count = 0;
    view.disabled_count = 0;
    view.entry_total = "—".into();
    view.enabled_total = "—".into();
    view.disabled_total = "—".into();
    view.summary = String::new();
    view.warning = String::new();
    view.pending_title = String::new();
    view.pending_detail = String::new();
    view.pending_action = "Disable".into();
    view.entries.clear();
}

fn apply_startup_overview(
    view: &mut StartupView,
    entries: &[StartupEntry],
    warnings: &[String],
    loaded: bool,
) {
    let enabled = entries.iter().filter(|entry| entry.enabled).count();
    let disabled = entries.len().saturating_sub(enabled);

    view.entry_count = entries.len() as i32;
    view.enabled_count = enabled as i32;
    view.disabled_count = disabled as i32;
    view.entry_total = format::count(entries.len() as u64);
    view.enabled_total = format::count(enabled as u64);
    view.disabled_total = format::count(disabled as u64);
    view.summary = format!(
        "{} enabled · {} disabled · Run keys and Startup folders only",
        format::count(enabled as u64),
        format::count(disabled as u64)
    );
    view.warning = warnings.join(" ");
    view.loaded = loaded;
    view.entries = entries.iter().map(startup_row).collect();
}

fn startup_headline(count: usize) -> String {
    match count {
        0 => "No startup entries found".to_string(),
        1 => "1 startup entry found".to_string(),
        count => format!("{} startup entries found", format::count(count as u64)),
    }
}

fn startup_row(entry: &StartupEntry) -> StartupRowView {
    StartupRowView {
        id: entry.id.clone(),
        name: entry.name.clone(),
        publisher: entry.publisher.clone().unwrap_or_default(),
        description: entry.description.clone().unwrap_or_default(),
        location: entry.location.clone(),
        command: entry.command.clone(),
        source: entry.source.label().to_string(),
        scope: entry.source.scope().to_string(),
        status: if entry.enabled { "ENABLED" } else { "DISABLED" }.to_string(),
        enabled: entry.enabled,
        note: entry.note.clone().unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Localization and emission
// ---------------------------------------------------------------------------

impl AppState {
    pub fn localized_startup(&self) -> StartupView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.startup.clone();

        view.status = tr(&view.status);
        view.detail = tr(&view.detail);
        view.headline = tr(&view.headline);
        view.entry_total = tr(&view.entry_total);
        view.enabled_total = tr(&view.enabled_total);
        view.disabled_total = tr(&view.disabled_total);
        view.summary = tr(&view.summary);
        view.warning = tr(&view.warning);
        view.pending_title = tr(&view.pending_title);
        view.pending_detail = tr(&view.pending_detail);
        view.pending_action = tr(&view.pending_action);

        for row in &mut view.entries {
            row.name = tr(&row.name);
            row.publisher = tr(&row.publisher);
            row.description = tr(&row.description);
            row.location = tr(&row.location);
            row.command = tr(&row.command);
            row.source = tr(&row.source);
            row.scope = tr(&row.scope);
            row.status = tr(&row.status);
            row.note = tr(&row.note);
        }

        view.revision = self.startup_revision;
        view
    }
}

pub fn emit_startup(app: &AppHandle, state: &AppState) {
    emit(app, "startup-updated", &state.localized_startup());
}

fn bump_startup_revision(state: &mut AppState) {
    state.startup_revision = state.startup_revision.wrapping_add(1);
    state.startup.revision = state.startup_revision;
}

// ---------------------------------------------------------------------------
// Detection worker
// ---------------------------------------------------------------------------

pub fn spawn_startup_detect(app: AppHandle, state: SharedState) {
    let view = {
        let mut guard = lock_state(&state);
        if guard.startup_loading || guard.startup_busy {
            return;
        }
        guard.startup_generation = guard.startup_generation.wrapping_add(1);
        guard.startup_loading = true;
        guard.startup_pending = None;
        {
            let view = &mut guard.startup;
            view.loading = true;
            view.busy = false;
            view.confirming = false;
            view.pending_title = String::new();
            view.pending_detail = String::new();
            view.pending_action = "Disable".into();
            view.status = "READING".into();
            view.headline = "Reading startup entries".into();
            view.detail =
                "Reading both Run keys and both Startup folders. Nothing is changed.".into();
        }
        bump_startup_revision(&mut guard);
        guard.localized_startup()
    };
    emit(&app, "startup-updated", &view);
    spawn_startup_detect_worker(app, state);
}

fn spawn_startup_detect_worker(app: AppHandle, state: SharedState) {
    let generation = {
        let guard = lock_state(&state);
        guard.startup_generation
    };
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let report = startup::detect();
            finish_startup_detect(&app, &state, report, generation);
        }));
        if outcome.is_err() {
            finish_startup_detect_panic(&app, &state, generation);
        }
    });
}

fn finish_startup_detect_panic(app: &AppHandle, state: &SharedState, generation: u64) {
    let (view, status) = {
        let mut guard = lock_state(state);
        if guard.startup_generation != generation {
            return;
        }
        guard.startup_loading = false;
        guard.startup.loading = false;
        let message = guard.tr("Startup inspection failed. Try refreshing again.");
        guard.bump_status(message, true);
        bump_startup_revision(&mut guard);
        (guard.localized_startup(), guard.status.clone())
    };
    emit(app, "startup-updated", &view);
    emit(app, "status-updated", &status);
}

fn finish_startup_detect(
    app: &AppHandle,
    state: &SharedState,
    report: StartupReport,
    generation: u64,
) {
    let (view, status) = {
        let mut guard = lock_state(state);
        if guard.startup_generation != generation || guard.startup_busy {
            return;
        }
        guard.startup_loading = false;
        guard.startup_entries = report.entries.clone();
        guard.startup_warnings = report.warnings.clone();
        {
            let view = &mut guard.startup;
            view.loading = false;
            apply_startup_overview(view, &report.entries, &report.warnings, true);
            view.status = "READY".into();
            view.headline = startup_headline(report.entries.len());
            view.detail = format!(
                "{} enabled and {} disabled. Changes take effect the next time you sign in.",
                format::count(report.enabled_count() as u64),
                format::count(report.disabled_count() as u64)
            );
        }
        let message = if report.warnings.is_empty() {
            format!(
                "Startup inspection complete: {} entries.",
                format::count(report.entries.len() as u64)
            )
        } else {
            "Startup entries loaded with warnings. See the Startup page.".to_string()
        };
        let translated = guard.tr(&message);
        guard.bump_status(translated, false);
        info!(
            entries = report.entries.len(),
            enabled = report.enabled_count(),
            warnings = report.warnings.len(),
            "startup inspection finished"
        );
        bump_startup_revision(&mut guard);
        (guard.localized_startup(), guard.status.clone())
    };
    emit(app, "startup-updated", &view);
    emit(app, "status-updated", &status);
}

// ---------------------------------------------------------------------------
// Confirmation and change worker
// ---------------------------------------------------------------------------

fn request_startup_toggle(app: &AppHandle, state: &SharedState, id: &str) {
    let emitted = {
        let mut guard = lock_state(state);
        if guard.startup_loading || guard.startup_busy {
            return;
        }
        let entry = guard
            .startup_entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned();
        match entry {
            None => {
                guard.startup_pending = None;
                {
                    let view = &mut guard.startup;
                    view.confirming = false;
                    view.pending_title = String::new();
                    view.pending_detail = String::new();
                    view.pending_action = "Disable".into();
                }
                report_error(
                    app,
                    &mut guard,
                    "That startup entry is no longer available. Refresh the list.",
                );
                bump_startup_revision(&mut guard);
                Some((guard.localized_startup(), guard.status.clone()))
            }
            Some(entry) => {
                guard.startup_pending = Some(entry.id.clone());
                let action = if entry.enabled { "Disable" } else { "Enable" };
                let pending_detail = if entry.source.scope() == "MACHINE" {
                    "This is a machine-wide entry, so Windows may require administrator permission. ClearWin writes only the StartupApproved status that Windows Task Manager uses. The startup entry itself is not removed. The change takes effect the next time you sign in."
                } else {
                    "ClearWin writes only the StartupApproved status that Windows Task Manager uses. The startup entry itself is not removed. The change takes effect the next time you sign in."
                };
                {
                    let view = &mut guard.startup;
                    view.confirming = true;
                    view.pending_title = format!("{action} “{}”?", entry.name);
                    view.pending_action = action.into();
                    view.pending_detail = pending_detail.into();
                }
                let message = guard
                    .tr("Review the startup change. Nothing is modified until you approve it.");
                guard.bump_status(message, false);
                bump_startup_revision(&mut guard);
                Some((guard.localized_startup(), guard.status.clone()))
            }
        }
    };
    if let Some((view, status)) = emitted {
        emit(app, "startup-updated", &view);
        emit(app, "status-updated", &status);
    }
}

fn start_startup_change(app: &AppHandle, state: &SharedState) {
    enum Outcome {
        None,
        Emit(StartupView, crate::dto::StatusView),
        Start(Box<StartupView>, crate::dto::StatusView, StartupEntry, u64),
    }

    let outcome = {
        let mut guard = lock_state(state);
        if guard.startup_loading || guard.startup_busy {
            Outcome::None
        } else if !guard.startup.confirming || guard.startup_pending.is_none() {
            // A confirmation must be shown and approved; ignore stray confirm calls.
            if guard.startup_pending.is_none() {
                report_error(app, &mut guard, "Choose a startup entry to change first.");
                Outcome::Emit(guard.localized_startup(), guard.status.clone())
            } else {
                Outcome::None
            }
        } else {
            let id = guard
                .startup_pending
                .clone()
                .expect("pending checked immediately above");
            let entry = guard
                .startup_entries
                .iter()
                .find(|entry| entry.id == id)
                .cloned();
            match entry {
                None => {
                    guard.startup_pending = None;
                    {
                        let view = &mut guard.startup;
                        view.confirming = false;
                        view.pending_title = String::new();
                        view.pending_detail = String::new();
                        view.pending_action = "Disable".into();
                    }
                    report_error(
                        app,
                        &mut guard,
                        "That startup entry is no longer available. Refresh the list.",
                    );
                    bump_startup_revision(&mut guard);
                    Outcome::Emit(guard.localized_startup(), guard.status.clone())
                }
                Some(entry) => {
                    guard.startup_busy = true;
                    guard.startup_generation = guard.startup_generation.wrapping_add(1);
                    let generation = guard.startup_generation;
                    let action = if entry.enabled {
                        "Disabling"
                    } else {
                        "Enabling"
                    };
                    {
                        let view = &mut guard.startup;
                        view.busy = true;
                        view.confirming = false;
                        view.status = "APPLYING".into();
                        view.headline = format!("{action} “{}”…", entry.name);
                        view.detail =
                            "Writing only the StartupApproved status, then reading it back to confirm."
                                .into();
                    }
                    let message =
                        guard.tr("Applying the startup change. No startup entry is being removed.");
                    guard.bump_status(message, false);
                    bump_startup_revision(&mut guard);
                    Outcome::Start(
                        Box::new(guard.localized_startup()),
                        guard.status.clone(),
                        entry,
                        generation,
                    )
                }
            }
        }
    };

    match outcome {
        Outcome::None => {}
        Outcome::Emit(view, status) => {
            emit(app, "startup-updated", &view);
            emit(app, "status-updated", &status);
        }
        Outcome::Start(view, status, entry, generation) => {
            emit(app, "startup-updated", &view);
            emit(app, "status-updated", &status);
            spawn_startup_change(app.clone(), Arc::clone(state), entry, generation);
        }
    }
}

fn spawn_startup_change(app: AppHandle, state: SharedState, entry: StartupEntry, generation: u64) {
    thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let enable = !entry.enabled;
            let outcome = startup::set_enabled(&entry, enable).map_err(|error| error.to_string());
            let report = startup::detect();

            let history_file = {
                let guard = lock_state(&state);
                guard.paths.history_file.clone()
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

            finish_startup_change(&app, &state, &entry, enable, outcome, report, generation);
        }));
        if outcome.is_err() {
            finish_startup_change_panic(&app, &state, generation);
        }
    });
}

fn finish_startup_change_panic(app: &AppHandle, state: &SharedState, generation: u64) {
    let (view, status, dashboard) = {
        let mut guard = lock_state(state);
        if guard.startup_generation != generation {
            return;
        }
        guard.startup_busy = false;
        guard.startup_pending = None;
        {
            let view = &mut guard.startup;
            view.busy = false;
            view.confirming = false;
            view.pending_title = String::new();
            view.pending_detail = String::new();
            view.pending_action = "Disable".into();
        }
        let message = guard.tr("The startup change stopped unexpectedly. Refresh and try again.");
        guard.bump_status(message, true);
        bump_startup_revision(&mut guard);
        (
            guard.localized_startup(),
            guard.status.clone(),
            guard.dashboard.clone(),
        )
    };
    emit(app, "startup-updated", &view);
    emit(app, "status-updated", &status);
    emit(app, "dashboard-updated", &dashboard);
}

fn finish_startup_change(
    app: &AppHandle,
    state: &SharedState,
    entry: &StartupEntry,
    enabled: bool,
    outcome: std::result::Result<(), String>,
    report: StartupReport,
    generation: u64,
) {
    let (view, dashboard, status) = {
        let mut guard = lock_state(state);
        if guard.startup_generation != generation {
            return;
        }
        guard.startup_busy = false;
        guard.startup_pending = None;
        guard.startup_entries = report.entries.clone();
        guard.startup_warnings = report.warnings.clone();

        {
            let view = &mut guard.startup;
            view.busy = false;
            view.confirming = false;
            view.pending_title = String::new();
            view.pending_detail = String::new();
            view.pending_action = "Disable".into();
            apply_startup_overview(view, &report.entries, &report.warnings, true);
        }
        guard.rebuild_dashboard();

        match outcome {
            Ok(()) => {
                {
                    let view = &mut guard.startup;
                    view.status = "READY".into();
                    view.headline = startup_headline(report.entries.len());
                    view.detail = format!(
                        "“{}” was {}. The change takes effect the next time you sign in.",
                        entry.name,
                        if enabled { "enabled" } else { "disabled" }
                    );
                }
                let message = format!(
                    "Startup entry {}: {}",
                    if enabled { "enabled" } else { "disabled" },
                    entry.name
                );
                let translated = guard.tr(&message);
                guard.bump_status(translated, false);
                info!(
                    entry = %entry.name,
                    enabled,
                    "startup entry status changed"
                );
            }
            Err(error) => {
                {
                    let view = &mut guard.startup;
                    view.status = "CHANGE FAILED".into();
                    view.headline = startup_headline(report.entries.len());
                    view.detail = "The startup status was not changed. The list below was read again from Windows.".into();
                    let warning = if report.warnings.is_empty() {
                        error.clone()
                    } else {
                        format!("{error} {}", report.warnings.join(" "))
                    };
                    view.warning = warning;
                }
                let translated = guard.tr(&error);
                guard.bump_status(translated, true);
            }
        }

        bump_startup_revision(&mut guard);
        (
            guard.localized_startup(),
            guard.dashboard.clone(),
            guard.status.clone(),
        )
    };
    emit(app, "startup-updated", &view);
    emit(app, "dashboard-updated", &dashboard);
    emit(app, "status-updated", &status);
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn startup_refresh(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let started = {
        let mut guard = lock_state(&state);
        if guard.startup_loading || guard.startup_busy || guard.startup.confirming {
            return ack();
        }
        guard.startup_generation = guard.startup_generation.wrapping_add(1);
        guard.startup_loading = true;
        guard.startup_pending = None;
        {
            let view = &mut guard.startup;
            view.loading = true;
            view.busy = false;
            view.confirming = false;
            view.pending_title = String::new();
            view.pending_detail = String::new();
            view.pending_action = "Disable".into();
            view.status = "READING".into();
            view.headline = "Reading startup entries".into();
            view.detail =
                "Reading both Run keys and both Startup folders. Nothing is changed.".into();
        }
        let message = guard.tr("Reading startup entries from Windows…");
        guard.bump_status(message, false);
        bump_startup_revision(&mut guard);
        Some((guard.localized_startup(), guard.status.clone()))
    };
    let Some((view, status)) = started else {
        return ack();
    };
    emit(&app, "startup-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_startup_detect_worker(app, Arc::clone(state.inner()));
    ack()
}

#[tauri::command]
pub fn startup_toggle(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    request_startup_toggle(&app, &state, id.as_str());
    ack()
}

#[tauri::command]
pub fn startup_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    start_startup_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn startup_cancel_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let (view, status) = {
        let mut guard = lock_state(&state);
        if guard.startup_busy || guard.startup_loading || !guard.startup.confirming {
            return ack();
        }
        guard.startup_pending = None;
        {
            let view = &mut guard.startup;
            view.confirming = false;
            view.pending_title = String::new();
            view.pending_detail = String::new();
            view.pending_action = "Disable".into();
        }
        let message = guard.tr("Startup change cancelled. Nothing was modified.");
        guard.bump_status(message, false);
        bump_startup_revision(&mut guard);
        (guard.localized_startup(), guard.status.clone())
    };
    emit(&app, "startup-updated", &view);
    emit(&app, "status-updated", &status);
    ack()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::config::Settings;
    use clearwin_core::startup::StartupSource;

    fn entry(id: &str, enabled: bool, source: StartupSource) -> StartupEntry {
        StartupEntry {
            id: id.into(),
            name: "Updater".into(),
            value_name: "Updater".into(),
            command: "\"C:\\Program Files\\Updater\\updater.exe\"".into(),
            executable: None,
            publisher: Some("Example".into()),
            description: None,
            source,
            location: "HKCU\\...\\Run".into(),
            enabled,
            target_exists: None,
            note: None,
        }
    }

    #[test]
    fn initial_view_matches_idle_overview() {
        let view = initial_view(&Settings::default());
        assert!(!view.loading && !view.loaded && !view.busy && !view.confirming);
        assert_eq!(view.status, "READY");
        assert_eq!(view.headline, "Reading startup entries");
        assert_eq!(view.entry_total, "0");
        assert_eq!(view.enabled_total, "0");
        assert_eq!(view.disabled_total, "0");
        assert_eq!(
            view.summary,
            "0 enabled · 0 disabled · Run keys and Startup folders only"
        );
        assert!(!view.loaded);
        assert!(view.entries.is_empty());
    }

    #[test]
    fn overview_counts_enabled_and_disabled_rows() {
        let entries = vec![
            entry("a", true, StartupSource::RunUser),
            entry("b", false, StartupSource::RunMachine),
        ];
        let mut view = StartupView::base(&Settings::default());
        apply_startup_overview(&mut view, &entries, &["Warn".into()], true);
        assert_eq!(view.entry_count, 2);
        assert_eq!(view.enabled_count, 1);
        assert_eq!(view.disabled_count, 1);
        assert_eq!(view.entry_total, "2");
        assert_eq!(view.enabled_total, "1");
        assert_eq!(view.disabled_total, "1");
        assert!(view.loaded);
        assert_eq!(view.warning, "Warn");
        assert_eq!(view.entries.len(), 2);
        assert_eq!(view.entries[0].status, "ENABLED");
        assert_eq!(view.entries[1].status, "DISABLED");
        assert_eq!(view.entries[1].scope, "MACHINE");
        assert_eq!(view.entries[0].source, StartupSource::RunUser.label());
    }

    #[test]
    fn headline_pluralizes_like_bridge() {
        assert_eq!(startup_headline(0), "No startup entries found");
        assert_eq!(startup_headline(1), "1 startup entry found");
        assert_eq!(startup_headline(2), "2 startup entries found");
    }

    #[test]
    fn view_serializes_with_camel_case_keys() {
        let value = serde_json::to_value(initial_view(&Settings::default())).unwrap();
        let names: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for expected in [
            "entryCount",
            "enabledCount",
            "disabledCount",
            "entryTotal",
            "enabledTotal",
            "disabledTotal",
            "pendingTitle",
            "pendingDetail",
            "pendingAction",
            "revision",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
        assert!(!names.iter().any(|key| key.contains('_')));
    }
}
