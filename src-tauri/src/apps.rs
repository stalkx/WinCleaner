//! Application domain: cache-only cleanup for supported desktop apps plus the
//! installed-application catalog, official uninstaller launch, and review-only
//! leftover scan.
//!
//! Logic, safety checks, and strings mirror `crates/clearwin/src/bridge.rs`.
//! Cache cleanup only touches rebuildable cache folders; the catalog and
//! leftover scan are read-only, and uninstall uses the official Windows
//! mechanism without shell interpretation.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use clearwin_core::apps::{
    self, AppFilter, AppInstall, AppSort, Application, DiscoveryReport, LeftoverReport, RgbaIcon,
    load_icon, uninstall_launch,
};
use clearwin_core::browsers;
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
pub struct AppRowView {
    pub id: String,
    pub name: String,
    pub status: String,
    pub detail: String,
    pub installed: bool,
    pub running: bool,
    pub selected: bool,
    pub measured: bool,
    pub size: String,
    pub files: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationRowView {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub kind: String,
    pub size: String,
    pub install_date: String,
    pub location: String,
    pub status: String,
    pub status_note: String,
    pub source: String,
    pub architecture: String,
    pub running: bool,
    pub cleanup: bool,
    pub cleanup_id: String,
    pub cleanup_size: String,
    pub supported: bool,
    pub selected: bool,
    pub icon_data_url: String,
    pub has_icon: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationDetailView {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub kind: String,
    pub scope: String,
    pub architecture: String,
    pub install_location: String,
    pub install_date: String,
    pub size: String,
    pub source: String,
    pub status: String,
    pub status_note: String,
    pub uninstall_kind: String,
    pub uninstall_command: String,
    pub uninstall_enabled: bool,
    pub cleanup_supported: bool,
    pub cleanup_folders: String,
    pub cleanup_size: String,
    pub running: bool,
    pub address: String,
    pub has_address: bool,
    pub icon_data_url: String,
    pub has_icon: bool,
}

impl ApplicationDetailView {
    pub fn empty() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            publisher: String::new(),
            version: String::new(),
            kind: String::new(),
            scope: String::new(),
            architecture: String::new(),
            install_location: String::new(),
            install_date: String::new(),
            size: String::new(),
            source: String::new(),
            status: String::new(),
            status_note: String::new(),
            uninstall_kind: String::new(),
            uninstall_command: String::new(),
            uninstall_enabled: false,
            cleanup_supported: false,
            cleanup_folders: String::new(),
            cleanup_size: String::new(),
            running: false,
            address: String::new(),
            has_address: false,
            icon_data_url: String::new(),
            has_icon: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLeftoverRowView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub origin: String,
    pub size: String,
    pub files: String,
    pub confidence: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    pub ready: bool,
    pub detecting: bool,
    pub status: String,
    pub detail: String,
    pub count: i32,
    pub count_text: String,
    pub rows: Vec<ApplicationRowView>,
    pub selected: ApplicationDetailView,
    pub detail_open: bool,
    pub uninstall_confirming: bool,
    pub uninstall_running: bool,
    pub uninstall_status: String,
    pub leftovers_scanning: bool,
    pub leftovers_ready: bool,
    pub leftovers_status: String,
    pub leftovers_summary: String,
    pub leftovers_rows: Vec<AppLeftoverRowView>,
}

impl CatalogView {
    pub fn initial() -> Self {
        Self {
            ready: false,
            detecting: false,
            status: "IDLE".into(),
            detail: String::new(),
            count: 0,
            count_text: String::new(),
            rows: Vec::new(),
            selected: ApplicationDetailView::empty(),
            detail_open: false,
            uninstall_confirming: false,
            uninstall_running: false,
            uninstall_status: String::new(),
            leftovers_scanning: false,
            leftovers_ready: false,
            leftovers_status: String::new(),
            leftovers_summary: String::new(),
            leftovers_rows: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsView {
    pub detecting: bool,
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
    pub cache_app_count: i32,
    pub running_note: String,
    pub skipped_text: String,
    pub sample_caption: String,
    pub confirm_side_text: String,
    pub apps: Vec<AppRowView>,
    pub summary: Vec<CleanupSummaryRowView>,
    pub samples: Vec<String>,
    pub confirm_before_delete: bool,
    pub dry_run_default: bool,
    pub revision: u64,
    pub catalog: CatalogView,
}

impl AppsView {
    pub fn base(settings: &Settings) -> Self {
        Self {
            detecting: false,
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
            detail: "Cache-only cleanup for supported desktop applications. Messages, accounts, settings, saves, and installed games are never part of a preview.".into(),
            current_path: String::new(),
            category_progress: String::new(),
            total: "-".into(),
            files: "-".into(),
            total_label: "Measured".into(),
            files_label: "Cache files".into(),
            duration: "-".into(),
            selection: String::new(),
            selected_count: 0,
            cache_app_count: 0,
            running_note: String::new(),
            skipped_text: String::new(),
            sample_caption: String::new(),
            confirm_side_text: String::new(),
            apps: Vec::new(),
            summary: Vec::new(),
            samples: Vec::new(),
            confirm_before_delete: settings.behavior.confirm_before_delete,
            dry_run_default: settings.behavior.dry_run_by_default,
            revision: 0,
            catalog: CatalogView::initial(),
        }
    }

    pub fn reset_to_idle(&mut self) {
        self.planning = false;
        self.executing = false;
        self.has_plan = false;
        self.confirming = false;
        self.has_report = false;
        self.last_cancelled = false;
        self.dry_run = false;
        self.can_remove = false;
        self.progress = 0.0;
        self.status = "READY".into();
        self.headline = "Nothing has been removed".into();
        self.detail = "Cache-only cleanup for supported desktop applications. Messages, accounts, settings, saves, and installed games are never part of a preview.".into();
        self.total = "—".into();
        self.files = "—".into();
        self.total_label = "Measured".into();
        self.files_label = "Cache files".into();
        self.duration = "—".into();
        self.current_path.clear();
        self.category_progress.clear();
        self.summary.clear();
        self.samples.clear();
        self.sample_caption.clear();
        self.skipped_text.clear();
    }
}

pub fn initial_view(
    settings: &Settings,
    installs: &[AppInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) -> AppsView {
    let mut view = AppsView::base(settings);
    apply_app_overview(&mut view, installs, measured, selected);
    view
}

// ---------------------------------------------------------------------------
// Formatting helpers identical to the Slint bridge
// ---------------------------------------------------------------------------

pub(crate) fn app_count_text(count: usize) -> String {
    match count {
        1 => "1 application".to_string(),
        count => format!("{count} applications"),
    }
}

pub(crate) fn app_cache_count_text(count: usize) -> String {
    match count {
        1 => "1 cache folder".to_string(),
        count => format!("{count} cache folders"),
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

fn app_row(
    install: &AppInstall,
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) -> AppRowView {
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
    AppRowView {
        id: id.clone(),
        name: install.app.name().to_string(),
        status: status.to_string(),
        detail,
        installed: install.installed,
        running: install.running,
        selected: selected.contains(&id),
        measured: result.is_some(),
        size,
        files,
    }
}

fn apply_app_rows(
    view: &mut AppsView,
    installs: &[AppInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    view.apps = installs
        .iter()
        .map(|install| app_row(install, measured, selected))
        .collect();
}

fn apply_app_overview(
    view: &mut AppsView,
    installs: &[AppInstall],
    measured: Option<&ScanReport>,
    selected: &HashSet<String>,
) {
    apply_app_rows(view, installs, measured, selected);

    let total_with_cache = installs
        .iter()
        .filter(|install| !install.cache_roots.is_empty())
        .count();
    view.selection = app_selection_text(selected.len(), total_with_cache);
    view.selected_count = selected.len() as i32;
    view.cache_app_count = total_with_cache as i32;
    view.running_note = app_running_note(installs);
}

fn preview_status_message(plan: &CleanupPlan) -> String {
    if plan.total_files > 0 {
        format!(
            "Application preview ready: {} files, {}. Nothing has been removed.",
            format::count(plan.total_files),
            format::bytes(plan.total_bytes)
        )
    } else {
        "Application preview finished. No eligible cache files were found.".to_string()
    }
}

fn apply_app_plan_ui(view: &mut AppsView, plan: &CleanupPlan) {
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
        "{} of {} application caches checked",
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
            "{} cache files ({}) passed every safety check. Messages, accounts, settings, saves, and installed games are not in this preview. Nothing has been removed yet.",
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
            "No files in the selected applications passed the safety checks. Nothing will be removed."
                .into();
    }
}

// ---------------------------------------------------------------------------
// Icon encoding: dependency-free PNG so extracted RGBA icons keep alpha
// ---------------------------------------------------------------------------

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for byte in data {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn png_bytes(icon: &RgbaIcon) -> Option<Vec<u8>> {
    let width = icon.width;
    let height = icon.height;
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if icon.pixels.len() < expected {
        return None;
    }
    let row = 1 + width as usize * 4;
    let mut raw = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        let start = y * width as usize * 4;
        raw.extend_from_slice(&icon.pixels[start..start + width as usize * 4]);
    }

    let mut zlib = vec![0x78, 0x01];
    let mut offset = 0;
    while offset < raw.len() {
        let len = (raw.len() - offset).min(65535);
        let last = offset + len >= raw.len();
        zlib.push(if last { 1 } else { 0 });
        zlib.extend_from_slice(&(len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + len]);
        offset += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 80);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

fn icon_data_url(icon: Option<&RgbaIcon>) -> String {
    icon.and_then(png_bytes)
        .map(|bytes| format!("data:image/png;base64,{}", base64_encode(&bytes)))
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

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

fn is_browser_managed(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("google chrome")
        || name == "chrome"
        || name.contains("microsoft edge")
        || name.contains("mozilla firefox")
}

fn application_row(
    application: &Application,
    measured: Option<&ScanReport>,
    icon: Option<&RgbaIcon>,
    selected: bool,
) -> ApplicationRowView {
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
    ApplicationRowView {
        id: application.id.clone(),
        name: application.name.clone(),
        publisher: application
            .publisher
            .clone()
            .unwrap_or_else(|| "Publisher not recorded".to_string()),
        version: application
            .version
            .clone()
            .unwrap_or_else(|| "Version not recorded".to_string()),
        kind: application.kind.label().to_string(),
        size: application
            .size_bytes()
            .map(format::bytes)
            .unwrap_or_else(|| "Size not recorded".to_string()),
        install_date: application
            .install_date
            .clone()
            .unwrap_or_else(|| "Install date not recorded".to_string()),
        location: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Install location not recorded".to_string()),
        status: application.status.label().to_string(),
        status_note: application.status_explanation().unwrap_or_default(),
        source: application.source.clone(),
        architecture: application.architecture.clone().unwrap_or_default(),
        running: application.running,
        cleanup: !cleanup_id.is_empty() && !application.cache_roots.is_empty(),
        cleanup_id,
        cleanup_size,
        supported: application.supported.is_some(),
        selected,
        icon_data_url: icon_data_url(icon),
        has_icon: icon.is_some(),
    }
}

fn application_detail(
    application: &Application,
    measured: Option<&ScanReport>,
    icon: Option<&RgbaIcon>,
) -> ApplicationDetailView {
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
    ApplicationDetailView {
        id: application.id.clone(),
        name: application.name.clone(),
        publisher: application
            .publisher
            .clone()
            .unwrap_or_else(|| "Publisher not recorded".to_string()),
        version: application
            .version
            .clone()
            .unwrap_or_else(|| "Version not recorded".to_string()),
        kind: application.kind.label().to_string(),
        scope: application.scope.label().to_string(),
        architecture: application.architecture.clone().unwrap_or_default(),
        install_location: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Install location not recorded".to_string()),
        install_date: application
            .install_date
            .clone()
            .unwrap_or_else(|| "Install date not recorded".to_string()),
        size: application
            .size_bytes()
            .map(format::bytes)
            .unwrap_or_else(|| "Size not recorded".to_string()),
        source: application.source.clone(),
        status: application.status.label().to_string(),
        status_note,
        uninstall_kind: match uninstall.map(|info| &info.kind) {
            Some(apps::UninstallKind::Msi { .. }) => "Windows Installer",
            Some(apps::UninstallKind::Store { .. }) => "Microsoft Store",
            Some(apps::UninstallKind::Command) => "Application uninstaller",
            None => "Not recorded",
        }
        .to_string(),
        uninstall_command: uninstall
            .map(|info| info.display.clone())
            .unwrap_or_else(|| {
                "Windows does not record an uninstall command for this entry.".to_string()
            }),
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
        },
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
        },
        running: application.running,
        address: application
            .install_location
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        has_address: application
            .install_location
            .as_ref()
            .is_some_and(|path| path.is_dir()),
        icon_data_url: icon_data_url(icon),
        has_icon: icon.is_some(),
    }
}

fn rebuild_catalog(state: &mut AppState) {
    let indices = apps::filter_sort(
        &state.app_catalog,
        &state.app_search,
        state.app_filter,
        state.app_sort,
    );
    let total = state.app_catalog.len();
    let shown = indices.len();
    let rows: Vec<ApplicationRowView> = indices
        .iter()
        .map(|index| {
            let application = &state.app_catalog[*index];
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
    let selected = state
        .app_detail_id
        .as_ref()
        .and_then(|id| {
            state
                .app_catalog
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
        .unwrap_or_else(ApplicationDetailView::empty);
    let detail_note = if state.app_catalog.is_empty() {
        "Windows did not report any installed applications.".to_string()
    } else {
        format!(
            "{} application records read from the registry, Microsoft Store, and per-user program folders. No application is inferred.",
            format::count(total as u64)
        )
    };
    let has_detail = !selected.id.is_empty();
    let ready = state.app_catalog_ready;
    let detecting = state.app_catalog_detecting;
    let catalog = &mut state.app.catalog;
    catalog.rows = rows;
    catalog.count = shown as i32;
    catalog.count_text = format!(
        "{} of {} applications",
        format::count(shown as u64),
        format::count(total as u64)
    );
    catalog.ready = ready;
    catalog.detecting = detecting;
    catalog.status = if detecting {
        "SCANNING"
    } else if ready {
        "READY"
    } else {
        "IDLE"
    }
    .to_string();
    catalog.detail = detail_note;
    catalog.selected = selected;
    catalog.detail_open = has_detail;
}

fn clear_leftovers(state: &mut AppState) {
    let catalog = &mut state.app.catalog;
    catalog.leftovers_scanning = false;
    catalog.leftovers_ready = false;
    catalog.leftovers_rows.clear();
    catalog.leftovers_summary.clear();
    catalog.leftovers_status.clear();
}

fn leftover_rows(report: &LeftoverReport) -> Vec<AppLeftoverRowView> {
    report
        .candidates
        .iter()
        .map(|candidate| AppLeftoverRowView {
            id: candidate.id.clone(),
            name: candidate.name.clone(),
            path: candidate.path.display().to_string(),
            origin: candidate.origin.clone(),
            size: format::bytes(candidate.bytes),
            files: files_text(candidate.files),
            confidence: candidate.confidence.label().to_string(),
            note: candidate.note.clone(),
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

fn open_folder(app: &AppHandle, state: &mut AppState, path: &Path) {
    if !path.is_dir() {
        report_error(
            app,
            state,
            &format!("Folder is unavailable: {}", path.display()),
        );
        return;
    }
    match Command::new("explorer.exe").arg(path).spawn() {
        Ok(_) => info!(path = %path.display(), "opened folder"),
        Err(error) => {
            warn!(path = %path.display(), %error, "could not open folder");
            report_error(
                app,
                state,
                &format!("Could not open {}: {error}", path.display()),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Localization and emission
// ---------------------------------------------------------------------------

impl AppState {
    pub fn localized_apps(&self) -> AppsView {
        let tr = |text: &str| self.tr(text);
        let mut view = self.app.clone();
        view.confirm_before_delete = self.settings.behavior.confirm_before_delete;
        view.dry_run_default = self.settings.behavior.dry_run_by_default;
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
        for row in &mut view.apps {
            row.name = tr(&row.name);
            row.status = tr(&row.status);
            row.detail = tr(&row.detail);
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

        let catalog = &mut view.catalog;
        catalog.status = tr(&catalog.status);
        catalog.detail = tr(&catalog.detail);
        catalog.count_text = tr(&catalog.count_text);
        catalog.uninstall_status = tr(&catalog.uninstall_status);
        catalog.leftovers_status = tr(&catalog.leftovers_status);
        catalog.leftovers_summary = tr(&catalog.leftovers_summary);
        for row in &mut catalog.rows {
            row.name = tr(&row.name);
            row.publisher = tr(&row.publisher);
            row.version = tr(&row.version);
            row.kind = tr(&row.kind);
            row.size = tr(&row.size);
            row.install_date = tr(&row.install_date);
            row.location = tr(&row.location);
            row.status = tr(&row.status);
            row.status_note = tr(&row.status_note);
            row.source = tr(&row.source);
            row.architecture = tr(&row.architecture);
            row.cleanup_size = tr(&row.cleanup_size);
        }
        let detail = &mut catalog.selected;
        detail.name = tr(&detail.name);
        detail.publisher = tr(&detail.publisher);
        detail.version = tr(&detail.version);
        detail.kind = tr(&detail.kind);
        detail.scope = tr(&detail.scope);
        detail.architecture = tr(&detail.architecture);
        detail.install_location = tr(&detail.install_location);
        detail.install_date = tr(&detail.install_date);
        detail.size = tr(&detail.size);
        detail.source = tr(&detail.source);
        detail.status = tr(&detail.status);
        detail.status_note = tr(&detail.status_note);
        detail.uninstall_kind = tr(&detail.uninstall_kind);
        detail.uninstall_command = tr(&detail.uninstall_command);
        detail.cleanup_folders = tr(&detail.cleanup_folders);
        detail.cleanup_size = tr(&detail.cleanup_size);
        for row in &mut catalog.leftovers_rows {
            row.name = tr(&row.name);
            row.path = tr(&row.path);
            row.origin = tr(&row.origin);
            row.size = tr(&row.size);
            row.files = tr(&row.files);
            row.confidence = tr(&row.confidence);
            row.note = tr(&row.note);
        }
        view.revision = self.app_revision;
        view
    }
}

pub fn emit_apps(app: &AppHandle, state: &AppState) {
    emit(app, "apps-updated", &state.localized_apps());
}

fn bump_app_revision(state: &mut AppState) {
    state.app_revision = state.app_revision.wrapping_add(1);
    state.app.revision = state.app_revision;
}

fn ack() -> Result<CommandAck, ApiError> {
    Ok(CommandAck { ok: true })
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

pub fn spawn_app_detect(app: AppHandle, state: SharedState) {
    thread::spawn(move || {
        let installs = apps::detect_apps();
        let discovery = apps::discover();
        let icons = load_application_icons(&discovery.applications);
        finish_app_detect(&app, &state, installs, discovery, icons);
    });
}

fn finish_app_detect(
    app: &AppHandle,
    state: &SharedState,
    installs: Vec<AppInstall>,
    discovery: DiscoveryReport,
    icons: HashMap<String, Option<RgbaIcon>>,
) {
    let catalog_count = discovery.applications.len();
    let warnings = discovery.warnings.clone();
    let catalog_view = {
        let mut guard = lock_state(state);
        guard.app_catalog = discovery.applications;
        guard.app_icon_cache = icons;
        guard.app_catalog_ready = true;
        guard.app_catalog_detecting = false;
        if guard
            .app_detail_id
            .as_ref()
            .is_some_and(|id| !guard.app_catalog.iter().any(|app| &app.id == id))
        {
            guard.app_detail_id = None;
            guard.app_leftovers = None;
        }
        rebuild_catalog(&mut guard);
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(app, "apps-updated", &catalog_view);
    if !warnings.is_empty() {
        let mut guard = lock_state(state);
        let message = format!(
            "{} application records found; {} source warning{}.",
            format::count(catalog_count as u64),
            warnings.len(),
            if warnings.len() == 1 { "" } else { "s" }
        );
        let translated = guard.tr(&message);
        guard.bump_status(translated, false);
        emit(app, "status-updated", &guard.status);
    }

    let (view, cache_app_count) = {
        let mut guard = lock_state(state);
        guard.app_detecting = false;
        guard.app.detecting = false;
        if guard.app_busy || guard.app_measuring {
            bump_app_revision(&mut guard);
            let view = guard.localized_apps();
            emit(app, "apps-updated", &view);
            return;
        }

        let selectable: HashSet<String> = installs
            .iter()
            .filter(|install| {
                install.installed && !install.running && !install.cache_roots.is_empty()
            })
            .map(|install| format!("app:{}", install.app.id()))
            .collect();
        guard.app_selected.retain(|id| selectable.contains(id));
        if !guard.app_selection_touched {
            guard.app_selected = selectable;
        }

        guard.app_installs = installs;
        guard.app_measured = None;
        guard.app_plan = None;

        let installs = guard.app_installs.clone();
        let measured = guard.app_measured.clone();
        let selected = guard.app_selected.clone();
        let detected_any = installs.iter().any(|install| install.installed);
        let cache_app_count = installs
            .iter()
            .filter(|install| !install.cache_roots.is_empty())
            .count();
        let running: Vec<&str> = installs
            .iter()
            .filter(|install| install.running && !install.cache_roots.is_empty())
            .map(|install| install.app.name())
            .collect();

        guard.app.detecting = false;
        guard.app.measured = false;
        apply_app_overview(&mut guard.app, &installs, measured.as_ref(), &selected);
        if !detected_any {
            guard.app.status = "NO APPLICATIONS FOUND".into();
            guard.app.headline = "No supported application data found".into();
            guard.app.detail = "ClearWin looked for Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, and Telegram in their standard locations. Nothing is invented when an application is missing.".into();
        } else if cache_app_count == 0 {
            guard.app.status = "NO CACHE FOLDERS".into();
            guard.app.headline = "Applications found, but no cache folders".into();
            guard.app.detail = "The application data folder exists, but none of the supported cache folders were present. Open the application once, then refresh.".into();
        } else {
            guard.app.status = "APPLICATIONS FOUND".into();
            guard.app.headline = "Choose application caches to review".into();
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
            guard.app.detail = detail;
        }
        rebuild_catalog(&mut guard);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), cache_app_count)
    };
    emit(app, "apps-updated", &view);
    info!(
        applications = cache_app_count,
        "application detection finished"
    );
}

// ---------------------------------------------------------------------------
// Commands: cache cleanup workflow
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn app_refresh(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        let blocked = guard.app_busy
            || guard.app_measuring
            || guard.app_detecting
            || guard.browser_busy
            || guard.browser_measuring
            || guard.browser_detecting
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
        guard.app.reset_to_idle();
        guard.app.status = "DETECTING".into();
        guard.app.headline = "Looking for supported applications".into();
        guard.app.detail = "Reading the standard per-user and program-files folders and checking for running processes. This is read-only.".into();
        guard.app.detecting = true;
        guard.app_detecting = true;
        guard.app_catalog_detecting = true;
        guard.app.catalog.detecting = true;
        guard.app.catalog.status = "SCANNING".into();
        guard.app.catalog.detail =
            "Refreshing installed applications from Windows and loading icons. This is read-only."
                .into();
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &emitted);
    spawn_app_detect(app, Arc::clone(state.inner()));
    ack()
}

#[tauri::command]
pub fn app_measure(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.app_busy
            || guard.app_measuring
            || guard.app_detecting
            || guard.browser_busy
            || guard.browser_measuring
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
        let categories = app_categories(&guard.app_installs, None);
        if categories.is_empty() {
            report_error(
                &app,
                &mut guard,
                "No application cache folders were detected.",
            );
            return ack();
        }
        guard.app_measuring = true;
        guard.app_plan = None;
        guard.app_cancel.store(false, Ordering::SeqCst);
        {
            let view = &mut guard.app;
            view.measuring = true;
            view.measuring_cancelled = false;
            view.measured = false;
            view.has_plan = false;
            view.confirming = false;
            view.has_report = false;
            view.progress = 0.0;
            view.status = "MEASURING".into();
            view.headline = "Measuring application caches".into();
            view.detail = "Only cache folders are read. Messages, accounts, settings, saves, and installed games are never opened.".into();
            view.current_path.clear();
            view.category_progress.clear();
        }
        let message = guard.tr("Measuring application caches. Nothing is being deleted.");
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (
            guard.localized_apps(),
            guard.status.clone(),
            categories,
            guard.policy.clone(),
            Arc::clone(&guard.app_cancel),
        )
    };
    let (view, status, categories, policy, cancel) = prepared;
    emit(&app, "apps-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_app_measure(app, Arc::clone(state.inner()), categories, policy, cancel);
    ack()
}

#[tauri::command]
pub fn app_cancel_measure(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.app_measuring {
            return ack();
        }
        guard.app_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.app;
            view.status = "CANCELLING MEASUREMENT".into();
            view.headline = "Stopping the measurement…".into();
            view.detail = "Finishing the current file. Nothing is being deleted.".into();
        }
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &view);
    ack()
}

#[tauri::command]
pub fn app_toggle(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.app_busy
            || guard.app_measuring
            || guard.app_detecting
            || guard.browser_busy
            || guard.browser_measuring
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
        let Some(install) = guard
            .app_installs
            .iter()
            .find(|install| format!("app:{}", install.app.id()) == id)
        else {
            return ack();
        };
        if install.running {
            let message = format!(
                "Close {} before selecting its cache for cleanup.",
                install.app.name()
            );
            report_error(&app, &mut guard, &message);
            return ack();
        }
        if !install.installed || install.cache_roots.is_empty() {
            return ack();
        }
        guard.app_selection_touched = true;
        if !guard.app_selected.insert(id.clone()) {
            guard.app_selected.remove(&id);
        }
        guard.app_plan = None;
        let installs = guard.app_installs.clone();
        let measured = guard.app_measured.clone();
        let selected = guard.app_selected.clone();
        guard.app.reset_to_idle();
        apply_app_overview(&mut guard.app, &installs, measured.as_ref(), &selected);
        let message = guard
            .tr("Application selection changed. Build a new preview before removing anything.");
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(&app, "apps-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn app_preview(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.app_busy {
            if guard.app_executing {
                report_error(
                    &app,
                    &mut guard,
                    "An application cleanup is already running.",
                );
            }
            return ack();
        }
        if guard.app_detecting || guard.app_measuring {
            report_error(
                &app,
                &mut guard,
                "Wait for application detection or measurement to finish.",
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
        let selected = app_categories(&guard.app_installs, Some(&guard.app_selected));
        if selected.is_empty() {
            report_error(
                &app,
                &mut guard,
                "Select at least one application with cache folders.",
            );
            return ack();
        }
        guard.app_busy = true;
        guard.app_executing = false;
        guard.app_plan = None;
        guard.app_cancel.store(false, Ordering::SeqCst);
        {
            let view = &mut guard.app;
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
        let message =
            guard.tr("Building an application cache preview. No files are being deleted.");
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (
            guard.localized_apps(),
            guard.status.clone(),
            guard.app_installs.clone(),
            guard.app_selected.clone(),
            selected,
            guard.policy.clone(),
            Arc::clone(&guard.app_cancel),
        )
    };
    let (view, status, installs, selected, categories, policy, cancel) = prepared;
    emit(&app, "apps-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_app_plan(
        app,
        Arc::clone(state.inner()),
        installs,
        selected,
        categories,
        policy,
        cancel,
    );
    ack()
}

#[tauri::command]
pub fn app_cancel_preview(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        if guard.app_busy && guard.app_executing {
            return ack();
        }
        if guard.app_busy {
            guard.app_cancel.store(true, Ordering::SeqCst);
            {
                let view = &mut guard.app;
                view.status = "CANCELLING PREVIEW".into();
                view.headline = "Stopping the preview…".into();
                view.detail = "Finishing the current file. Nothing has been removed.".into();
            }
            bump_app_revision(&mut guard);
            (guard.localized_apps(), None)
        } else {
            guard.app_plan = None;
            let installs = guard.app_installs.clone();
            let measured = guard.app_measured.clone();
            let selected = guard.app_selected.clone();
            guard.app.reset_to_idle();
            apply_app_overview(&mut guard.app, &installs, measured.as_ref(), &selected);
            let message = guard.tr("Application preview discarded. Nothing was removed.");
            guard.bump_status(message, false);
            bump_app_revision(&mut guard);
            (guard.localized_apps(), Some(guard.status.clone()))
        }
    };
    emit(&app, "apps-updated", &emitted.0);
    if let Some(status) = emitted.1 {
        emit(&app, "status-updated", &status);
    }
    ack()
}

#[tauri::command]
pub fn app_request_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let outcome = {
        let guard = lock_state(&state);
        if guard.app_busy || guard.app_detecting || guard.app_measuring {
            drop(guard);
            let mut guard = lock_state(&state);
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return ack();
        }
        let Some(plan) = guard.app_plan.as_ref() else {
            drop(guard);
            let mut guard = lock_state(&state);
            report_error(
                &app,
                &mut guard,
                "Build an application cache preview first.",
            );
            return ack();
        };
        if plan.total_files == 0 {
            drop(guard);
            let mut guard = lock_state(&state);
            report_error(
                &app,
                &mut guard,
                "No eligible cache files were found in the preview.",
            );
            return ack();
        }
        (
            plan.total_files,
            plan.total_bytes,
            plan.categories.len(),
            guard.settings.behavior.dry_run_by_default,
            guard.settings.behavior.confirm_before_delete,
        )
    };
    let (files, bytes, categories, dry_run, confirm) = outcome;
    if dry_run || !confirm {
        start_app_cleanup(app, Arc::clone(state.inner()));
        return ack();
    }

    let emitted = {
        let mut guard = lock_state(&state);
        {
            let view = &mut guard.app;
            view.confirming = true;
            view.can_remove = false;
            view.status = "CONFIRM".into();
            view.headline = format!("Remove {} cache files permanently?", format::count(files));
            view.detail = format!(
                "{} from {}. Messages, accounts, settings, saves, and installed games are not part of this preview. Files are not moved to the Recycle Bin.",
                format::bytes(bytes),
                app_count_text(categories)
            );
        }
        let message = guard.tr(
            "Review the application cache confirmation. Nothing is removed until you approve it.",
        );
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(&app, "apps-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn app_confirm(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    start_app_cleanup(app, Arc::clone(state.inner()));
    ack()
}

#[tauri::command]
pub fn app_cancel_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let emitted = {
        let mut guard = lock_state(&state);
        let plan = guard.app_plan.clone();
        let Some(plan) = plan else {
            return ack();
        };
        apply_app_plan_ui(&mut guard.app, &plan);
        let message = guard.tr("Application deletion cancelled. Nothing was removed.");
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(&app, "apps-updated", &emitted.0);
    emit(&app, "status-updated", &emitted.1);
    ack()
}

#[tauri::command]
pub fn app_cancel(app: AppHandle, state: State<'_, SharedState>) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.app_executing {
            return ack();
        }
        guard.app_cancel.store(true, Ordering::SeqCst);
        {
            let view = &mut guard.app;
            view.status = "CANCELLING".into();
            view.headline = "Stopping application cleanup…".into();
            view.detail =
                "Finishing the current file. Cache files already removed stay removed.".into();
        }
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &view);
    ack()
}

// ---------------------------------------------------------------------------
// Commands: catalog, uninstall, leftovers
// ---------------------------------------------------------------------------

fn emit_catalog_change(app: &AppHandle, state: &SharedState) -> AppsView {
    let mut guard = lock_state(state);
    rebuild_catalog(&mut guard);
    bump_app_revision(&mut guard);
    let view = guard.localized_apps();
    emit(app, "apps-updated", &view);
    view
}

#[tauri::command]
pub fn catalog_search_changed(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: String,
) -> Result<CommandAck, ApiError> {
    lock_state(&state).app_search = value;
    emit_catalog_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn catalog_filter_changed(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: String,
) -> Result<CommandAck, ApiError> {
    lock_state(&state).app_filter = AppFilter::from_id(&value);
    emit_catalog_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn catalog_sort_changed(
    app: AppHandle,
    state: State<'_, SharedState>,
    value: String,
) -> Result<CommandAck, ApiError> {
    lock_state(&state).app_sort = AppSort::from_id(&value);
    emit_catalog_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn catalog_select(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    {
        let mut guard = lock_state(&state);
        if !guard
            .app_catalog
            .iter()
            .any(|application| application.id == id)
        {
            return ack();
        }
        guard.app_detail_id = Some(id);
        guard.app_leftovers = None;
        guard.app_uninstall_pending = None;
        clear_leftovers(&mut guard);
        guard.app.catalog.uninstall_confirming = false;
        guard.app.catalog.uninstall_running = false;
        guard.app.catalog.uninstall_status.clear();
    }
    emit_catalog_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn catalog_close(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    {
        let mut guard = lock_state(&state);
        guard.app_detail_id = None;
        guard.app_leftovers = None;
        guard.app_uninstall_pending = None;
        clear_leftovers(&mut guard);
        guard.app.catalog.uninstall_confirming = false;
        guard.app.catalog.uninstall_running = false;
        guard.app.catalog.uninstall_status.clear();
    }
    emit_catalog_change(&app, &state);
    ack()
}

#[tauri::command]
pub fn catalog_open_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    path: String,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    let path = PathBuf::from(path);
    if path.as_os_str().is_empty() {
        report_error(
            &app,
            &mut guard,
            "This application does not record an install folder.",
        );
    } else {
        open_folder(&app, &mut guard, &path);
    }
    ack()
}

#[tauri::command]
pub fn catalog_uninstall_request(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        let Some(application) = guard
            .app_catalog
            .iter()
            .find(|application| application.id == id)
        else {
            return ack();
        };
        let Some(uninstall) = application.uninstall.as_ref() else {
            report_error(
                &app,
                &mut guard,
                "Windows does not record an uninstall command for this application.",
            );
            return ack();
        };
        if !uninstall.usable() {
            report_error(
                &app,
                &mut guard,
                "The recorded uninstall command is incomplete.",
            );
            return ack();
        }
        if guard.app_uninstall_running {
            report_error(&app, &mut guard, "An uninstall is already running.");
            return ack();
        }
        let name = application.name.clone();
        let kind = uninstall.kind.clone();
        guard.app_uninstall_pending = Some(id);
        let catalog = &mut guard.app.catalog;
        catalog.uninstall_confirming = true;
        catalog.uninstall_running = false;
        catalog.uninstall_status = format!(
            "Uninstall {name}? ClearWin will start the official {} mechanism. The application may close. ClearWin will verify whether Windows still lists it afterwards.",
            match kind {
                apps::UninstallKind::Msi { .. } => "Windows Installer",
                apps::UninstallKind::Store { .. } => "Microsoft Store package",
                apps::UninstallKind::Command => "application uninstaller",
            }
        );
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &view);
    ack()
}

#[tauri::command]
pub fn catalog_uninstall_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        guard.app_uninstall_pending = None;
        guard.app.catalog.uninstall_confirming = false;
        guard.app.catalog.uninstall_status = "Uninstall cancelled. Nothing was started.".into();
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &view);
    ack()
}

#[tauri::command]
pub fn catalog_uninstall_confirm(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let pending = lock_state(&state).app_uninstall_pending.take();
    let Some(id) = pending else {
        let mut guard = lock_state(&state);
        report_error(
            &app,
            &mut guard,
            "Choose an application to uninstall first.",
        );
        return ack();
    };
    start_uninstall(app, Arc::clone(state.inner()), id);
    ack()
}

#[tauri::command]
pub fn leftovers_scan(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<CommandAck, ApiError> {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.app_leftovers_busy {
            report_error(&app, &mut guard, "A leftover scan is already running.");
            return ack();
        }
        let Some(application) = guard
            .app_catalog
            .iter()
            .find(|application| application.id == id)
            .cloned()
        else {
            return ack();
        };
        guard.app_leftovers = None;
        guard.app_leftovers_busy = true;
        guard.app_leftovers_cancel.store(false, Ordering::SeqCst);
        let detail_id = guard.app_detail_id.clone();
        if detail_id.as_deref() != Some(application.id.as_str()) {
            guard.app_leftovers_busy = false;
            return ack();
        }
        let catalog = &mut guard.app.catalog;
        catalog.leftovers_scanning = true;
        catalog.leftovers_ready = false;
        catalog.leftovers_rows.clear();
        catalog.leftovers_summary.clear();
        catalog.leftovers_status = format!(
            "Scanning AppData, ProgramData, and the install location for {} leftovers…",
            application.name
        );
        bump_app_revision(&mut guard);
        (
            guard.localized_apps(),
            application,
            Arc::clone(&guard.app_leftovers_cancel),
        )
    };
    let (view, application, cancel) = prepared;
    emit(&app, "apps-updated", &view);
    spawn_leftover_scan(app, Arc::clone(state.inner()), application, cancel);
    ack()
}

#[tauri::command]
pub fn leftovers_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<CommandAck, ApiError> {
    let view = {
        let mut guard = lock_state(&state);
        if !guard.app_leftovers_busy {
            return ack();
        }
        guard.app_leftovers_cancel.store(true, Ordering::SeqCst);
        guard.app.catalog.leftovers_status = "Cancelling the leftover scan…".into();
        bump_app_revision(&mut guard);
        guard.localized_apps()
    };
    emit(&app, "apps-updated", &view);
    ack()
}

#[tauri::command]
pub fn leftovers_open(
    app: AppHandle,
    state: State<'_, SharedState>,
    path: String,
) -> Result<CommandAck, ApiError> {
    let mut guard = lock_state(&state);
    let path = PathBuf::from(path);
    open_folder(&app, &mut guard, &path);
    ack()
}

// ---------------------------------------------------------------------------
// Workers: cache cleanup
// ---------------------------------------------------------------------------

fn spawn_app_measure(
    app: AppHandle,
    state: SharedState,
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
            let view = {
                let mut guard = lock_state(&state);
                apply_app_measure_progress(&mut guard.app, progress);
                bump_app_revision(&mut guard);
                guard.localized_apps()
            };
            emit(&app, "apps-updated", &view);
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

        let (view, status, dashboard) = {
            let mut guard = lock_state(&state);
            guard.app_measuring = false;
            guard.app_cancel.store(false, Ordering::SeqCst);
            guard.app_measured = Some(report.clone());
            guard.app.measuring = false;
            guard.app.measured = true;
            let installs = guard.app_installs.clone();
            let measured = guard.app_measured.clone();
            let selected = guard.app_selected.clone();
            apply_app_overview(&mut guard.app, &installs, measured.as_ref(), &selected);
            rebuild_catalog(&mut guard);
            guard.app.progress = 1.0;
            guard.app.current_path.clear();

            if report.cancelled {
                guard.app.measuring_cancelled = true;
                guard.app.status = "MEASUREMENT CANCELLED".into();
                guard.app.headline = "Partial cache sizes kept".into();
                guard.app.detail = format!(
                    "Stopped after measuring {} cache files ({}). Nothing was deleted.",
                    format::count(report.total_files()),
                    format::bytes(report.total_bytes())
                );
                let message = guard.tr(&format!(
                    "Application cache measurement cancelled. Kept {} files already measured.",
                    format::count(report.total_files())
                ));
                guard.bump_status(message, false);
            } else {
                guard.app.status = "CACHES MEASURED".into();
                guard.app.headline = "Cache sizes measured".into();
                guard.app.detail = format!(
                    "{} across {} cache files in {}. Select the applications you want to review, then build a preview.",
                    format::bytes(report.total_bytes()),
                    format::count(report.total_files()),
                    app_count_text(report.scanned_category_count())
                );
                let message = guard.tr(&format!(
                    "Measured {} of application cache. Nothing was deleted.",
                    format::bytes(report.total_bytes())
                ));
                guard.bump_status(message, false);
            }
            guard.rebuild_dashboard();
            bump_app_revision(&mut guard);
            (
                guard.localized_apps(),
                guard.status.clone(),
                guard.dashboard.clone(),
            )
        };
        emit(&app, "apps-updated", &view);
        emit(&app, "status-updated", &status);
        emit(&app, "dashboard-updated", &dashboard);

        info!(
            files = report.total_files(),
            bytes = report.total_bytes(),
            cancelled = report.cancelled,
            "application cache measurement finished"
        );
    });
}

fn apply_app_measure_progress(view: &mut AppsView, progress: &ScanProgress) {
    view.measuring = true;
    view.progress = progress.progress;
    view.total = format::bytes(progress.bytes);
    view.files = format::count(progress.files);
    view.total_label = "Measured so far".into();
    view.files_label = "Files so far".into();
    view.current_path = progress.current_path.clone();
    view.category_progress = format!(
        "{} of {} application caches finished",
        progress.completed.len(),
        progress.categories_total
    );
}

fn spawn_app_plan(
    app: AppHandle,
    state: SharedState,
    installs: Vec<AppInstall>,
    selected: HashSet<String>,
    categories: Vec<CleanupCategory>,
    policy: SafetyPolicy,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let running = browsers::running_processes();
        let blocked = selected_running_apps(&installs, &selected, &running);
        if !blocked.is_empty() {
            finish_app_plan_blocked(&app, &state, &blocked);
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
                apply_app_plan_progress(&mut guard.app, progress);
                bump_app_revision(&mut guard);
                guard.localized_apps()
            };
            emit(&app, "apps-updated", &view);
        });

        finish_app_plan(&app, &state, plan);
    });
}

fn finish_app_plan_blocked(app: &AppHandle, state: &SharedState, blocked: &[&'static str]) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.app_busy = false;
        guard.app_executing = false;
        guard.app_plan = None;
        guard.app_cancel.store(false, Ordering::SeqCst);
        for install in &mut guard.app_installs {
            if blocked.contains(&install.app.name()) {
                install.running = true;
            }
        }
        let installs = guard.app_installs.clone();
        let measured = guard.app_measured.clone();
        let selected = guard.app_selected.clone();
        {
            let view = &mut guard.app;
            view.planning = false;
            view.executing = false;
            view.has_plan = false;
            view.can_remove = false;
            view.status = "APPLICATION RUNNING".into();
            view.headline = "Close the application first".into();
            view.detail = format!(
                "{} is running. Cache files are locked and must not be changed while the application is open. Close it, refresh detection, then build the preview again.",
                blocked.join(" and ")
            );
        }
        apply_app_overview(&mut guard.app, &installs, measured.as_ref(), &selected);
        let message = guard.tr(&format!(
            "{} is running. Nothing was previewed or removed.",
            blocked.join(" and ")
        ));
        guard.bump_status(message, true);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
}

fn apply_app_plan_progress(view: &mut AppsView, progress: &PlanProgress) {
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
        "{} of {} application caches checked",
        progress.categories_done, progress.categories_total
    );
    if progress.skipped > 0 {
        view.skipped_text = format!(
            "{} items skipped so far; they are left untouched.",
            format::count(progress.skipped)
        );
    }
}

fn finish_app_plan(app: &AppHandle, state: &SharedState, plan: CleanupPlan) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.app_busy = false;
        guard.app_executing = false;
        guard.app_cancel.store(false, Ordering::SeqCst);
        guard.app_plan = None;

        if plan.cancelled {
            {
                let view = &mut guard.app;
                view.planning = false;
                view.executing = false;
                view.has_plan = false;
                view.can_remove = false;
                view.status = "PREVIEW CANCELLED".into();
                view.headline = "Application preview stopped".into();
                view.detail = "You cancelled the preview. No cache files were removed; every measurement kept is real.".into();
                view.total = format::bytes(plan.total_bytes);
                view.files = format::count(plan.total_files);
                view.total_label = "Measured before cancel".into();
                view.files_label = "Files found".into();
                view.duration = format_duration(plan.duration_ms);
                view.current_path.clear();
                view.category_progress = format!(
                    "{} of {} application caches checked",
                    plan.categories.len(),
                    plan.categories_planned
                );
                view.summary = build_plan_summary(&plan.categories);
                let samples = plan.sample_paths(SAMPLE_PATH_LIMIT);
                view.sample_caption = plan_sample_caption(plan.total_files, samples.len());
                view.samples = samples;
                view.skipped_text = plan_skip_text(&plan);
            }
            let message = guard.tr("Application preview cancelled. Nothing was removed.");
            guard.bump_status(message, false);
            bump_app_revision(&mut guard);
            (guard.localized_apps(), guard.status.clone())
        } else {
            apply_app_plan_ui(&mut guard.app, &plan);
            let message = guard.tr(&preview_status_message(&plan));
            guard.bump_status(message, false);
            let files = plan.total_files;
            let bytes = plan.total_bytes;
            let skipped = plan.skipped_total();
            let duration_ms = plan.duration_ms;
            guard.app_plan = Some(plan);
            bump_app_revision(&mut guard);
            info!(
                files,
                bytes, skipped, duration_ms, "application cache preview built"
            );
            (guard.localized_apps(), guard.status.clone())
        }
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
}

fn start_app_cleanup(app: AppHandle, state: SharedState) {
    let prepared = {
        let mut guard = lock_state(&state);
        if guard.app_busy
            || guard.app_detecting
            || guard.app_measuring
            || guard.scan_running
            || guard.cleanup_busy
        {
            report_error(
                &app,
                &mut guard,
                "Wait for the current operation to finish.",
            );
            return;
        }
        let Some(plan) = guard.app_plan.as_ref() else {
            report_error(
                &app,
                &mut guard,
                "Build an application cache preview first.",
            );
            return;
        };
        if plan.total_files == 0 {
            report_error(
                &app,
                &mut guard,
                "No eligible cache files were found in the preview.",
            );
            return;
        }
        let plan = guard
            .app_plan
            .take()
            .expect("plan checked immediately above");
        let categories = app_categories(&guard.app_installs, Some(&guard.app_selected));
        let policy = guard.policy.clone().with_extra_approved(
            categories
                .iter()
                .flat_map(|category| category.roots.clone()),
        );
        guard.app_busy = true;
        guard.app_executing = true;
        guard.app_cancel.store(false, Ordering::SeqCst);
        let dry_run = guard.settings.behavior.dry_run_by_default;
        {
            let view = &mut guard.app;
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
            "Application cache dry run started. Files are validated but not deleted."
        } else {
            "Application cache cleanup started. Messages, accounts, and saves are not included."
        });
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (
            guard.localized_apps(),
            guard.status.clone(),
            plan,
            policy,
            Arc::clone(&guard.app_cancel),
            guard.app_installs.clone(),
            guard.app_selected.clone(),
            dry_run,
        )
    };
    let (view, status, plan, policy, cancel, installs, selected, dry_run) = prepared;
    emit(&app, "apps-updated", &view);
    emit(&app, "status-updated", &status);
    spawn_app_cleanup(
        app,
        state,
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
    app: AppHandle,
    state: SharedState,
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
            finish_app_cleanup_blocked(&app, &state, plan, &blocked);
            return;
        }

        let report = cleaner::execute(&plan, &policy, &cancel, options, |progress| {
            let view = {
                let mut guard = lock_state(&state);
                apply_app_cleanup_progress(&mut guard.app, progress, options.dry_run);
                bump_app_revision(&mut guard);
                guard.localized_apps()
            };
            emit(&app, "apps-updated", &view);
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

        finish_app_cleanup(&app, &state, report);
    });
}

fn finish_app_cleanup_blocked(
    app: &AppHandle,
    state: &SharedState,
    plan: CleanupPlan,
    blocked: &[&'static str],
) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.app_busy = false;
        guard.app_executing = false;
        guard.app_cancel.store(false, Ordering::SeqCst);
        guard.app_plan = Some(plan.clone());
        for install in &mut guard.app_installs {
            if blocked.contains(&install.app.name()) {
                install.running = true;
            }
        }
        let installs = guard.app_installs.clone();
        let measured = guard.app_measured.clone();
        let selected = guard.app_selected.clone();

        apply_app_plan_ui(&mut guard.app, &plan);
        apply_app_rows(&mut guard.app, &installs, measured.as_ref(), &selected);
        {
            let view = &mut guard.app;
            view.status = "APPLICATION RUNNING".into();
            view.headline = "Close the application first".into();
            view.detail = format!(
                "{} started while the cleanup was about to run. Cache files must not be changed while the application is open. Close it, refresh detection, then build the preview again.",
                blocked.join(" and ")
            );
            view.can_remove = false;
        }
        let message = guard.tr(&format!(
            "{} is running. Nothing was removed.",
            blocked.join(" and ")
        ));
        guard.bump_status(message, true);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
}

fn apply_app_cleanup_progress(view: &mut AppsView, progress: &CleanupProgress, dry_run: bool) {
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

fn finish_app_cleanup(app: &AppHandle, state: &SharedState, report: CleanupReport) {
    let files = format::count(report.files);
    let bytes = format::bytes(report.bytes);
    let skipped = report.skipped_total();

    let (view, status, dashboard) = {
        let mut guard = lock_state(state);
        guard.app_busy = false;
        guard.app_executing = false;
        guard.app_cancel.store(false, Ordering::SeqCst);
        guard.app_plan = None;
        if !report.dry_run && report.files > 0 {
            guard.app_measured = None;
        }
        let installs = guard.app_installs.clone();
        let measured = guard.app_measured.clone();
        let selected = guard.app_selected.clone();
        {
            let view = &mut guard.app;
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
                view.headline = "Application cleanup stopped".into();
                view.detail = if report.dry_run {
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
                };
            } else if report.dry_run {
                view.status = "DRY RUN COMPLETE".into();
                view.headline = "No cache files were deleted".into();
                view.detail = format!(
                    "Validated {files} cache files ({bytes}) that would be removed from {}. This was preview mode; every file is untouched.",
                    app_count_text(report.categories.len())
                );
            } else if report.files == 0 {
                view.status = "CLEANUP COMPLETE".into();
                view.headline = "No cache files were removed".into();
                view.detail =
                    "Every planned cache file was skipped by the final safety checks. Nothing changed."
                        .into();
            } else {
                view.status = "CLEANUP COMPLETE".into();
                view.headline = "Application cache removed".into();
                view.detail = format!(
                    "Permanently removed {files} cache files ({bytes}) from {}. Messages, accounts, settings, saves, and installed games were not touched.",
                    app_count_text(report.categories.len())
                );
            }
        }

        let raw_status = if report.cancelled {
            if report.dry_run {
                format!(
                    "Application dry run cancelled after validating {files} files. Nothing was deleted."
                )
            } else {
                format!("Application cleanup cancelled after removing {files} files ({bytes}).")
            }
        } else if report.dry_run {
            format!(
                "Application dry run complete: {files} files ({bytes}) would be removed. Nothing was deleted."
            )
        } else if report.files == 0 {
            "Application cleanup finished. No files were removed.".to_string()
        } else if skipped > 0 {
            format!(
                "Application cleanup complete: removed {files} files ({bytes}); {skipped} skipped."
            )
        } else {
            format!("Application cleanup complete: removed {files} files ({bytes}).")
        };
        let message = guard.tr(&raw_status);
        guard.bump_status(message, false);

        apply_app_rows(&mut guard.app, &installs, measured.as_ref(), &selected);
        rebuild_catalog(&mut guard);
        if !report.dry_run && report.files > 0 {
            guard.app.measured = false;
        }
        guard.rebuild_dashboard();
        bump_app_revision(&mut guard);
        (
            guard.localized_apps(),
            guard.status.clone(),
            guard.dashboard.clone(),
        )
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
    emit(app, "dashboard-updated", &dashboard);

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

// ---------------------------------------------------------------------------
// Workers: uninstall and leftovers
// ---------------------------------------------------------------------------

fn start_uninstall(app: AppHandle, state: SharedState, id: String) {
    let (name, info) = {
        let guard = lock_state(&state);
        let Some(application) = guard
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
    let (view, status) = {
        let mut guard = lock_state(&state);
        guard.app_uninstall_running = true;
        guard.app_uninstall_pending = None;
        guard.app.catalog.uninstall_confirming = false;
        guard.app.catalog.uninstall_running = true;
        guard.app.catalog.uninstall_status = format!("Started: {}", launch.display());
        let message = guard.tr(&format!("Running the official uninstaller for {name}…"));
        guard.bump_status(message, false);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(&app, "apps-updated", &view);
    emit(&app, "status-updated", &status);

    thread::spawn(move || {
        let mut command = Command::new(&launch.program);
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
        finish_uninstall(
            &app,
            &state,
            &id,
            &name,
            outcome,
            still_listed,
            discovery,
            icons,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn finish_uninstall(
    app: &AppHandle,
    state: &SharedState,
    id: &str,
    name: &str,
    outcome: Result<(), String>,
    still_listed: bool,
    discovery: DiscoveryReport,
    icons: HashMap<String, Option<RgbaIcon>>,
) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.app_uninstall_running = false;
        guard.app_uninstall_pending = None;
        guard.app_catalog = discovery.applications;
        guard.app_icon_cache = icons;
        guard.app_catalog_ready = true;
        guard.app_catalog_detecting = false;
        if !still_listed && guard.app_detail_id.as_deref() == Some(id) {
            guard.app_detail_id = None;
            guard.app_leftovers = None;
        }
        rebuild_catalog(&mut guard);
        guard.app.catalog.uninstall_running = false;
        guard.app.catalog.uninstall_confirming = false;

        let is_error = !(outcome.is_ok() && !still_listed);
        let raw_status = match outcome {
            Ok(()) if !still_listed => {
                clear_leftovers(&mut guard);
                guard.app.catalog.uninstall_status = format!(
                    "{name} is no longer listed by Windows. The list was refreshed from real records."
                );
                format!("{name} was uninstalled. ClearWin verified the removal.")
            }
            Ok(()) => {
                guard.app.catalog.uninstall_status = format!(
                    "The uninstaller finished, but Windows still lists {name}. Review its remaining entry, then refresh."
                );
                format!("{name} is still listed by Windows after the uninstaller finished.")
            }
            Err(error) => {
                guard.app.catalog.uninstall_status = error.clone();
                error
            }
        };
        let translated = guard.tr(&raw_status);
        guard.bump_status(translated, is_error);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
}

fn spawn_leftover_scan(
    app: AppHandle,
    state: SharedState,
    application: Application,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let roots = apps::AppRoots::from_env();
        let report = apps::find_leftovers(&application, &roots, &cancel);
        finish_leftover_scan(&app, &state, report);
    });
}

fn finish_leftover_scan(app: &AppHandle, state: &SharedState, report: LeftoverReport) {
    let (view, status) = {
        let mut guard = lock_state(state);
        guard.app_leftovers_busy = false;
        guard.app_leftovers_cancel.store(false, Ordering::SeqCst);
        if guard.app_detail_id.as_deref() != Some(report.app_id.as_str()) {
            return;
        }
        guard.app_leftovers = Some(report.clone());
        let catalog = &mut guard.app.catalog;
        catalog.leftovers_scanning = false;
        catalog.leftovers_ready = true;
        catalog.leftovers_status = leftovers_status(&report);
        catalog.leftovers_summary = if report.candidates.is_empty() {
            String::new()
        } else {
            format!(
                "{} · {} folders",
                format::bytes(report.total_bytes()),
                format::count(report.candidates.len() as u64)
            )
        };
        catalog.leftovers_rows = leftover_rows(&report);
        let message = if !report.warnings.is_empty() {
            report.warnings.join(" · ")
        } else {
            "Leftover scan finished. Nothing was removed.".to_string()
        };
        let translated = guard.tr(&message);
        guard.bump_status(translated, false);
        bump_app_revision(&mut guard);
        (guard.localized_apps(), guard.status.clone())
    };
    emit(app, "apps-updated", &view);
    emit(app, "status-updated", &status);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwin_core::apps::AppKind;

    fn install(app: AppKind, running: bool, roots: &[&str]) -> AppInstall {
        AppInstall {
            app,
            installed: true,
            running,
            cache_roots: roots.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn app_rows_describe_detection_and_measurements() {
        let running = install(AppKind::Discord, true, &["C:/x/Cache"]);
        let row = app_row(&running, None, &HashSet::new());
        assert_eq!(row.status, "RUNNING");
        assert_eq!(row.files, "Close app to clean");

        let ready = install(AppKind::Slack, false, &["C:/x/Cache", "C:/x/GPUCache"]);
        let row = app_row(&ready, None, &HashSet::new());
        assert_eq!(row.status, "READY");
        assert_eq!(row.files, "Measure to see size");
        assert!(row.detail.contains("2 cache folders"));
    }

    #[test]
    fn app_categories_only_include_selected() {
        let installs = vec![
            install(AppKind::Discord, false, &["C:/x/Cache"]),
            install(AppKind::Slack, false, &["C:/y/Cache"]),
        ];
        let mut selected = HashSet::new();
        selected.insert("app:discord".to_string());
        let categories = app_categories(&installs, Some(&selected));
        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].id, "app:discord");
    }

    #[test]
    fn selection_and_count_helpers_match_bridge() {
        assert_eq!(app_count_text(1), "1 application");
        assert_eq!(app_count_text(2), "2 applications");
        assert_eq!(
            app_selection_text(0, 0),
            "No application cache folders detected"
        );
        assert_eq!(
            app_selection_text(1, 2),
            "1 of 2 detected applications selected · cache only"
        );
    }

    #[test]
    fn png_encoding_produces_valid_signature_and_base64() {
        let icon = RgbaIcon {
            width: 1,
            height: 1,
            pixels: vec![255, 0, 0, 255],
        };
        let url = icon_data_url(Some(&icon));
        assert!(url.starts_with("data:image/png;base64,"));
        assert_eq!(base64_encode(b"PNG"), "UE5H");
        assert!(!url.is_empty());
        let png = png_bytes(&icon).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(icon_data_url(None).is_empty());
    }
}
