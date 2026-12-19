# ClearWin — Backend Integration Design (Tauri 2 Adapter)

Status: **Complete — implemented in `src-tauri/` (final package `clearwin`)
and `frontend/`; Slint removed in Phase 6.**

Sections 1–6 are the Phase 1 design contract, kept as the migration record.
Deviations from the proposed contract decided and verified during
implementation:

- Final crate/package naming: Tauri package and binary are `clearwin`
  (`clearwin.exe`), Rust library `clearwin_app`; `src-tauri/` remains the
  standard Tauri project directory at the workspace root.
- Shared i18n lives in `crates/clearwin-i18n` and owns `ru.txt` plus the
  translator/templates/plural correction. The Tauri adapter translates view
  strings server-side (`guard.tr`, `localized_*`) and the frontend translates
  static keys with the same catalog (`t(key)`).
- Catalog presentation state (`catalogSearch`, `catalogFilter`, `catalogSort`,
  `catalogView`) is kept in React and mirrored to Rust via
  `catalog_search_changed`, `catalog_filter_changed`, `catalog_sort_changed`.
  The selected application detail intentionally persists when filtered out,
  matching the Slint bridge. All catalog rows/count formatting, filtering,
  sorting, and search matching stay in Rust (`filter_sort`).
- `spawn_explorer_folder` is `pub(crate)` and shared by Settings, Reports, and
  Analyzer folder/reveal commands; report opening uses the validated
  `report_open_folder`/`report_open` path checks from the bridge.
- Domain events: `cleanup-updated`, `browsers-updated`, `apps-updated`,
  `analyzer-updated`, `startup-updated`, `reports-updated`,
  `dashboard-updated`, `status-updated`, `settings-updated`.
  `emit_all_domain_views` re-emits localized views on theme/language/settings
  changes. Adapter listeners await registration before `start_background_tasks`.
- No operation-token layer was needed beyond the bridge's mutex-guarded busy
  flags, per-operation cancellation atomics, and the finish-path resets; all
  worker completion/error/cancel paths reset their busy/confirming flags
  (audited in Phase 5).
- Window theme uses Tauri's native `set_theme` API instead of a title lookup;
  window starts hidden, frontend calls `show_main_window` after bootstrap, with
  a 3 s fallback. Native decorations are kept (`decorations: true`).
- Minimal capabilities: only `core:event:allow-listen`,
  `core:event:allow-unlisten`, and `core:window:allow-is-focused`. No
  filesystem, shell, dialog, process, opener, or HTTP plugin is present.
- Adapter tests: 36 tests in `src-tauri` cover state transitions, formatters,
  DTO mapping, i18n-backed views, and command/state-safety helpers (they cover
  the same formatting/state/translation parity checks as the former 25 Slint
  bridge tests, plus adapter-specific tests). The shared `clearwin-i18n` crate
  has 17 tests (moved from the old Slint `i18n.rs`). Total workspace tests at
  completion: 169 (116 core + 17 i18n + 36 adapter).

See `MIGRATION_PLAN.md` for phases and risks, and `FEATURE_INVENTORY.md` for the
screen-by-screen checklist.

---

## 1. Boundary principles

1. **Commands call core, never reimplement it.** Scanning, previewing, removal,
   detection, discovery, analysis, startup changes, reporting, journaling,
   settings, path resolution, and logging stay in `clearwin-core`.
2. **No business logic in TypeScript.** Size/date/count formatting
   (`clearwin_core::format`), search/filter/sort (`apps::filter_sort`),
   skip-reason labels, plural text, and path display are produced in Rust.
   The frontend lays out typed view models.
3. **Authoritative state lives in Rust.** Selections, in-memory cleanup plans,
   confirmation flags, busy flags, report format, settings, catalog query, and
   analysis root live in a Tauri-managed `AppState` behind a `Mutex` (as in the
   Slint bridge). The webview cannot forge a plan or mark a confirmation as
   approved; Rust gates every destructive command on its own state.
4. **All privileged OS interaction stays in Rust.** No `fs`, `shell`, `dialog`,
   `process`, `opener`, or `http` capabilities are exposed to the webview.
   Report opening, folder opening, and uninstall spawning are narrow Rust
   commands with backend validation.
5. **Existing safety semantics are preserved:** deny-by-default `SafetyPolicy`,
   per-operation `with_extra_approved`, reparse rejection, plan handle
   revalidation, dry run, explicit confirmation, running browser/app refusal,
   selection invalidation, plan single-use, 200k cap/truncation disclosure,
   journaling, and startup StartupApproved-only writes.
6. **Minimal backend changes only.** The only anticipated touch to existing
   Slint-crate code is extracting the `i18n` matcher from `slint::SharedString`
   to a UI-agnostic module returning `String` (so the adapter can reuse the same
   `ru.txt` catalog without duplicating it); `crates/clearwin` behavior and
   tests remain unchanged. Frontend labels are supplied by Rust from the same
   catalog.

---

## 2. Runtime and startup sequence

Match `crates/clearwin/src/main.rs` and `bridge::build_ui`:

1. `AppPaths::resolve()` → portable vs per-user paths (creates data/log/report
   dirs).
2. `Settings::load_or_default(&paths.config_file)` → settings + optional
   corruption warning (backup `.toml.invalid` handled by core).
