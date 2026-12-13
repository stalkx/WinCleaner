# Architecture

ClearWin separates the user interface, the scanning/cleanup engine, safety
validation, system integration, and configuration. The separation is not
cosmetic: the Slint layer has no filesystem deletion capability at all, so a UI
bug cannot remove a file.

## Workspace layout

```
clearwin-core   ← UI-independent library (no Slint dependency)
    ↑
clearwin        ← Slint desktop application (UI + bridge)
```

Only `clearwin` depends on `clearwin-core`. The core never depends on the UI,
which keeps every safety rule testable with plain `cargo test`.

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
thumbnail/icon cache (name-filtered `.db` files), and per-user crash dumps
(`.dmp`, marked sensitive). Each carries a description and a plain-language note
explaining why it is disposable and what is excluded.

`ScanStore` persists the last `ScanReport` to `data\last_scan.json` atomically
(`.tmp` + rename). The bridge restores it at startup so the dashboard never
reports a value that was not measured.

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

1. The plan is taken out of the bridge state, so the same plan cannot be run
   twice.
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
6. The bridge appends one `cleanup` journal record and writes
   `data\last_cleanup.json` with totals, per-category results, reason counts, and
   bounded skip samples. No full file list is retained in the report.
7. After a real removal that removed at least one file, the bridge clears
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
not in Slint, so hundreds of rows stay responsive.

### Uninstall

`uninstall_launch` maps the recorded mechanism to a shell-free launch:

- `UninstallKind::Msi` → `msiexec /x {product}`,
- Store package → `powershell.exe -NoProfile -Command Remove-AppxPackage ...`,
- otherwise the registered command split into program and arguments.

The bridge shows the exact command, requires confirmation, starts the process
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
6. The bridge generates reports on a worker thread and delivers the result through
   `slint::invoke_from_event_loop`. Opening a report re-canonicalizes both the
   reports folder and the requested path, requires the file to be inside the
   folder and to start with the report prefix, then hands it to the Windows file
   association. An unassociated format may show the standard Windows "open with"
   picker; ClearWin does not install or change associations.

Reports are audit records, not backups. They never include file contents, and
they cannot restore removed files.

## Accessibility and keyboard

- Shared controls (`PrimaryButton`, `DangerButton`, `SecondaryButton`,
  `IconButton`, `NavItem`, `ToggleSwitch`, `ChoiceChip`, `LanguageSwitch`)
  expose Slint accessible roles, labels, enabled/checked state, and a default
  action.
- Each custom control owns a zero-width `FocusScope`, accepts Space/Return, and
  paints a visible accent focus ring while focused. The top-bar language switch
  is a radio group and also accepts Left/Right. Decorative text and icons are
  marked `accessible-role: none` so screen readers announce the control once.
- `AppWindow` wraps the interface in a global `FocusScope` that maps
  `Ctrl+1`–`Ctrl+8` to pages 0–7 and `F5` to a live system refresh. Keys bubble
  from any focused control, and unhandled keys are rejected.
- Settings toggles carry explicit labels, so their purpose is announced without
  relying on nearby visual text.

This is a baseline pass, not a certified accessibility audit. High-contrast
system themes and full screen-reader coverage are not implemented.

## Localization

The interface is available in English and Russian. English source strings stay
in the Slint files and in the bridge; `crates/clearwin/src/translations/ru.txt`
maps them to Russian as `English ||| Russian` entries.

- `ui/tr.slint` defines the `Tr` global with an `in-out bool ru` flag and a
  `pure callback tr(bool, string) -> string`. A pure callback is required so
  Slint re-evaluates every binding when the flag changes. The callback takes a
  boolean rather than a language string because Slint can fold constant string
  arguments into the generated code, which would prevent live switching.
- `src/i18n.rs` implements the callback. Exact entries are looked up directly;
  entries containing `{}` are templates. Strings that Rust already formatted
  (counts, byte sizes, skip reasons, running applications) are reverse-matched
  against the templates using the literal anchors around each placeholder.
- Captured values are translated only when they are known interface labels.
  Comma-separated lists and `"A and B"` pairs are translated element by element,
  and numeric fragments such as `2 profiles` reuse the catalog's count
  templates. Values that contain path separators are returned unchanged, so a
  folder named `Rock and Roll` is never rewritten.
- Russian count nouns are adjusted after translation: one, two-to-four, and five
  and above take different endings, and prepositional phrases such as
  `в 2 браузерах` use the locative form. Punctuation normalization also treats a
  single ellipsis glyph and three periods as the same string.
- Shared components translate their own internal text, and every page wraps its
  `text:` and `accessible-label:` bindings in `Tr.tr(Tr.ru, …)`, so changing the
  language updates the whole window immediately.
- The compact EN/RU switch in the top bar and the language card in Settings call
  the same callback. The language is persisted as
  `[appearance] language = "en" | "ru"` in `clearwin.toml`. The journal and
  generated reports are audit records and keep the language they were written
  in.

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
3. Initialize `tracing` file logging at the configured level.
4. Build the Slint window and apply saved preferences.
5. Restore the last `ScanReport` from `data\last_scan.json`, if present, so the
   dashboard and cleanup workspace only show real measurements.
6. Show the window immediately, then capture a `SystemSnapshot` and detect
   browsers, applications, and startup entries on worker threads, delivering
   results through `slint::invoke_from_event_loop`.
7. Run the event loop.

This keeps perceived startup at roughly 150–350 ms; system enumeration and
scanning never block the first frame.

## UI composition

