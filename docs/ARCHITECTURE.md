# Architecture

ClearWin separates the user interface, the scanning/cleanup engine, safety
validation, system integration, and configuration. The separation is not
cosmetic: the Tauri webview has no filesystem deletion capability at all (no
filesystem/shell/dialog/process/opener/http plugin permissions exist), and all
privileged actions go through narrow Rust commands. A UI bug cannot remove a
file.

## Workspace layout

```
clearwin-core   UI-independent library (all business logic and safety policy)
clearwin-i18n   shared English -> Russian/Ukrainian catalogs and translation matcher
clearwin        Tauri 2 desktop application (src-tauri/, package `clearwin`,
                library `clearwin_app`, binary `clearwin.exe`)
frontend/       React 19 + strict TypeScript + Vite web UI served to the
                WebView2 webview by Tauri
```

`clearwin-core` never depends on the UI, which keeps every safety rule testable
with plain `cargo test`. `src-tauri` is a thin adapter: typed commands/events,
DTO serialization, a managed `AppState`, worker threads, and display-string
localization. `clearwin-i18n` contains no UI toolkit code and is shared by the
adapter and (through the bootstrap catalog and `t(key)` lookup) the frontend.

### clearwin-core modules

| Module | Responsibility | Deletion capability |
| --- | --- | --- |
| `safety` | Path normalization, reparse rejection, approved/protected roots | Policy only |
| `paths` | Portable vs per-user config/data locations, directory creation | Creates app folders only |
| `config` | Typed settings, TOML load/save, corruption recovery | Writes one config file |
| `scanner` | Approved-root traversal, live progress, cancellation, scan persistence | Read-only |
| `browsers` | Chrome/Edge/Firefox profile detection, cache-only category construction, running-process detection | Read-only |
| `apps` | Application catalog (registry, Store, portable), cache-only category construction, official uninstall launch, review-only leftover scan, running-process detection | Read-only; launches the user-approved uninstaller; no directory deletion |
| `disk` | Read-only folder-size analysis, large-file discovery, cancellation | Read-only |
| `startup` | Run key and Startup folder inspection, StartupApproved enable/disable | Writes one documented status value |
| `cleaner` | Two-phase preview, handle-checked removal, dry run, skip reasons, report store | Deletes verified candidates only |
| `report` | Markdown/HTML report rendering, escaping, exclusive report store | Writes new report files only |
| `system` | Host, OS, CPU, memory, uptime, volume capacity via `sysinfo` | Read-only |
| `history` | Append-only JSONL operation journal | Appends records |
| `logging` | Rotating local log file | Writes logs inside the data dir |
| `format` | Stable byte/percent/uptime formatting | Pure functions |
| `error` | `CoreError` with path context (`thiserror`) | — |

`cleaner` is the only module with deletion capability. `plan` is read-only and
opens candidates with delete access without removing them; `execute` reopens each
path, compares identity and size with the preview, verifies the final handle path
still matches the previewed path and category root, then deletes through that
handle. The UI can start these functions, but cannot perform filesystem deletion
itself.

`startup` is the only module that writes a registry value, and only the
documented `StartupApproved` status that Windows Task Manager also uses. It never
creates, rewrites, or removes a startup entry.

## Scan engine

`scanner::scan` measures a list of `CleanupCategory` values:

1. Each category root is canonicalized, must be a directory, and must pass
   `SafetyPolicy::check`. Rejected or missing roots are counted, never guessed.
2. `WalkDir` walks the root lexically with `follow_links(false)`, and
   `filter_entry` drops every reparse point before it is descended into.
3. Only regular files matching the category filter are counted. Each size comes
   from `metadata.len()`; there are no estimates.
4. Unreadable entries increment a per-category `skipped` count and are excluded
   from the total.
5. Progress callbacks are throttled to roughly 120 ms and also fire at category
   and root boundaries. Completed categories are snapshotted for the UI.
6. Cancellation is a cooperative `AtomicBool` check before every entry. A
   cancelled scan keeps every measurement already taken, including a partial
   category, and persists it with `cancelled: true`.

The shipping categories are user temp (`TEMP`, `TMP`, `%LOCALAPPDATA%\Temp`),
Windows temp (`%SystemRoot%\Temp`, `%SystemRoot%\SystemTemp`), the Explorer
thumbnail/icon cache (name-filtered `.db` files), rebuildable GPU driver shader
caches for NVIDIA, AMD, and Intel (each marked safe and restricted to exact
cache folders), and per-user crash dumps (`.dmp`, marked sensitive). Each
carries a description and a plain-language note explaining why it is disposable
and what is excluded.

`ScanStore` persists the last `ScanReport` to `data\last_scan.json` atomically
(`.tmp` + rename). The Tauri adapter restores it at startup so the dashboard
never reports a value that was not measured.

