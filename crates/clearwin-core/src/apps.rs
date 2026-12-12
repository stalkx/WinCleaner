//! Cache-only application discovery for supported desktop applications.
//!
//! Like [`crate::browsers`], this module knows only rebuildable cache folders.
//! Messages, accounts, settings, local databases, saved downloads, installed
//! games, cloud saves, extensions, workspace storage, and session files are never
//! part of a detected cache root, so they cannot reach the cleanup engine through
//! this module.
//!
//! Detection is read-only. Running applications are reported so the interface can
//! refuse to touch a live cache; deletion is still revalidated file by file by
//! [`crate::cleaner`].

use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use crate::browsers::running_processes;
use crate::scanner::{CategoryFilter, CategorySafety, CleanupCategory};

pub mod discovery;
pub mod icon;
pub use discovery::{
    AppFilter, AppSort, AppStatus, Application, DiscoveryReport, InstallKind, InstallScope,
    LeftoverCandidate, LeftoverConfidence, LeftoverReport, UninstallInfo, UninstallKind, discover,
    filter_sort, find_leftovers, uninstall_launch,
};
pub use icon::{RgbaIcon, load_icon};

/// Chromium cache folders used by Electron-based applications.
pub const CHROMIUM_CACHE_FOLDERS: &[&str] = &["Cache", "Code Cache", "GPUCache"];

/// Supported applications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppKind {
    Discord,
    DiscordPtb,
    DiscordCanary,
    Slack,
    VisualStudioCode,
    Steam,
    EpicGames,
    Telegram,
    Spotify,
    Teams,
}

/// Where an application keeps its data by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppLocation {
    Roaming,
    Local,
    ProgramFiles,
}

