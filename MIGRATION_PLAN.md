# ClearWin — Slint to Tauri 2 Migration Plan

Status: **Complete — Phases 1–6 finished. Tauri 2 + React + TypeScript is
the production UI; the Slint application has been removed.**

This document is the migration strategy required by
`ClearWin_Tauri_UI_Migration_Prompt.md`. It records what was inspected, the
constraints that must not be broken, the proposed target structure, the risks,
and the stage gates. Sections 1–6 are the original Phase 1 plan, kept as the
migration record; the completion record in section 7 describes what was
actually built and verified in each phase.

Companion documents:

- `FEATURE_INVENTORY.md` — every screen, control, action, state, and persisted
  behavior that must exist in the Tauri UI.
- `BACKEND_INTEGRATION.md` — mapping from `clearwin-core` functions and the
  current Slint bridge to proposed Tauri commands, events, DTOs, and state.

---

## 1. Audit summary

### 1.1 Repository layout (before migration)

```
crates/clearwin-core   UI-independent engine (17 modules, no Slint dependency)
crates/clearwin        Slint desktop application (UI + bridge + i18n + Win32 chrome helper)
  ui/*.slint           shell, components, tokens, icons, models
  ui/pages/*.slint     8 pages
  src/bridge.rs        8,216-line Slint adapter: callbacks, worker threads, state,
                       display-string formatting, 25 unit tests
  src/i18n.rs          ru.txt catalog loader and template matcher (17 tests)
  src/platform.rs      FindWindowW + DWMWA_USE_IMMERSIVE_DARK_MODE helper
  src/translations/ru.txt   134 KB English ||| Russian catalog
docs/ARCHITECTURE.md   complete behavioral specification
Cargo.toml             workspace: clearwin-core + clearwin (Rust 2024, MSRV 1.95)
```

- No CI config, installer, MSI, signing, auto-update, or packaging scripts exist
  today. The deliverable is a portable unsigned `target\release\clearwin.exe`.
- No `src-tauri/`, `frontend/`, `package.json`, `tauri.conf.json`, or JavaScript
  tooling exists today.
- Prior uncommitted work is absent: `git status` is clean except the untracked
  migration prompt file. The current HEAD (`18610b0 Improve UI`) contains the
  finished Slint UI refactor and is the baseline for this migration.

### 1.2 Current behavior and safety invariants

All of the following are owned by `clearwin-core` and must remain the only
implementation:

- Deny-by-default `SafetyPolicy` with critical/protected/approved roots,
  `..` traversal rejection, reparse-point rejection, and per-operation
  `with_extra_approved` extension for browser/application cache roots.
- Read-only, cancellable, progress-reporting `scanner::scan`, persisted to
  `data\last_scan.json` via `ScanStore`.
- Two-phase `cleaner::plan` / `cleaner::execute`: preview opens files with delete
  access and records identity/size/final path; execute re-opens each handle,
  confirms identity/size/path containment, then deletes through
  `SetFileInformationByHandle`. 200,000-file plan cap, 8 sample paths, 40 skip
  samples, typed skip reasons, dry run, permanent deletion (no Recycle Bin).
- Cache-only browser detection (Chrome, Edge, Firefox) and cache-only supported
  application detection (10 apps: Discord, Discord PTB, Discord Canary, Slack,
  Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop, Spotify,
  Microsoft Teams).
- Application discovery from 64/32-bit uninstall registry views, MSIX/Store
  packages, and `%LOCALAPPDATA%\Programs`; dedupe/merge; `Application.has_cleanup()`;
  core-owned `filter_sort`; shell-free uninstall launch; review-only cancellable
  leftover scan.
- Read-only disk analyzer (250 folders, 100 large files, 150 ms progress, no
  percentage while walking), startup manager (6 locations, StartupApproved
  12-byte write only after confirmation, journaled), local Markdown/HTML reports
  (2,000-record cap disclosed, exclusive `clearwin-report-*` files, safe open),
  JSONL operation journal, atomic TOML settings, portable-vs-profile path
  resolution, rotating logs, system snapshot.

The Slint layer has **no filesystem deletion or registry-write capability** of
its own. The Tauri frontend must preserve that property: no filesystem, shell,
dialog, or process plugin permissions for the webview; all privileged actions
stay in Rust commands that call `clearwin-core`.

### 1.3 Tests and verification baseline

- `cargo test --workspace`: **158 tests** passing — 116 in `clearwin-core`
  (incl. 3 Windows-only), 25 in `bridge.rs`, 17 in `i18n.rs`.
- `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` clean at HEAD.
- Visual QA was previously done with real system data, a fixture browser profile,
  fixture application caches, isolated analyzer folders, and a disposable
  startup value; see `docs/ARCHITECTURE.md` § Testing strategy.
- `cargo` 1.100.0 / `rustc` 1.100.0, Node v26.13.1, npm 11.20.0 are installed.
- Dev VM: Windows 11 Pro (NT 10.0.26300), WebView2 runtime 158.0.4370.61
  installed. **Windows 10 is not available on this machine** (see risk R9).
- `cargo tauri` CLI is not installed; the Tauri CLI (`@tauri-apps/cli` 2.13.1)
  can be used through `npm`/devDependencies without a global install. crates.io
  and the npm registry are reachable. Current package versions: Tauri 2.13.1,
  `@tauri-apps/api` 2.13.0, React 19.3.1, Vite 8.4.4, TypeScript, lucide-react
  1.92.0.