## Cleanup engine

Cleanup is deliberately split into two phases so that a preview can never remove
anything and a deletion can never run without a preview.

### 1. Preview (`cleaner::plan`)

1. The UI sends only categories whose roots are already approved by the shared
   `SafetyPolicy`. Roots are canonicalized and revalidated before walking.
2. `WalkDir` uses `follow_links(false)`; every reparse point, directory, and
   unreadable entry is rejected or counted, never followed.
3. Each regular file that matches the category filter is opened with delete
   access (but not deleted) using `FILE_FLAG_OPEN_REPARSE_POINT`. Its volume/file
   identity, size, and final handle path are recorded in an in-memory
   `CleanupCandidate`. Paths are de-duplicated by case-insensitive key.
4. Locked, read-only, inaccessible, changed, and missing files are skipped with a
   typed `SkipReason`. Counts are aggregated and up to eight real candidate paths
   are kept as preview samples.
5. The plan is capped at 200,000 files to bound memory. If the cap is reached the
   plan is marked `truncated` and the UI says so.
6. Cancellation is cooperative. A cancelled plan keeps the real measurements it
   already validated, is marked `cancelled`, and cannot be executed.
7. The plan itself is never written to disk. Changing the category selection
   discards it.

### 2. Execution (`cleaner::execute`)

1. The plan is taken out of the adapter `AppState`, so the same plan cannot be
   run twice.
2. For each candidate, the path is reopened, and the handle must resolve to the
   same final path as the preview, stay inside the candidate's category root, and
   report the same file identity and size. Any mismatch is skipped as
   `Changed`, `Moved`, `ReadOnly`, `InUse`, or another recorded reason.
3. Removal calls `SetFileInformationByHandle(FileDispositionInfo)` on that
   verified handle. The Recycle Bin is not used.
4. Dry run performs the same open/recheck path and records what would be removed
   without setting the disposition flag.
5. Cancellation is checked before every file. Files already removed stay removed;
   the report says exactly how many were processed and removed.
6. The adapter appends one `cleanup` journal record and writes
   `data\last_cleanup.json` with totals, per-category results, reason counts, and
   bounded skip samples. No full file list is retained in the report.
7. After a real removal that removed at least one file, the adapter clears
   `last_scan.json` and resets dashboard/scan totals, because the measured bytes
   no longer match the disk.

## Browser cleaner

`browsers::detect` is read-only and runs on a worker thread after the window is
shown. It inspects the standard per-user locations for Chrome, Edge, and Firefox
and reports each browser as installed, running, or not found. No browser is
guessed and no missing browser is invented.

1. **Profiles.** Chromium-family profiles are directories under
   `User Data` that contain a `Preferences` file. Their display names come from
   `Local State` → `profile.info_cache`; Firefox profiles come from
   `profiles.ini`. When a name cannot be read, the directory name is used.
2. **Cache-only roots.** A profile contributes only these folders:
   Chromium `Cache`, `Code Cache`, and `GPUCache`; Firefox `cache2` and
   `startupCache`. Cookies, history, downloads, passwords, passkeys, autofill,
   bookmarks, local storage, IndexedDB, service workers, sessions, extensions,
   and sign-in data are never included in a detected root.
3. **Running browsers.** Process detection matches the browser's executable name
   case-insensitively. If a browser is running, all of its profiles are
   unselectable and a preview or execution that would touch them is refused.
4. **Policy extension.** Browser cache roots are approved through
   `SafetyPolicy::with_extra_approved`, which adds exactly those roots for the
   duration of the operation. The global policy is not broadened, and every other
   rule — reparse rejection, protected roots, root containment — still applies.
5. **Reuse.** Measurement calls `scanner::scan`, preview calls `cleaner::plan`,
   and removal calls `cleaner::execute`. The browser page therefore inherits the
   same handle revalidation, skip reasons, dry run, cancellation, and report
   writing as the Cleanup page. Browser cleanup also writes
   `data\last_cleanup.json`, with the same totals, per-category results, and
   bounded skip samples.
6. **Invalidation.** A preview belongs to the selection that produced it; changing
   a profile selection discards it. After a real browser cleanup that removed
   files, cached measurements are invalidated and the page asks for a new
   measurement before the next preview.

The browser page never offers a "clear everything" action and never claims that
clearing cache signs the user out or resets their profile. The exclusions are
listed on the page itself.

## Applications

The Applications page has two cooperating layers: a discovery/management
catalog (`apps::discovery`) and the original cache-only cleaner (the rest of
`apps`). Discovery runs on a worker thread after the window is shown and never
blocks the UI.

### Discovery and catalog

`apps::discovery::discover` reads only sources Windows actually exposes:

1. Per-user (`HKCU`) and machine (`HKLM`) uninstall keys in both the 64-bit and
   32-bit registry views. System components, update/hotfix entries, and child
   entries with a `ParentKeyName` are excluded.
2. Installed Microsoft Store/MSIX packages from the per-user package repository,
   including `AppxManifest.xml` reads for display name, publisher, version,
   architecture, executable, and icon. Framework, system-app, and runtime helper
   packages are filtered out.
3. Untracked programs inside `%LOCALAPPDATA%\Programs`: each immediate folder is
   probed for its largest plausible executable (depth two, no reparse points),
   and name/publisher/version come from that file's version resource. No
   metadata is fabricated when the resource is absent.

`RawRecord` values are converted to `Application` records, deduplicated by
normalized install path, then by normalized name and publisher, with field-level
merging. A portable record is upgraded to a Windows record when the same folder
also has a registry entry. Each record carries an `AppStatus`: `Ready`,
`MissingPath` when the recorded folder no longer exists, or `Incomplete` when a
Win32 entry has no usable uninstall command. Missing values stay `Option::None`
and are rendered as "Not recorded"; they are never treated as zero.

Icons are extracted on the discovery thread with `ExtractIconExW`/GDI and
converted on the UI thread; failures leave a placeholder instead of failing
discovery. The full catalog is filtered and sorted in the core (`filter_sort`),
not in the webview, so hundreds of rows stay responsive.

### Uninstall

`uninstall_launch` maps the recorded mechanism to a shell-free launch:

- `UninstallKind::Msi` → `msiexec /x {product}`,
- Store package → `powershell.exe -NoProfile -Command Remove-AppxPackage ...`,
- otherwise the registered command split into program and arguments.

The adapter shows the exact command, requires confirmation, starts the process
without a shell, waits with a bounded timeout, and re-runs discovery afterwards
to verify whether Windows still lists the application. ClearWin never deletes
the install directory as a substitute and reports failures, cancellation, and
timeouts instead of claiming success.

### Leftovers

`find_leftovers` is read-only and cancellable. It measures `%LOCALAPPDATA%`,
`%APPDATA%`, `ProgramData`, and the recorded install folder, matching folder
names against normalized application/publisher tokens. Candidates are labelled
`Verified` only for the recorded install folder and `Review` for name matches
inside AppData/ProgramData. Every candidate is review-only: no directory is
removed automatically, ambiguous matches stay listed with a note, and user
files are preserved.

## Application cleaner

`apps::detect_apps` is read-only and runs on a worker thread after the window is
shown. It checks the standard per-user and program-files locations for Discord
(stable, PTB, and Canary), Slack, Visual Studio Code, Steam, Epic Games Launcher,
Telegram Desktop, Spotify, and Microsoft Teams. Missing applications are reported
as not found; nothing is guessed.

1. **Cache-only roots.** Each application contributes only known rebuildable
   folders:
   - Discord, Slack: `Cache`, `Code Cache`, `GPUCache`
   - Visual Studio Code: `Cache`, `Code Cache`, `GPUCache`, `CachedData`
   - Steam: `appcache\httpcache`, `appcache\librarycache`,
     `steamapps\shadercache`
   - Epic Games Launcher: `Saved\webcache`, `Saved\webcache_4147`,
     `Saved\webcache_4430`
   - Telegram Desktop: `tdata\user_data\cache`
   - Spotify: `Storage`, `Browser\Cache`
   - Microsoft Teams: `Cache`, `Code Cache`, `GPUCache`

   Messages, accounts, settings, local databases, saved downloads, installed
   games, workshop content, cloud saves, extensions, workspace storage, and
   session files are never included in a detected root.
2. **Running applications.** Process detection matches each application's
   executable name case-insensitively. A running application's cache is
   unselectable, and preview or execution that would touch it is refused.
3. **Policy extension and reuse.** Application cache roots are approved through
   `SafetyPolicy::with_extra_approved` for the operation only. Measurement calls
   `scanner::scan`, preview calls `cleaner::plan`, and removal calls
   `cleaner::execute`, so the page inherits the same handle revalidation, skip
   reasons, dry run, cancellation, and report writing as the Cleanup page. Application
   cleanup also writes `data\last_cleanup.json`.
4. **Invalidation.** Changing the selection discards the preview. After a real
   cleanup that removed files, cached measurements are invalidated so the page
   never shows a stale size.

Steam is located only in the standard `Program Files (x86)` or `Program Files`
folders. Additional Steam libraries on other drives are not guessed or scanned.

## Disk analyzer

`disk::analyze` is read-only and runs on a worker thread. It rejects a root that
is missing, is not a directory, or is a reparse point, then walks the tree with
`follow_links(false)` and drops every junction or symbolic link before descent.

1. Totals and folder shares come from `metadata.len()` of files that were
   actually read. No value is estimated.
