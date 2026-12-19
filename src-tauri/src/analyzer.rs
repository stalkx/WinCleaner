//! Disk analyzer domain: read-only folder measurement.
//!
//! Logic, formatting, and safety behavior mirror `crates/clearwin/src/bridge.rs`.
//! Traversal, symlink/junction refusal, cancellation, and result limits live in
//! `clearwin_core::disk`; this module only owns presentation state and workers.

use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use clearwin_core::disk::{self, AnalyzeProgress, AnalyzeReport};
use clearwin_core::format;
use clearwin_core::scanner;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tracing::info;

use crate::cleanup::files_text;
use crate::commands::{SharedState, emit, lock_state, report_error, spawn_explorer_folder};
use crate::dto::{ApiError, CommandAck};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerShortcutView {
    pub key: String,
    pub label: String,
    pub path: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerFolderView {
    pub name: String,
    pub path: String,
    pub size: String,
    pub files: String,
    pub share: f32,
    pub share_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerFileView {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub size: String,
    pub modified: String,
}

/// Complete disk analyzer view stored in canonical English and localized on
/// emission so a language change re-renders every string immediately.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerView {
    pub running: bool,
    pub has_report: bool,
    pub cancelled: bool,
    pub can_up: bool,
    pub status: String,
    pub headline: String,
    pub detail: String,
    pub root_path: String,
    pub current_path: String,
    pub total: String,
    pub file_total: String,
    pub skipped: String,
    pub duration: String,
    pub loose_text: String,
    pub folder_note: String,
    pub skipped_text: String,
    pub shortcuts: Vec<AnalyzerShortcutView>,
    pub folders: Vec<AnalyzerFolderView>,
    pub files: Vec<AnalyzerFileView>,
    pub revision: u64,
}

impl AnalyzerView {
    pub fn base() -> Self {
        Self {
            running: false,
            has_report: false,
            cancelled: false,
            can_up: false,
            status: "READY".into(),
            headline: "See what is using your disk".into(),
            detail: "Choose a starting folder. ClearWin measures real file sizes and never changes anything.".into(),
            root_path: "—".into(),
            current_path: String::new(),
            total: "—".into(),
            file_total: "—".into(),
            skipped: "—".into(),
            duration: "—".into(),
            loose_text: String::new(),
            folder_note: String::new(),
            skipped_text: String::new(),
            shortcuts: Vec::new(),
            folders: Vec::new(),
            files: Vec::new(),
            revision: 0,
        }
    }
}

pub fn initial_view() -> AnalyzerView {
    let mut view = AnalyzerView::base();
    reset_analyzer_to_idle(&mut view);
    view.shortcuts = analyzer_shortcuts();
    view
}

// ---------------------------------------------------------------------------
// Helpers identical to the Slint bridge
// ---------------------------------------------------------------------------

fn analyzer_shortcuts() -> Vec<AnalyzerShortcutView> {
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

fn analyzer_shortcut(key: &str, label: &str, path: PathBuf) -> AnalyzerShortcutView {
    let available = path.is_dir();
    AnalyzerShortcutView {
        key: key.into(),
        label: label.into(),
        path: scanner::display_path(&path),
        available,
    }
}

fn reset_analyzer_to_idle(view: &mut AnalyzerView) {
    view.running = false;
    view.has_report = false;
    view.cancelled = false;
    view.can_up = false;
    view.status = "READY".into();
    view.headline = "See what is using your disk".into();
    view.detail =
        "Choose a starting folder. ClearWin measures real file sizes and never changes anything."
            .into();
    view.root_path = "—".into();
    view.current_path = String::new();
    view.total = "—".into();
    view.file_total = "—".into();
    view.skipped = "—".into();
    view.duration = "—".into();
    view.loose_text = String::new();
    view.folder_note = String::new();
    view.skipped_text = String::new();
    view.folders.clear();
    view.files.clear();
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

fn analyzer_display_name(root: &std::path::Path) -> String {
    match root.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => scanner::display_path(root),
    }
}

fn apply_analyzer_progress(view: &mut AnalyzerView, progress: &AnalyzeProgress) {
    view.running = true;
    view.total = format::bytes(progress.bytes);
    view.file_total = format::count(progress.files);
    view.current_path = progress.current_path.clone();
}

fn apply_analyzer_report(view: &mut AnalyzerView, report: &AnalyzeReport) {
    view.has_report = true;
    view.cancelled = report.cancelled;
    view.can_up = report.root.parent().is_some();
    view.root_path = report.root_text();
    view.current_path = String::new();
    view.total = format::bytes(report.total_bytes);
    view.file_total = format::count(report.total_files);
    view.skipped = format::count(report.skipped);
    view.duration = report.duration_text();

    view.loose_text = if report.loose_files > 0 {
        format!("{} directly in this folder", files_text(report.loose_files))
    } else {
        String::new()
    };

    view.folder_note = if report.folder_count > report.folders.len() {
        format!(
            "Showing the largest {} of {} folders. Analyze a folder to see its own contents.",
            report.folders.len(),
            report.folder_count
        )
    } else {
        String::new()
    };

    view.skipped_text = match report.skipped {
        0 => String::new(),
        1 => "1 item could not be read and is excluded from the totals. It was left untouched."
            .to_string(),
        skipped => format!(
            "{} items could not be read and are excluded from the totals. They were left untouched.",
            format::count(skipped)
        ),
    };

    view.folders = report
        .folders
        .iter()
        .map(|folder| {
            let percent = format::percent(folder.bytes, report.total_bytes);
            AnalyzerFolderView {
                name: folder.name.clone(),
                path: scanner::display_path(&folder.path),
                size: format::bytes(folder.bytes),
                files: files_text(folder.files),
                share: (percent / 100.0).clamp(0.0, 1.0),
                share_text: format!("{percent:.1}% of measured"),
            }
        })
        .collect();

    view.files = report
        .large_files
        .iter()
        .map(|file| AnalyzerFileView {
            path: scanner::display_path(&file.path),
            name: file
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| scanner::display_path(&file.path)),
            folder: file
                .path
                .parent()
                .map(scanner::display_path)
                .unwrap_or_default(),
            size: format::bytes(file.bytes),
            modified: file
                .modified_unix
                .map(format::local_datetime)
                .unwrap_or_else(|| "—".to_string()),
        })
        .collect();
}

// ---------------------------------------------------------------------------
// Localization and emission
// ---------------------------------------------------------------------------

impl AppState {
    pub fn localized_analyzer(&self) -> AnalyzerView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.analyzer.clone();

        view.status = tr(&view.status);
        view.headline = tr(&view.headline);
        view.detail = tr(&view.detail);
        view.root_path = tr(&view.root_path);
        view.current_path = tr(&view.current_path);
        view.total = tr(&view.total);
        view.file_total = tr(&view.file_total);
        view.skipped = tr(&view.skipped);
        view.duration = tr(&view.duration);
        view.loose_text = tr(&view.loose_text);
        view.folder_note = tr(&view.folder_note);
        view.skipped_text = tr(&view.skipped_text);

        for shortcut in &mut view.shortcuts {
            shortcut.label = tr(&shortcut.label);
            shortcut.path = tr(&shortcut.path);
        }
        for folder in &mut view.folders {
            folder.name = tr(&folder.name);
            folder.path = tr(&folder.path);
            folder.size = tr(&folder.size);
            folder.files = tr(&folder.files);
            folder.share_text = tr(&folder.share_text);
        }
        for file in &mut view.files {
            file.path = tr(&file.path);
            file.name = tr(&file.name);
            file.folder = tr(&file.folder);
            file.size = tr(&file.size);
            file.modified = tr(&file.modified);
        }

        view.revision = self.analyzer_revision;
        view
    }
}

