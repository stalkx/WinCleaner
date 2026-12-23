//! Typed IPC payloads. Every struct uses camelCase on the wire and contains
//! only presentation-ready values produced by the Rust adapter.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::browsers::BrowserView;
use crate::cleanup::CleanupView;
use crate::reports::ReportsView;
use crate::startup::StartupView;

/// Error returned from a Tauri command. The message is already translated.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub message: String,
    pub is_error: bool,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub theme: String,
    pub language: String,
    pub confirm_before_delete: bool,
    pub dry_run_default: bool,
    pub log_level: String,
    pub portable: bool,
    pub config_file: String,
    pub data_dir: String,
    pub log_dir: String,
    pub reports_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRowView {
    pub name: String,
    pub mount: String,
    pub file_system: String,
    pub kind: String,
    pub total: String,
    pub free: String,
    pub capacity_text: String,
    pub used_percent: f32,
    pub removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityRowView {
    pub title: String,
    pub detail: String,
    pub when: String,
    pub success: bool,
}

/// Dashboard content. Field names mirror the Slint dashboard properties so the
/// frontend renders the same facts in the same places.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardView {
    pub host_name: String,
    pub os_name: String,
    pub os_version: String,
    pub cpu_name: String,
    pub cores_text: String,
    pub memory_text: String,
    pub uptime_text: String,
    pub reclaimable_text: String,
    pub detected_files_text: String,
    pub fixed_storage_text: String,
    pub memory_percent: f32,
    pub fixed_storage_percent: f32,
    pub last_scan_text: String,
    pub disks: Vec<DiskRowView>,
    pub activity: Vec<ActivityRowView>,
    pub refreshing: bool,
    pub revision: u64,
}

impl DashboardView {
    pub fn initial() -> Self {
        Self {
            host_name: "—".into(),
            os_name: "—".into(),
            os_version: "—".into(),
            cpu_name: "—".into(),
            cores_text: "—".into(),
            memory_text: "—".into(),
            uptime_text: "—".into(),
            reclaimable_text: "—".into(),
            detected_files_text: "—".into(),
            fixed_storage_text: "—".into(),
            memory_percent: 0.0,
            fixed_storage_percent: 0.0,
            last_scan_text: "Never".into(),
            disks: Vec::new(),
            activity: Vec::new(),
            refreshing: false,
            revision: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: String,
    pub build_profile: String,
    pub portable: bool,
    pub config_file: String,
    pub data_dir: String,
    pub log_dir: String,
    pub settings: SettingsView,
    pub status: StatusView,
    pub translations: BTreeMap<String, BTreeMap<String, String>>,
    pub dashboard: DashboardView,
    pub cleanup: CleanupView,
    pub browsers: BrowserView,
    pub startup: StartupView,
    pub reports: ReportsView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAck {
    pub ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(value: &serde_json::Value) -> Vec<String> {
        value.as_object().expect("object").keys().cloned().collect()
    }

    #[test]
    fn dashboard_view_serializes_with_camel_case_keys() {
        let value = serde_json::to_value(DashboardView::initial()).unwrap();
        let names = keys(&value);
        for expected in [
            "hostName",
            "osName",
            "osVersion",
            "cpuName",
            "coresText",
            "memoryText",
            "uptimeText",
            "reclaimableText",
            "detectedFilesText",
            "fixedStorageText",
            "memoryPercent",
            "fixedStoragePercent",
            "lastScanText",
            "refreshing",
            "revision",
        ] {
            assert!(
                names.iter().any(|key| key == expected),
                "missing {expected}"
            );
        }
        assert!(!names.iter().any(|key| key.contains('_')));
    }

    #[test]
    fn bootstrap_and_settings_use_the_documented_wire_names() {
        let settings = SettingsView {
            theme: "dark".into(),
            language: "en".into(),
            confirm_before_delete: true,
            dry_run_default: false,
            log_level: "info".into(),
            portable: true,
            config_file: "config.toml".into(),
            data_dir: "data".into(),
            log_dir: "logs".into(),
            reports_dir: "reports".into(),
        };
        let value = serde_json::to_value(&settings).unwrap();
        let names = keys(&value);
        for expected in [
            "confirmBeforeDelete",
            "dryRunDefault",
            "logLevel",
            "configFile",
            "dataDir",
            "logDir",
            "reportsDir",
        ] {
            assert!(
                names.iter().any(|key| key == expected),
                "missing {expected}"
            );
        }

        let bootstrap = Bootstrap {
            version: "0.1.0".into(),
            build_profile: "Debug".into(),
            portable: true,
            config_file: "config.toml".into(),
            data_dir: "data".into(),
            log_dir: "logs".into(),
            settings,
            status: StatusView {
                message: "Ready".into(),
                is_error: false,
                revision: 3,
            },
            translations: BTreeMap::from([
                (
                    "ru".to_string(),
                    BTreeMap::from([("Dashboard".to_string(), "Обзор".to_string())]),
                ),
                (
                    "uk".to_string(),
                    BTreeMap::from([("Dashboard".to_string(), "Огляд".to_string())]),
                ),
            ]),
            dashboard: DashboardView::initial(),
            cleanup: CleanupView::base(&clearwin_core::config::Settings::default()),
            browsers: BrowserView::base(&clearwin_core::config::Settings::default()),
            startup: StartupView::base(&clearwin_core::config::Settings::default()),
            reports: ReportsView::base(),
        };
        let value = serde_json::to_value(&bootstrap).unwrap();
        let names = keys(&value);
        assert!(names.iter().any(|key| key == "buildProfile"));
        assert!(names.iter().any(|key| key == "dashboard"));
        assert!(names.iter().any(|key| key == "cleanup"));
        assert!(names.iter().any(|key| key == "browsers"));
        assert!(names.iter().any(|key| key == "startup"));
        assert!(names.iter().any(|key| key == "reports"));
        assert!(value["status"]["isError"].is_boolean());
        assert_eq!(value["translations"]["ru"]["Dashboard"], "Обзор");
        assert_eq!(value["translations"]["uk"]["Dashboard"], "Огляд");
    }

    #[test]
    fn api_error_is_plain_code_and_message() {
        let value = serde_json::to_value(ApiError::new("bad-input", "Not valid")).unwrap();
        assert_eq!(value["code"], "bad-input");
        assert_eq!(value["message"], "Not valid");
    }
}