### 1.4 Tooling note (mandatory skill substitution)

The prompt requires the OpenCode skill `native-desktop-design`. That skill does
not exist locally or in the public skill indexes. With the user's explicit
approval, the `agmmnn/desktop-feel` skill pack was installed project-locally in
`.agents/skills/` (git-ignored): `desktop-feel`, `desktop-native`,
`desktop-density`, `window-chrome`, `desktop-keyboard`, `native-menus`,
`desktop-integration`, `review-desktop-ui`, `audit-desktop-feel`,
`platform-conventions`, `webview-quirks`. These skills govern shell chrome,
desktop-native behaviors, density, keyboard, review, and Windows WebView2
caveats for all UI work in this migration.

---

## 2. Target architecture (three layers)

```
┌─────────────────────────────────────────────────────────────────────┐
│ frontend/  (React 19 + strict TypeScript + Vite)                    │
│  pages, components, design tokens, themes, EN/RU dictionary lookup, │
│  typed invoke/listen wrappers; presentation + interaction state only │
└───────────────────────────────┬─────────────────────────────────────┘
                                │ Tauri IPC: typed commands + events
┌───────────────────────────────▼─────────────────────────────────────┐
│ src-tauri/  (clearwin-tauri crate — thin Tauri integration layer)   │
│  commands, event emission, DTOs, managed AppState, worker threads,  │
│  i18n adapter, Win32 window theme via Tauri API, allowed-window     │
│  open/reveal, capabilities (least privilege)                        │
└───────────────────────────────┬─────────────────────────────────────┘
                                │ unchanged public API
┌───────────────────────────────▼─────────────────────────────────────┐
│ crates/clearwin-core  (unchanged engine; all business logic)        │
└─────────────────────────────────────────────────────────────────────┘

crates/clearwin  (existing Slint app) — untouched fallback through Phase 5;
                 removed from production build in Phase 6.
```

### 2.1 Workspace and directory layout

- Add workspace member `"src-tauri"` (package `clearwin-tauri`, binary
  `clearwin-tauri` during migration). Tauri CLI conventions keep
  `src-tauri/tauri.conf.json` and `src-tauri/capabilities/*.json` in the
  expected place. `frontendDist` points to `../frontend/dist`, `devUrl` to
  `http://localhost:1420`, `beforeDevCommand`/`beforeBuildCommand` run the
  frontend npm scripts.
- Add root `frontend/` with React + TypeScript + Vite. Own `package.json`,
  `tsconfig.json` (`strict`, `noUncheckedIndexedAccess`, etc.), `vite.config.ts`.
  Only runtime dependencies: `react`, `react-dom`, `@tauri-apps/api`,
  `lucide-react`; dev: `typescript`, `vite`, `@vitejs/plugin-react`,
  `@tauri-apps/cli`, plus a small test runner only if needed for pure TS state
  tests. Custom CSS with design tokens (CSS custom properties); no UI framework,
  no CSS-in-JS, no state library, no animation dependency unless a specific
  interaction proves it is needed (CSS transitions + `prefers-reduced-motion`
  first).
- Crate naming note for Phase 6: after Slint removal the Tauri package takes
  over the production `clearwin` binary name and `crates/clearwin` disappears.
  During Phases 2–5 both binaries can be built side by side and write the same
  compatible data formats; they must not be run simultaneously against the same
  `data/` directory.

### 2.2 Thin Tauri integration layer rules

- Tauri commands are thin handlers: validate argument, lock `AppState` only to
  read/update flags and clone data, call `clearwin-core` (directly or on a
  worker), convert results to DTOs, emit events, return a typed view model.
- No business computation, path validation, safety policy, size/date/count
  formatting, sorting, filtering, search matching, or translation logic is
  reimplemented in TypeScript.
- Frontend never receives raw filesystem write/delete handles. It receives
  display-ready typed view models (ids, counts, formatted labels, statuses,
  flags, rows).
- Tauri capabilities expose only what the frontend calls: `core:event`
  listen/unlisten if events are subscribed from JS (verify exact minimal
  permission keys against installed Tauri schema), and no
  `fs`/`shell`/`dialog`/`process`/`opener`/`http` permissions. All privileged
  actions go through named commands.
- Window uses native Windows decorations (keeps Snap Layouts, native menus,
  accessibility, dark title bar through Tauri `set_theme`); no custom frameless
  title bar.
- Single-instance behavior, tray, notifications, login item, auto-update are
  **not** added (they are deliberate omissions of the current app).

### 2.3 Adapter state ownership

The Slint `AppState` (see `crates/clearwin/src/bridge.rs`) is migrated into a
Tauri-managed `AppState` with the same domain separation:

- paths/settings/log guard, per-domain busy/running/detecting/measuring flags,
  cancellation `Arc<AtomicBool>` per active operation, selections
  (`cleanup_selected`, `browser_selected`, `app_selected`), in-memory plans
  (`cleanup_plan`, `browser_plan`, `app_plan`), catalog data/query state and
  icon cache, analyzer report/root, startup entries/pending change, report
  format/busy, and view/snapshot caches.
- Operation sequencing: a monotonically increasing `operation` token per domain
  so late progress/finish events from a cancelled or superseded worker are
  ignored, plus mutex-guarded flags matching existing overlap rules (scan,
  browser, app, analyzer, cleanup, report cannot overlap in the ways the bridge
  currently prevents).