pub fn emit_analyzer(app: &AppHandle, state: &AppState) {
    emit(app, "analyzer-updated", &state.localized_analyzer());
}

fn bump_analyzer_revision(state: &mut AppState) {
    state.analyzer_revision = state.analyzer_revision.wrapping_add(1);
    state.analyzer.revision = state.analyzer_revision;
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

fn start_analyzer(app: &AppHandle, state: &SharedState, root: PathBuf) {
    let prepared = {
        let mut guard = lock_state(state);
        if guard.analyzer_running {
            return;
        }
        if guard.scan_running || guard.cleanup_busy || guard.browser_busy || guard.app_busy {
            report_error(
                app,
                &mut guard,
                "Wait for the current scan, preview, or cleanup to finish before analyzing a folder.",
            );
            return;
        }
        guard.analyzer_running = true;
        guard.analyzer_cancel.store(false, Ordering::SeqCst);
        guard.analyzer_root = Some(root.clone());
        let cancel = Arc::clone(&guard.analyzer_cancel);

        {
            let view = &mut guard.analyzer;
            view.running = true;
            view.has_report = false;
            view.cancelled = false;
            view.can_up = false;
            view.status = "MEASURING".into();
            view.headline = format!("Measuring {}", analyzer_display_name(&root));
            view.detail = "Read-only traversal. Junctions and symbolic links are not followed. You can cancel at any time.".into();
            view.root_path = scanner::display_path(&root);
            view.current_path = String::new();
            view.total = format::bytes(0);
            view.file_total = "0".into();
            view.skipped = "0".into();
            view.duration = "—".into();
            view.loose_text = String::new();
            view.folder_note = String::new();
            view.skipped_text = String::new();
            view.folders.clear();
            view.files.clear();
        }
        let message = guard.tr("Analyzing a folder. Nothing is being modified.");
        guard.bump_status(message, false);
        bump_analyzer_revision(&mut guard);
        (guard.localized_analyzer(), guard.status.clone(), cancel)
    };
    let (view, status, cancel) = prepared;
    emit(app, "analyzer-updated", &view);
    emit(app, "status-updated", &status);
    spawn_analyzer(app.clone(), Arc::clone(state), root, cancel);
}

fn spawn_analyzer(app: AppHandle, state: SharedState, root: PathBuf, cancel: Arc<AtomicBool>) {
    thread::spawn(move || {
        let result = disk::analyze(&root, &cancel, |progress| {
            let view = {
                let mut guard = lock_state(&state);
                apply_analyzer_progress(&mut guard.analyzer, progress);
                bump_analyzer_revision(&mut guard);
                guard.localized_analyzer()
            };
            emit(&app, "analyzer-updated", &view);
        })
        .map_err(|error| error.to_string());

        finish_analyzer(&app, &state, result);
    });
}

fn finish_analyzer(
    app: &AppHandle,
    state: &SharedState,
    result: std::result::Result<AnalyzeReport, String>,
) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.analyzer_running = false;
        guard.analyzer_cancel.store(false, Ordering::SeqCst);

        match result {
            Ok(report) => {
                guard.analyzer_report = Some(report.clone());
                {
                    let view = &mut guard.analyzer;
                    view.running = false;
                    apply_analyzer_report(view, &report);
                    view.status = if report.cancelled {
                        "CANCELLED"
                    } else {
                        "COMPLETE"
                    }
                    .into();
                    view.headline = if report.cancelled {
                        format!(
                            "Analysis stopped after {}",
                            format::bytes(report.total_bytes)
                        )
                    } else {
                        format!("{} measured", format::bytes(report.total_bytes))
                    };
                    view.detail = if report.cancelled {
                        "The partial result below contains only files that were actually measured. Nothing was modified."
                    } else {
                        "Every value came from readable files. Click a folder to analyze it, or a large file to open its containing folder."
                    }
                    .into();
                }
                let message = if report.cancelled {
                    format!(
                        "Analysis cancelled. Kept {} from {} files.",
                        format::bytes(report.total_bytes),
                        format::count(report.total_files)
                    )
                } else {
                    format!(
                        "Analysis complete: {} in {} files.",
                        format::bytes(report.total_bytes),
                        format::count(report.total_files)
                    )
                };
                let translated = guard.tr(&message);
                guard.bump_status(translated, false);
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
                guard.analyzer_report = None;
                {
                    let view = &mut guard.analyzer;
                    view.running = false;
                    view.has_report = false;
                    view.can_up = false;
                    view.status = "ERROR".into();
                    view.headline = "Analysis failed".into();
                    view.detail = error.clone();
                    view.folders.clear();
                    view.files.clear();
                }
                let translated = guard.tr(&error);
                guard.bump_status(translated, true);
            }
        }

        bump_analyzer_revision(&mut guard);
        (guard.localized_analyzer(), guard.status.clone())
    };
    emit(app, "analyzer-updated", &view);
    emit(app, "status-updated", &status);
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