3. `logging::init(&paths.log_dir, settings.diagnostics.log_level)`; retain
   `LogGuard` in managed state (required for worker lifetime). Failure logs to
   stderr and does not abort.
4. Log startup (version, portable, config path, elapsed).
5. Build `AppState`: paths, settings, `SafetyPolicy::windows_default()`,
   categories `CleanupCategory::windows_defaults()`, default selections (all
   non-sensitive present categories selected, matching bridge
   `apply_cleanup_categories` default logic), restore last scan via
   `ScanStore::new(data_dir.join("last_scan.json")).load()`, load reports
   overview / dashboard activity, initial domain views (translated).
6. Setup Tauri window: title `ClearWin`, 1200×720 preferred, min 1180×640,
   native decorations, dark/light theme via Tauri window `set_theme` matching
   saved appearance (replaces `platform::apply_window_theme` title lookup).
   Show window immediately.
7. Start background warm-up on worker threads (never blocking first frame):
   `SystemSnapshot::capture` + activity/journal read + dashboard view (existing
   `spawn_refresh`), `browsers::detect_browsers`, `apps::detect_apps`,
   `apps::discovery::discover` + icon extraction/cache, `startup::detect`.
   Results update state and emit domain view events. Initial config warning is
   shown as an error status message.
8. Run Tauri event loop.

Tauri startup timing should be logged (`window ready` elapsed) as today.

---

## 3. State model

`AppState` mirrors the fields in `bridge.rs` (lines 44-103), split by domain so
locking is clear. Keep one `Mutex<AppState>` or per-domain mutexes with an
explicit lock order; the simplest parity-preserving choice is one
`Mutex<AppState>` held only for short state reads/writes, never across I/O.
Worker threads receive cloned owned inputs (`categories`, `policy`,
`Arc<AtomicBool>`, selected IDs) and return results to state via events; they
must not hold the lock during scans/plans/executions.

Fields to migrate (authoritative in Rust):

| Domain | State |
|---|---|
| Shell | `paths`, `settings`, `log_guard`, global status `{message, is_error}` |
| Cleanup | `categories`, `policy`, `cancel: Arc<AtomicBool>`, `scan_running`, `last_scan: Option<ScanReport>`, `cleanup_selected: HashSet<String>`, `cleanup_plan: Option<CleanupPlan>`, `cleanup_busy`, `cleanup_running`, `cleanup_cancel`, scan/cleanup view flags and progress fields |
| Browsers | `browser_installs`, `browser_selected`, `browser_selection_touched`, `browser_plan`, `browser_busy`, `browser_executing`, `browser_detecting`, `browser_measuring`, `browser_detected`, `browser_measured: Option<ScanReport>`, `browser_cancel` |
| App cleaner | `app_installs`, `app_selected`, `app_selection_touched`, `app_plan`, `app_busy`, `app_executing`, `app_detecting`, `app_measuring`, `app_measured`, `app_cancel` |
| Catalog | `app_catalog: Vec<Application>`, `app_icon_cache: HashMap<String, Option<RgbaIcon>>`, `app_catalog_ready`, `app_catalog_detecting`, `app_search`, `app_filter`, `app_sort`, `app_detail_id`, `app_leftovers`, `app_leftovers_busy`, `app_leftovers_cancel`, `app_uninstall_pending`, `app_uninstall_running` |
| Analyzer | `analyzer_root`, `analyzer_report`, `analyzer_running`, `analyzer_cancel` |
| Startup | `startup_entries`, `startup_warnings`, `startup_loading`, `startup_busy`, `startup_pending` |
| Reports | `report_format` (default Markdown each launch), `report_busy` |
| Dashboard | latest `SystemSnapshot`, activity records, `refreshing`, last scan summary (derived from `last_scan`) |

Adapter additions:

- `operation_id`/generation counter per domain (incremented when an operation
  starts or is invalidated). Each emitted event carries `operation_id`;
  frontend stores ignore events for superseded operations, and Rust ignores
  late worker results whose id no longer matches. This replaces Slint's
  implicit ordering through one UI event loop.
- `revision: u64` on every domain view DTO so out-of-order IPC delivery cannot
  regress the UI.
- View fields are derived on the Rust side from state using the same formatting
  functions currently in `bridge.rs` (see §5).

The frontend keeps only presentation state: `currentPage` (0–7), catalog view
mode (`list`/`grid`, local), search input composition, scroll positions, focus,
and transient UI (e.g. open tooltip). Navigation and F5 (`refresh_dashboard`)
are local/command actions; Ctrl+1..8 and F5 remain global shortcuts. The
confirmation card visibility is **not** frontend-only; it comes from Rust
`*_confirming` fields in the domain views, exactly like the Slint properties.

### 3.1 Overlap and gating rules (must match `bridge.rs`)

The adapter enforces the same mutual exclusion/validation matrix. Exact checks
must be ported from the callback handlers, not approximated. Summary:

| Action | Blocked when | Other checks / effects |
|---|---|---|
| `start_scan` | `scan_running` (silent no-op); `cleanup_busy` (error) | Sets `scan_running`, resets cancel, clears `cleanup_plan`, resets cleanup UI; scan runs against default categories + global policy |
| `cleanup_toggle(id)` | `cleanup_busy` (error) | Only known category ids; running category cannot be toggled? (category rows disabled while busy; bridge checks known id + `cleanup_busy`, selection toggled regardless of running — port exact), clears `cleanup_plan`, resets cleanup UI, status "Category selection changed..." |
| `cleanup_preview` | `cleanup_busy` (error if running, else no-op); `scan_running` (error) | Requires non-empty selection; sets `cleanup_busy`; clears plan; planning state |
| `cleanup_request_confirm` | `cleanup_busy || scan_running` (error) | Requires `cleanup_plan` with `total_files > 0`; if `dry_run_by_default || !confirm_before_delete` starts cleanup immediately, else sets confirming state |
| `cleanup_confirm` | — | Starts cleanup only from current plan/confirmation (port `start_cleanup` guards) |
| `cleanup_cancel_preview` | — | If planning: sets cancel flag and cancelling UI; else discards plan, resets idle |
| `cleanup_cancel_confirm` | — | Returns to plan UI, status "Deletion cancelled..." |
| `cleanup_cancel` | `!cleanup_running` no-op | Sets cancel flag + cancelling UI |
| `browser_refresh` | `browser_busy || browser_measuring || browser_detecting || cleanup_busy || scan_running` (error) | Resets browser UI, detects on worker |
| `browser_measure` | same busy set (error) | Requires non-empty `browser_categories(all)`; clears plan, measures all detected cache profiles (not only selected); writes scan journal + `last_scan` semantics as bridge |
| `browser_toggle(id)` | same busy set (error) | Rejects running browser profile with "Close {name} before selecting..."; unknown id no-op; clears plan; resets to idle + overview |
| `browser_preview` | `browser_busy` (error if executing); `browser_detecting || browser_measuring` (error); `scan_running || cleanup_busy` (error) | Requires selected categories; clears plan; builds plan |
| `browser_request_confirm` | `browser_busy || browser_detecting || browser_measuring` (error) | Requires plan with files; dry-run/confirm setting logic as cleanup |
| `browser_confirm` | — | Starts browser cleanup from plan |
| `app_refresh` / `app_measure` / `app_toggle` / `app_preview` / `app_confirm` / cancel variants | symmetric with browsers | Note `app_measure` measures all detected app caches; app toggle requires installed + cache roots and not running; preview requires selected categories |
| Catalog search/filter/sort | — | Updates state and re-renders catalog via `filter_sort`; selection preserved if still present (port `apply_catalog` behavior) |
| Catalog uninstall request/confirm/cancel | `app_uninstall_running`/pending as bridge | Confirmation shows exact command from `uninstall_launch`; confirm spawns shell-free with 180 s timeout + 400 ms poll, rediscovery, status/journal as bridge |
| Leftovers scan/cancel | `app_leftovers_busy` | Read-only `find_leftovers`; results review-only, open validated path |
| Analyzer start/open/up/refresh | `analyzer_running` rules | `analyzer_reveal` only validates/reveals paths present in report; analyzer report cancellation behavior from bridge |
| Analyzer cancel | `!analyzer_running` no-op | Sets cancel flag |
| Startup refresh | `startup_loading || startup_busy` as UI/bridge | Worker `startup::detect` |
| Startup toggle/confirm/cancel | `startup_loading || startup_busy || pending` as bridge | Confirmation sets pending; confirm runs `startup::set_enabled` on worker, journals attempt, refreshes entries, returns idle; cancel clears pending |
| Report generate | `report_busy` | Worker render+write with app version/portable/last cleanup/MAX_REPORT_RECORDS, updates reports view + global status |
| Report open | — | Canonicalize reports dir + requested file, must start with reports dir, filename prefix `clearwin-report-`, `is_file()`; shell-open via file association; errors as bridge |
| Settings changes | — | Validate parseable ids; persist atomically; errors shown in status; reset restores defaults, reapplies theme + translation |
| Dashboard refresh | `refreshing` guard (port `spawn_refresh`) | Worker snapshot + activity; updates dashboard view |

Destructive execution is only ever invoked by `cleanup_confirm`,
`browser_confirm`, `app_confirm` after Rust checks that a non-empty plan exists
and was produced by the matching preview, and only then calls
`cleaner::execute` with the plan taken out of state (single-use). Selection
changes discard the plan.

### 3.2 History/journal side effects (preserve exactly)

Write `HistoryStore` records for: scan completion (Cleanup page scan; browser
measure; app measure), every cleanup execution (main/browser/app; dry-run with
zero removed bytes; cancelled flags), and every startup change attempt
(success/failure). Do **not** journal uninstall or leftover scans. Save
`last_cleanup.json` via `CleanupStore` after all cleanup executions. Clear
`last_scan.json` and reset dashboard/scan summary after a real cleanup that
removed at least one file (`finish_cleanup` semantics). The adapter uses the
same title/detail strings and helpers as bridge (`cleanup_journal_record`,
etc.) so existing reports remain compatible.

---

## 4. Serde DTO boundary

All IPC DTOs live in `src-tauri/src/dto.rs` (or `dto/` modules), derive
`Serialize` (and `Deserialize` where the frontend sends them), and use
`#[serde(rename_all = "camelCase")]`. Enum tags are explicit lowercase strings
matching existing UI identifiers (e.g. `"dark"`, `"light"`, `"en"`, `"ru"`,
`"all"`, `"win32"`, `"store"`, `"portable"`, `"large"`, `"cleanup"`, `"name"`,
`"size"`, `"publisher"`, `"installed"`, `"markdown"`, `"html"`, `"list"`,
`"grid"`).