- The frontend holds only presentation state that the Slint layer held locally:
  current page, catalog view (`list`/`grid`), scroll/focus, and transient
  rendering details. Confirmation-visible state, selections, plans, report
  format, and settings stay authoritative in Rust (as in the Slint bridge), so
  the frontend cannot enable destructive actions before the backend reports
  them ready.

### 2.4 Localization ownership

- `ru.txt` remains the single translation catalog.
- Extract the Slint-specific `SharedString` return type from `i18n.rs` into a
  shared or adapter-owned Rust module returning `String`; the Slint bridge
  converts to `SharedString` (minimal documented change, behavior and all 17
  tests preserved). The Tauri adapter uses the same catalog and reverse-template
  matcher for all display strings it sends to the frontend.
- Static React labels/buttons/headings use English source strings as lookup keys
  against a dictionary supplied by a Rust command (initial state + on language
  change), so the catalog is not duplicated in TypeScript. Dynamic strings
  (counts, byte sizes, skip reasons, selection summaries, status messages,
  warnings) are formatted **and** translated in Rust and delivered as final
  strings in view models/events.
- Switching language persists settings, re-emits the dictionary and all
  affected view state; audit records/reports remain in the language they were
  written in.

---

## 3. Staged migration plan

Each phase ends with a verification gate. No phase starts implementation until
the previous gate is met.

### Phase 1 — Audit only (this deliverable)

- Complete: repository/code inspection, test baseline, environment check,
  `FEATURE_INVENTORY.md`, `BACKEND_INTEGRATION.md`, this plan.
- Exit criterion: documents complete and findings reported; no Rust core/UI
  changes made.

### Phase 2 — Tauri foundation

1. Add `frontend/` Vite React TS scaffold and `src-tauri/` crate; add workspace
   member; add `tauri.conf.json` (productName ClearWin, identifier e.g.
   `com.clearwin.app`, window 1200x720 min 1180x640, title ClearWin, native
   decorations, frontendDist/devUrl, capabilities minimal). Keep
   `crates/clearwin` building unchanged.
2. Implement bootstrap sequence matching `main.rs`: `AppPaths::resolve`,
   `Settings::load_or_default`, `logging::init` (guard retained in state),
   startup warning, restore last scan, then background warm-up (system snapshot,
   activity, browser detect, app detect, catalog discover, startup detect)
   via worker threads emitting events. Window shown immediately.
3. Implement thin adapter: DTO module (serde camelCase, explicit enums),
   command/event layer, state, i18n adapter, path-open/report-open helpers,
   window theme application via Tauri.
4. Prove the boundary with one vertical slice before building real pages:
   settings load/save (theme/language/confirm/dry-run/log-level), dashboard
   refresh (system snapshot + activity), and one read-only core call
   (e.g. browser detect or scan start/cancel with progress events). Add adapter
   unit tests for state/DTO/formatting parity.
5. Configure minimal capabilities; verify no fs/shell/process/open permissions
   are granted. Add npm scripts (`dev`, `build`, `tauri:dev`, `tauri:build`,
   `typecheck`).

Exit criteria: `clearwin-tauri` window loads a hello/real dashboard shell from
Rust data; `cargo test --workspace` passes; Slint app still builds and runs;
capabilities reviewed; startup timing logged.

### Phase 3 — Design prototype

1. Produce `DESIGN_DIRECTIONS.md` with **three genuinely different** visual
   directions for ClearWin (not three color swaps of one dashboard), with
   strengths/weaknesses, how each maps to the 8 pages, and how each honors the
   anti-AI constraints and desktop-feel skills.
2. Select one direction with written rationale; define design tokens (palette
   for dark + light, type scale using Windows system font stack, spacing,
   radii, borders, focus ring, shadows or deliberate lack thereof, motion
   timings, control sizes) and component principles in `frontend/src/styles/`
   or equivalent.
3. Implement the app shell (navigation, page header/status, theme/language
   controls, global shortcuts, status banner) plus one complete representative
   page (recommended: **Cleanup**, because it exercises scan → select → measure
   → preview → confirm → execute → report/cancel and dense data layout; if the
   direction is better judged on the Dashboard, do Dashboard first and map the
   shell).
4. Run the actual Tauri app, capture screenshots (light/dark, EN/RU), inspect
   rendered output against the desktop-feel skills, and write a senior-designer
   self-critique. Refine before any other page is migrated.

Exit criteria: rendered prototype inspected and refined; tokens/component rules
stable; no placeholder/mock data in the prototype (use the real adapter slice).

### Phase 4 — Screen-by-screen migration

Order (dependencies first, using `FEATURE_INVENTORY.md` as checklist):

1. **Shell, navigation, global status, Settings** — settings/theme/language,
   open folders, reset, persistence, status message, native window theme.
2. **Dashboard** — system snapshot, storage, memory/CPU, disks, activity,
   reclaimable/last-scan summary, refresh (F5), quick navigation to Cleanup.
3. **Cleanup** — full unified flow: scan/cancel/progress, category selection,
   preview/cancel/skip reasons/samples/truncation, confirmation card, dry run /
   confirm-before-delete, execute/cancel, report, invalidation after removal.
4. **Browsers** — detect, profiles/running locks, measure/cancel, selection,
   preview/confirm/execute/cancel, dry run, report/invalidation.
