//! Cache-only browser discovery for Chrome, Edge, and Firefox.
//!
//! The module deliberately knows only rebuildable cache directories. Cookies,
//! history, passwords, bookmarks, local storage, IndexedDB, sessions, extension
//! data, and sign-in state are never part of a detected cache root, so they can
//! never reach the cleanup engine through this module.
//!
//! Detection is read-only. Running browsers are reported so the interface can
//! refuse to touch a live cache; actual deletion is still revalidated file by
//! file by [`crate::cleaner`].

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessesToUpdate, System};

use crate::scanner::{CategoryFilter, CategorySafety, CleanupCategory};

/// Chromium cache folders that are safe to rebuild. All are inside one profile
/// directory; none contains cookies, history, logins, or extension settings.
pub const CHROMIUM_CACHE_FOLDERS: &[&str] = &["Cache", "Code Cache", "GPUCache"];

/// Firefox cache folders inside a local profile directory.
pub const FIREFOX_CACHE_FOLDERS: &[&str] = &["cache2", "startupCache"];

/// Supported browser families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Firefox,
}

impl BrowserKind {
    pub const ALL: [Self; 3] = [Self::Chrome, Self::Edge, Self::Firefox];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Firefox => "firefox",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Firefox => "Mozilla Firefox",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
        }
    }

    /// Executable names used only for running-process detection.
    pub const fn process_names(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &["chrome.exe"],
            Self::Edge => &["msedge.exe"],
            Self::Firefox => &["firefox.exe"],
        }
    }

    const fn cache_folders(self) -> &'static [&'static str] {
        match self {
            Self::Chrome | Self::Edge => CHROMIUM_CACHE_FOLDERS,
            Self::Firefox => FIREFOX_CACHE_FOLDERS,
        }
    }
}

/// One browser profile that exposes at least one cache location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserProfile {
    /// Stable identifier used by models and selections (`chrome:Default`).
    pub id: String,
    pub browser: BrowserKind,
    /// Human-readable profile name when the browser records one.
    pub name: String,
    /// Real profile directory name, never invented.
    pub directory: String,
    /// Existing cache roots only. Missing folders are omitted.
    pub cache_roots: Vec<PathBuf>,
}

impl BrowserProfile {
    /// Build the cache-only cleanup category for this profile.
    pub fn cleanup_category(&self) -> CleanupCategory {
        CleanupCategory {
            id: self.id.clone(),
            title: format!("{} · {}", self.browser.short_name(), self.name),
            description: format!(
                "Rebuildable {} cache for this profile.",
                self.browser.short_name()
            ),
            note: "Cache-only. Cookies, history, saved passwords, bookmarks, local storage, IndexedDB, sessions, extensions, and sign-in data are never included.".into(),
            safety: CategorySafety::Safe,
            filter: CategoryFilter::Everything,
            roots: self.cache_roots.clone(),
        }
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

/// Detection result for one supported browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserInstall {
    pub browser: BrowserKind,
    pub installed: bool,
    pub running: bool,
    pub profiles: Vec<BrowserProfile>,
}

impl BrowserInstall {
    pub fn cache_roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.profiles
            .iter()
            .flat_map(|profile| profile.cache_roots.iter())
    }

    pub fn cleanup_categories(&self) -> Vec<CleanupCategory> {
        self.profiles
            .iter()
            .filter(|profile| !profile.cache_roots.is_empty())
            .map(BrowserProfile::cleanup_category)
            .collect()
    }
}

/// Base directories used for detection. Kept explicit so tests can use fixture
/// folders instead of the real user profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserRoots {
    pub local_appdata: Option<PathBuf>,
    pub roaming_appdata: Option<PathBuf>,
}

impl BrowserRoots {
    pub fn from_env() -> Self {
        Self {
            local_appdata: env::var_os("LOCALAPPDATA").map(PathBuf::from),
            roaming_appdata: env::var_os("APPDATA").map(PathBuf::from),
        }
    }
}

/// Detect browsers and profiles using the current environment and process list.
pub fn detect_browsers() -> Vec<BrowserInstall> {
    detect_in(&BrowserRoots::from_env(), &running_processes())
}

