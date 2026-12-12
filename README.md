# ClearWin

A modern, portable, safety-first cleaner for Windows 10 and 11, written in Rust
with a [Slint](https://slint.dev) interface.

ClearWin is built around one rule: **nothing is deleted without measurement,
explanation, and explicit approval.** It runs entirely on your machine — no
telemetry, no accounts, no network access, and no background service.

> **Project status: Stage 8 — Localization; Applications module complete.**
> The application shell, real system dashboard, persisted settings, unified
> cleanup workspace (read-only scan, reviewed preview, and removal on one page),
> cache-only browser cleaner, application inventory with official uninstall and
> review-only leftover scanning, cache-only application cleaner, read-only disk
> analyzer, startup manager, and
> local reporting are functional. Scans measure approved temporary folders and
> caches with real file metadata. Cleanup builds a validated preview, rechecks
> every file through an open handle, and removes only approved files after
> explicit approval. The browser cleaner detects Chrome, Edge, and Firefox
> profiles, and the application cleaner detects Discord, Slack, Visual Studio
> Code, Steam, Epic Games Launcher, Telegram Desktop, Spotify, and Microsoft
> Teams. Both measure and remove only known rebuildable cache folders and never
> touch personal data. The Applications page lists what Windows actually
> reports — per-user and machine uninstall entries in both registry views,
> Microsoft Store packages, and untracked portable programs in the standard
> per-user programs folder — with search, filters, sorting, real icons, details,
> official uninstall, and review-only leftover scans. The disk
> analyzer reports measured folder sizes and large files without changing
> anything, and the startup manager enables or disables existing entries through
> Windows' own StartupApproved status. The Reports page writes Markdown or HTML
> audit reports from the real operation journal, and the main controls support
> keyboard focus and activation. The interface is available in English and
> Russian; the language can be changed live from the top bar or in Settings.
> ClearWin never removes or cleans registry entries.
>
> Distribution packaging (MSI/EXE installers and a signed release) is **not**
> included in this stage; the build remains a portable unsigned executable.

---

## What works today

| Area | Status | Notes |
| --- | --- | --- |
| Application shell & navigation | **Functional** | Eight-page layout, shared theme, keyboard shortcuts (`Ctrl+1`–`Ctrl+8` pages, `F5` refresh), and keyboard focus rings on custom controls |
| Dashboard | **Functional** | Real hostname, OS version, CPU, cores, memory, uptime, and volume capacity from Windows; no invented numbers |
| Settings | **Functional** | Theme, interface language (English/Russian), confirmation preference, preview preference, log level; saved to TOML next to the EXE |
| Portable data model | **Functional** | Config/logs/history stay beside the EXE when writable; per-user fallback otherwise |
| Safety policy engine | **Functional** | Deny-by-default path validation with reparse-point and protected-root rejection (tested) |
| Cleanup workspace | **Functional** | One page combines a cancellable read-only scan of approved temp/cache roots with category selection, validated preview, dry run, and permanent handle-checked removal; bytes, file counts, explanations, skip reasons, and the selected total stay in place |
| Last scan & cleanup summaries | **Functional** | `data\last_scan.json` restores the last scan on the Cleanup page; `data\last_cleanup.json` stores cleanup totals, per-category results, reason counts, and bounded skip samples |
| Browser cleaner | **Functional (cache only)** | Chrome, Edge, and Firefox profile detection, read-only cache measurement, preview, and handle-checked removal; running browsers are blocked |
| Application manager | **Functional** | Real discovery from per-user and machine uninstall keys (64- and 32-bit), Microsoft Store packages, and untracked portable folders; search, filters, sorting, list/grid views, real icons, details, official uninstall with confirmation, and review-only leftover scans; never deletes an install folder as a substitute for uninstalling |
| Application cleaner | **Functional (cache only)** | Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop, Spotify, and Microsoft Teams cache detection, measurement, preview, and removal; running applications are blocked |
| Disk analyzer | **Functional (read-only)** | Measured folder sizes, largest files, folder drill-down, skipped-item counts, and volume overview; never modifies files and never follows junctions or symbolic links |
| Startup manager | **Functional (explicit changes)** | Per-user and machine Run keys plus both Startup folders; name, publisher, executable, scope, and status; reversible enable/disable through StartupApproved only |
| Operation journal | **Functional** | Every completed or cancelled scan, cleanup, startup change, and report-relevant dry run is appended locally with real file/byte counts |
| Local logging | **Functional** | Rotating file log with configurable level |
| Reports | **Functional** | Markdown and HTML audit reports generated locally from the real journal and last cleanup; existing reports are never overwritten |
| Accessibility | **Functional (baseline)** | Accessible roles and labels on primary controls, visible keyboard focus rings, Space/Return activation, and page shortcuts |

The dashboard shows `—` and `Never` where no measurement exists. It will never
display a made-up "GB cleaned" figure or a simulated progress bar. Scan progress
advances only in response to files the scanner actually read.

## Applications

**Applications** inventories what Windows reports rather than a hand-written
list. Discovery reads the per-user and machine uninstall keys in both registry
views (64-bit and 32-bit), the installed Microsoft Store package repository and
each package manifest, and folders inside `%LOCALAPPDATA%\Programs` that have an
executable but no Windows registration. Records are merged by package identity
or normalized install path; a portable record is upgraded when Windows also
registers the same folder.

Each application keeps its real identity: name, publisher, version, install
location, install date and estimated size when Windows records them,
architecture, install scope, detection sources, status (ready, missing path, or
incomplete uninstall data), supported cache roots, and an icon extracted from
the executable when one exists. Missing values are shown as `Not recorded`; they
are never replaced with zero or a guess.

Search matches name, publisher, version, and install path. Filters select
Windows-installed, Microsoft Store, portable, large, and cache-supported
applications; sorting covers name, size, publisher, and install date. List and
grid views are backed by the same real catalog, and the details panel shows the
uninstall mechanism, cache support, and management actions.

Uninstall always uses the official Windows mechanism: `msiexec /x` for MSI
products, `Remove-AppxPackage` for Store packages, or the application's
registered uninstall command. The exact command is shown before confirmation,
ClearWin never deletes the install folder as a substitute, and the list is
refreshed afterwards to verify whether Windows still lists the application.
Failure, cancellation, and timeout results are reported plainly.

Leftover scanning is read-only. It measures `%LOCALAPPDATA%`, `%APPDATA%`,
`ProgramData`, and the recorded install folder, labels each candidate
Verified or Review, and never removes a directory automatically.
Ambiguous folders stay review-only, and user files are preserved unless the user
explicitly acts on a reviewed candidate elsewhere in the interface.

## Reports

**Reports** generates a dated Markdown or HTML file in `data\reports\` from the
real `history.jsonl` journal and the last cleanup report. Each file records the
application version, portability mode, coverage (including when only the newest
records fit), summary counts, operation rows, and the last cleanup's categories
and skip reasons. Reports contain no file contents, no scripts, no external
resources, and no network references. Existing reports are never overwritten;
each generation adds a new timestamped file. A report is an audit record, not a
backup or rollback journal.

## Languages

The interface is available in English and Russian. Choose the language with the
compact EN/RU switch in the top bar, or in **Settings → Language**; the change
applies immediately and is saved to `clearwin.toml`. All pages, buttons, hints,
live status messages, and confirmation text are translated. Operating-system and
application names (browsers, applications, volumes, paths) are shown as Windows
reports them.

The operation journal and generated reports are audit records: they keep the
language they were written in and are not rewritten when the interface language
changes.

## Design principles

1. **Safety is enforced in the core, not the UI.** Cleanup operations must pass
   through `clearwin-core::safety`; the interface cannot bypass it.
2. **Deny by default.** Only an explicit allow-list of disposable roots is
   eligible. Relative paths, `..`, reparse points, critical system roots, and
   personal folders are rejected.
3. **No registry cleaning.** ClearWin never removes or cleans registry entries.
   The startup manager writes only the documented `StartupApproved` status value
   used by Windows Task Manager, after explicit confirmation, and never edits the
   startup entry itself.
4. **Honest interface.** Unimplemented features say so. Numbers come from the
   operating system or are absent.
5. **Portable first.** A single EXE, configuration and data beside it, no
   installer required.
6. **Local only.** No telemetry, analytics, crash uploads, or update pings.

## Security model (short version)

- The only paths eligible for deletion are roots the user has approved (by
  default the user temp directory, the local temp directory, the Windows temp
  directories, the Explorer thumbnail/icon cache, and the per-user crash dump
  folder).
- Every category root is canonicalized and re-validated against the policy
  before it is walked. Walking never follows reparse points, junctions, or
  symbolic links.
- Every candidate is checked structurally: absolute path, no parent traversal,
  reparse-point targets rejected, protected locations rejected, and the path must
  resolve inside an approved cleanup root. Windows, Program Files, user
  documents, the desktop, downloads, and similar personal locations are
  protected.
- A preview is mandatory. The preview opens each candidate with delete access
  and records its identity, size, and final path, but deletes nothing. The plan
  lives in memory only.
- Immediately before removal, each file is reopened by path and rechecked: the
  file identity and size must match the preview, the handle must still resolve
  to the previewed path, and that path must remain inside the category root.
  Locked, read-only, moved, changed, or inaccessible files are skipped with a
  recorded reason.
- Deletion uses `SetFileInformationByHandle` with `FileDispositionInfo` on the
  verified handle. The Recycle Bin is not used; approved removal is permanent.
- A final confirmation card is shown by default. Preview mode validates the same
  steps and deletes nothing. Logs and history stay on disk under the ClearWin
  data directory.
- Generated reports are plain Markdown or self-contained HTML with no scripts,
  external styles, or remote URLs. They are written with exclusive-create inside
  `data\reports\`, never overwrite an existing file, and opening a report
  revalidates that it is a ClearWin report inside that folder.
- Browser cleanup uses the same engine with a narrower policy extension. Only
  Chromium `Cache`, `Code Cache`, and `GPUCache` folders and Firefox `cache2` and
  `startupCache` folders are approved, per selected profile. Cookies, history,
  passwords, bookmarks, local storage, IndexedDB, sessions, extensions, and
  sign-in data are never part of a detected root. If a browser is running, its
  profiles cannot be selected, previewed, or cleaned.
- Application cleanup is also cache-only. Only known rebuildable cache folders
  for Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, and
  Telegram Desktop are approved, one category per application. Messages,
  accounts, settings, local databases, saves, installed games, workshop content,
  extensions, workspace storage, and session files are never part of a detected
  root. If an application is running, its cache cannot be selected, previewed, or
  cleaned.

The full policy lives in [`crates/clearwin-core/src/safety.rs`](crates/clearwin-core/src/safety.rs).
See [SECURITY.md](SECURITY.md) for reporting and scope.

## Requirements

- Windows 10 (2004+) or Windows 11, x64
- [Rust](https://rustup.rs) 1.95 or newer with the MSVC toolchain
- Visual Studio 2022 Build Tools with the Windows 10/11 SDK
- No administrator rights are required to build or run

## Build and run

```powershell
# Debug build and run
cargo run -p clearwin

# Optimized single executable
cargo build -p clearwin --release
# -> target\release\clearwin.exe
```

The release profile enables LTO, strips symbols, and optimizes for size. The
resulting EXE is self-contained; copy it anywhere and run it.

### Tests

```powershell
cargo test -p clearwin-core --all-targets
```

The core crate currently has 116 unit tests covering path resolution, settings
round-trips and corruption recovery, formatting, history ordering, logging
initialization, real system capture, browser and application detection and
cache-root construction, application discovery, de-duplication, filtering,
sorting, search, portable detection, uninstall command parsing, and
review-only leftover scanning, disk-analyzer measurements and limits, startup
entry parsing and StartupApproved encoding, report rendering and storage, and
the safety policy (including junction/reparse rejection). Scanner tests use
temporary-directory fixtures to verify real byte/file measurements, name filters,
root validation, cancellation, partial-result retention, and last-scan
persistence. Cleanup tests build real temporary-directory previews and verify
handle-checked deletion, dry runs, filter enforcement, read-only and locked-file
skips, replacement-after-preview rejection, cancellation, progress counters, and
report persistence. Report tests verify Markdown/HTML escaping, dry-run and
failure counts, last-cleanup sections, coverage notices, exclusive file creation,
and newest-first listing. Forty-two additional bridge tests check scan-duration
formatting, the presentation of interrupted or missing categories, cleanup
summaries, skip reasons, sample captions, browser rows, running-browser notes,
browser selection text, application rows, running-application notes, application
selection text, application catalog filtering and search, details presentation,
leftover confidence labels, uninstall confirmation translation, disk analyzer
rows and shortcuts, startup rows and headlines, report rows and format
identifiers, cleanup journal dry-run flags, the dry-run removal metric, and the
runtime translation layer (exact strings, templates, specific-template
precedence, captured counts, captured reasons, and path preservation).

## Portable vs installed behaviour

At startup ClearWin probes the folder containing the executable.

- **Writable (portable):**
  - settings: `<exe folder>\clearwin.toml`
  - data: `<exe folder>\data` (logs, reports, history)
- **Read-only (for example under `Program Files`):**
  - settings: `%APPDATA%\ClearWin\clearwin.toml`
  - data: `%LOCALAPPDATA%\ClearWin\data`
  - if roaming/local app data are unavailable, ClearWin falls back to a
    `userdata` folder beside the executable

Settings are written atomically (temp file + rename) and a malformed file is
preserved as `clearwin.toml.invalid` while the app starts with safe defaults.

## Configuration

```toml
[appearance]
theme = "dark"              # "dark" or "light"
language = "en"             # "en" or "ru"

[behavior]
confirm_before_delete = true
dry_run_by_default = false

[diagnostics]
log_level = "info"          # "off", "error", "warn", "info", "debug", "trace"
```

Changes made in **Settings** are saved immediately; the log level applies after
a restart. Restoring defaults only rewrites this file — it does not delete logs,
history, or any user file.

## Project layout

```
Cargo.toml                     Workspace (resolver 3, shared dependencies)
crates/
  clearwin-core/               UI-independent engine and safety policy
    src/config.rs              Typed TOML settings with atomic save
    src/paths.rs               Portable/installed location resolution
    src/safety.rs              Deny-by-default cleanup policy
    src/scanner.rs             Read-only, cancellable category scanner
    src/browsers.rs            Chrome/Edge/Firefox detection and cache roots
    src/apps.rs                Supported application cache detection and roots
    src/apps/discovery.rs      Registry/Store/portable discovery, uninstall, leftovers
    src/apps/icon.rs           Windows executable icon extraction
    src/disk.rs                Read-only folder-size analysis and large files
    src/startup.rs             Startup entry detection and StartupApproved changes
    src/cleaner.rs             Two-phase preview and handle-checked cleanup
    src/system.rs              Real system & volume reporting
    src/history.rs             Append-only operation journal
    src/report.rs              Markdown/HTML report rendering and report store
    src/logging.rs             Local file logging
    src/format.rs              Byte / percent / uptime formatting
  clearwin/                    Slint desktop application
    ui/theme.slint             Design tokens and dark/light palette
    ui/tr.slint                Translation global (`Tr`) and language flag
    ui/components.slint        Reusable controls with focus rings and accessible roles
    ui/icons.slint             Vector icon paths
    ui/sidebar.slint           Navigation
    ui/topbar.slint            Utility bar with breadcrumb, language, and theme controls
    ui/pages/                  Dashboard, Cleanup, Browsers, Applications, Disk Analyzer, Startup, Reports, Settings
    ui/app-window.slint        Window, router, and data bindings
    src/bridge.rs              Slint <-> core bridge, scan/cleanup/analysis workers
    src/i18n.rs                Runtime catalog lookup and template matching
    src/translations/ru.txt    English ||| Russian interface catalog
    src/main.rs                Startup, paths, logging, event loop
    src/platform.rs            Native window frame theming
docs/ARCHITECTURE.md           Deeper design notes
```

## Roadmap

1. **Stage 1 — Foundation (done):** architecture, design system, navigation,
   real dashboard, settings, portable storage, safety policy, tests.
2. **Stage 2 — Scan engine (done):** approved-root scanning, cancellable
   traversal, measured category sizes, persisted preview model.
3. **Stage 3 — Cleanup engine (done):** reviewed preview, dry run, handle-checked
   permanent removal, per-file skip reasons, journal and report output.
4. **Stage 4 — Browsers (done):** Chrome, Edge, and Firefox profile detection,
   read-only cache measurement, cache-only preview and removal, running-browser
   blocking, and explicit exclusion of personal browser data.
5. **Stage 5 — Applications (done):** full inventory of registry, Microsoft
   Store, and untracked portable programs; search, filters, sorting, list/grid,
   real icons, details, official uninstall with verification, review-only
   leftover scans, and cache-only cleanup for Discord, Slack, Visual Studio Code,
   Steam, Epic Games Launcher, Telegram Desktop, Spotify, and Microsoft Teams
   with running-application blocking and explicit exclusion of personal data.
6. **Stage 6 — Disk analyzer and startup (done):** read-only folder and
   large-file analysis with drill-down, volume overview, honest skipped counts,
   and a startup manager that inspects Run keys and Startup folders and performs
   reversible enable/disable through StartupApproved without removing entries.
7. **Stage 7 — Logging and reporting (done):** local Markdown/HTML audit reports
   generated from the real operation journal and last cleanup, a dedicated
   Reports page, and a baseline accessibility pass (roles, labels, focus rings,
   keyboard activation, and page shortcuts).
8. **Stage 8 — Localization (done):** English and Russian interfaces with a live
   language switch in Settings, a shared runtime translation layer, translated
   static and live status text, and English-only audit records.

Distribution packaging is intentionally not part of this build. There is no MSI
or EXE installer and no code-signing certificate, so the release remains a
portable unsigned executable. Those items are tracked as future work, not as
implemented features.

## Privacy

ClearWin collects nothing. It does not contact a server, does not include an
auto-updater, and does not run in the background. Logs contain local file paths
and error messages by design, and never leave the machine unless you copy them.

## License

MIT. See [LICENSE](LICENSE).
