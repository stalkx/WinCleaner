# Changelog

All notable changes to ClearWin are documented here. The project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased] — Tauri 2 interface

### Added

- NVIDIA, AMD, and Intel driver shader-cache cleanup categories. Each safe
  system category scans only exact rebuildable cache leaves (including legacy
  NVIDIA `NV_Cache`/`PerDriverVersion` and AMD `Dx9Cache`/`OglpCache`
  locations), uses the existing preview and handle-checked removal flow, and is
  backed by matching exact approved roots in `SafetyPolicy::windows_default`;
  Russian and Ukrainian catalog entries were added for the new category text.
- Ukrainian interface language alongside English and Russian: complete
  `crates/clearwin-i18n/translations/uk.txt` catalog with key/placeholder
  parity against `ru.txt`, Ukrainian plural/genitive/locative handling and
  `" та "` list conjunctions in `clearwin-i18n`, `Language::Ukrainian` in
  `[appearance] language = "uk"`, a third language option in the top strip
  and Settings, and locale-keyed Bootstrap dictionaries (`ru`, `uk`).
- `node scripts/check-i18n.mjs` now verifies both catalogs, duplicate keys,
  key parity, and placeholder-count parity.
- Fixed literal question marks in Russian catalog entries (system/browser
  cleanup labels and hints).
- Global hover/focus tooltip layer (`TooltipLayer`). Non-essential explanatory
  text — page intros, subtitles, asides, and control notes — was removed from
  the persistent layout and moved into translated tooltips on controls,
  checkboxes, chips, rows, badges, sheet titles, and standalone shield hints.
  Tooltips open on hover (260ms) and keyboard focus, clamp to the viewport, work
  on disabled controls, and dismiss on leave, blur, scroll, pointer down, input,
  window blur, or `Escape`.
- Russian catalog entries for the tooltip strings (`# --- Tooltip explanations
  ---` in `crates/clearwin-i18n/translations/ru.txt`); the static key checker
  now covers 407 used keys with 0 missing.

### Changed

- Replaced the Slint desktop interface with **Tauri 2 + React 19 + strict
  TypeScript + Vite** while keeping `clearwin-core` unchanged as the sole owner
  of scanning, preview/removal safety, discovery, analysis, startup changes,
  reports, settings, logging, and formatting.
- New **Instrument Ledger** visual direction: graphite/paper surfaces, a single
  steel-blue ink accent, ruled sheets instead of cards, 48px command strip,
  28px status rail, 248px side columns, `Segoe UI Variable` with `Cascadia
  Mono`, 2px radii, and no shadows or gradients. Dark and light themes are
  deliberately designed; all eight pages, states, and confirmations are
  preserved in English and Russian.
- Native Windows title bar and frame stay in place; the saved theme is applied
  through Tauri's window theme API. The window starts hidden and is shown after
  the frontend has read the initial state, with a 3-second safety fallback.
- Shared localization moved to the UI-agnostic `clearwin-i18n` crate
  (`crates/clearwin-i18n/translations/ru.txt` plus the matcher/plural logic);
  the Tauri adapter and frontend share that single catalog.
- Tauri package, library, and binary are now the production `clearwin`
  (`clearwin.exe`); `crates/clearwin` (Slint UI, bridge, build script, platform
  helper) and all Slint dependencies were removed from the workspace and
  `Cargo.lock`.
- `custom-protocol = ["tauri/custom-protocol"]` is a default feature in
  `src-tauri/Cargo.toml`, so "cargo build --release -p clearwin" embeds
  `frontend/dist` and runs offline without a dev server. `--no-default-features`
  (used by `tauri dev`) keeps the `devUrl` workflow.
- Minimal webview capabilities: only event listen/unlisten and window focus
  query; no filesystem, shell, dialog, process, opener, or HTTP plugin
  permissions exist. CSP is restricted and `withGlobalTauri` is off.
- Added `scripts/check-i18n.mjs` to verify static frontend translation keys
  against the shared catalog.

### Fixed

- Cleanup scans clear the running/scanning state before applying the finished
  report, so completed scans always show the correct result actions and
  category selectors. Covered by the adapter regression test
  `completed_scan_clears_running_flags_before_emitting_view`.