/// Detect browsers against explicit roots and a process-name set.
///
/// Process names are compared case-insensitively. Windows names include the
/// `.exe` suffix; other spellings are reported as not running rather than
/// guessed.
pub fn detect_in(roots: &BrowserRoots, running_processes: &HashSet<String>) -> Vec<BrowserInstall> {
    let running_names: HashSet<String> = running_processes
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    BrowserKind::ALL
        .into_iter()
        .map(|browser| {
            let (installed, profiles) = match browser {
                BrowserKind::Chrome => detect_chromium(roots, browser, "Google/Chrome"),
                BrowserKind::Edge => detect_chromium(roots, browser, "Microsoft/Edge"),
                BrowserKind::Firefox => detect_firefox(roots),
            };
            let running = browser
                .process_names()
                .iter()
                .any(|name| running_names.contains(*name));
            BrowserInstall {
                browser,
                installed,
                running,
                profiles,
            }
        })
        .collect()
}

/// All cache roots across detected profiles, for the safety policy.
pub fn cache_roots(installs: &[BrowserInstall]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = installs
        .iter()
        .flat_map(BrowserInstall::cache_roots)
        .cloned()
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Cleanup categories for every usable browser profile.
pub fn cleanup_categories(installs: &[BrowserInstall]) -> Vec<CleanupCategory> {
    installs
        .iter()
        .flat_map(BrowserInstall::cleanup_categories)
        .collect()
}

/// Lower-cased process names that currently own a visible top-level window.
///
/// Chromium-based browsers such as Microsoft Edge keep background processes
/// alive after the last window is closed (Startup Boost and background apps).
/// Those processes must not make the browser look open in the interface, so a
/// browser counts as running only while it has a visible window. On platforms
/// without a window enumeration helper every process is treated as visible.
///
/// A process-list failure yields an empty set: the interface then reports the
/// browser as not running rather than inventing a state. Cleanup still refuses
/// files locked by a running browser.
pub fn running_processes() -> HashSet<String> {
    let mut system = match System::new() {
        Ok(system) => system,
        Err(error) => {
            tracing::warn!(%error, "could not initialize process detection");
            return HashSet::new();
        }
    };
    system.refresh_processes(ProcessesToUpdate::All, true);
    #[cfg(windows)]
    let visible_pids = visible_window_pids();
    #[cfg(not(windows))]
    let visible_pids: HashSet<u32> = system.processes().keys().map(|pid| pid.as_u32()).collect();
    select_open_processes(
        system.processes().values().map(|process| {
            (
                process.pid().as_u32(),
                process.name().to_string_lossy().to_string(),
            )
        }),
        &visible_pids,
    )
}

fn select_open_processes<I>(processes: I, visible_pids: &HashSet<u32>) -> HashSet<String>
where
    I: IntoIterator<Item = (u32, String)>,
{
    processes
        .into_iter()
        .filter(|(pid, _)| visible_pids.contains(pid))
        .map(|(_, name)| name.to_ascii_lowercase())
        .collect()
}

#[cfg(windows)]
fn visible_window_pids() -> HashSet<u32> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };

    unsafe extern "system" fn collect(hwnd: HWND, lparam: isize) -> i32 {
        // SAFETY: `lparam` points to the `HashSet<u32>` owned by
        // `visible_window_pids` for the whole duration of `EnumWindows`.
        unsafe {
            if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != 0 {
                    let pids = &mut *(lparam as *mut HashSet<u32>);
                    pids.insert(pid);
                }
            }
        }
        1
    }

    let mut pids = HashSet::new();
    // SAFETY: the callback only writes into `pids`, which outlives the call.
    unsafe {
        EnumWindows(Some(collect), &mut pids as *mut HashSet<u32> as isize);
    }
    pids
}

fn detect_chromium(
    roots: &BrowserRoots,
    browser: BrowserKind,
    relative: &str,
) -> (bool, Vec<BrowserProfile>) {
    let Some(local) = roots.local_appdata.as_deref() else {
        return (false, Vec::new());
    };
    let user_data = relative
        .split('/')
        .fold(local.to_path_buf(), |path, part| path.join(part))
        .join("User Data");
    let installed = user_data.is_dir();
    let profiles = if installed {
        chromium_profiles(&user_data, browser)
    } else {
        Vec::new()
    };
    (installed, profiles)
}