#[tauri::command]
pub fn analyzer_start(
    app: AppHandle,
    state: State<'_, SharedState>,
    key: String,
) -> Result<CommandAck, ApiError> {
    let Some(root) = analyzer_root_for_key(key.as_str()) else {
        let mut guard = lock_state(&state);
        report_error(
            &app,
            &mut guard,
            "That folder is not available on this computer.",
        );
        return ack();
    };
    start_analyzer(&app, &state, root);
    ack()
}

#[tauri::command]
pub fn analyzer_open(
    app: AppHandle,
    state: State<'_, SharedState>,
    path: String,
) -> Result<CommandAck, ApiError> {
    let path = PathBuf::from(path);
    if path.as_os_str().is_empty() {
        let mut guard = lock_state(&state);
        report_error(&app, &mut guard, "The selected folder is unavailable.");
        return ack();
    }
    start_analyzer(&app, &state, path);
    ack()
}

#[tauri::command]
pub fn analyzer_up(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let current = {
        let guard = lock_state(&state);
        guard
            .analyzer_report
            .as_ref()
            .map(|report| report.root.clone())
            .or_else(|| guard.analyzer_root.clone())
    };
    let Some(current) = current else {
        let mut guard = lock_state(&state);
        report_error(&app, &mut guard, "Analyze a folder before going up.");
        return ack();
    };
    match current.parent() {
        Some(parent) if parent != current => start_analyzer(&app, &state, parent.to_path_buf()),
        _ => {
            let mut guard = lock_state(&state);
            report_error(&app, &mut guard, "This is already a drive root.");
        }
    }
    ack()
}