- Startup confirmation scrolls the page to the top so the pending action is
  visible next to the status hero.
- Applications list grid columns and long Settings paths fit the minimum window
  width; paths elide on one line with a full-path tooltip.

### Notes

- Release verification was performed on Windows 11 Pro only. Windows 10 and
  clean-machine/WebView2 installation scenarios remain untested; the app
  depends on the system Evergreen WebView2 Runtime, which is preinstalled on
  Windows 11.
- No installer or code-signed package is produced; the deliverable remains a
  portable unsigned `target\release\clearwin.exe`.

## [Unreleased] — Interface refinement

### Added

- A shared 4px spacing scale, control heights, and type scale in `ui/theme.slint`
  alongside the existing graphite/slate palette. Panels now use a 10px radius
  and controls a 6px radius; all borders remain exactly one pixel.
- `TextField`, a single-line input primitive with a translated placeholder, a
  quiet hover border, and an accent focus border, used by Applications search.
- A pressed state for primary, danger, secondary, icon, nav, chip, toggle, and
  row controls, complementing the existing hover and keyboard-focus feedback.

### Changed

- Audited and normalized every page against the token scale: off-grid
  paddings/spacings, oversized radii, fractional type sizes, and the duplicated
  Applications search field were replaced with shared tokens and primitives.
- List rows inside cards now sit flat on the card surface. Hover, pressed, and
  selected states use tint instead of individual raised backgrounds and borders,
  so lists no longer read as cards nested inside cards. Selectable grid tiles,
  theme previews, and the details pane keep their distinct surfaces.
- Settings theme previews now use named preview tokens instead of literal
  colors. No public Slint property or callback used by the Rust bridge changed.

## [Unreleased] — Applications module

### Added

- Real application discovery from per-user and machine uninstall keys in both
  registry views, Microsoft Store/MSIX packages and manifests, and untracked
  programs in `%LOCALAPPDATA%\Programs`. Records are deduplicated by package
  identity or normalized install path, with portable entries upgraded when
  Windows also registers the same folder.
- A full Applications workspace: search across name, publisher, version, and
  path; Win32/Store/portable/large/cache filters; name/size/publisher/install
  date sorting; list and grid views; extracted executable icons; and a details
  panel with identity, install scope, architecture, detection sources, status,
  install location, uninstall mechanism, cache support, and management actions.
- Official uninstall through `msiexec /x`, `Remove-AppxPackage`, or the
  registered uninstall command, with the exact command shown before
  confirmation, shell-free launch, bounded wait, post-uninstall discovery
  verification, and explicit failure/timeout reporting.
- Review-only leftover scanning of AppData (Local and Roaming), ProgramData, and
  the recorded install folder, with Verified/Review confidence labels,
  measured sizes, cancellation, and no automatic removal.
- Spotify and Microsoft Teams cache profiles alongside the existing supported
  applications.
- Real GDI icon extraction (`apps::icon`) and discovery/catalog tests for
  deduplication, portable upgrade, filtering, sorting, search, status, size,
  uninstall parsing, leftovers, and cancellation.

### Changed

- The Applications page now combines the real application inventory and the
  cache-only cleaner in one workspace while keeping cache cleanup limited to
  documented rebuildable folders.
- Uninstall confirmation prose and leftover origin labels are translated
  independently of the command or path they accompany, so Russian text is not
  skipped when a value contains a filesystem path.

## [Unreleased] — Stage 8

### Added

- Full Russian localization alongside English, covering every page, shared
  control, button, hint, empty state, confirmation, and live status message.
- A **Language** card in Settings with English and Russian choices. The switch
  applies immediately across the whole window and is persisted as
  `[appearance] language` in `clearwin.toml`.
- Runtime translation layer (`src/i18n.rs` + `translations/ru.txt`): exact
  entries, `{}` templates reverse-matched against already-formatted strings, and
  translation of captured counts, skip reasons, and joined names.
- `Tr` Slint global (`ui/tr.slint`) with a boolean language flag and a pure
  translation callback, plus `Language` in `clearwin-core::config` with
  `locale()`, `as_str()`, and `parse()` helpers.
- 12 bridge tests for the translation layer: exact strings, templates, captured
  counts, captured reasons, conjunctions, path preservation, and punctuation
  normalization.