### 4.1 Why adapter DTOs are required

Core types are mostly not `Serialize`, and several carry paths or private data
that must not cross IPC verbatim. Never expose:

- `SafetyPolicy` internals or mutable policy controls.
- `CleanupPlan.candidates` (private handle-validated list; stays in Rust) —
  only plan summary + `sample_paths(SAMPLE_PATH_LIMIT)` + skipped counts/samples
  cross IPC.
- Raw `CleanupCandidate` identity/root fields.
- `LogGuard`, store handles, `RgbaIcon.pixels` as JSON arrays.

`PathBuf` values are converted to display strings with
`scanner::display_path()` where shown to users (matching bridge). IDs sent back
from the frontend are validated against Rust-owned state (known category ids,
profile/app ids from current detected lists, report paths from current list,
analyzer paths from current report, startup entry ids from current entries).

### 4.2 Core-to-DTO wrapping summary

| Core type | Serialization today | Adapter DTO / notes |
|---|---|---|
| `Settings`, `Theme`, `Language`, `LogLevel` | Serde | Can be re-exported in a shell/settings DTO; expose `theme.as_str()`, `language.locale()`, `log_level.as_str()` for UI keys |
| `SystemSnapshot`, `DiskVolume` | Serde | Usable directly or mapped to dashboard view strings (`format::bytes`, `format::percent`, `format::uptime`, labels) |
| `ScanReport`, `CategoryResult`, `CategorySafety` | Serde | Stored/reloaded via `ScanStore`; adapter builds `ScanView`/rows (counts, bytes, duration, progress) mirroring bridge |
| `CleanupCategory`, `CategoryFilter` | Not Serde | Never crosses IPC; adapter derives selection rows (`id`, `title`, `description`, `note`, `safety`, `present`, formatted size/files/skip note) |
| `CleanupPlan`, `PlanProgress` | Not Serde | Held in state; adapter creates preview view: categories summary rows, total files/bytes, truncated flag, skip counts/samples, `sample_paths(8)`, sample caption, can-remove |
| `CleanupOptions` | Not Serde | Adapter takes `dry_run: bool` from settings at confirmation time (same bridge logic) |
| `CleanupReport`, `CleanupCategoryResult`, `SkipCount`, `SkippedItem` | Serde | Adapter creates report view + persists; journal record created as bridge |
| `OperationRecord` | Serde | Dashboard activity rows formatted (`relative_time`, `local_datetime`, file/byte text) |
| `ReportFile`, `ReportSummary`, `ReportFormat` | ReportFormat Serde only | Adapter DTOs for rows and summary; `ReportInput` built inside worker from `HistoryStore`, `CleanupStore`, version, portable |
| `BrowserInstall`, `BrowserProfile`, `BrowserKind` | Not Serde | Adapter builds browser rows/profiles (`id`, browser id/name, status, detail, profile/folder/size strings, selected/running/measured flags) in Rust, matching bridge text |
| `AppInstall`, `AppKind` | Not Serde | Adapter builds application cache rows (`id` = `app:{app.id()}`, name, status, detail, size/files, selected/running/measured/installed, cache folders) |
| `Application`, `InstallKind`, `InstallScope`, `AppStatus`, `UninstallInfo`, `UninstallLaunch` | Not Serde | Adapter maps to catalog row + detail DTOs; includes `cleanupId`, flags, icon availability, exact uninstall command string, address/detail strings, status explanation |
| `AppFilter`, `AppSort` | Not Serde | Parse validated ids via core `from_id`; reject unknown? Bridge `from_id` falls back; adapter validates allowed key strings and returns error for unknown input |
| `LeftoverReport`, `LeftoverCandidate`, `LeftoverConfidence` | Not Serde | Adapter leftover rows; open by candidate id validated in current report |
| `AnalyzeReport`, `FolderUsage`, `LargeFile`, `AnalyzeProgress` | Not Serde | Adapter builds analyzer view rows/shares/loose/skipped/folder-note strings; paths via `display_path` |
| `StartupEntry`, `StartupReport`, `StartupSource` | Not Serde | Adapter builds startup row view + counts/summary/warnings; confirmation stores pending id in state; confirm resolves entry by id |
| `RgbaIcon` | Not Serde | Binary command response (see §7), cached in Rust; never JSON array |
| `CoreError`, `SafetyViolation` | Not Serde | Mapped to `ApiError { code, message }`; messages formatted/translated by adapter helpers |

### 4.3 View model groups (initial DTO sketch)

- **Shell / Bootstrap:** `Bootstrap { version, buildProfile, portable,
  configFile, dataDir, logDir, settings: SettingsView, status: StatusView,
  theme, language, translations: Record<string,string>, domains: {
  dashboard, cleanup, browser, apps, catalog, analyzer, startup, reports } }`.
- **SettingsView:** `theme: "dark"|"light"`, `language: "en"|"ru"`,
  `confirmBeforeDelete`, `dryRunDefault`, `logLevel:
  "error"|"warn"|"info"|"debug"`, `portable`, `configFile`, `dataDir`,
  `logDir`, plus translated labels? Labels come from dictionary.
- **StatusView:** `{ message, isError, revision }` (global notice banner).
- **DashboardView:** metrics strings/numbers for host/os/cpu/cores/memory
  percent+text/uptime, reclaimable bytes text, detected files text, last scan
  text, fixed storage percent+text, volumes rows, activity rows, refreshing,
  revision.