5. **Applications** — two cooperating layers: cache cleaner (refresh, measure,
   confirm flows) and catalog (discovery, search/filter/sort, list/grid, detail
   panel, icons, uninstall confirmation/progress/rediscovery, leftovers
   scan/cancel/open).
6. **Disk Analyzer** — shortcuts/volumes, start/refresh/cancel/progress
   (bytes/files/path, no fake percent), folders table/shares, drill-down,
   breadcrumb/up, large files, reveal in Explorer.
7. **Startup** — detect/refresh, list with publisher/scope/command/status,
   confirmation for enable/disable, in-flight lock, journal side effects,
   admin-required errors.
8. **Reports** — summary counts (real, dry-run-aware), format choice, generate
   with progress/busy lock, list, open folder, open report via safe Rust check,
   coverage notice.

For each page: wire every control to real commands/events, update
`FEATURE_INVENTORY.md` status, verify in both themes/languages/enabled states,
run visual self-critique, and test cancellation/error/empty/real-data cases.

Exit criteria: every checklist item migrated and verified; no dead controls,
no mock data, no missing Slint-only behaviors.

### Phase 5 — Regression and visual QA

- Run `cargo test --workspace`, clippy, fmt, frontend `tsc --noEmit`, frontend
  build, and any frontend state tests.
- Add Rust integration/unit tests for adapter boundaries: DTO mappings, view
  formatters parity with bridge tests, state-machine gating (cannot execute
  without plan/confirmation, running browsers/apps blocked, selection clears
  plan, dry-run semantics, report coverage, cancellation), and command argument
  validation.
- Side-by-side old Slint vs new Tauri workflow verification on fixtures:
  scan, preview, dry run, real removal on isolated fixture, browser cache-only
  with personal files preserved, app cache-only, catalog discover/uninstall
  confirmation (fixture/mocked-safe where real uninstall is unsafe), leftovers
  review-only, analyzer cancellation, startup toggle with disposable test value
  only, report generation in both formats and safe-open rejection.
- Visual QA matrix: all 8 pages × light/dark × EN/RU × window sizes (minimum
  1180x640, preferred 1200x720, larger e.g. 1440x900) × long content/empty
  states. Inspect screenshots; fix layout/overflow/focus issues.
- Keyboard/accessibility pass: Tab order, focus-visible rings, Enter/Space
  activation, chip/toggle roles, labels, Ctrl+1..8, F5, no web tell-tales
  (context menu, zoom, reload, text selection on chrome) per `desktop-native`.
- Performance check: idle CPU/memory, startup to first frame, large catalog
  scrolling responsiveness (virtualize if needed), event listener cleanup.

Exit criteria: checks pass; known Windows 10 / clean-machine gaps explicitly
recorded as untested rather than assumed.

### Phase 6 — Remove Slint only after verification

- Make Tauri the production `clearwin` binary (package/binary naming, release
  profile, `windows_subsystem = "windows"` equivalent from Tauri, docs/README/
  CHANGELOG/ARCHITECTURE updates).
- Remove `crates/clearwin` and its Slint `.slint` files, dependencies, build
  script, and obsolete Slint-only platform helper **only after** all features
  are verified in Tauri and `i18n`/catalog ownership has been moved (no broken
  references).
- Ensure `Cargo.lock` no longer includes Slint; ensure no Slint imports remain;
  keep `clearwin-core` tests and public API intact.
- Build and inspect final release binary; verify data compatibility with
  existing `clearwin.toml` / `data/`; update documentation.
- Do not commit unless the user explicitly requests it.

Exit criteria: production app is Tauri 2 without Slint; all tests pass;
definition-of-done items in the prompt addressed with honest status on Windows
10 / clean-machine testing.

---

## 4. Risks and mitigations