2. Immediate subfolders are measured separately so the interface can show the
   largest folders first and let the user drill into one. Empty folders are kept
   with a size of zero so they remain navigable.
3. Files directly in the analyzed folder are reported as loose files, separate
   from subfolder totals. The largest files below the root are kept in a bounded
   heap and reported largest first.
4. Unreadable entries increment a `skipped` counter and are excluded from the
   totals. The interface states the skipped count instead of hiding it.
5. Cancellation is a cooperative `AtomicBool` checked before every entry. A
   cancelled analysis keeps the measurements already taken and is labelled as
   cancelled.
6. No percentage is shown while walking because the total is unknown until the
   walk finishes. The page shows live measured bytes, file count, and the current
   path instead of an invented progress bar.

The analyzer never deletes, moves, renames, or opens a file for writing. Cleanup
remains on the Cleanup, Browser, and Applications pages.

## Startup manager

`startup::detect` reads six documented locations: the per-user and machine `Run`
keys, their 32-bit `WOW6432Node` variants, and the per-user and common Startup
folders. Scheduled tasks, services, drivers, and logon scripts are out of scope.

1. Registry values are read as `REG_SZ` or `REG_EXPAND_SZ`; environment variables
   are expanded for target inspection. The command line itself is preserved for
   display.
2. The executable is extracted without interpreting the rest of the command
   line: a quoted path ends at the closing quote, and an unquoted path ends at
   `.exe`. Publisher and description come from the executable's version resource
   when present and are otherwise reported as unavailable.
3. Startup folder shortcuts are resolved through `IShellLinkW` on a worker
   thread. If resolution fails, the shortcut file is shown and the note says the
   target could not be resolved; no target is guessed.
4. Status decoding matches Task Manager: a missing `StartupApproved` value means
   enabled, an even first byte means enabled, and an odd first byte means
   disabled.
5. Enable and disable write a 12-byte `StartupApproved` value under the matching
   `Run`, `Run32`, or `StartupFolder` approval key, then read it back to confirm
   that Windows stored it. The startup entry itself is never modified or removed.
   Machine-wide failures report that administrator permission may be required.
6. Every attempted change is appended to the operation journal as
   `OperationKind::StartupChange`, including failures.

The interface requires an explicit confirmation for each change and states that
it takes effect at the next sign-in.

## Reports

`report` is a pure renderer plus a narrow file store. It has no access to the
cleanup engine and cannot delete anything.

1. `ReportInput` carries the application version, portability mode, generation
   time, total journal count, the newest `OperationRecord` values, and the last
   cleanup report. `ReportSummary::from_records` counts scans, cleanups, dry runs,
   startup changes, restores, failures, cancellations, files, and bytes from those
   records only.
2. `render` produces Markdown or HTML. HTML values are escaped, the document uses
   inline CSS only, and it contains no scripts, external stylesheets, fonts, or
   URLs. Markdown table cells flatten newlines and escape pipes.
3. Coverage is explicit: when the journal holds more records than
   `MAX_REPORT_RECORDS`, the report says that only the newest records are
   included. A missing last cleanup is reported as unavailable rather than
   invented.
