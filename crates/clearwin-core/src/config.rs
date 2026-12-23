//! Typed application settings stored as TOML.
//!
//! The loader is deliberately forgiving at the application boundary: a missing
//! file yields defaults, and a malformed file is preserved for inspection while
//! the app starts with defaults. Unknown keys are rejected so typos are not
//! silently ignored.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

pub const CONFIG_FILE_NAME: &str = "clearwin.toml";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    pub const fn from_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Interface language. The audit journal and generated reports keep the
/// language they were recorded in; only the live interface is translated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en", alias = "english")]
    English,
    #[serde(rename = "ru", alias = "russian")]
    Russian,
    #[serde(rename = "uk", alias = "ukrainian")]
    Ukrainian,
}

impl Language {
    /// The locale code used by the UI translation layer.
    pub const fn locale(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
            Self::Ukrainian => "uk",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
            Self::Ukrainian => "uk",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "ru" | "russian" => Some(Self::Russian),
            "uk" | "ukrainian" => Some(Self::Ukrainian),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "error" => Some(Self::Error),
            "warn" | "warning" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub behavior: BehaviorSettings,
    pub diagnostics: DiagnosticsSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppearanceSettings {
    pub theme: Theme,
    pub language: Language,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            language: Language::English,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BehaviorSettings {
    /// Ask for explicit confirmation before any cleanup runs.
    pub confirm_before_delete: bool,
    /// Start cleanup in preview-only mode.
    pub dry_run_by_default: bool,
}

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            confirm_before_delete: true,
            dry_run_by_default: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiagnosticsSettings {
    pub log_level: LogLevel,
}

impl Default for DiagnosticsSettings {
    fn default() -> Self {
        Self {
            log_level: LogLevel::Info,
        }
    }
}

impl Settings {
    /// Load settings. Returns `Ok(None)` when the file does not exist.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        match fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(CoreError::io(path.to_path_buf(), e)),
        }
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| CoreError::Config(format!("invalid settings: {e}")))
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self)
            .map_err(|e| CoreError::Config(format!("could not serialize settings: {e}")))
    }

    /// Load settings for application startup.
    ///
    /// Missing files produce defaults silently. Malformed files are copied to
    /// `<name>.invalid` and a human-readable warning is returned, so the user
    /// never loses their file and the app still starts.
    pub fn load_or_default(path: &Path) -> (Self, Option<String>) {
        match Self::load(path) {
            Ok(Some(settings)) => (settings, None),
            Ok(None) => (Self::default(), None),
            Err(error) => {
                let warning = format!(
                    "Settings could not be read ({error}). Defaults are in use; the original file was kept."
                );
                let backup = path.with_extension("toml.invalid");
                if path.is_file() {
                    let _ = fs::copy(path, &backup);
                }
                (Self::default(), Some(warning))
            }
        }
    }

    /// Persist settings atomically: write a sibling temp file, then rename it
    /// over the destination.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::io(parent.to_path_buf(), e))?;
        }

        let body = self.to_toml()?;
        let text = format!(
            "# ClearWin settings\n# This file is local to your machine. ClearWin sends nothing anywhere.\n\n{body}"
        );

        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text).map_err(|e| CoreError::io(tmp.clone(), e))?;
        fs::rename(&tmp, path).map_err(|e| CoreError::io(path.to_path_buf(), e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Theme;

    #[test]
    fn defaults_are_safe() {
        let settings = Settings::default();
        assert_eq!(settings.appearance.theme, Theme::Dark);
        assert_eq!(settings.appearance.language, Language::English);
        assert!(settings.behavior.confirm_before_delete);
        assert!(!settings.behavior.dry_run_by_default);
        assert_eq!(settings.diagnostics.log_level, LogLevel::Info);
    }

    #[test]
    fn roundtrips_through_toml() {
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Light;
        settings.appearance.language = Language::Russian;
        settings.diagnostics.log_level = LogLevel::Debug;

        let text = settings.to_toml().unwrap();
        let parsed = Settings::from_toml(&text).unwrap();
        assert_eq!(settings, parsed);
        assert!(text.contains("theme = \"light\""));
        assert!(text.contains("language = \"ru\""));
    }

    #[test]
    fn missing_language_defaults_to_english() {
        let settings = Settings::from_toml("[appearance]\ntheme = \"dark\"\n").unwrap();
        assert_eq!(settings.appearance.language, Language::English);
    }

    #[test]
    fn legacy_language_names_still_parse() {
        let settings = Settings::from_toml("[appearance]\nlanguage = \"russian\"\n").unwrap();
        assert_eq!(settings.appearance.language, Language::Russian);
        let settings = Settings::from_toml("[appearance]\nlanguage = \"english\"\n").unwrap();
        assert_eq!(settings.appearance.language, Language::English);
        let settings = Settings::from_toml("[appearance]\nlanguage = \"ukrainian\"\n").unwrap();
        assert_eq!(settings.appearance.language, Language::Ukrainian);
    }

    #[test]
    fn language_parsing_accepts_codes_and_names() {
        assert_eq!(Language::parse("ru"), Some(Language::Russian));
        assert_eq!(Language::parse("RUSSIAN"), Some(Language::Russian));
        assert_eq!(Language::parse("en"), Some(Language::English));
        assert_eq!(Language::parse("uk"), Some(Language::Ukrainian));
        assert_eq!(Language::parse("Ukrainian"), Some(Language::Ukrainian));
        assert_eq!(Language::parse("nope"), None);
        assert_eq!(Language::Russian.locale(), "ru");
        assert_eq!(Language::English.locale(), "en");
        assert_eq!(Language::Ukrainian.locale(), "uk");
    }

    #[test]
    fn rejects_unknown_keys() {
        let error =
            Settings::from_toml("[appearance]\ntheme = \"dark\"\nmystery = 1\n").unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn saves_and_loads_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clearwin.toml");
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Light;

        settings.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap().unwrap();
        assert_eq!(loaded, settings);
        assert!(!dir.path().join("clearwin.toml.tmp").exists());
    }

    #[test]
    fn malformed_file_falls_back_and_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clearwin.toml");
        fs::write(&path, "this is not toml").unwrap();

        let (settings, warning) = Settings::load_or_default(&path);
        assert_eq!(settings, Settings::default());
        assert!(warning.is_some());
        assert!(dir.path().join("clearwin.toml.invalid").is_file());
    }

    #[test]
    fn missing_file_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, warning) = Settings::load_or_default(&dir.path().join("absent.toml"));
        assert_eq!(settings, Settings::default());
        assert!(warning.is_none());
    }

    #[test]
    fn log_level_parsing_is_case_insensitive() {
        assert_eq!(LogLevel::parse("DEBUG"), Some(LogLevel::Debug));
        assert_eq!(LogLevel::parse("nope"), None);
    }
}