- **CleanupView:** scan section (running, hasResult, lastCancelled, progress,
  status label/headline/detail, currentCategory, currentPath,
  categoryProgress, total/files/duration, lastCompleted, rows), category
  selection rows + selection summary + selected count + sensitive note,
  preview plan section (planning, hasPlan, confirming, running, hasReport,
  lastCancelled, dryRun, canRemove, progress, labels/metrics, summary rows,
  samples, sampleCaption, skippedText, confirm title/detail text), revision.
- **BrowserView / AppsView (cache cleaner):** detect/measure/plan/confirm/
  execute/report flags and progress/metrics/summary/samples/skipped text;
  browser rows + profile rows + selection count/text/running note; app rows +
  cache app count/selection; revision.
- **CatalogView:** detecting/ready/status/count/countText/query/filter/sort/
  viewMode? (viewMode local), rows, grid split (can be computed from rows in
  frontend or supplied as existing two-column split; keep simple ordered rows),
  selected detail (or empty detail), detailNote, leftovers state/rows/status,
  uninstall pending/running/status/command, revision.
- **AnalyzerView:** running/cancelled/status/headline/detail/rootPath,
  canUp, hasReport, totals/duration/loose/folder note/skipped text, shortcuts
  rows, folder rows (name/path/size/files/share/shareText), file rows
  (name/path/folder/size/modified), volumes for shortcuts, progress fields,
  revision.
- **StartupView:** loading/busy/status/detail/headline, counts/totals/summary/
  warning, pending `{id, action, title, detail}` or null, rows, revision.
- **ReportsView:** records/scans/removedKnown+text/lastCleanup/saved/coverage/
  reportsDir/hasReports/format/generating/status/lastGenerated/rows
  (name/format/size/when/path), revision.

Exact fields will be implemented from the bridge's `apply_*` functions and
validated by parity tests using the existing bridge test fixtures.

---

## 5. Formatting and translation parity

The bridge contains pure UI-mapping functions. The Tauri adapter ports them to
a UI-agnostic `views` module (or shared helper module if extraction is small
and verified), preserving exact strings and behaviors:

- `build_scan_rows`, `build_plan_summary`, `build_report_summary`
- `files_text`, `profile_count_text`, `browser_count_text`,
  `app_cache_count_text`, `app_count_text`, `format_duration`
- `skip_text`, `plan_skip_text`, `plan_sample_caption`
- `browser_row`, `browser_selection_text`, `browser_running_note`
- `app_row`, `app_selection_text`, `app_running_note`
- `application_row`, `application_detail`, `is_browser_managed`,
  `leftover_rows`, `leftovers_status`
- `reset_*_to_idle` details (initial status/headline/detail text)
- `analyzer_shortcuts`, `analyzer_root_for_key`, `analyzer_display_name`,
  `build_analyzer_folders`, `build_analyzer_files`, analyzer report notes
- `apply_startup_overview` strings, `startup_headline`, `startup_row`
- `build_report_rows`, `last_cleanup_removed_text`,
  `cleanup_journal_record`, scan/cleanup status strings
- `open_folder` / `open_report_file` validation and error messages
- `report_format_id`

Unit tests for these view formatters will be ported from the 25 `bridge.rs`
tests (same fixtures/assertions where possible) plus new tests for DTO
serialization and command gating.

**Translation:** `crates/clearwin/src/i18n.rs` uses the `ru.txt` catalog with
exact entries and `{}` templates and reverse-matches formatted strings. The
adapter needs the same matcher returning `String`. Extract the catalog parsing
and matching logic into a Slint-independent helper (smallest change; Slint's
`i18n.rs` becomes a wrapper converting to `SharedString`, preserving its API
and tests). The Tauri adapter:

- Loads the same catalog once (via `include_str!` or moved shared resource).
- Translates all display strings it formats/emits (`translate(lang, text)`),
  including status messages and errors, before putting them in views/progress
  events.
- Supplies a `Record<string, string>` dictionary (English→Russian for exact
  UI labels) in `bootstrap` and on language change so React static labels call
  `t("Dashboard")`; missing entries fall back to the English key. Because
  templates are handled in Rust, the frontend needs only exact-key lookup.
  If a static label needs parameter interpolation in the UI, it is either
  formatted in Rust or uses an exact template + simple substitution with the
  same anchors (prefer Rust formatting).
- On language change: persist setting, regenerate/re-emit every domain view
  and dictionary in the new language, update view revision, emit
  `settings-updated` and domain updates. Journal and reports remain in the
  language they were written in.

The 17 `i18n.rs` tests remain and the adapter adds parity checks for any moved
module.

---

## 6. Commands

All commands are `#[tauri::command]` async or synchronous quick handlers; long
work runs on `tauri::async_runtime::spawn_blocking` / `std::thread` and never
on the webview thread. Commands return `Result<CommandAck, ApiError>`; state
changes are delivered through typed view events (§7) carrying revisions.
`ApiError { code: string, message: string }` uses translated user-facing
messages where displayed. Commands validate enum/string inputs against
backend state; unknown ids are ignored or rejected exactly where the Slint
callback did, and never cause filesystem access from JS-provided paths except
the validated reset/open/reveal cases below.