impl AppKind {
    pub const ALL: [Self; 10] = [
        Self::Discord,
        Self::DiscordPtb,
        Self::DiscordCanary,
        Self::Slack,
        Self::VisualStudioCode,
        Self::Steam,
        Self::EpicGames,
        Self::Telegram,
        Self::Spotify,
        Self::Teams,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Discord => "discord",
            Self::DiscordPtb => "discord-ptb",
            Self::DiscordCanary => "discord-canary",
            Self::Slack => "slack",
            Self::VisualStudioCode => "vscode",
            Self::Steam => "steam",
            Self::EpicGames => "epic-games",
            Self::Telegram => "telegram",
            Self::Spotify => "spotify",
            Self::Teams => "teams",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Discord => "Discord",
            Self::DiscordPtb => "Discord PTB",
            Self::DiscordCanary => "Discord Canary",
            Self::Slack => "Slack",
            Self::VisualStudioCode => "Visual Studio Code",
            Self::Steam => "Steam",
            Self::EpicGames => "Epic Games Launcher",
            Self::Telegram => "Telegram Desktop",
            Self::Spotify => "Spotify",
            Self::Teams => "Microsoft Teams",
        }
    }

    /// Executable names used only for running-process detection.
    pub const fn process_names(self) -> &'static [&'static str] {
        match self {
            Self::Discord => &["discord.exe"],
            Self::DiscordPtb => &["discordptb.exe"],
            Self::DiscordCanary => &["discordcanary.exe"],
            Self::Slack => &["slack.exe"],
            Self::VisualStudioCode => &["code.exe"],
            Self::Steam => &["steam.exe", "steamwebhelper.exe"],
            Self::EpicGames => &["epicgameslauncher.exe"],
            Self::Telegram => &["telegram.exe"],
            Self::Spotify => &["spotify.exe"],
            Self::Teams => &["teams.exe", "ms-teams.exe", "msteams.exe"],
        }
    }

    /// The default install/data folder for this application.
    const fn base(self) -> (&'static str, AppLocation) {
        match self {
            Self::Discord => ("discord", AppLocation::Roaming),
            Self::DiscordPtb => ("discordptb", AppLocation::Roaming),
            Self::DiscordCanary => ("discordcanary", AppLocation::Roaming),
            Self::Slack => ("Slack", AppLocation::Roaming),
            Self::VisualStudioCode => ("Code", AppLocation::Roaming),
            Self::Steam => ("Steam", AppLocation::ProgramFiles),
            Self::EpicGames => ("EpicGamesLauncher", AppLocation::Local),
            Self::Telegram => ("Telegram Desktop", AppLocation::Roaming),
            Self::Spotify => ("Spotify", AppLocation::Local),
            Self::Teams => ("Microsoft/Teams", AppLocation::Roaming),
        }
    }

    /// Cache-only subfolders relative to the application base folder.
    const fn cache_subfolders(self) -> &'static [&'static str] {
        match self {
            Self::Discord | Self::DiscordPtb | Self::DiscordCanary | Self::Slack => {
                CHROMIUM_CACHE_FOLDERS
            }
            Self::VisualStudioCode => &["Cache", "Code Cache", "GPUCache", "CachedData"],
            Self::Steam => &[
                "appcache/httpcache",
                "appcache/librarycache",
                "steamapps/shadercache",
            ],
            Self::EpicGames => &[
                "Saved/webcache",
                "Saved/webcache_4147",
                "Saved/webcache_4430",
            ],
            Self::Telegram => &["tdata/user_data/cache"],
            Self::Spotify => &["Storage", "Browser/Cache"],
            Self::Teams => &["Cache", "Code Cache", "GPUCache"],
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::Discord | Self::DiscordPtb | Self::DiscordCanary => {
                "Rebuildable Discord web and GPU cache."
            }
            Self::Slack => "Rebuildable Slack web and GPU cache.",
            Self::VisualStudioCode => "Rebuildable editor and extension-host cache.",
            Self::Steam => "Rebuildable launcher, library, and shader cache.",
            Self::EpicGames => "Rebuildable launcher web cache.",
            Self::Telegram => "Rebuildable cached media.",
            Self::Spotify => "Rebuildable streamed-audio and web cache.",
            Self::Teams => "Rebuildable Teams web and GPU cache.",
        }
    }

    const fn note(self) -> &'static str {
        match self {
            Self::Discord | Self::DiscordPtb | Self::DiscordCanary => {
                "Cache-only. Messages, attachments, account data, settings, and local databases are never included."
            }
            Self::Slack => {
                "Cache-only. Messages, files, workspace data, and sign-in state are never included."
            }
            Self::VisualStudioCode => {
                "Cache-only. Settings, extensions, workspace storage, and local history are never included."
            }
            Self::Steam => {
                "Cache-only. Installed games, saves, account data, and workshop content are never included."
            }
            Self::EpicGames => {
                "Cache-only. Installed games, account data, and cloud saves are never included."
            }
            Self::Telegram => {
                "Cached media only. Chats, account data, session files, and saved downloads are never included."
            }
            Self::Spotify => {
                "Cache-only. Account data, playlists, downloads you keep offline, and saved music files are never included."
            }
            Self::Teams => {
                "Cache-only. Chats, files, meetings, account data, and sign-in state are never included."
            }
        }
    }

    /// Match a detected display name to a supported cleanup profile.
    ///
    /// Matching is deliberately conservative: only well-known names and the
    /// publisher-qualified variants Windows reports are accepted.
    pub fn from_display_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let has = |needle: &str| lower.contains(needle);
        if has("discord") {
            if has("canary") {
                return Some(Self::DiscordCanary);
            }
            if has("ptb") {
                return Some(Self::DiscordPtb);
            }
            return Some(Self::Discord);
        }
        if has("visual studio code") || lower == "code" {
            return Some(Self::VisualStudioCode);
        }
        if has("telegram") {
            return Some(Self::Telegram);
        }
        if has("epic games") {
            return Some(Self::EpicGames);
        }
        if has("spotify") {
            return Some(Self::Spotify);
        }
        if has("steam") {
            return Some(Self::Steam);
        }
        if has("slack") {
            return Some(Self::Slack);
        }
        if has("microsoft teams") || lower == "teams" || has("teams classic") {
            return Some(Self::Teams);
        }
        None
    }

    /// Existing cache roots for this application below explicit data roots.
    pub fn cache_roots_in(self, roots: &AppRoots) -> Vec<PathBuf> {
        let Some(base) = app_base(roots, self) else {
            return Vec::new();
        };
        if !base.is_dir() {
            return Vec::new();
        }
        self.cache_subfolders()
            .iter()
            .map(|folder| join_relative(&base, folder))
            .filter(|folder| folder.is_dir())
            .collect()
    }
}

/// Detection result for one supported application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInstall {
    pub app: AppKind,
    pub installed: bool,
    pub running: bool,
    /// Existing cache roots only. Missing folders are omitted.
    pub cache_roots: Vec<PathBuf>,
}

impl AppInstall {
    /// Build the cache-only cleanup category for this application, if it has any
    /// cache folders.
    pub fn cleanup_category(&self) -> Option<CleanupCategory> {
        if self.cache_roots.is_empty() {
            return None;
        }
        Some(CleanupCategory {
            id: format!("app:{}", self.app.id()),
            title: self.app.name().to_string(),
            description: self.app.description().to_string(),
            note: self.app.note().to_string(),
            safety: CategorySafety::Safe,
            filter: CategoryFilter::Everything,
            roots: self.cache_roots.clone(),
        })
    }

    /// Folder names for a compact, truthful detail line.
    pub fn folder_names(&self) -> Vec<String> {
        self.cache_roots
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().to_string())
            .collect()
    }
}