4. `ReportStore::write` creates a timestamped file inside `data\reports\` with
   exclusive-create semantics, so an existing report is never overwritten. A
   collision gets a numeric suffix.
5. `ReportStore::list` returns newest-first metadata for files that start with
   `clearwin-report-` and have a supported extension. Symlinks and unrelated files
   are ignored.
6. The adapter generates reports on a worker thread and delivers the result
   through a Tauri event; the frontend re-reads the typed report view. Opening
   a report re-canonicalizes both the reports folder and the requested path, requires the file to be inside the
   folder and to start with the report prefix, then hands it to the Windows file
   association. An unassociated format may show the standard Windows "open with"
   picker; ClearWin does not install or change associations.

Reports are audit records, not backups. They never include file contents, and
they cannot restore removed files.

## Accessibility and keyboard

- Inputs are native HTML controls and buttons where possible (`button`, `input`,
  `select`), with ARIA roles/groups and accessible labels for custom controls
  (`role="tablist"`, `role="tab"`, `aria-selected`, radio groups for the
  language switch, switches for toggles, dialog-like `role="alertdialog"` for
  inline confirmations).
- `:focus-visible` paints an accent ring on all interactive controls. Tab order
  follows each page's reading order; disabled controls are natively disabled.
- The shell listens for `Ctrl+1`–`Ctrl+8` (pages 0–7) and `F5` (live refresh;
  `preventDefault`ed). Standard editing keys inside inputs are never
  intercepted. In release builds the guard also suppresses Electron/WebView
  browser shortcuts (reload, print, find, zoom, view-source) and the webview
  context menu outside editable fields; `browserAcceleratorKeys`,
  `zoomHotkeysEnabled`, `generalAutofillEnabled`, and `allowLinkPreview` are
  disabled in `tauri.conf.json`.
- The Apps catalog search field has a translated `aria-label`/placeholder.
  Decorative icons are `aria-hidden="true"`; icon-only buttons carry labels.
- Settings theme option cards are selectable buttons; confirmations are inline
  panels, not browser `alert`/`confirm` dialogs.
- Tooltips use one global `TooltipLayer` bound to `[data-tooltip]` attributes
  (shared primitives take a `hint` prop and also set `aria-description`).
  The bubble has `role="tooltip"`, opens after a 260ms hover delay or
  immediately on `:focus-visible`, and hides on leave, blur, pointer down,
  text input, scroll, window blur, or `Escape`. Hover is hit-tested with
  `elementFromPoint`, so disabled native controls still show their hint. A
  single live bubble is clamped to the viewport and placed above the anchor
  with a below fallback. Standalone shield hints in page notes are focusable
  `role="note"` buttons with visible focus rings; native `title` is kept only
  for revealing complete truncated paths/values.

This is a baseline pass, not a certified accessibility audit. High-contrast
system themes and full screen-reader coverage are not implemented.

## Localization

The interface is available in English, Russian, and Ukrainian. The catalogs
live in `crates/clearwin-i18n/translations/ru.txt` and `uk.txt` as
`English ||| translated` entries, and `crates/clearwin-i18n/src/lib.rs` owns the
UI-agnostic matcher.

- Static frontend keys are written in English in the React source and passed
  through `t("...")`/`translator("...")`; the Bootstrap response carries the
  full dictionaries for both non-English locales keyed by locale code
  (`translations.ru` and `translations.uk`), and the frontend selects the
  active language's map. `src/i18n.tsx` normalizes keys like the Rust matcher
  and performs lookup.
- Rust-generated view strings (statuses, counts, byte sizes, skip reasons,
  running notes, confirmation text) are translated on emit through
  `guard.tr(...)` and `localized_*` view builders; the frontend stores raw
  English keys for dynamic state and displays only localized views. Exact
  entries are looked up directly; entries containing `{}` are templates and
  previously formatted Rust strings are reverse-matched against literal
  anchors. Russian and Ukrainian count nouns are adjusted for
  one/two-to-four/five-plus and locative/genitive phrases by the shared crate.
- Captured values are translated only when they are known interface labels.
  Comma-separated lists and `"A and B"` pairs are translated element by
  element, and numeric fragments such as `2 profiles` reuse the count
  templates. Values containing path separators are returned unchanged.
- Changing the language re-emits localized domain views
  (`emit_all_domain_views`) and updates every visible page immediately. The
  language is persisted as `[appearance] language = "en" | "ru" | "uk"` in
  `clearwin.toml`. The journal and generated reports are audit records and keep
  the language they were written in.
- `node scripts/check-i18n.mjs` verifies that every static key in `frontend/src`
  exists in both catalogs and that key sets and placeholder counts stay in
  parity.

## Safety pipeline

```text
candidate path / category root
     │
     ▼
structural validation        absolute, no `..`, exists for scan roots,
     │                        not a reparse point
     ▼
protected-root rejection     Windows, Program Files, Users profiles,
     │                        Documents, Desktop, Downloads, ...
     ▼
approved-root requirement    must be inside a user-approved cleanup root
     │
     ▼
(scan) read-only traversal    no link following, per-entry reparse rejection
     │
     ▼
(cleanup preview)             open with delete access, record identity/size/path
     │
     ▼
(user confirmation)           explicit approval card or preview-only dry run
     │
     ▼
(cleanup execute)             reopen, compare identity/size/final path, verify
     │                        root containment, then SetFileInformationByHandle
     ▼