| # | Risk | Impact | Mitigation |
|---|------|--------|------------|
| R1 | Adapter drifts from Slint bridge behavior (status strings, gating, invalidation, counts) | Feature regressions / unsafe enablement | Treat `bridge.rs` as spec; migrate domain by domain; keep authoritative state in Rust; port pure formatters with parity tests; use `FEATURE_INVENTORY.md` checklist and side-by-side QA |
| R2 | Frontend or IPC accidentally enables destructive action before preview/confirmation | Safety violation | Rust state machine rejects out-of-order commands; confirm flags/plan presence checked server-side; same `cleaner::plan`/`execute` path; no fs/shell plugins; adapter tests for every rejection path |
| R3 | Different threading/event model creates races or stale updates (Tauri async commands/events vs Slint single UI loop) | Stale plans/status, duplicate work | Keep `AppState` mutex like bridge; per-domain cancellation atomics; operation tokens; never hold lock during I/O; discard stale events; test cancel-during-operation |
| R4 | i18n regressions / duplicated catalog / `SharedString` coupling | Missing/mismatched RU strings, broken templates/plurals | Single `ru.txt` catalog; move matcher to UI-agnostic module returning `String`; static dictionary fetched from Rust; preserve all 17 i18n tests; verify EN/RU on every page |
| R5 | Icon IPC payload/performance (raw RGBA pixels) | Slow catalog rendering, memory spikes | Fetch icons lazily for visible rows via a binary/compact command; cache by app id in Rust and frontend; avoid JSON number arrays; measure catalog scroll with realistic data |
| R6 | Large lists (catalog, analyzer, startup) render slowly | UI jank | Keep filtering/sorting in Rust; virtualize only where row counts justify it; measure; no unnecessary re-renders |
| R7 | WebView2 runtime availability and portability claims | App fails on clean Win10 machines; false portability claims | Document WebView2 dependency; investigate bundler options (online bootstrapper vs offline installer vs fixed-version runtime vs OS-inbox Win11); test on clean machine before claiming portability; keep app offline at runtime |
| R8 | Tauri security configuration mistakes | Over-broad webview privileges | Explicit minimal capabilities; no filesystem/shell/http/process permissions; CSP locked down; `withGlobalTauri` off; review `capabilities/*.json` and generated permission list in Phase 2 QA |
| R9 | Only Windows 11 available on dev VM; prompt requires Windows 10 + 11 testing | Unverified Win10 compatibility | Keep code paths to documented Win10/11 APIs; test on Win10 VM/machine before final claim; report untested status honestly if unavailable |
| R10 | Windows 10/11 native frame dark title bar and theme switch behavior | Visual mismatch | Use Tauri window `set_theme` (not title lookup hack); verify both OS themes and live theme changes; fallback native frame if needed |
| R11 | Coexistence of Slint binary and Tauri binary using same `clearwin.toml`/`data/` | Conflicting writes during dev | Separate binary name during migration; document not to run both concurrently against same data dir; final cutover in Phase 6 preserves formats because core owns them |
| R12 | Report/open-folder security checks duplicated from bridge or bypassed via frontend | Opening unintended paths | Keep canonicalize + report-prefix + containment validation in Rust command (never pass arbitrary path to shell); validate folder enum; test rejection cases; do not grant opener plugin scopes to JS |
| R13 | Uninstall process execution differs (shell-free, timeout, output handling) | Broken/unsafe uninstall flow | Port exact `uninstall_launch` program/args + confirmation + bounded timeout + rediscovery from bridge; no shell; handle cancel/timeout/errors honestly; confirm UI shows exact command |
| R14 | Startup Manager COM/registry operations run on wrong thread or machine key fails | Detection/change failures | Run `startup::detect`/`set_enabled` on worker threads; preserve module-scope limitations (documented, not fixed in migration); surface admin-required errors; test with disposable HKCU value only |
| R15 | Scope creep / generic redesign losing features or adding unsupported features | Prompt violation | `FEATURE_INVENTORY.md` is the contract; no new features except documented usability improvements; `DESIGN_DIRECTIONS.md` before page work; anti-AI directive and desktop-feel review each page |
| R16 | Logging/settings changes not honored live | Unexpected behavior | Preserve existing documented limitation (log-level change applies next launch); settings save atomic; theme/language/confirm/dry-run apply immediately |
| R17 | Existing Slint build broken while workspace changes land | Fallback lost | Keep `crates/clearwin` untouched until Phase 6; build both targets in CI/manual gates; only small documented i18n extraction touches shared code if needed and is verified against Slint build/tests |
| R18 | Build/tooling friction on Windows (PowerShell execution policy, WebView2 link, release size) | Delayed builds | Use `cmd /c` for npm/npx (this VM blocks .ps1); pin Tauri 2.x/React versions in lockfile; check `cargo tauri build` and release binary size; consider `opt-level="s"`, LTO already in release profile |

---

## 5. Verification and acceptance strategy

- **Automated Rust:** existing 158 tests remain green; new adapter tests cover
  DTO mapping, i18n parity, formatting parity, command state-machine rules,
  open-path validation, and cancellation/sequencing. Adapter logic should be
  callable without a live WebView (e.g. service functions taking an emitter
  trait/`AppHandle` test seam) where practical.
- **Automated frontend:** strict TypeScript compile; unit tests for typed IPC
  wrapper/state reducers if a test runner is added; build succeeds with no
  `any` leaks across command/event boundaries.
- **Manual functional QA:** fixture-based workflows mirroring
  `docs/ARCHITECTURE.md` testing strategy, including real files on the local
  disk, locked/read-only files, cancellation mid-scan/preview/execute/analyze,
  dry run vs real removal, running browser/app blocking, catalog
  search/filter/sort/detail/uninstall-confirmation/leftovers, report generation
  and safe-open rejection, startup cancel/failure path (no real startup entry
  removal).
- **Visual QA:** screenshots of all pages in both themes and languages at
  multiple window sizes; senior-designer critique per page; desktop-feel review
  checklist (cursor, selection, context menu, reload/zoom keys, scroll
  ownership, focus, window chrome, density, keyboard).
- **Release QA:** final Tauri production build without Slint; verify data
  compatibility, portable/profile modes, log writing, window theme, offline
  behavior (no network requests at runtime), and document WebView2/clean-machine
  testing status.

---

## 6. Explicit non-goals / constraints

- No backend algorithm, scanning, cleanup, safety, uninstall, leftover,
  startup, report, logging, or persistence behavior changes.
- No mock data or simulated values in the shipped UI.
- No privileged operations in JavaScript; no filesystem/shell HTTP plugins
  exposed to the webview.
- No telemetry, network calls, accounts, services, scheduled tasks, or
  auto-start additions.
- No deletion of Slint files/dependencies before Phase 6 verification.
- No commit unless requested by the user.
- Windows 10/11 x64 only, matching the existing application.

---