### Changed

- All `text:` and `accessible-label:` bindings are translated at display time,
  and shared components translate their own internal labels, so the language can
  change without rebuilding the UI.
- Operating-system and application names (browsers, applications, volumes,
  paths) are shown as Windows reports them and are not translated.
- Unified the former Smart Scan and Cleaner pages into one **Cleanup** workspace:
  scan, review, select, clean, and summarize in place, with the selected total
  and primary action kept in the same view.
- Simplified navigation to eight pages — Dashboard, Cleanup, Browsers,
  Applications, Disk Analyzer, Startup, Reports, and Settings. `Ctrl+1`–`Ctrl+8`
  map directly to them.
- Replaced the warm evergreen palette with neutral graphite layers and a
  desaturated slate-blue accent. Amber marks warnings, and red is reserved for
  destructive confirmation states.

### Known limitations

- The operation journal and generated reports remain in the language they were
  recorded in. They are audit records, not translatable interface text.
- Russian noun forms after counts use a single catalog form rather than full
  plural rules.

## [Unreleased] — Stage 7

### Added

- Local report engine (`clearwin-core::report`): Markdown and self-contained HTML
  rendering from the real operation journal and last cleanup report, with
  explicit coverage notices when only the newest records are included.
- `ReportStore` with timestamped exclusive-create writes inside
  `data\reports\`, newest-first listing, supported-format filtering, and symlink
  rejection. Existing reports are never overwritten.
- Functional Reports page: recorded-operation and scan counts, last-cleanup
  totals, saved-report count, Markdown/HTML format choice, background generation,
  saved-report list with format/size/time, Open, Open folder, Refresh, and honest
  empty states.
- HTML report escaping and inline-only styling. Reports contain no scripts,
  external resources, or remote URLs, and never include file contents.
- Keyboard shortcuts: `Ctrl+1`–`Ctrl+9` navigate to pages 0–8 and `F5` refreshes
  live system data.
- Baseline accessibility pass on shared controls: accessible roles, labels,
  enabled/checked state, default actions, visible focus rings, and Space/Return
  activation for buttons, navigation items, toggles, and choice chips. Settings
  toggles now have explicit accessible labels.
- `OperationRecord::dry_run` (serde-defaulted) so reports and the journal
  distinguish preview records from real removals without breaking older journals.
- 10 additional core tests for Markdown/HTML rendering, escaping, summary counts,
  coverage, last-cleanup output, exclusive creation, and listing; 4 additional
  bridge tests for report rows, format identifiers, cleanup journal dry-run
  flags, and the dry-run removal metric.

### Fixed

- The Reports page no longer presents a dry run's validated bytes as space
  removed. The "Removed by last cleanup" metric shows `0 B` for a dry run, while
  generated reports already labelled the mode and "Would remove" values
  correctly.
- Cleanup pages and Smart Scan no longer claim application caches are
  unimplemented; they point to the Applications page.

### Changed

- `ReportSummary` and `coverage_text` are public so the bridge can show the same
  counts and coverage notice that the report uses.
- Cleanup journaling now sets the real `dry_run` flag on the operation record for
  the Cleaner, Browsers, and Applications through one shared helper, so previews
  are never counted as removals in reports.
- The application is now a nine-page layout: Reports is page 7 and Settings is
  page 8. The sidebar adds Reports under Tools.
- Settings page indices, navigation, and shared component focus behaviour were
  updated for the new page and keyboard pass.

### Security

- Report writes use exclusive-create and are confined to the reports directory.
- Opening a report re-canonicalizes the reports folder and the requested path,
  requires the file to be a regular file inside that folder with the ClearWin
  report prefix, and then delegates to the Windows file association.
- HTML report content is escaped; there is no script, external stylesheet, font,
  or remote URL, so a report cannot make a network request.
- No new deletion, registry, elevation, background, or network code was added.

### Known limitations

- Installers (MSI/EXE) and a signed release are **not** implemented. The build is
  a portable unsigned executable, and Windows SmartScreen may warn about an
  unknown publisher.
- Accessibility is a baseline pass, not a certified audit. High-contrast system
  themes, full screen-reader coverage, and localization are not implemented.
- Reports are audit records only. They cannot restore removed files, and there is
  no scheduled or automatic export.
- Opening a Markdown report relies on a Windows file association. If none exists,
  Windows shows its standard "open with" picker.

## [Unreleased] — Stage 6

### Added

- Read-only disk analyzer (`clearwin-core::disk`): measured folder sizes,
  loose-file totals, largest-file discovery with a bounded heap, folder and file
  display limits, cooperative cancellation, live counters, and a skipped-item
  count. It rejects reparse-point roots and never descends into junctions or
  symbolic links.
- Functional Disk Analyzer page: common-folder and volume starting points,
  folder drill-down and "up one folder", volume overview with real capacity,
  largest-folder and largest-file lists, share bars, modified timestamps, and an
  honest explanation of what is not measured.
- Startup manager (`clearwin-core::startup`): read-only enumeration of the
  per-user and machine `Run` keys, their 32-bit variants, and both Startup
  folders, with name, publisher, description, command, executable, scope,
  location, existence, and enabled/disabled status.
- Reversible startup enable/disable. The manager writes a 12-byte
  `StartupApproved` value under the matching `Run`, `Run32`, or `StartupFolder`
  approval key, reads it back to confirm, and never removes or rewrites the
  startup entry. Machine-wide failures report the permission requirement.
- Best-effort shortcut target resolution through `IShellLinkW` and publisher
  lookup through the executable's version resource, with honest "unavailable"
  text when either is missing.
- Functional Startup page with explicit confirmation, cancellation of the
  pending change, refresh, scope badges, warnings, and an explanation of what is
  out of scope.
- Startup change journal entries using `OperationKind::StartupChange`.
- 14 additional core tests and 3 additional bridge tests for disk measurements,
  limits, cancellation, startup parsing, approval encoding, analyzer rows,
  shortcut keys, startup rows, and headlines.

### Security

- The disk analyzer is read-only by construction and has no deletion, move, or
  rename code path. Reparse-point roots are rejected and reparse points are
  never followed.
- The startup manager's only registry write is the documented StartupApproved
  status used by Task Manager. Only fixed approval keys are created, and no
  startup value or shortcut is ever deleted.
- Every startup change requires an explicit confirmation and is recorded in the
  local operation journal, including failures.

### Known limitations

- The startup manager lists only Run keys and Startup folders. Scheduled tasks,
  services, drivers, and logon scripts are out of scope.
- Shortcut targets and publisher metadata are shown only when Windows and the
  executable provide them; unresolved values are not guessed.
- There is no restore/rollback journal; cleanup reports are audit records only.
- Only English is supported.

## [Unreleased] — Stage 5

### Added

- Read-only application detection for Discord (stable, PTB, and Canary), Slack,
  Visual Studio Code, Steam, Epic Games Launcher, and Telegram Desktop
  (`clearwin-core::apps`). Missing applications are reported honestly and are
  never guessed.
- Cache-only cleanup categories built from known rebuildable folders:
  Chromium-style `Cache`, `Code Cache`, and `GPUCache` for Discord and Slack,
  plus `CachedData` for Visual Studio Code; Steam `appcache\httpcache`,
  `appcache\librarycache`, and `steamapps\shadercache`; Epic Games Launcher
  `Saved\webcache*`; and Telegram `tdata\user_data\cache`.
- Running-application detection. An application's cache is unselectable while
  its process is running, and preview or execution that would touch it is
  refused.
- Functional Applications page: per-application status rows, selection with
  measured sizes, read-only cache measurement, preview, dry run, confirmation,
  cancellation, and a result view.
- Application cleanup and measurement journal entries, with cancelled and dry-run
  states recorded accurately, and application cleanup reports written to
  `data\last_cleanup.json`.
- Application measurement and preview invalidation after selection changes and
  after a real cleanup that removed files.
- 7 additional core tests and 6 additional bridge tests for application
  detection, policy extension, rows, measured totals, running-application notes,
  and selection text.

### Security

- Application cleanup is cache-only by construction. Messages, accounts,
  settings, local databases, saved downloads, installed games, workshop content,
  cloud saves, extensions, workspace storage, and session files are never
  included in a detected root.
- Application cache roots are added through a scoped policy extension; all
  existing reparse-point, protected-root, and containment checks still apply.
- Preview and execution reuse the handle-based revalidation from Stage 3; no
  application path is deleted based on a path check alone.

### Known limitations

- Application support covers the six named applications only. Other applications
  are not guessed.
- Steam libraries outside the standard `Program Files` / `Program Files (x86)`
  location are not detected.
- At the time of Stage 5, Disk Analyzer and Startup were explicit placeholders;
  both are implemented in Stage 6.
- There is no restore/rollback journal; cleanup reports are audit records only.
- Only English is supported.

## [Unreleased] — Stage 4

### Added

- Read-only browser detection for Chrome, Edge, and Firefox
  (`clearwin-core::browsers`). It discovers per-user profiles, reads display names
  from `Local State` and `profiles.ini`, and reports missing browsers honestly.
- Cache-only cleanup categories for Chromium `Cache`, `Code Cache`, and
  `GPUCache`, and Firefox `cache2` and `startupCache`, one category per selected
  profile.
- Running-browser detection. Profiles whose browser is running are unselectable,
  and preview or execution that would touch them is refused.
- Functional Browsers page: per-browser status rows, profile selection with
  measured sizes, read-only cache measurement, preview, dry run, confirmation,
  cancellation, and a result view.
- `SafetyPolicy::with_extra_approved`, which approves exactly the detected cache
  roots for one operation without broadening the global policy.
- Browser cleanup and measurement journal entries, with cancelled and dry-run
  states recorded accurately, and browser cleanup reports written to
  `data\last_cleanup.json`.
- Browser measurement and preview invalidation after selection changes and after
  a real cleanup that removed files.
- 9 additional core tests and 5 additional bridge tests for browser detection,
  policy extension, rows, running-browser notes, selection text, and cache-only
  category construction.

### Security

- Browser cleanup is cache-only by construction: cookies, history, passwords,
  bookmarks, local storage, IndexedDB, sessions, extensions, and sign-in data are
  never included in a detected root.
- Browser cache roots are added through a scoped policy extension; all existing
  reparse-point, protected-root, and containment checks still apply.
- Preview and execution reuse the handle-based revalidation from Stage 3; no
  browser path is deleted based on a path check alone.

### Known limitations

- Browser support covers Chrome, Edge, and Firefox only. Other browsers are not
  guessed.
- Disk Analyzer and Startup remain explicit placeholders.
- There is no restore/rollback journal; cleanup reports are audit records only.
- Only English is supported.

## [Unreleased] — Stage 3

### Added

- Two-phase cleanup engine (`clearwin-core::cleaner`). `plan` builds an
  in-memory preview by opening each candidate with delete access without
  removing it; `execute` revalidates and removes approved candidates.
- Handle-based revalidation before every deletion: file identity, size, and final
  handle path must match the preview, and the path must still be inside the
  approved category root. Removal uses
  `SetFileInformationByHandle(FileDispositionInfo)`.
- Functional Cleaner page: category selection, validated preview with real sample
  paths, per-category totals, skipped-item reasons, dry run, an explicit
  destructive confirmation card, cancellation, and a final result view.
- Dry-run mode that performs the full revalidation and deletes nothing.
- Per-reason skip counts and bounded skip samples for locked, read-only, moved,
  changed, missing, and inaccessible files.
- Cleanup reports persisted to `data\last_cleanup.json` with totals,
  per-category results, reason counts, and skip samples; no full file list.
- Cleanup journal entries, including cancellation and dry-run labels.
- Real-time cleanup progress, processed/planned counters, and current-path
  display.
- 12 cleaner tests using real temporary-directory fixtures, including permanent
  deletion, dry-run preservation, filter enforcement, read-only and locked-file
  skips, replacement-after-preview rejection, cancellation, and report
  persistence.
- 4 additional bridge tests for cleanup summaries, skip reasons, and preview
  captions (7 bridge tests total).

### Changed

- `OperationRecord` now records a `cancelled` flag, so cancelled scans and
  cleanups are labelled accurately in activity.
- Settings text now explains that a preview is always required and that the
  confirmation toggle adds a final approval card.
- Smart Scan and dashboard notes now describe the available cleanup flow instead
  of saying deletion is unimplemented.
- After a real cleanup that removed files, the stale `last_scan.json` is cleared
  and dashboard/scan measurements reset to `—` until a new scan runs.

### Security

- Cleanup roots are revalidated by the existing deny-by-default policy; no link,
  junction, or reparse point is followed.
- Every deletion is authorized by an open handle, not by a path check alone.
- Plans are capped at 200,000 files and are never persisted.
- The Recycle Bin is not used; approved removal is permanent and explicit.

### Known limitations

- Browsers, Applications, Disk Analyzer, and Startup remain explicit
  placeholders.
- Only four cleanup categories are implemented; browser caches, installer
  leftovers, and application caches are not touched.
- There is no restore/rollback journal; cleanup reports are audit records only.
- Only English is supported.

## [Unreleased] — Stage 2

### Added

- Read-only Smart Scan engine (`clearwin-core::scanner`) that measures user
  temp, Windows temp, Explorer thumbnail/icon cache, and crash-dump files.
- Every category root is canonicalized and re-checked against the safety policy
  before traversal; reparse points are excluded entry by entry.
- Live, cancellable scan with real byte/file counters, per-category progress,
  current-path display, and a final measured report.
- Smart Scan page: category breakdown with descriptions, plain-language notes
  on what is excluded, `SAFE`/`SENSITIVE` badges, skipped-item counts, and
  `Not on this PC` for missing roots.
- Last scan persisted to `data\last_scan.json` and restored on the dashboard and
  Smart Scan page after restart.
- Scan journal entries with real file/byte counts; cancelled scans are recorded
  as unsuccessful while retaining partial measurements.
- Dashboard "Recoverable", "Files found", and "Last scan" now reflect a real
  completed scan instead of placeholders.
- Scanner fixtures covering measurement, filters, cancellation, root rejection,
  de-duplication, progress snapshots, and persistence.
- Three bridge tests covering duration formatting and the presentation of
  interrupted or missing scan categories.

### Changed

- `ScanProgress` now carries a snapshot of completed category results; the UI
  fills in rows as categories finish.
- `SafetyPolicy` approves the Explorer cache and per-user CrashDumps folders for
  read-only scanning; category name filters keep them narrow.
- `format` adds thousands grouping and local date-time formatting.
- The bridge state is `Arc<Mutex<_>>` so the worker thread can persist results
  and update scan state without touching the UI thread.

### Security

- The scanner performs no writes to scanned locations and follows no links,
  junctions, or reparse points.
- Unreadable entries are counted and excluded; they are never assumed
  reclaimable.
- No deletion code was added. The application still cannot remove a file.

### Known limitations

- Cleaner, Browsers, Applications, Disk Analyzer, and Startup remain explicit
  placeholders.
- Only English is supported.
- Dashboard values refresh on demand (and once at startup); there is no live
  polling.

## [0.1.0] — 2026-11-20

### Added

- Rust workspace with a UI-independent `clearwin-core` crate and a Slint
  desktop application.
- Eight-page application shell with a dark/light design system, vector icons,
  sidebar navigation, and a clear in-development state for unfinished modules.
- Real dashboard data: hostname, OS name and version, CPU, physical/logical
  cores, memory usage, uptime, per-volume capacity and filesystem, plus a
  fixed-volume summary. No simulated values.
- Persisted settings: theme, confirm-before-delete, dry-run default, and log
  level. Atomic TOML save beside the executable (or per-user fallback).
- Portable-first path resolution with a writability probe and `%APPDATA%` /
  `%LOCALAPPDATA%` fallback.
- Deny-by-default safety policy with critical/protected roots, approved cleanup
  roots, traversal rejection, and reparse-point rejection.
- Append-only JSONL operation journal and rotating local file logging.
- Native window frame theming (Windows immersive dark mode attribute).
- 29 core unit tests covering safety, configuration, paths, history, logging,
  formatting, and system capture.

### Security

- No network access, telemetry, accounts, auto-updater, or background service.
- No registry access.
- The application contains no file-deletion code in this release. Since no
  scanning or cleanup exists yet, the safety policy is exercised only by tests.

### Known limitations

- Smart Scan, Cleaner, Browsers, Applications, Disk Analyzer, and Startup are
  placeholders. Their pages state this explicitly and perform no operation.
- Only English is supported.
- Dashboard values refresh on demand (and once at startup); there is no live
  polling.