(local report + journal)      totals, reasons, bounded samples; no upload
```

`SafetyPolicy` is deny-by-default. The target itself must not be a reparse
point: on Windows the policy reads `FILE_ATTRIBUTE_REPARSE_POINT` through
`symlink_metadata`, so junctions and symlinks are rejected even when the target
looks harmless. When the path exists, it is canonicalized before comparison, so
an ancestor junction that redirects into a protected folder is evaluated as that
protected folder and rejected. Paths that do not exist yet fall back to a lexical
comparison, which is sufficient for pre-scan validation.

Path checks are only the first gate. The cleanup engine revalidates every file by
handle immediately before removal and compares its final path to the previewed
path, so a swap between preview and deletion is skipped rather than accepted.

Default approved roots:

- `%TEMP%`
- `%TMP%`
- `%LOCALAPPDATA%\Temp`
- `%LOCALAPPDATA%\Microsoft\Windows\Explorer` (name-filtered cache files only)
- `%LOCALAPPDATA%\CrashDumps` (`.dmp` files only, marked sensitive)
- `%SystemRoot%\Temp`
- `%SystemRoot%\SystemTemp`
- NVIDIA shader caches: `%LOCALAPPDATA%\NVIDIA\{DXCache,GLCache,ComputeCache,OptixCache}`,
  `%APPDATA%\NVIDIA\ComputeCache`,
  `%USERPROFILE%\AppData\LocalLow\NVIDIA\PerDriverVersion\{DXCache,GLCache}`,
  `%LOCALAPPDATA%\NVIDIA Corporation\NV_Cache`, and
  `%PROGRAMDATA%\NVIDIA Corporation\NV_Cache`
- AMD shader caches: `Dx9Cache`, `DxCache`, `DxcCache`, `GLCache`, `OglpCache`,
  and `VkCache` directly under `%LOCALAPPDATA%\AMD` and
  `%USERPROFILE%\AppData\LocalLow\AMD`
- Intel shader caches: `%LOCALAPPDATA%\Intel\ShaderCache` and
  `%USERPROFILE%\AppData\LocalLow\Intel\ShaderCache`

These vendor entries approve exact cache leaves only; vendor folders, driver
install directories, profiles, and game data remain outside the approved set.

Critical roots (never eligible): `System32`, `SysWOW64`, `WinSxS`, `servicing`,
`Boot`, `Fonts`, `assembly`, and the driver store. Protected roots additionally
cover `%SystemRoot%`, Program Files, Program Files (x86), ProgramData, the whole
user profile, common personal folders, the per-drive Recycle Bin, System Volume
Information, and Recovery. Anything outside the approved roots is rejected even
if it is not explicitly protected, so volume roots and arbitrary folders can
never be cleaned.

## Application startup

1. Resolve executable-relative or per-user paths (`AppPaths::resolve`).
2. Load settings with `Settings::load_or_default`; a corrupt file is copied to
   `clearwin.toml.invalid` and defaults are used.
3. Initialize `tracing` file logging at the configured level and retain the log
   guard in managed state.
4. Build the Tauri app/state, apply the saved theme to the native window frame
   and background, and keep the window hidden so the first painted frame matches
   the theme.
5. The React frontend calls `bootstrap`, receives the initial typed views and
   translation dictionary, applies `data-theme`/`lang`, calls
   `show_main_window`, registers all event listeners, and only then calls
   `start_background_tasks`. A 3-second fallback in Rust shows the window even
   if the frontend fails to load.
6. Workers capture a `SystemSnapshot`, refresh activity, and detect browsers,
   applications, the application catalog, and startup entries on threads,
   emitting typed domain events (`dashboard-updated`, `browsers-updated`,
   `apps-updated`, `startup-updated`, etc.). The last `ScanReport` is restored
   from `data\last_scan.json`, so pages only show real measurements.
7. Tauri runs the native event loop around the WebView2 window.

This keeps the UI responsive; system enumeration and scanning never block the
first frame. Debug builds load the Vite dev URL (`http://localhost:1420`), while
release builds embed `frontend/dist`.

## UI composition

```
App.tsx (React shell, role="tablist" command strip)
├── title strip: brand, Local only, EN/RU/UK radio group, theme toggle
├── indexed tabs 1..8 (Ctrl+1..8, arrow/Home/End navigation)
├── page scroller (only scroll region)
│   ├── 0 DashboardPage            real system, volume data, last scan, activity
│   ├── 1 CleanupPage              scan, selection, validated preview,
│   │                              confirmation, dry run, skip reasons,
│   │                              progress, result, and report
│   ├── 2 BrowsersPage             browser/profile detection, cache-only
│   │                              measurement, preview, confirmation, report
│   ├── 3 ApplicationsPage         app cache cleaner + catalog discovery,
│   │                              search/filter/sort, list/grid, detail,
│   │                              uninstall, leftover scans
│   ├── 4 AnalyzerPage             read-only folder and large-file analysis
│   ├── 5 StartupPage              startup review and explicit status changes
│   ├── 6 ReportsPage              local Markdown/HTML report generation
│   └── 7 SettingsPage             persisted preferences
└── 28px status rail (live status on the left; version + PORTABLE/INSTALLED)
    └── TooltipLayer (single delegated hover/focus tooltip bubble)
```

- The selected direction is **Instrument Ledger** (`DESIGN_DIRECTIONS.md`):
  graphite/paper surfaces, one desaturated steel-blue ink accent, ruled sheets,
  2px radii, no shadows or gradients, 48px command strip, 28px status rail,
  248px side columns, Segoe UI Variable + Cascadia Mono, tabular numerals.
  Tokens and theme palettes live in `frontend/src/styles/tokens.css`; dark is
  `[data-theme="dark"]`, light is the default variable set. Changing the theme
  updates `data-theme`, persists via Rust, and calls the native `set_theme` API.