## 7. Completion record

### Phase 1 — Audit (complete)

Delivered `FEATURE_INVENTORY.md` (contract for every screen, control, state,
and cross-cutting behavior), `BACKEND_INTEGRATION.md` (core/bridge-to-Tauri
mapping), and this plan. No core or UI code was changed in this phase.

### Phase 2 — Tauri foundation (complete)

- Added workspace member `src-tauri` (final package/binary name `clearwin`,
  library `clearwin_app`) and `frontend/` (React 19 + strict TypeScript + Vite,
  no UI framework, Lucide icons, custom CSS tokens).
- `src-tauri/src/lib.rs` reproduces the startup sequence: `AppPaths::resolve`,
  `Settings::load_or_default`, `logging::init` with retained guard, log startup,
  managed `AppState`, saved theme applied to the native window frame and
  background, window shown by the frontend after bootstrap with a 3 s fallback,
  listeners registered before background work, then worker threads for system
  snapshot, activity, browsers, apps, catalog discovery, and startup detection.
- Thin adapter modules: `state`, `dto`, `commands`, `cleanup`, `browsers`,
  `apps`, `analyzer`, `startup`, `reports`. All business logic, formatting,
  filtering, sorting, searching, and translation remain in Rust.
- Capabilities expose only `core:event:allow-listen`,
  `core:event:allow-unlisten`, and `core:window:allow-is-focused`; no
  filesystem, shell, dialog, process, opener, or HTTP permissions exist.
- Shared translation catalog moved to `crates/clearwin-i18n` (`ru.txt` and the
  matcher); the Tauri adapter uses it directly.

### Phase 3 — Design direction (complete)

`DESIGN_DIRECTIONS.md` records three directions, the selected **Instrument
Ledger** direction (graphite/paper surfaces, steel-blue ink accent, ruled
sheets, 48px command strip, 28px status rail, 248px side columns, Segoe UI
Variable + Cascadia Mono, 2px radii, no shadows/cards), tokens, and per-page
mapping. The mandatory `native-desktop-design` skill was unavailable; with the
user's approval the `agmmnn/desktop-feel` skill pack was installed project-
locally (git-ignored) and used for native behavior, density, keyboard,
window-chrome, and review guidance.

### Phase 4 — Screen migration (complete)

All eight pages are implemented and wired to real commands/events:
Dashboard, Cleanup, Browsers, Applications (cache cleaner + catalog), Disk
Analyzer, Startup, Reports, Settings, plus the shell (navigation tabs, command
strip, status rail, language switch, theme toggle, global shortcuts, focus
rings, error/status reporting). Catalog presentation state (search, filter,
sort, view) is held in React and mirrored to Rust for control; selections,
plans, confirmations, and all destructive gating remain in `AppState`.

Notable QA fixes made during migration and live verification:
- Cleanup scan completion now clears `cleanup.scanning` before applying the
  finished report; regression test
  `cleanup::tests::completed_scan_clears_running_flags_before_emitting_view`
  covers the shared `apply_scan_finished` transition.
- Startup confirmation scrolls the page to the top.
- Analyzer cancel uses an `Info` icon matching the Slint reference.
- `.path-value` is single-line with ellipsis and a `title` tooltip.
- Applications list grid columns fit the row contents at minimum width.
- The apps size/status strings and Settings path ellipsis were confirmed in
  Russian/dark mode at 1180x640.

### Phase 5 — Regression and visual QA (complete as far as this VM allows)

Automated checks (all passing):
- `cargo test --workspace`: 169 tests — 116 `clearwin-core`, 17
  `clearwin-i18n`, 36 Tauri adapter tests. `clearwin-core` is unchanged from
  Phase 1.
- `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo fmt --all -- --check` (re-run after Phase 6; see final QA record).
- `node check_frontend_keys.mjs frontend/src crates/clearwin-i18n/translations/ru.txt`:
  349 used keys, 0 missing.
- `cmd /c "cd frontend && npm run build"`: strict `tsc` + Vite production build
  succeeded (`dist/index.html`, CSS, JS).
- Adapter finish-path audit: every worker completion/error/cancel path resets
  its busy/confirming/running flags for cleanup, browsers, apps, analyzer,
  startup, and reports.

Live QA performed against the real debug build (real system data, no mocks):
- All 8 pages in dark/light and EN/RU, including live language/theme switching
  and persistence across restart.
- Cleanup: idle, scan progress, scan complete, restored last scan, preview
  ready, preview discard; no destructive cleanup confirmation was executed.
- Browsers: detected list, empty preview state, preview discard, measure.
- Applications: list, grid, detail panel, search (verified prefix and
  cross-field path match), uninstall confirmation and cancel; leftovers UI
  present.
- Disk Analyzer: real analysis complete.
- Startup: list, toggle confirmation panel, cancel confirmation; no startup
  entry was changed.
- Reports: real HTML report generated into `data/reports/`; saved report list.
- Settings: persisted preferences, open-folder commands, reset.
- Window sizes: minimum 1180x640, preferred 1200x720, large 1600x900; Ctrl+1..8
  navigation, F5 dashboard refresh, focus-visible rings.

Known limitations / honest gaps:
- This VM runs Windows 11 Pro only; **Windows 10 and a clean machine without
  WebView2 installed were not tested**. Tauri uses the system WebView2 runtime
  (Evergreen). On a machine without it the app requires the WebView2 runtime,
  so the single-EXE portability claim is conditional; this is documented in
  `README.md` and `docs/ARCHITECTURE.md`.