fn chromium_profiles(user_data: &Path, browser: BrowserKind) -> Vec<BrowserProfile> {
    let display_names = chromium_display_names(user_data);
    let Ok(entries) = fs::read_dir(user_data) else {
        return Vec::new();
    };

    let mut profiles = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let directory = entry.file_name().to_string_lossy().to_string();
        if directory.eq_ignore_ascii_case("System Profile")
            || directory.eq_ignore_ascii_case("Guest Profile")
        {
            continue;
        }
        // A real Chromium profile records preferences. Without this marker the
        // folder is not assumed to be a profile just because it contains cache.
        if !path.join("Preferences").is_file() {
            continue;
        }
        let cache_roots = browser
            .cache_folders()
            .iter()
            .map(|folder| path.join(folder))
            .filter(|folder| folder.is_dir())
            .collect::<Vec<_>>();
        let name = display_names
            .get(&directory)
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&directory)
            .to_string();
        profiles.push(BrowserProfile {
            id: format!("{}:{directory}", browser.id()),
            browser,
            name,
            directory,
            cache_roots,
        });
    }

    profiles.sort_by(|left, right| left.directory.cmp(&right.directory));
    profiles
}

fn chromium_display_names(user_data: &Path) -> HashMap<String, String> {
    let Ok(text) = fs::read_to_string(user_data.join("Local State")) else {
        return HashMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return HashMap::new();
    };
    let Some(cache) = value
        .get("profile")
        .and_then(|profile| profile.get("info_cache"))
        .and_then(serde_json::Value::as_object)
    else {
        return HashMap::new();
    };
    cache
        .iter()
        .filter_map(|(directory, info)| {
            let name = info.get("name")?.as_str()?.trim();
            (!name.is_empty()).then(|| (directory.clone(), name.to_string()))
        })
        .collect()
}

fn detect_firefox(roots: &BrowserRoots) -> (bool, Vec<BrowserProfile>) {
    let local_firefox = roots
        .local_appdata
        .as_ref()
        .map(|local| local.join("Mozilla").join("Firefox"));
    let roaming_firefox = roots
        .roaming_appdata
        .as_ref()
        .map(|roaming| roaming.join("Mozilla").join("Firefox"));

    let installed = local_firefox.as_ref().is_some_and(|path| path.is_dir())
        || roaming_firefox.as_ref().is_some_and(|path| path.is_dir());
    if !installed {
        return (false, Vec::new());
    }

    let display_names = roaming_firefox
        .as_ref()
        .map(|path| firefox_display_names(&path.join("profiles.ini")))
        .unwrap_or_default();
    let profiles_dir = local_firefox
        .as_ref()
        .map(|path| path.join("Profiles"))
        .filter(|path| path.is_dir());
    let Some(profiles_dir) = profiles_dir else {
        return (true, Vec::new());
    };

    let Ok(entries) = fs::read_dir(&profiles_dir) else {
        return (true, Vec::new());
    };

    let mut profiles = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let directory = entry.file_name().to_string_lossy().to_string();
        let cache_roots = BrowserKind::Firefox
            .cache_folders()
            .iter()
            .map(|folder| path.join(folder))
            .filter(|folder| folder.is_dir())
            .collect::<Vec<_>>();
        if cache_roots.is_empty() {
            continue;
        }
        let name = display_names
            .get(&directory)
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&directory)
            .to_string();
        profiles.push(BrowserProfile {
            id: format!("firefox:{directory}"),
            browser: BrowserKind::Firefox,
            name,
            directory,
            cache_roots,
        });
    }

    profiles.sort_by(|left, right| left.directory.cmp(&right.directory));
    (true, profiles)
}