- `frontend/src/components/ui.tsx` holds shared buttons, chips, status/empty
  states, toggle and inline confirmation primitives; `hint` props feed the
  global tooltip layer. List rows sit on ruled sheets with hairline separators
  instead of nested cards. `frontend/src/components/TooltipLayer.tsx` handles
  all hover/focus explanations through `data-tooltip`, so pages carry no
  persistent explanatory subtitles or asides.
- Icons are Lucide React components; decorative icons are `aria-hidden`.
- The React shell holds only presentation state: current page, catalog
  search/filter/sort/view mirror, and focus/scroll. Every page receives typed
  view data and callbacks from `App.tsx`; components do not call core logic.
- Authoritative state lives in Rust `AppState` (`src-tauri/src/state.rs`):
  `AppPaths`, `Settings`, scan state, selected cleanup categories, in-memory
  cleanup plan, browser installs/profiles/plan, application installs/apps/plan,
  catalog data, query/filter/sort, selected detail, icons, analyzer
  report/root, startup entries/pending change, reports format/busy state, and
  view caches. Tauri commands validate arguments, lock state briefly, and call
  `clearwin-core` directly or on worker threads; they emit typed domain events
  rather than returning large results. A mutex-guarded `AppState` prevents
  overlapping operations, and cancellation atomics stop active workers.
- The adapter (`src-tauri/src/`) is split by domain: `commands.rs` (shell,
  settings, window, folders), `cleanup.rs`, `browsers.rs`, `apps.rs`,
  `analyzer.rs`, `startup.rs`, `reports.rs`, with `dto.rs`/`state.rs`.
  `apply_scan_finished` is the shared scan-completion transition covered by the
  cleanup regression test.

### Native frame theming

The window uses native Windows decorations and Tauri's window theme API
(`set_theme` for the saved dark/light appearance, applied at startup and on live
changes, plus a matching window background color). This preserves native Snap
Layouts, menus, accessibility, and the Windows title bar. If the theme call
fails, the frame keeps the system theme; the app still works.

## Configuration and data model

| Item | Portable | Fallback |
| --- | --- | --- |
| Settings | `<exe>\clearwin.toml` | `%APPDATA%\ClearWin\clearwin.toml` |
| Data root | `<exe>\data` | `%LOCALAPPDATA%\ClearWin\data` |
| Logs | `<data>\logs` | same layout |
| Reports | `<data>\reports` | same layout |
| History | `<data>\history.jsonl` | same layout |
| Last scan | `<data>\last_scan.json` | same layout |
| Last cleanup report | `<data>\last_cleanup.json` | same layout |

Portability is decided by a write probe (create a uniquely named file in the EXE
folder, then remove it), not by guessing from the path. Settings are serialized
with `serde` + `toml`, unknown keys are rejected so typos surface, and writes are
atomic (`clearwin.toml.tmp` → rename).

## Operation journal

`HistoryStore` appends one JSON object per line with an ID, timestamp, operation
kind, title, file count, byte count, success, cancellation, and dry-run flags,
plus a detail message. Appends are flushed immediately and the newest entries are
read back for the dashboard and reports. Every cleanup scan, cleanup, and startup
change appends a record. Cancelled scans and cancelled cleanups retain the files
and bytes actually processed, and are marked `cancelled: true` so the interface
does not present them as complete. Dry runs are marked `dry_run: true` and
journalled with zero removed bytes. The field is serde-defaulted so journals
written before Stage 7 still load.

The journal is an audit log, not a rollback mechanism. Cleanup reports carry the
same totals, per-category results, and skip reasons; they do not contain the full
candidate path list.

## Error handling

- `CoreError` (thiserror) carries the failing path for I/O errors.
- The application boundary uses `anyhow` only in `main.rs`/adapter glue.
- System information failures degrade to empty values and are logged; they never
  abort startup.
- Settings save failures are shown in the Settings status area and logged.
- A malformed `last_scan.json` is ignored (logged) and the dashboard falls back
  to `—`/`Never`.
- A malformed `last_cleanup.json` is ignored by the report store; the persisted
  report is for inspection and is not replayed as a current result.
- Logging initialization failure is reported to stderr but does not stop the app.

## Testing strategy