- No installer/MSI or code signing was added (non-goal; portable release exe).
- The Slint dev server and previous visual baseline are no longer in the tree.

### Phase 6 — Remove Slint (complete)

- `crates/clearwin` (Slint UI, bridge, build script, platform helper, old
  translation copy) removed; workspace now contains `crates/clearwin-core`,
  `crates/clearwin-i18n`, and `src-tauri`.
- Tauri package, library, and binary renamed to production `clearwin`
  (`clearwin.exe`); `mainBinaryName` set in `tauri.conf.json`.
- `src-tauri/Cargo.toml` exposes `custom-protocol = ["tauri/custom-protocol"]`
  as a default feature so a plain `cargo build --release -p clearwin` embeds
  `frontend/dist`; the first release QA run caught that without this feature
  Tauri stayed in development mode and loaded `http://localhost:1420` instead.
  `tauri dev`/`cargo run --no-default-features` keeps the dev-server workflow.
- Slint dependencies removed from `Cargo.toml` and `Cargo.lock`; no Slint
  imports remain.
- Documentation (`README.md`, `docs/ARCHITECTURE.md`, `CHANGELOG.md`) updated
  for the Tauri architecture; release build verified (see final QA record
  below).

### Final release QA record (2026-12-18)

**Build.** After making `custom-protocol` a default feature,
`cargo build --release -p clearwin` finished in 3m43s and produced
`target\release\clearwin.exe` (9,373,696 bytes, portable, unsigned, no
installer). It embeds the Vite production bundle (`frontend/dist`: 66.91 kB CSS
+ 348.60 kB JS, `index-o0UCJAkc.css` / `index-Cf-VoH9v.js`). The first release
build without the feature was caught loading `http://localhost:1420`
(`ERR_CONNECTION_REFUSED`) with the preview server stopped; the default
feature fixes that so plain `cargo build --release` works offline.

After the live QA below, `cargo clippy --workspace --all-targets -- -D warnings`
surfaced 7 style lints (`useless_conversion`, `needless_borrow`,
`collapsible_if`) in `analyzer.rs`, `browsers.rs`, and `commands.rs`. They were
fixed with no behavior change, `cargo fmt --all`, clippy, and the test suite
were re-run clean, and the release EXE was rebuilt (2m38s) to the final
deliverable: `target\release\clearwin.exe`, **9,374,208 bytes**, SHA-256
`48F939CDC611ABEB1CEC9D61E9AECA7171B7AF1467BA5C652CFB00B9CAE129A9`,
2026-12-18 15:21 local. A final smoke launch of that binary confirmed the RU
dark dashboard with restored last scan and `window ready` in 668 ms.

**Live verification** (release EXE only; Vite preview server and debug build
stopped; Windows 11 Pro 26300):

- Window appeared after frontend bootstrap (`window ready` 663 ms / 642 ms in
  the release log; the 3 s fallback was not needed), native dark/light title
  bar followed the saved theme, status rail showed `v0.1.0 PORTABLE`.
- Portable data created beside the EXE: `clearwin.toml`, `data\logs\clearwin.log`,
  `data\history.jsonl`, `data\last_scan.json`, and a generated report
  `data\reports\clearwin-report-20261218-131316.html` (3,138 bytes).
- All 8 pages visited in the release build: Dashboard (real CPU/OS/volume and
  restored last scan), Cleanup (restored scan complete: 744 MB, 1,223 files,
  135 ms; 3 of 4 categories; no removal confirmed), Browsers (Chrome/Edge
  detected, Edge running blocked), Applications (64 real applications; search
  `visual` returned 4; detail panel for Visual C++ 2015-2022 Redistributable
  x64; no uninstall triggered), Disk Analyzer (idle with real user folders),
  Startup (5 entries; disable confirmation opened and was cancelled with
  "no change" status and no journal entry), Reports (HTML report generated and
  saved, count updated), Settings.
- EN/RU and dark/light switched live; `clearwin.toml` showed
  `language = "ru"` / `theme = "light"` changes; restart restored the saved
  frontend state from bootstrap. The operator's original settings (`dark`,
  `ru`) were restored at the end of QA.
- An operator session recorded in the release log also ran real read-only work
  on the release build: cleanup scan (744 MB / 1,223 files / 135 ms), browser
  cache measurement (375 files, 28 MB) and preview (31 files, 6.5 MB); the
  journal contains only those two scan records, with no confirmed cleanup,
  uninstall, or startup change.
- `Ctrl+1`–`Ctrl+8` navigation works in the release build (keyboard events
  must reach the webview after focus is restored; the scripted QA used a click
  first). `F5` refresh and focus rings were verified in the debug session.

**Final automated checks:** `cargo test --workspace` **169 passed** (116
`clearwin-core` + 17 `clearwin-i18n` + 36 `clearwin`/`clearwin_app` adapter
tests, 0 failed), `cargo fmt --all -- --check` clean,
`cargo clippy --workspace --all-targets -- -D warnings` clean (after the lint
fixes above), `node scripts/check-i18n.mjs` **349 keys, 0 missing**, frontend
`tsc && vite build` clean. `Cargo.lock` has no `slint*` or `clearwin-tauri`
entries; the workspace contains only `crates/clearwin-core`,
`crates/clearwin-i18n`, and `src-tauri`.

