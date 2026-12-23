English | [Русский](README.ru.md)

# ClearWin

A modern, portable, safety-first cleaner for Windows 10 and 11, written in Rust
with a [Tauri 2](https://tauri.app) + React + TypeScript interface.

ClearWin is built around one rule: **nothing is deleted without measurement,
explanation, and explicit approval.** It runs entirely on your machine — no
telemetry, no accounts, no network access, and no background service.

> **Project status: UI migrated to Tauri 2 + React + TypeScript.**
> The original Rust engine (`clearwin-core`) is unchanged and remains the only
> implementation of scanning, preview, removal, safety validation, discovery,
> analysis, startup changes, reports, logging, and settings. The Slint UI has
> been removed. The application shell, real system dashboard, persisted
> settings, unified cleanup workspace (read-only scan, reviewed preview, and
> removal on one page), cache-only browser cleaner, application inventory with
> official uninstall and review-only leftover scanning, cache-only application
> cleaner, read-only disk analyzer, startup manager, and local reporting are
> functional. Scans measure approved temporary folders and caches with real
> file metadata. Cleanup builds a validated preview, rechecks every file
> through an open handle, and removes only approved files after explicit
> approval.
>
> Distribution packaging (MSI/EXE installers and a signed release) is **not**
> included; the build remains a portable unsigned executable. The app uses the
> system WebView2 runtime (preinstalled on Windows 11; see Requirements).

---

## What works today

| Area | Status | Notes |
| --- | --- | --- |
| Application shell & navigation | **Functional** | Eight-page Instrument Ledger shell, shared theme, keyboard shortcuts (`Ctrl+1`–`Ctrl+8` pages, `F5` refresh), and keyboard focus rings |
| Dashboard | **Functional** | Real hostname, OS version, CPU, cores, memory, uptime, and volume capacity from Windows; no invented numbers |
| Settings | **Functional** | Theme, interface language (English/Russian/Ukrainian), confirmation preference, preview preference, log level; saved to TOML next to the EXE |
| Portable data model | **Functional** | Config/logs/history stay beside the EXE when writable; per-user fallback otherwise |
| Safety policy engine | **Functional** | Deny-by-default path validation with reparse-point and protected-root rejection (tested) |
| Cleanup workspace | **Functional** | One page combines a cancellable read-only scan of approved temp and cache roots (including NVIDIA, AMD, and Intel driver shader caches) with category selection, validated preview, dry run, and permanent handle-checked removal; bytes, file counts, explanations, skip reasons, and the selected total stay in place |
| Last scan & cleanup summaries | **Functional** | `data\last_scan.json` restores the last scan on the Cleanup page; `data\last_cleanup.json` stores cleanup totals, per-category results, reason counts, and bounded skip samples |
| Browser cleaner | **Functional (cache only)** | Chrome, Edge, and Firefox profile detection, read-only cache measurement, preview, and handle-checked removal; running browsers are blocked |
| Application manager | **Functional** | Real discovery from per-user and machine uninstall keys (64- and 32-bit), Microsoft Store packages, and untracked portable folders; search, filters, sorting, list/grid views, real icons, details, official uninstall with confirmation, and review-only leftover scans; never deletes an install folder as a substitute for uninstalling |
| Application cleaner | **Functional (cache only)** | Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop, Spotify, and Microsoft Teams cache detection, measurement, preview, and removal; running applications are blocked |
| Disk analyzer | **Functional (read-only)** | Measured folder sizes, largest files, folder drill-down, skipped-item counts, and volume overview; never modifies files and never follows junctions or symbolic links |
| Startup manager | **Functional (explicit changes)** | Per-user and machine Run keys plus both Startup folders; name, publisher, executable, scope, and status; reversible enable/disable through StartupApproved only |
| Operation journal | **Functional** | Every completed or cancelled scan, cleanup, startup change, and report-relevant dry run is appended locally with real file/byte counts |
| Local logging | **Functional** | Rotating file log with configurable level |
| Reports | **Functional** | Markdown and HTML audit reports generated locally from the real journal and last cleanup; existing reports are never overwritten |
| Accessibility | **Functional (baseline)** | Semantic roles/labels on primary controls, visible keyboard focus rings, Space/Return activation, radio-group language switch, hover/focus tooltips on controls and standalone hint icons, and page shortcuts |
| Interface | **English / Russian / Ukrainian** | Live switch in the command strip or Settings; all static and Rust-generated view text and tooltips translated from shared catalogs |

The dashboard shows `—` and `Never` where no measurement exists. It will never
display a made-up "GB cleaned" figure or a simulated progress bar. Scan progress
advances only in response to files the scanner actually read.

Non-essential explanatory prose is not permanently printed in the layout:
controls, tabs, chips, toggles, rows, sheet titles, badges, and standalone shield
hints show concise explanations in hover/focus tooltips instead. Tooltips open
on hover or keyboard focus, clamp to the viewport, work on disabled controls,
and dismiss on leave, blur, scroll, pointer down, text input, window blur, or
`Escape`. Confirmations, warnings, status messages, counts, empty-state bodies,
and backend-provided headlines/details remain visible in place.

## Cleanup categories

The built-in scanner measures these approved locations. Safe categories start
selected; crash dumps are marked sensitive and start off.

| Category | Safety | Approved scope |
| --- | --- | --- |
| User temporary files | Safe | `TEMP`, `TMP`, and `%LOCALAPPDATA%\Temp` |
| Windows temporary files | Safe | `%SystemRoot%\Temp` and `%SystemRoot%\SystemTemp` |
| Thumbnail & icon cache | Safe | Only `thumbcache_*.db` and `iconcache_*.db` in `%LOCALAPPDATA%\Microsoft\Windows\Explorer` |
| NVIDIA shader cache | Safe | Exact driver cache leaves: `DXCache`, `GLCache`, `ComputeCache`, `OptixCache`, `PerDriverVersion`, and legacy `NV_Cache` under `NVIDIA` / `NVIDIA Corporation` |
| AMD shader cache | Safe | Exact `Dx9Cache`, `DxCache`, `DxcCache`, `GLCache`, `OglpCache`, and `VkCache` folders under `%LOCALAPPDATA%\AMD` and `%USERPROFILE%\AppData\LocalLow\AMD` |
| Intel shader cache | Safe | Exact `ShaderCache` folders under `%LOCALAPPDATA%\Intel` and `%USERPROFILE%\AppData\LocalLow\Intel` |
| Application crash dumps | Sensitive | Only `.dmp` files in `%LOCALAPPDATA%\CrashDumps` |

GPU shader caches are rebuildable files generated by graphics drivers. Clearing
them never removes driver files, driver settings, game saves, or user profiles;
graphics drivers rebuild the cache on demand, so the first launches afterwards
may briefly recompile shaders. Every category uses the same read-only scan,
preview, explicit approval, and handle-checked removal flow as the rest of
ClearWin.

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

The interface is available in English, Russian, and Ukrainian. Choose the
language with the compact EN/RU/UK switch in the top strip, or in
**Settings → Language**; the change applies immediately and is saved to
`clearwin.toml`. All pages, buttons, hints, live status messages, and
confirmation text are translated. The catalogs are
`crates/clearwin-i18n/translations/ru.txt` and `uk.txt`, shared by the Rust
adapter and the React frontend. Operating-system and application names
(browsers, applications, volumes, paths) are shown as Windows reports them.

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

- The webview has **no filesystem, shell, dialog, process, opener, or HTTP
  capabilities**. All privileged actions go through narrow Rust commands. The
  only window/event permissions granted are event listen/unlisten and window
  focus query; a restrictive CSP and `withGlobalTauri: false` are configured.
- The only paths eligible for deletion are roots the user has approved (by
  default the user temp directory, the local temp directory, the Windows temp
  directories, the Explorer thumbnail/icon cache, exact NVIDIA/AMD/Intel
  shader-cache leaves, and the per-user crash dump folder). Vendor folders,
  driver install directories, profiles, game saves, and other user data are
  never part of an approved root.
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
  for Discord, Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram
  Desktop, Spotify, and Microsoft Teams are approved, one category per
  application. Messages, accounts, settings, local databases, saves, installed
  games, workshop content, extensions, workspace storage, and session files are
  never part of a detected root. If an application is running, its cache cannot
  be selected, previewed, or cleaned.

The full policy lives in [`crates/clearwin-core/src/safety.rs`](crates/clearwin-core/src/safety.rs).
See [SECURITY.md](SECURITY.md) for reporting and scope.

## Requirements

- Windows 10 (2004+) or Windows 11, x64
- WebView2 Runtime (Evergreen) — preinstalled on Windows 11 and most updated
  Windows 10 systems. ClearWin does not bundle a WebView2 runtime; on a machine
  without it, install the Microsoft Evergreen WebView2 Runtime first. Release
  testing was performed on Windows 11 only (see Testing).
- [Rust](https://rustup.rs) 1.95 or newer with the MSVC toolchain
- Visual Studio 2022 Build Tools with the Windows 10/11 SDK
- [Node.js](https://nodejs.org) 20+ and npm (for building the frontend)
- No administrator rights are required to build or run

`src-tauri/Cargo.toml` enables Tauri's `custom-protocol` feature by default so
every production build embeds `frontend/dist` and runs offline; build the
frontend first, as shown below. Debug development against the Vite dev server
uses `--no-default-features` (see the note after the build steps).

## Build and run

```powershell
# 1. Build the React frontend (embedded into the release executable)
cd frontend
npm install
npm run build
cd ..

# 2. Build the optimized single executable
cargo build --release -p clearwin
# -> target\release\clearwin.exe

# 3. Run it
.\target\release\clearwin.exe
```

The release build embeds `frontend/dist`, so re-run `npm run build` after
changing frontend sources before rebuilding. The release profile enables LTO,
strips symbols, and optimizes for size; the resulting EXE is self-contained
apart from the system WebView2 runtime and Windows itself. The default
`custom-protocol` Cargo feature (see `src-tauri/Cargo.toml`) turns on Tauri's
production asset protocol, so a plain `cargo build --release` embeds the
frontend; a debug build without `frontend/dist` fails at compile time instead
of silently pointing at a dev server.

Debug builds use the configured `devUrl` (`http://localhost:1420`) only when
the default feature is turned off: run
`cargo run -p clearwin --no-default-features` (as `npm run tauri:dev` does)
while serving the frontend with `npm run dev` or
`npm run preview -- --port 1420 --strictPort` from `frontend/`. Plain
`cargo run -p clearwin` embeds `frontend/dist` just like the release build.
`npm run tauri:build` invokes the Tauri CLI with the same config and features;
the portable executable is still `target\release\clearwin.exe`. The tested
release path for this project is the plain `cargo build --release -p clearwin`
command above, which produces only the unsigned portable EXE (no installer).

### Tests and checks

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
node scripts/check-i18n.mjs
cmd /c "cd frontend && npm run build"
```

Current automated coverage:
- `clearwin-core`: **89 unit tests** covering path resolution, settings
  round-trips and corruption recovery, formatting, history ordering, logging
  initialization, real system capture, browser and application detection and
  cache-root construction, application discovery, de-duplication, filtering,
  sorting, search, portable detection, uninstall command parsing, and
  review-only leftover scanning, disk-analyzer measurements and limits, startup
  entry parsing and StartupApproved encoding, report rendering and storage,
  GPU shader-cache root discovery for NVIDIA, AMD, and Intel, and the safety
  policy (including exact vendor-cache approvals, parent-folder rejection, and
  junction/reparse rejection). Scanner tests use temporary-directory fixtures
  to verify real byte/file measurements, name filters, root validation,
  cancellation, partial-result retention, vendor category configuration, and
  last-scan persistence. Cleanup tests build real temporary-directory previews
  and verify handle-checked deletion, dry runs, filter enforcement, read-only
  and locked-file skips, replacement-after-preview rejection, cancellation,
  progress counters, and report persistence.
- `clearwin-i18n`: **27 tests** for exact strings, templates, specific-template
  precedence, captured counts, captured reasons, plural correction, Russian and
  Ukrainian catalogs, GPU shader-cache category translations, and path
  preservation.
- `clearwin` Tauri adapter (`src-tauri`, library `clearwin_app`): **30 tests**
  for DTO mapping, scan-duration formatting, interrupted/missing categories,
  cleanup summaries, skip reasons and sample captions, browser/application
  rows and selection text, running notes, catalog filtering/search/detail views,
  leftover confidence labels, uninstall confirmation translation, disk analyzer
  rows and shortcut keys, startup rows/headlines, report rows and formats,
  dry-run journal and removal metrics, settings/state view mapping, and the
  cleanup scan-completion regression (finished scan clears scanning flags).
- `node scripts/check-i18n.mjs`: confirms every static `t("...")` key in
  `frontend/src` exists in the shared catalogs, catalogs keep matching keys and
  placeholder counts, and no duplicate entries exist (1,178 entries per catalog,
  297 frontend keys, 0 missing).
- `frontend`: strict TypeScript compile (`tsc`) and Vite production build.

QA notes:
- Functional and visual QA was performed on Windows 11 Pro (build 26300) with
  real system data, real installed applications, a real generated HTML report,
  and live EN/RU and light/dark switching across all 8 pages at 1180x640,
  1200x720, and 1600x900. No destructive cleanup/uninstall was confirmed during
  QA; the Startup confirmation was exercised and cancelled without modifying
  any entry. The tooltip pass was verified in the release build on all 8 pages
  in dark/light and EN/RU: hover and keyboard-focus tooltips, disabled-control
  explanations, viewport clamping, and Escape/scroll dismissal, with the Startup
  confirmation again cancelled and no entry changed.
- The 2026-12-18 tooltip-pass release executable (`target\release\clearwin.exe`,
  9,397,248 bytes, SHA-256
  `83E8335437434D589C18CF6282D1EFA9283F8BC74F3FA813E3AAED439C74E9CC`)
  was run from an isolated copy with the
  Vite preview server and debug build stopped. It loaded its embedded frontend
  offline, showed the native window after bootstrap, created `clearwin.toml` and
  `data\` beside the EXE, restored settings and the last scan across a restart,
  navigated all 8 pages, searched the 64-application catalog, opened an
  application detail panel, cancelled a Startup confirmation without changing
  anything, and generated a real HTML report. See `MIGRATION_PLAN.md` §7 "Final
  release QA record" and "Follow-up: hover/focus tooltip pass".
- Current release build (2026-12-23, GPU shader-cache cleanup):
  `cargo build --release -p clearwin` produced `target\release\clearwin.exe`,
  9,116,160 bytes, SHA-256
  `9B20DFE3CDEFCC0ACC9137651BF5E1721B032D062A0552745C1A4B29DBD51D5E`.
  Automated checks passed (fmt, clippy, 146 workspace tests, i18n catalog check,
  frontend build). Interactive QA of the new shader-cache categories on a
  machine with installed NVIDIA, AMD, or Intel driver caches was not performed;
  the QA machine had none of those cache folders.
- **Not tested:** Windows 10, a clean machine without WebView2, and clean-machine
  installer/portability scenarios. These are recorded as untested rather than
  assumed.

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
language = "en"             # "en", "ru", or "uk"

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
    src/gpu_cache.rs           Exact NVIDIA/AMD/Intel shader-cache roots shared by scanner and policy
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
  clearwin-i18n/               Shared EN->RU/UK catalogs and translator
    src/lib.rs                 Exact/template lookup, reverse matching, plurals
    translations/ru.txt        English ||| Russian interface catalog
    translations/uk.txt        English ||| Ukrainian interface catalog
src-tauri/                     Tauri 2 adapter, package/binary `clearwin`
  Cargo.toml                   Package `clearwin`, library `clearwin_app`
  tauri.conf.json              Window, CSP, bundle, frontendDist/devUrl config
  build.rs                     Tauri build script (config, capabilities, icons)
  capabilities/default.json    Minimal event/window-focus permissions only
  src/main.rs                  Windows-subsystem entry point
  src/lib.rs                   Tauri setup, startup sequence, command registry
  src/state.rs                 Authoritative `AppState` and view caches
  src/dto.rs                   Typed camelCase DTOs / serializable views
  src/commands.rs              Shell/settings/window/open/report commands
  src/cleanup.rs               Cleanup scan/preview/confirm/execute worker commands
  src/browsers.rs              Browser detection/measure/cleanup commands
  src/apps.rs                  App cache cleaner + catalog/uninstall/leftovers
  src/analyzer.rs              Disk analyzer commands and worker
  src/startup.rs               Startup detection/toggle/confirm/in-flight lock
  src/reports.rs               Report generation/list/open commands
frontend/                      React 19 + strict TypeScript + Vite
  src/App.tsx                  Shell, navigation, listeners, shortcuts, routing
  src/pages/                   Dashboard, Cleanup, Browsers, Applications,
                               Analyzer, Startup, Reports, Settings
  src/components/              Shared controls and inline confirmation panels
  src/lib/ipc.ts               Typed invoke/event wrappers
  src/lib/types.ts             DTO types mirroring Rust DTOs
  src/i18n.tsx                 Catalog lookup context for static UI keys
  src/styles/                  Instrument Ledger tokens, themes, page CSS
scripts/check-i18n.mjs         Verifies static frontend keys against both catalogs
docs/ARCHITECTURE.md           Deeper design notes
MIGRATION_PLAN.md              Slint -> Tauri migration plan and completion record
FEATURE_INVENTORY.md           Verified feature checklist
BACKEND_INTEGRATION.md         Core-to-Tauri adapter contract and decisions
DESIGN_DIRECTIONS.md           Design exploration and selected Instrument Ledger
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
8. **Stage 8 — Localization (done):** English, Russian, and Ukrainian interfaces
   with a live language switch in Settings, a shared runtime translation layer,
   translated static and live status text, and English-only audit records.
9. **Stage 9 — Tauri UI migration (done):** replaced the Slint interface with
   Tauri 2 + React + TypeScript, preserved the Rust engine and safety behavior,
   moved localization to `clearwin-i18n`, verified all eight pages, and removed
   Slint from the workspace and `Cargo.lock`.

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