- Core: 116 unit tests covering every safety rule (critical roots, traversal,
  reparse points, approved roots, extra-approved browser and application roots),
  path resolution (including a forced read-only EXE folder), config round-trips
  and corruption handling, history ordering, formatting, real system capture,
  browser and application detection and cache-root construction, application
  discovery, de-duplication, filtering, sorting, search, portable detection,
  uninstall command parsing, and review-only leftover scanning, disk-analyzer
  measurement, limits, cancellation, and progress, startup entry parsing and
  StartupApproved encoding, report rendering and storage, the scanner, and the
  cleaner. Scanner fixtures verify measured bytes/files, name filters, safety
  rejection, root de-duplication, cancellation with partial retention, progress
  snapshots, display-path cleanup, and persisted scan round-trips. Cleanup
  fixtures verify real previews, filter enforcement, policy rejection, permanent
  deletion, dry-run preservation, read-only and locked-file skips,
  replacement-after-preview rejection, cancellation, progress counters, and
  report persistence. Report tests verify Markdown/HTML escaping, summary counts
  including dry runs and failures, last-cleanup sections, coverage notices,
  exclusive creation, and newest-first listing.
- Localization: 17 tests in `clearwin-i18n` cover exact strings, templates,
  specific-template precedence, captured counts and reasons, path preservation,
  plural correction, and normalization.
- Tauri adapter: 36 tests in `src-tauri` cover DTO mapping, duration formatting,
  interrupted/missing scan categories, plan and report summaries, skip reasons,
  sample captions, browser categories/rows/notes/selection text, application
  categories/rows/totals/notes/selection text, catalog filtering and search,
  details, leftover confidence labels, uninstall confirmation, disk analyzer
  rows and shortcut keys, startup rows and headlines, report rows and format
  identifiers, cleanup journal dry-run flags, dry-run removal metric, state
  view mapping, status revisions, settings mapping, config warnings, and the
  cleanup scan-completion regression (finished scan clears running flags before
  emitting the view).
- UI/QA: automated checks are `node scripts/check-i18n.mjs` (407 keys, 0
  missing), strict `tsc` + Vite production build, and the Rust checks above.
  Live Tauri QA on Windows 11 covered all 8 pages in dark/light and EN/RU,
  minimum (1180x640), preferred (1200x720), and large (1600x900) sizes, live
  language/theme switching and persistence, scan progress/complete/restored,
  preview ready/discard, browser measure/preview discard/empty state,
  application list/grid/detail/search/uninstall-confirm cancel, analyzer
  completion, startup confirmation/cancel (no entry changed), real HTML report
  generation, Ctrl+1..8, F5, focus rings, and the tooltip pass (hover/focus
  tooltips on all pages, disabled controls, Escape/scroll dismissal). The final
  release EXE was also run from an isolated copy with no dev server or debug
  build running: it loaded its embedded frontend, created portable config/data
  beside the EXE, restored the saved settings and last scan across a restart,
  navigated all 8 pages, searched the real 64-application catalog, cancelled a
  Startup confirmation, and generated a real HTML report. The engine-level
  fixture verification (real temporary directories, cache-only removal,
  locked-file skips, StartupApproved writes) remains in the `clearwin-core`
  tests and was established before the UI migration. Windows 10 and
  clean-machine/no-WebView2 scenarios were not tested and are reported as
  untested (see `MIGRATION_PLAN.md` §7).
- The cleanup tests run against real temporary directories, including a real
  locked file, rather than a mocked filesystem.

## Deliberate omissions in the current build

- No elevation, service, or background task.
- No registry cleaning, registry backup, or registry entry removal. The startup
  manager writes only the documented StartupApproved status value after explicit
  confirmation.
- No network client or updater.
- No scheduled task, service, driver, or logon-script management. The startup
  manager lists only Run keys and Startup folders and never removes an entry.
- No Recycle Bin integration: approved cleanup deletion is permanent by design.
- Browser support is cache-only. Cookies, history, passwords, bookmarks, local
  storage, IndexedDB, sessions, extensions, and sign-in data are deliberately
  excluded and are never offered as a selectable category.
- Application support is cache-only and limited to Discord (stable, PTB, Canary),
  Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop,
  Spotify, and Microsoft Teams. Personal application data and installed games
  are deliberately excluded. Steam libraries outside the standard program-files
  location are not detected.
- Reports are generated only from the local journal and last cleanup report. They
  cannot restore files, and there is no scheduled or automatic report export.
- No installer, MSI, auto-update package, or code-signed release is produced. The
  build is a portable unsigned executable; Windows SmartScreen may warn about an
  unknown publisher.
- The UI requires the system WebView2 Runtime; ClearWin does not bundle a
  WebView2 runtime. Windows 11 ships it; older Windows 10 images may need the
  Evergreen Runtime installed first. The app makes no network requests itself.
  Testing was performed on Windows 11 only; Windows 10 and clean-machine
  behavior are untested.
- Accessibility is a baseline pass, not a certified audit. High-contrast themes
  and full screen-reader coverage are not implemented. English, Russian, and
  Ukrainian are the only interface languages; audit records are not translated.

These omissions are visible in the interface: the startup page names the
locations it reads, and unavailable folders or unresolved shortcut targets are
reported instead of guessed.