| Command | Arg(s) | Core / bridge behavior invoked |
|---|---|---|
| `bootstrap` | — | Returns initial `Bootstrap`; does not start workers (frontend calls `start_background_tasks` after listeners are attached, or bootstrap starts workers after building snapshot with revisions protecting ordering — pick: separate command avoids lost-event races) |
| `start_background_tasks` | — | Starts dashboard refresh, browser detect, app detect, catalog discover, startup detect workers if not already running; idempotent |
| `refresh_dashboard` | — | `spawn_refresh`: `SystemSnapshot::capture`, journal activity read, updates dashboard view (F5) |
| `set_theme` | `dark: bool` | Persist `Theme::from_dark`, update window theme via Tauri, status "Theme saved." |
| `set_language` | `language: "en"\|"ru"` | `Language::parse`, persist, re-emit dictionary + all views |
| `set_confirm_before_delete` | `value: bool` | Persist setting, status |
| `set_dry_run_default` | `value: bool` | Persist setting, status |
| `set_log_level` | `level: "error"\|"warn"\|"info"\|"debug"` (+ `off`/`trace` if UI exposes; bridge supports all `LogLevel::parse` values but UI chips are four — preserve UI choices) | Parse `LogLevel`, persist, status "Log level saved. Restart to apply." |
| `reset_settings` | — | `Settings::default()`, persist, apply theme/translation/dashboard unchanged |
| `open_folder` | `location: "config"\|"data"\|"logs"\|"reports"` | Resolve path from state; `open_folder` validation (`is_dir`, `explorer.exe <path>`), status/error; replaces five separate folder callbacks |
| `start_scan` | — | `scanner::scan(categories, policy, cancel, on_progress)` on worker; emits `scan-progress`; persists `ScanStore`; appends scan journal record; updates dashboard/cleanup; clears preview |
| `cancel_scan` | — | Sets scan cancel `AtomicBool`, updates cancelling view |
| `cleanup_toggle` | `categoryId: string` | Validates known id, toggles selection, clears plan, emits cleanup view + status |
| `cleanup_preview` | — | `cleaner::plan(selected, policy, cancel, on_progress)`; emits plan progress; stores `CleanupPlan`; emits preview view; worker |
| `cleanup_cancel_preview` | — | Cancels planning or discards plan; emits view |
| `cleanup_request_confirm` | — | Validates plan/non-empty; dry-run/confirm setting routing; emits confirm view or starts cleanup |
| `cleanup_confirm` | — | Starts `cleaner::execute(plan, policy, cancel, CleanupOptions{dry_run}, on_progress)`; emits cleanup progress; journals, saves last cleanup, clears last scan if real removed>0; emits report view; worker |
| `cleanup_cancel_confirm` | — | Returns to plan view, status cancellation |
| `cleanup_cancel` | — | Sets cleanup cancel flag, cancelling view |
| `browser_refresh` | — | `browsers::detect_browsers()` on worker, updates view; resets UI; gating per bridge |
| `browser_measure` | — | `scanner::scan` over all browser cache categories with extended policy; emits progress; journal + scan persistence as bridge; updates browser view/dashboard |
| `browser_cancel_measure` | — | Sets measure cancel flag |
| `browser_toggle` | `profileId: string` | Validates known/non-running, toggles, clears plan, emits overview |
| `browser_preview` | — | `cleaner::plan(selected profiles categories, extended policy, cancel, on_progress)`; emits plan progress; stores plan |
| `browser_cancel_preview` | — | Cancel planning or discard plan |
| `browser_request_confirm` | — | Validates plan; dry-run/confirm routing |
| `browser_confirm` | — | `cleaner::execute`; progress; journal, last cleanup, scan invalidation (bridge semantics); report view |
| `browser_cancel_confirm` | — | Restore plan view |
| `browser_cancel` | — | Cancel execution |
| `app_refresh` / `app_measure` / `app_cancel_measure` / `app_toggle` / `app_preview` / `app_cancel_preview` / `app_request_confirm` / `app_confirm` / `app_cancel_confirm` / `app_cancel` | `appId` for toggle | Symmetric to browser using `apps::detect_apps` + app cache categories and extended policy; `apps::cleanup_categories` behavior, running app refusal |
| `catalog_search` | `query: string` | Update `app_search`, recompute catalog view via `filter_sort` |
| `catalog_filter` | `filter: "all"\|"win32"\|"store"\|"portable"\|"large"\|"cleanup"` | Validate + `AppFilter::from_id`, recompute |
| `catalog_sort` | `sort: "name"\|"size"\|"publisher"\|"installed"` | Validate + `AppSort::from_id`, recompute |
| `catalog_select` | `appId: string` | Select known app (validate in core catalog), detail view |
| `catalog_close` | — | Clear detail selection |
| `catalog_open_folder` | `appId: string` | Validate app's current detail has `install_location` that `is_dir()`, open via `explorer.exe` with same error behavior (no arbitrary path from JS) |
| `catalog_icon` | `appId: string` | Returns binary icon response for known catalog app; lazily invokes/caches `load_icon` / `app_icon_cache` (see §7) |
| `uninstall_request` | `appId: string` | Validate known app + usable uninstall; emits pending confirmation with exact command |
| `uninstall_confirm` | — | Spawn shell-free `Command::new(launch.program).args(launch.args)`, worker poll 400 ms / 180 s timeout, rediscover catalog, update status/details (port `start_uninstall`/`finish_uninstall`) |
| `uninstall_cancel` | — | Clear pending confirmation |
| `leftovers_scan` | `appId: string` | `apps::discovery::find_leftovers` on worker with cancel flag; updates catalog leftovers view |
| `leftovers_cancel` | — | Sets leftover cancel flag |
| `leftovers_open` | `candidateId: string` | Validate candidate id in current leftover report, open its path via `explorer.exe` |
| `analyzer_start` | `key: string` | `analyzer_root_for_key`; validate root; start `disk::analyze` on worker (`on_progress`), emits analyzer progress; validation errors as bridge (`disk::analyze` rejects missing/file/reparse root) |
| `analyzer_open` | `path: string` | Validate path is a current folder child (or root? port exact bridge behavior: analyzer_open takes clicked folder path from current report), start analyze on that folder |
| `analyzer_up` | — | Move to parent of current root if exists, start analyze |
| `analyzer_refresh` | — | Re-run current root or default shortcuts if none |
| `analyzer_cancel` | — | Sets analyzer cancel flag |
| `analyzer_reveal` | `path: string` | Validate path exists in current analyzer report (large files/folders) or root; spawn `explorer.exe /select,<path>` per bridge (`analyzer_reveal` semantics) |
| `startup_refresh` | — | `startup::detect()` on worker; updates startup view |
| `startup_toggle` | `entryId: string` | Validate entry id in current entries; set pending confirm view (enable/disable) — no registry write yet |
| `startup_confirm` | — | Take pending entry, run `startup::set_enabled` on worker, journal attempt, refresh detection, report errors/admin hint as bridge |
| `startup_cancel_confirm` | — | Clear pending confirmation, restore startup overview |
| `report_format_changed` | `format: "markdown"\|"html"` | `ReportFormat::parse`, store in state, update reports view |
| `report_generate` | — | Worker reads history (`recent(MAX_REPORT_RECORDS)` + `count()`), last cleanup, `report::render`, `ReportStore::write`; updates reports view/status (bridge behavior) |
| `report_refresh` | — | Recompute reports overview from stores; emits view |
| `report_open_folder` | — | Open validated `reports_dir` via `explorer.exe` |
| `report_open` | `path: string` | Validate via canonicalize/prefix/containment (`open_report_file` logic); shell-open validated canonical path; status/errors exactly as bridge |