/// Base directories used for detection. Kept explicit so tests can use fixture
/// folders instead of the real user profile and program files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppRoots {
    pub roaming_appdata: Option<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub program_data: Option<PathBuf>,
    pub program_files: Option<PathBuf>,
    pub program_files_x86: Option<PathBuf>,
}

impl AppRoots {
    pub fn from_env() -> Self {
        Self {
            roaming_appdata: env::var_os("APPDATA").map(PathBuf::from),
            local_appdata: env::var_os("LOCALAPPDATA").map(PathBuf::from),
            program_data: env::var_os("ProgramData").map(PathBuf::from).or_else(|| {
                env::var_os("SystemDrive").map(|drive| PathBuf::from(drive).join("ProgramData"))
            }),
            program_files: env::var_os("ProgramFiles").map(PathBuf::from),
            program_files_x86: env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        }
    }
}

/// Detect supported applications using the current environment and process list.
pub fn detect_apps() -> Vec<AppInstall> {
    detect_in(&AppRoots::from_env(), &running_processes())
}

/// Detect applications against explicit roots and a process-name set.
///
/// Process names are compared case-insensitively. Windows names include the
/// `.exe` suffix; other spellings are reported as not running rather than
/// guessed.
pub fn detect_in(roots: &AppRoots, running_processes: &HashSet<String>) -> Vec<AppInstall> {
    let running_names: HashSet<String> = running_processes
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    AppKind::ALL
        .into_iter()
        .map(|app| {
            let base = app_base(roots, app);
            let installed = base.as_ref().is_some_and(|base| base.is_dir());
            let cache_roots = base
                .as_deref()
                .filter(|_| installed)
                .map(|base| {
                    app.cache_subfolders()
                        .iter()
                        .map(|folder| join_relative(base, folder))
                        .filter(|folder| folder.is_dir())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let running = app
                .process_names()
                .iter()
                .any(|name| running_names.contains(*name));
            AppInstall {
                app,
                installed,
                running,
                cache_roots,
            }
        })
        .collect()
}

fn app_base(roots: &AppRoots, app: AppKind) -> Option<PathBuf> {
    let (folder, location) = app.base();
    match location {
        AppLocation::Roaming => roots
            .roaming_appdata
            .as_ref()
            .map(|base| join_relative(base, folder)),
        AppLocation::Local => roots
            .local_appdata
            .as_ref()
            .map(|base| join_relative(base, folder)),
        // Steam may be installed in either program-files location. Prefer the
        // 32-bit folder, then the 64-bit folder; never search other drives or
        // invent a library location.
        AppLocation::ProgramFiles => roots
            .program_files_x86
            .as_ref()
            .map(|base| join_relative(base, folder))
            .filter(|path| path.is_dir())
            .or_else(|| {
                roots
                    .program_files
                    .as_ref()
                    .map(|base| join_relative(base, folder))
            }),
    }
}

fn join_relative(base: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(base.to_path_buf(), |path, part| path.join(part))
}

/// All cache roots across detected applications, for the safety policy.
pub fn cache_roots(installs: &[AppInstall]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = installs
        .iter()
        .flat_map(|install| install.cache_roots.iter())
        .cloned()
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Cleanup categories for every application with usable cache folders.
pub fn cleanup_categories(installs: &[AppInstall]) -> Vec<CleanupCategory> {
    installs
        .iter()
        .filter_map(AppInstall::cleanup_category)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety::SafetyPolicy;
    use std::fs;

    fn write_file(path: &Path, bytes: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn roots(base: &Path) -> AppRoots {
        AppRoots {
            roaming_appdata: Some(base.join("roaming")),
            local_appdata: Some(base.join("local")),
            program_data: Some(base.join("program-data")),
            program_files: Some(base.join("program-files")),
            program_files_x86: Some(base.join("program-files-x86")),
        }
    }

    fn discord_fixture(base: &Path) {
        let discord = base.join("roaming/discord");
        write_file(&discord.join("Cache/data_0"), 10);
        write_file(&discord.join("Code Cache/js/data_0"), 10);
        write_file(&discord.join("GPUCache/data_0"), 10);
        write_file(&discord.join("settings.json"), 10);
        write_file(&discord.join("Local Storage/leveldb/000003.log"), 10);
    }

    fn find(installs: &[AppInstall], app: AppKind) -> &AppInstall {
        installs.iter().find(|install| install.app == app).unwrap()
    }

    #[test]
    fn detects_discord_and_only_cache_folders() {
        let dir = tempfile::tempdir().unwrap();
        discord_fixture(dir.path());

        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        let discord = find(&installs, AppKind::Discord);
        assert!(discord.installed);
        assert_eq!(
            discord.folder_names(),
            vec!["Cache", "Code Cache", "GPUCache"]
        );
        assert!(
            discord
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("settings.json"))
        );
        assert!(
            discord
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("Local Storage"))
        );
    }

    #[test]
    fn detects_steam_cache_in_program_files() {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("program-files-x86/Steam");
        write_file(&steam.join("appcache/httpcache/data"), 10);
        write_file(&steam.join("appcache/librarycache/data"), 10);
        write_file(&steam.join("steamapps/shadercache/123/data"), 10);
        write_file(&steam.join("steamapps/common/Game/game.exe"), 10);
        write_file(&steam.join("config/loginusers.vdf"), 10);

        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        let steam = find(&installs, AppKind::Steam);
        assert!(steam.installed);
        assert_eq!(
            steam.folder_names(),
            vec!["httpcache", "librarycache", "shadercache"]
        );
        assert!(
            steam
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("common"))
        );
        assert!(
            steam
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("loginusers"))
        );
    }

    #[test]
    fn detects_epic_telegram_and_vscode_caches() {
        let dir = tempfile::tempdir().unwrap();
        write_file(
            &dir.path()
                .join("local/EpicGamesLauncher/Saved/webcache/data"),
            10,
        );
        write_file(
            &dir.path()
                .join("local/EpicGamesLauncher/Saved/webcache_4147/data"),
            10,
        );
        write_file(
            &dir.path()
                .join("local/EpicGamesLauncher/Saved/Config/GameUserSettings.ini"),
            10,
        );
        write_file(
            &dir.path()
                .join("roaming/Telegram Desktop/tdata/user_data/cache/0/data"),
            10,
        );
        write_file(
            &dir.path()
                .join("roaming/Telegram Desktop/tdata/user_data/cache/0/binlog"),
            10,
        );
        write_file(
            &dir.path().join("roaming/Telegram Desktop/tdata/key_datas"),
            10,
        );
        write_file(&dir.path().join("roaming/Code/Cache/data"), 10);
        write_file(&dir.path().join("roaming/Code/CachedData/data"), 10);
        write_file(&dir.path().join("roaming/Code/User/settings.json"), 10);

        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        let epic = find(&installs, AppKind::EpicGames);
        assert_eq!(epic.folder_names(), vec!["webcache", "webcache_4147"]);
        let telegram = find(&installs, AppKind::Telegram);
        assert_eq!(telegram.folder_names(), vec!["cache"]);
        let code = find(&installs, AppKind::VisualStudioCode);
        assert_eq!(code.folder_names(), vec!["Cache", "CachedData"]);
        assert!(
            code.cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("settings.json"))
        );
    }

    #[test]
    fn missing_applications_are_reported_not_invented() {
        let dir = tempfile::tempdir().unwrap();
        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        assert_eq!(installs.len(), AppKind::ALL.len());
        assert!(installs.iter().all(|install| !install.installed));
        assert!(
            installs
                .iter()
                .all(|install| install.cache_roots.is_empty())
        );
    }

    #[test]
    fn running_state_comes_from_process_names() {
        let dir = tempfile::tempdir().unwrap();
        discord_fixture(dir.path());
        let running = HashSet::from(["Discord.exe".to_string(), "STEAMWEBHELPER.EXE".to_string()]);
        let installs = detect_in(&roots(dir.path()), &running);
        assert!(find(&installs, AppKind::Discord).running);
        assert!(find(&installs, AppKind::Steam).running);
        assert!(!find(&installs, AppKind::Slack).running);
    }

    #[test]
    fn cache_roots_are_only_approved_after_explicit_extension() {
        let dir = tempfile::tempdir().unwrap();
        discord_fixture(dir.path());
        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        let roots = cache_roots(&installs);
        let cache_file = roots[0].join("data_0");

        let default_policy = SafetyPolicy::default();
        assert!(default_policy.check(&cache_file).is_err());

        let policy = default_policy.with_extra_approved(roots);
        assert!(policy.check(&cache_file).is_ok());
        assert!(
            policy
                .check(&dir.path().join("roaming/discord/settings.json"))
                .is_err()
        );
        assert!(
            policy
                .check(
                    &dir.path()
                        .join("roaming/discord/Local Storage/leveldb/000003.log")
                )
                .is_err()
        );
    }

    #[test]
    fn categories_are_cache_only_and_cover_every_detected_root() {
        let dir = tempfile::tempdir().unwrap();
        discord_fixture(dir.path());
        let installs = detect_in(&roots(dir.path()), &HashSet::new());
        let categories = cleanup_categories(&installs);
        assert_eq!(categories.len(), 1);
        let category = &categories[0];
        assert_eq!(category.id, "app:discord");
        assert_eq!(category.title, "Discord");
        assert_eq!(category.safety, CategorySafety::Safe);
        assert!(category.note.contains("Messages"));
        assert_eq!(category.roots.len(), 3);
        assert!(category.roots.iter().all(|root| root.is_dir()));
    }
}