fn firefox_display_names(path: &Path) -> HashMap<String, String> {
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };

    let mut names = HashMap::new();
    let mut in_profile = false;
    let mut profile_path: Option<String> = None;
    let mut profile_name: Option<String> = None;

    let mut flush = |path: &mut Option<String>, name: &mut Option<String>| {
        if let (Some(path), Some(name)) = (path.take(), name.take())
            && let Some(directory) = Path::new(&path).file_name()
        {
            names.insert(directory.to_string_lossy().to_string(), name);
        }
    };

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_profile {
                flush(&mut profile_path, &mut profile_name);
            }
            in_profile = line
                .trim_start_matches('[')
                .trim_end_matches(']')
                .starts_with("Profile");
            continue;
        }
        if !in_profile {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Path" => profile_path = Some(value.trim().to_string()),
            "Name" => profile_name = Some(value.trim().to_string()),
            _ => {}
        }
    }
    if in_profile {
        flush(&mut profile_path, &mut profile_name);
    }

    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety::SafetyPolicy;

    fn write_file(path: &Path, bytes: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn roots(base: &Path) -> BrowserRoots {
        BrowserRoots {
            local_appdata: Some(base.join("local")),
            roaming_appdata: Some(base.join("roaming")),
        }
    }

    fn chrome_fixture(base: &Path) {
        let user_data = base.join("local/Google/Chrome/User Data");
        write_file(&user_data.join("Default/Preferences"), 10);
        write_file(&user_data.join("Default/Cache/data_0"), 10);
        write_file(&user_data.join("Default/Code Cache/js/data_0"), 10);
        write_file(&user_data.join("Default/GPUCache/data_0"), 10);
        write_file(&user_data.join("Default/Login Data"), 10);
        write_file(&user_data.join("Default/Network/Cookies"), 10);
        fs::write(
            user_data.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Work"}}}}"#,
        )
        .unwrap();
    }

    #[test]
    fn detects_chrome_profiles_and_only_cache_folders() {
        let dir = tempfile::tempdir().unwrap();
        chrome_fixture(dir.path());

        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let chrome = &browsers[0];
        assert_eq!(chrome.browser, BrowserKind::Chrome);
        assert!(chrome.installed);
        assert_eq!(chrome.profiles.len(), 1);

        let profile = &chrome.profiles[0];
        assert_eq!(profile.id, "chrome:Default");
        assert_eq!(profile.name, "Work");
        assert_eq!(
            profile.folder_names(),
            vec!["Cache", "Code Cache", "GPUCache"]
        );
        assert!(
            profile
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("Login Data"))
        );
        assert!(
            profile
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("Cookies"))
        );
    }

    #[test]
    fn detects_edge_profile_without_local_state() {
        let dir = tempfile::tempdir().unwrap();
        let user_data = dir.path().join("local/Microsoft/Edge/User Data");
        write_file(&user_data.join("Profile 1/Preferences"), 10);
        write_file(&user_data.join("Profile 1/Cache/data_0"), 10);

        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let edge = browsers
            .iter()
            .find(|browser| browser.browser == BrowserKind::Edge)
            .unwrap();
        assert!(edge.installed);
        assert_eq!(edge.profiles.len(), 1);
        assert_eq!(edge.profiles[0].id, "edge:Profile 1");
        assert_eq!(edge.profiles[0].name, "Profile 1");
        assert_eq!(edge.profiles[0].folder_names(), vec!["Cache"]);
    }

    #[test]
    fn detects_firefox_cache_and_profile_name() {
        let dir = tempfile::tempdir().unwrap();
        let profile = "abc.default-release";
        write_file(
            &dir.path()
                .join("local/Mozilla/Firefox/Profiles")
                .join(profile)
                .join("cache2/entries/data"),
            10,
        );
        write_file(
            &dir.path()
                .join("local/Mozilla/Firefox/Profiles")
                .join(profile)
                .join("startupCache/startupCache.8.little"),
            10,
        );
        write_file(
            &dir.path()
                .join("local/Mozilla/Firefox/Profiles")
                .join(profile)
                .join("cookies.sqlite"),
            10,
        );
        write_file(&dir.path().join("roaming/Mozilla/Firefox/profiles.ini"), 10);
        fs::write(
            dir.path().join("roaming/Mozilla/Firefox/profiles.ini"),
            "[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=Research\nIsRelative=1\nPath=Profiles/abc.default-release\n",
        )
        .unwrap();

        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let firefox = browsers
            .iter()
            .find(|browser| browser.browser == BrowserKind::Firefox)
            .unwrap();
        assert!(firefox.installed);
        assert_eq!(firefox.profiles.len(), 1);
        assert_eq!(firefox.profiles[0].name, "Research");
        assert_eq!(firefox.profiles[0].id, format!("firefox:{profile}"));
        assert_eq!(
            firefox.profiles[0].folder_names(),
            vec!["cache2", "startupCache"]
        );
        assert!(
            firefox.profiles[0]
                .cache_roots
                .iter()
                .all(|root| !root.to_string_lossy().contains("cookies"))
        );
    }

    #[test]
    fn missing_browsers_are_reported_not_invented() {
        let dir = tempfile::tempdir().unwrap();
        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        assert_eq!(browsers.len(), 3);
        assert!(browsers.iter().all(|browser| !browser.installed));
        assert!(browsers.iter().all(|browser| browser.profiles.is_empty()));
    }

    #[test]
    fn background_process_without_a_window_does_not_mark_a_browser_running() {
        let processes = vec![
            (100u32, "msedge.exe".to_string()),
            (200u32, "msedge.exe".to_string()),
            (300u32, "chrome.exe".to_string()),
        ];
        // Only PID 200 owns a visible window: the other Edge process is a
        // Startup Boost/background worker and must not count as open.
        let visible = HashSet::from([200u32, 300u32]);
        let running = select_open_processes(processes, &visible);
        assert!(running.contains("msedge.exe"));
        assert!(running.contains("chrome.exe"));

        let background_only = select_open_processes(
            vec![(100u32, "msedge.exe".to_string())],
            &HashSet::from([200u32]),
        );
        assert!(background_only.is_empty());
    }

    #[test]
    fn running_state_comes_from_process_names() {
        let dir = tempfile::tempdir().unwrap();
        chrome_fixture(dir.path());
        let running = HashSet::from(["chrome.exe".to_string(), "FIREFOX.EXE".to_string()]);
        let browsers = detect_in(&roots(dir.path()), &running);
        assert!(browsers[0].running);
        assert!(!browsers[1].running);
        assert!(browsers[2].running);
    }

    #[test]
    fn cache_roots_are_only_approved_after_explicit_extension() {
        let dir = tempfile::tempdir().unwrap();
        chrome_fixture(dir.path());
        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let roots = cache_roots(&browsers);
        let cache_file = roots[0].join("data_0");

        let default_policy = SafetyPolicy::default();
        assert!(default_policy.check(&cache_file).is_err());

        let policy = default_policy.with_extra_approved(roots);
        assert!(policy.check(&cache_file).is_ok());
        assert!(
            policy
                .check(
                    &dir.path()
                        .join("local/Google/Chrome/User Data/Default/Login Data")
                )
                .is_err()
        );
    }

    #[test]
    fn categories_are_unique_cache_only_and_approved_candidates() {
        let dir = tempfile::tempdir().unwrap();
        chrome_fixture(dir.path());
        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let categories = cleanup_categories(&browsers);
        assert_eq!(categories.len(), 1);
        let category = &categories[0];
        assert_eq!(category.id, "chrome:Default");
        assert_eq!(category.title, "Chrome · Work");
        assert_eq!(category.safety, CategorySafety::Safe);
        assert!(category.note.contains("Cookies"));
        assert_eq!(category.roots.len(), 3);

        let roots = cache_roots(&browsers);
        assert_eq!(roots.len(), 3);
        assert!(roots.iter().all(|root| root.is_dir()));
    }

    #[test]
    fn firefox_cache_without_profiles_ini_uses_directory_name() {
        let dir = tempfile::tempdir().unwrap();
        let profile = "xyz.dev-edition-default";
        write_file(
            &dir.path()
                .join("local/Mozilla/Firefox/Profiles")
                .join(profile)
                .join("cache2/data"),
            10,
        );
        let browsers = detect_in(&roots(dir.path()), &HashSet::new());
        let firefox = browsers
            .iter()
            .find(|browser| browser.browser == BrowserKind::Firefox)
            .unwrap();
        assert_eq!(firefox.profiles[0].name, profile);
    }
}