(For `app_refresh`, the catalog refresh is handled by background discovery and
`catalog_select`/uninstall rediscovery; the existing bridge has no separate
manual catalog refresh command because catalog detection starts automatically.)

### 6.1 Icon transfer detail

`catalog_icon` validates the id exists in the current catalog and returns a
binary response: 8-byte little-endian header `width` u32 + `height` u32
followed by `width * height * 4` RGBA bytes. Empty response means no icon
(placeholder drawn by frontend). Alternative if Tauri binary invoke proves
awkward: a tiny `png` encoder in the adapter returning PNG bytes via
`tauri::ipc::Response`; choose during Phase 2 spike and document. Icons are
fetched lazily for visible rows and cached in the frontend keyed by app id;
Rust keeps its `app_icon_cache` as today (loaded during discovery for the
catalog, or on demand).

---

## 7. Events

Events are typed, versioned by per-view `revision`, and emitted only from the
adapter after state is updated. Frontend listens once in a central store and
cleans up listeners on unmount. Event names use only alphanumeric/`-`/`:`
characters.

### 7.1 Domain view events (full state replacement)

| Event | Payload | Emitted when |
|---|---|---|
| `status-updated` | `{ message, isError, revision }` | Any status/error message change |
| `settings-updated` | `SettingsView` | Settings, theme, language, paths view changes |
| `dashboard-updated` | `DashboardView` | Startup refresh, F5, scan/cleanup/startup side effects |
| `cleanup-updated` | `CleanupView` | Start/cancel/finish scan; toggle; preview start/progress boundaries/cancel/finish; confirm request/cancel; cleanup start/cancel/finish; resets |
| `browser-updated` | `BrowserView` | Detection finish; measure/plan/cleanup transitions/progress boundaries/finish; toggle; resets |
| `apps-updated` | `AppsView` | App cache detection/detect refresh; measure/plan/cleanup transitions; toggle; resets |
| `catalog-updated` | `CatalogView` | Discovery finish; search/filter/sort/select/close; uninstall request/confirm/cancel/progress finish; leftovers start/progress/finish/cancel |
| `analyzer-updated` | `AnalyzerView` | Start/open/up/refresh/cancel/finish; reset; progress boundaries |
| `startup-updated` | `StartupView` | Detect start/finish; toggle pending; confirm start/finish/cancel; error |
| `reports-updated` | `ReportsView` | Overview refresh; format change; generate start/finish/error |

Workers update the domain view on start and finish (and at phase boundaries so
status/headline changes appear immediately, matching bridge's direct `ui.set_*`
calls). Progress events only update hot progress fields; the frontend merges
them into the current domain view.

### 7.2 Progress events (throttled, high frequency)