#[tauri::command]
pub fn analyzer_refresh(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let root = {
        let guard = lock_state(&state);
        guard
            .analyzer_report
            .as_ref()
            .map(|report| report.root.clone())
            .or_else(|| guard.analyzer_root.clone())
    };
    match root {
        Some(root) => start_analyzer(&app, &state, root),
        None => {
            let mut guard = lock_state(&state);
            report_error(&app, &mut guard, "Choose a folder to analyze first.");
        }
    }
    ack()
}

#[tauri::command]
pub fn analyzer_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if !guard.analyzer_running {
            return ack();
        }
        guard.analyzer_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.analyzer;
            view.status = "CANCELLING".into();
            view.headline = "Stopping the analysis…".into();
            view.detail =
                "Finishing the current file, then keeping every measurement already taken.".into();
        }
        bump_analyzer_revision(&mut guard);
        Some(guard.localized_analyzer())
    };
    if let Some(view) = emitted {
        emit(&app, "analyzer-updated", &view);
    }
    ack()
}

#[tauri::command]
pub fn analyzer_reveal(
    app: AppHandle,
    state: State<'_, SharedState>,
    path: String,
) -> Result<CommandAck, ApiError> {
    let path = PathBuf::from(path);
    let mut guard = lock_state(&state);
    match path.parent() {
        Some(parent) if parent.is_dir() => {
            if let Err(message) = spawn_explorer_folder(parent) {
                report_error(&app, &mut guard, &message);
            }
        }
        _ => report_error(&app, &mut guard, "That file's folder is unavailable."),
    }
    ack()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_view_is_idle_with_shortcuts() {
        let view = initial_view();
        assert!(!view.running);
        assert!(!view.has_report);
        assert_eq!(view.status, "READY");
        assert_eq!(view.headline, "See what is using your disk");
        assert_eq!(view.root_path, "—");
        assert_eq!(view.total, "—");
        assert!(view.folders.is_empty());
        assert!(view.files.is_empty());
        assert!(
            view.shortcuts
                .iter()
                .any(|shortcut| shortcut.key == "home" || shortcut.key == "windows")
        );
    }

    #[test]
    fn shortcut_keys_resolve_documented_roots_only() {
        assert_eq!(
            analyzer_root_for_key("volume:D:\\"),
            Some(PathBuf::from("D:\\"))
        );
        assert_eq!(analyzer_root_for_key("volume:"), None);
        assert_eq!(analyzer_root_for_key("volume:   "), None);
        assert_eq!(analyzer_root_for_key("unknown-key"), None);
        #[cfg(windows)]
        {
            assert_eq!(
                analyzer_root_for_key("windows"),
                std::env::var_os("SystemRoot").map(PathBuf::from)
            );
        }
    }

    #[test]
    fn view_serializes_with_camel_case_keys() {
        let value = serde_json::to_value(initial_view()).unwrap();
        let names: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for expected in [
            "hasReport",
            "canUp",
            "rootPath",
            "currentPath",
            "fileTotal",
            "looseText",
            "folderNote",
            "skippedText",
            "revision",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
        assert!(!names.iter().any(|key| key.contains('_')));
    }

    #[test]
    fn report_rows_reflect_measured_data_and_limits() {
        use clearwin_core::disk::{AnalyzeReport, FolderUsage, LargeFile};

        let report = AnalyzeReport {
            root: PathBuf::from("C:\\Data"),
            started_at_unix: 0,
            finished_at_unix: 0,
            duration_ms: 1_500,
            cancelled: false,
            total_bytes: 4_000,
            total_files: 3,
            skipped: 1,
            loose_bytes: 1_000,
            loose_files: 1,
            folders: vec![FolderUsage {
                name: "Sub".into(),
                path: PathBuf::from("C:\\Data\\Sub"),
                bytes: 3_000,
                files: 2,
            }],
            folder_count: 4,
            large_files: vec![LargeFile {
                path: PathBuf::from("C:\\Data\\sub\\big.bin"),
                bytes: 2_048,
                modified_unix: None,
            }],
        };
        let mut view = AnalyzerView::base();
        apply_analyzer_report(&mut view, &report);

        assert!(view.has_report);
        assert!(view.can_up);
        assert_eq!(view.total, format::bytes(4_000));
        assert_eq!(view.file_total, "3");
        assert_eq!(view.duration, "1.5 s");
        assert!(view.loose_text.ends_with("directly in this folder"));
        assert!(view.folder_note.contains("1 of 4 folders"));
        assert!(view.skipped_text.starts_with("1 item could not be read"));
        assert_eq!(view.folders.len(), 1);
        assert_eq!(view.folders[0].share_text, "75.0% of measured");
        assert_eq!(view.files.len(), 1);
        assert_eq!(view.files[0].name, "big.bin");
        assert_eq!(view.files[0].modified, "—");
    }
}