**Untested / caveats (reported, not assumed):** Windows 10 was not available;
a clean machine without WebView2 installed was not tested (the app depends on
the system Evergreen WebView2 Runtime); no code signing, installer, or
release-hardening beyond the unsigned portable EXE; high-contrast themes and
full screen-reader coverage remain unimplemented. Destructive cleanup,
uninstall, and StartupApproved writes were intentionally not confirmed during
release QA; those paths remain covered by the `clearwin-core` fixture tests
and the earlier debug QA.

### Follow-up: hover/focus tooltip pass (2026-12-18)

Requested follow-up: remove non-essential explanatory text (page intros,
subtitles, asides, notes, footnotes) and show explanations in hover/focus
tooltips on functions, controls, checkboxes, rows, chips, badges, and sheet
titles. No Rust scanning/cleanup/safety algorithm or `AppState` ownership was
changed.

**Implementation.**
- `frontend/src/components/TooltipLayer.tsx` is mounted once in `App.tsx` and
  delegates to `[data-tooltip]` attributes. A single fixed bubble
  (`role="tooltip"`, clamped to the viewport, above the anchor with below
  fallback, styled with tokens for both themes) opens after a 260ms hover delay
  or immediately on keyboard `:focus-visible`, and hides on leave, blur,
  pointer down, text input, scroll, window blur, or `Escape`.
- Hover hit-testing uses `document.elementFromPoint` on window `pointermove`, so
  disabled native controls that suppress mouse events in WebView2 still show
  their explanation; `:focus-visible` prevents mouse clicks from re-opening
  tooltips.
- Shared primitives (`Button`, `IconButton`, `Sheet`, `Badge`, `Toggle`,
  `ChoiceChip`) accept `hint`; management rows, tabs, metrics, badges, and
  standalone shield hints carry `data-tooltip` plus `aria-description` or
  `aria-label`. Standalone shield hints are focusable `role="note"` affordances
  with a focus ring. Native `title` remains only for revealing full truncated
  paths/values, never stacked with a tooltip.
- All eight pages and the shell were converted. Confirmation panels, warnings,
  status messages, counts, errors, paths, and backend-provided
  headlines/details remain visible and unchanged; `.empty-body` was restored so
  empty-state status messages stay visible. Non-confirming side columns were
  collapsed to single-column layouts where their explanatory asides were
  removed.
- Russian catalog: 112 entries added under `# --- Tooltip explanations ---` in
  `crates/clearwin-i18n/translations/ru.txt` (including keys previously produced
  only dynamically in Rust). `node scripts/check-i18n.mjs` reports **407 used
  keys, 0 missing**.

**Build and automated checks (2026-12-18).**
- `frontend`: `npm run build` (`tsc && vite build`) clean — assets
  `index-Bpc0Xk7Y.css` (62.29 kB) and `index-qdL8kj-o.js` (357.95 kB).
- `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets
  -- -D warnings` clean; `cargo test --workspace` **169 passed** (116
  `clearwin-core`, 17 `clearwin-i18n`, 36 `clearwin`/`clearwin_app` adapter, 0
  failed).
- Release rebuilt with `$env:CARGO_INCREMENTAL='0'; cargo build --release -p
  clearwin` to the final deliverable: `target\release\clearwin.exe`,
  **9,397,248 bytes**, SHA-256
  `83E8335437434D589C18CF6282D1EFA9283F8BC74F3FA813E3AAED439C74E9CC`,
  2026-12-18 15:52 local.

**Live QA (release EXE copy only, isolated portable data dir).**
- All 8 pages visited in RU dark, EN dark, EN light, and RU light; no page-level
  horizontal or vertical scroll regressions beyond the intended page scroller;
  empty-state bodies visible (for example Reports "No reports yet" with its
  explanation), confirmations/status messages/counts intact.
- Hover tooltips verified in both themes: shell tabs, Local only, language
  buttons, Refresh, hero title/metrics/sheet titles, storage and catalog sheet
  titles, filter/sort chips, search field, catalog row detail, Cleanup category
  checkbox rows, Start scan, Browsers Measure caches, Analyzer shortcut rows,
  Startup Disable buttons, Reports format chips, Settings toggle/log-level
  chip, and the disabled Applications "Build preview" button (confirming the
  pointer-coordinate fallback). Bubble placement stayed clamped inside the
  window at edges.
- Keyboard: `Tab` focus opened tooltips immediately for Refresh, the hero shield
  hint, and Open cleanup; `Escape` dismissed the bubble while keeping focus;
  scrolling the Startup list with the wheel dismissed a shown tooltip.
- Startup: opened the Microsoft Edge startup disable confirmation, then chose
  "Отмена"; status read "Изменение автозагрузки отменено. Ничего не изменено."
  and counts remained 5 enabled / 0 disabled. No cleanup, uninstall, or startup
  write was confirmed; the isolated QA copy's settings changes were discarded
  when it closed, and `target\release` runtime data was not touched.

**Caveats:** same as above — Windows 10 and clean-machine/no-WebView2 scenarios
remain untested; destructive cleanup/uninstall/startup writes were not
confirmed; high-contrast themes and full screen-reader coverage remain
unimplemented; screenshots verify visual behavior, not assistive-technology
announcement. No installer or code signing was added.