| Event | Payload | Source callback |
|---|---|---|
| `scan-progress` | `{ operationId, progress, currentCategory, currentPath, categoryProgress, totalBytes, files, categoriesCompleted }` | `scanner::scan` `ScanProgress` (also reused by browser/app measure with a `domain` field or separate event names) |
| `plan-progress` | `{ domain: "cleanup"\|"browser"\|"apps", operationId, progress, currentPath, categoryTitle, bytes, files, skipped, categoriesDone, categoriesTotal }` | `cleaner::plan` `PlanProgress` |
| `cleanup-progress` | `{ domain, operationId, progress, currentPath, categoryTitle, files, bytes, processed, totalFiles, skipped }` | `cleaner::execute` `CleanupProgress` |
| `browser-progress` | `{ phase: "detect"\|"measure"\|"plan"\|"cleanup", ... }` | browser workers (measure/plan/cleanup progress; detect has no granular progress) |
| `app-progress` | same shape for app cache workers | app workers |
| `analyzer-progress` | `{ operationId, bytes, files, currentPath }` | `disk::analyze` `AnalyzeProgress` (no percentage, preserving design) |

Throttling is already done inside core (120 ms scan/plan/execute, 150 ms
analyzer); adapter forwards each callback as an event without extra buffering.
Large `ScanProgress.completed` snapshots are not sent on every tick; the
domain view update at boundaries/finish carries completed category rows.
Tauri `app.emit` is thread-safe and can be called from worker threads (or
delivered via a channel to an async task/event loop); verify ordering with
revision/operation id.

### 7.3 No separate finish events

The final `*-updated` view event is the completion signal; it carries finished
flags, report/plan data, logs-related status, and the same values the Slint
bridge sets on the UI thread at the end of each worker.

---

## 8. Window integration and least-privilege capabilities

- **Window chrome:** native Windows title bar/frame (Tauri default
  decorations, resize, min/max/close, Windows 11 Snap Layouts). Window 1200×720
  preferred, min 1180×640, title "ClearWin", centered default. Theme applied
  with Tauri's window theme API on startup, on theme change, and on settings
  reset; verify Win11 native dark title bar (remove need for
  `FindWindowW`/`DwmSetWindowAttribute` hack used by Slint). Consider Tauri
  window state restoration only if existing Slint behavior is extended —
  current app does not persist window geometry, so do not add without need.
- **Native menu/tray:** none in current app; do not add.
- **Single instance/tray/notifications/auto-update:** not added (existing
  intentional omissions).
- **Tauri plugins:** no dialog, fs, shell, http, updater, os, or opener plugin
  capability exposed to JS. If plugin APIs are useful, call them only from
  Rust or prefer existing Rust behavior for exact UX parity. Frontend needs
  only `@tauri-apps/api/core` (`invoke`) and `@tauri-apps/api/event` (`listen`).
- **Capabilities (`src-tauri/capabilities/default.json`):** minimal set for
  the main window: event listen/unlisten permissions as required by Tauri 2
  schema plus core defaults strictly necessary for invoke/event (verify exact
  permission identifiers against installed 2.13 schema in Phase 2; do not guess
  names). Explicitly no `fs`, `shell`, `dialog`, `process`, `http`, `opener`,
  `updater`, or `os` plugin permissions.
- **CSP / webview hardening:** explicit Content-Security-Policy
  (`default-src 'self'; img-src 'self' data: blob:; style-src 'self'
  'unsafe-inline'` as needed for Vite/CSS; no remote origins, no eval in
  production), `withGlobalTauri: false`, devtools disabled in release (Tauri
  default unless feature enabled), dev CSP adjusted in development config only.
  Follow `desktop-native` skill guards for context menu/reload/zoom/selection.
- **External links:** none in app; no anchor navigation to external URLs.

---

## 9. Minimal backend integration changes (to document in Phase 2)

1. **`i18n` extraction (proposed):** move catalog parsing/matching out of
   `slint::SharedString` into a Slint-independent module returning `String`;
   Slint's `i18n::translate` wraps it (`SharedString::from`). No behavior/test
   changes. Required because the adapter needs the same translations without
   depending on Slint. Alternative: copy catalog + matcher into adapter (not
   preferred: duplicates translation logic and risks drift).
2. **No changes to `clearwin-core` public API** are anticipated. If any small
   helper extraction is needed (e.g., sharing a pure bridge formatting helper),
   it will be additive, UI-independent, documented, and covered by tests;
   `clearwin-core` behavior/algorithms stay untouched.
3. **Workspace/config additions only:** add `src-tauri` workspace member, npm
   frontend, Tauri config/capabilities/icons; `crates/clearwin` remains and
   continues to pass tests until Phase 6.

---

## 10. Adapter test plan (Phase 2–5)

- Port/duplicate the 25 pure bridge tests against adapter view builders (same
  fixtures and expected strings), proving display parity.
- DTO serialization tests for every view/event payload shape (camelCase keys,
  enum tags, available vs missing fields).
- State-machine tests using service functions without a webview: overlap
  rejections, selection invalidates plan, request-confirm dry-run/confirm
  branches, confirm without plan rejected, plan cannot execute twice,
  running browser/app toggle refusal, selection clearing, cancellation, startup
  pending/confirm/cancel, report format ids, open-path validation rejection
  cases (outside reports dir, wrong prefix, symlink/not file, arbitrary folder
  /icon/app ids).
- Recording emitter test double to assert expected event sequences/revisions
  for start/progress/finish and that stale operation results are dropped.
- i18n parity tests across moved module and both languages for key dynamic
  strings (counts, plurals, skip text, selection summaries, errors).