```
AppWindow (ui/app-window.slint)
├── Theme global (ui/theme.slint)        palette, spacing, type, radii
├── Sidebar (ui/sidebar.slint)           navigation + portability badge
└── page router (integer current-page)
    ├── 0 DashboardPage                  real system, volume data, last scan
    ├── 1 CleanupPage                    scan, selection, validated preview,
    │                                    confirmation, dry run, skip reasons,
    │                                    progress, result, and report
    ├── 2 BrowserPage                    browser/profile detection, cache-only
    │                                    measurement, preview, confirmation, report
    ├── 3 AppsPage                       application detection, cache-only
    │                                    measurement, preview, confirmation, report
    ├── 4 AnalyzerPage                   read-only folder and large-file analysis
    ├── 5 StartupPage                    startup review and explicit status changes
    ├── 6 ReportsPage                    local Markdown/HTML report generation
    └── 7 SettingsPage                   persisted preferences
```

- `Theme.dark` is the single switch for both palettes; changing it repaints the
  whole interface.
- `ui/theme.slint` is the single source for visual tokens: a quiet graphite
  surface palette, one desaturated slate-blue accent, 4px spacing steps
  (`space-1`…`space-9`), 10/8/6px panel/control radii, 36/30/40px control
  heights, and the shared type scale. Borders stay at exactly one pixel; the
  interface uses no gradients or drop shadows.
- Interactive primitives in `ui/components.slint` share hover, pressed, and
  keyboard-focus feedback. The accent marks selection, primary actions, and
  focus; rows and secondary controls stay neutral. List rows sit directly on
  the card surface, using tint for hover and selection instead of nested
  bordered cards. `TextField` provides the single-line search field with an
  accent focus border and a translated placeholder.
- Vector icons are Slint `Path` elements (`ui/icons.slint`); there are no image
  assets to load.
- The route is an `in-out` integer held by `AppWindow`. Pages receive callbacks
  rather than reaching into global state.
- Data reaches the UI through typed properties and `ModelRc` models
  (`DiskRow`, `ActivityRow`, `ScanCategoryRow`, `CleanupCategoryRow`,
  `CleanupSummaryRow`, `BrowserRow`, `BrowserProfileRow`, `AppRow`,
  `AnalyzerShortcutRow`, `AnalyzerFolderRow`, `AnalyzerFileRow`, `StartupRow`,
  `ReportRow`), never through simulated timers.
- The bridge (`src/bridge.rs`) owns `AppPaths`, `Settings`, scan state, selected
  cleanup categories, the in-memory cleanup plan, detected browser installs,
  selected browser profiles, the in-memory browser plan, detected application
  installs, selected applications, the in-memory application plan, the current
  analyzer report, the detected startup entries, and the selected report format
  plus generation guard. Settings callbacks write synchronously (small TOML
  file). Scans, previews, browser and application detection, measurement,
  cleanup, disk analysis, startup inspection, startup changes, and report
  generation run on worker threads; progress and final reports return through
  `slint::invoke_from_event_loop`. A `Mutex`-guarded `AppState` prevents scan,
  browser, application, analyzer, cleanup, and report work from overlapping
  without holding the lock across UI calls.

### Native frame theming

`src/platform.rs` locates the top-level window by title and applies
`DWMWA_USE_IMMERSIVE_DARK_MODE` (with the Windows 10 fallback attribute) so the
title bar matches the app theme. Failure is silent; the frame keeps the system
theme.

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
- The application boundary uses `anyhow` only inside `main`/bridge glue.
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
- Application: 42 bridge tests cover duration formatting, interrupted/missing
  scan categories, plan and report summaries, skip reasons, sample captions,
  browser categories, browser rows, running-browser notes, browser selection
  text, application categories, application rows, measured application totals,
  running-application notes, application selection text, application catalog
  filtering and search, details presentation, leftover confidence labels,
  uninstall confirmation translation, disk-analyzer folder and file rows,
  analyzer shortcut keys, startup rows and headlines, report rows, report format
  identifiers, cleanup journal dry-run flags, and the dry-run removal metric.
- UI: manual verification with real data: scan completion, persisted summary
  after restart, scan cancellation, cleanup preview, preview cancellation,
  dry run, permanent removal in an isolated fixture sandbox, locked/read-only
  skips, theme switching, activity refresh, report generation in both formats,
  report listing and opening, keyboard page shortcuts, focus rings, and
  Space/Return activation. Browser verification used a fixture profile containing
  cache and personal files: only cache files were measured and removed, personal
  files were preserved, and a running browser blocked its profile until it was
  closed. Application verification used fixtures for the supported application
  profiles: 16 cache files were measured and removed, every personal fixture
  file was preserved, and a running `discord.exe` made Discord unselectable until
  it was closed. Disk-analyzer and startup verification use isolated fixture
  folders and disposable test values; no real startup entry is removed.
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
- Application support is cache-only and limited to Discord, Slack, Visual Studio
  Code, Steam, Epic Games Launcher, and Telegram Desktop. Personal application
  data and installed games are deliberately excluded. Steam libraries outside the
  standard program-files location are not detected.
- Reports are generated only from the local journal and last cleanup report. They
  cannot restore files, and there is no scheduled or automatic report export.
- No installer, MSI, auto-update package, or code-signed release is produced. The
  build is a portable unsigned executable; Windows SmartScreen may warn about an
  unknown publisher.
- Accessibility is a baseline pass, not a certified audit. High-contrast themes
  and full screen-reader coverage are not implemented. English and Russian are
  the only interface languages; audit records are not translated.

These omissions are visible in the interface: the startup page names the
locations it reads, and unavailable folders or unresolved shortcut targets are
reported instead of guessed.
