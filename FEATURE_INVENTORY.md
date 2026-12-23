# ClearWin — Feature Inventory (Slint → Tauri 2 Migration Checklist)

Status: **Complete — all items migrated to Tauri 2 + React and verified**
(Phases 4–5; Slint removed in Phase 6). The inventory below was written in
Phase 1 from the Slint application and is kept as the behavior contract. Every
item exists in the Tauri adapter (`src-tauri/`) and React frontend (`frontend/`)
with the same behavior, data sources, safety gating, and localization.
Evidence: adapter unit tests (36), workspace tests (169 total at Phase 6:
116 core + 17 i18n + 36 adapter), frontend strict TypeScript build, i18n key
checker (407 keys, 0 missing after the tooltip pass), and
live visual/functional QA across all 8 pages in dark/light, EN/RU, minimum and
large window sizes. Tauri intentionally uses native Windows decorations and the
"Instrument Ledger" design direction (`DESIGN_DIRECTIONS.md`) for visual
treatment; all information, actions, states, and enablement rules are preserved.
The 2026-12-18 follow-up moved non-essential explanatory prose into hover/focus
tooltips (plus 112 Russian catalog entries); labels, confirmations, warnings,
status/error text, counts, paths, and empty-state bodies shown by this inventory
remain visible and authoritative.

Verification notes:
- The Tauri frontend holds only presentation state (`page`, catalog
  search/filter/sort mirror and list/grid view, scroll/focus); authoritative
  state remains in Rust `AppState` behind typed commands and domain events.
- `clearwin-core` is unchanged; the Tauri adapter is a thin layer over it.
- Native frame theme uses Tauri's window theme API; the window starts hidden so
  the first painted frame matches the saved theme, with a 3 s visibility
  fallback.
- `ui/` and Slint source references in the historical sections below describe
  the Phase 1 baseline, not the final tree. The final tree is documented in
  `README.md` and `docs/ARCHITECTURE.md`.

---

## 1. Application shell & cross-cutting features

### 1.1 Window

- [x] Native window titled **ClearWin**, preferred size **1200×720**, minimum
      **1180×640**, background matches theme, default UI font `Segoe UI` 13px
      (Tauri port uses native Windows frame/title bar; no custom frameless bar).
- [x] Native frame theme follows saved appearance (dark/light) at startup, on
      live theme change, and after reset (Tauri window theme API; verify
      Windows 11 dark title bar).
- [x] Window opens with main content immediately; system capture, browser/app
      detection, catalog discovery, and startup detection run on worker threads
      (no blocking UI).
- [x] No tray, native menu, notifications, auto-start, updater, or extra
      windows (existing app has none; do not add).
- [x] Minimum-size layout keeps two-column pages and safety panels readable;
      content scrolls per page (scroll container is the page, not the whole
      window; custom slim scrollbar is desktop-styled, dark-mode aware).

### 1.2 Global navigation and shell layout

- [x] Left sidebar width **232**, background `sidebar`, 1px right border.
  - [x] Brand: 32×32 accent tile with shield icon, **ClearWin** (14/650),
        **Safe Windows cleanup** (10 muted).
  - [x] Section label **MAIN** and nav items (icon + label, height 36):
        **Dashboard** (0), **Cleanup** (1), **Browsers** (2),
        **Applications** (3).
  - [x] Section label **TOOLS** and nav items: **Disk Analyzer** (4),
        **Startup** (5), **Reports** (6).
  - [x] Footer safety note: shield icon + **Local by design** (11/600) and
        **No telemetry, accounts, or background service.** (10 muted).
  - [x] Nav item **Settings** (7).
  - [x] Footer: **v{appVersion}** + badge **PORTABLE** (accent) or
        **INSTALLED** (muted) reflecting portable mode.
  - [x] Selected nav item: accent-soft fill, 2×13px accent bar at left, icon
        accent, text 12/600; tabs have `role=tab`, selected state, focus ring;
        Space/Return activate.
- [x] Page header / top bar height **48**, background `bg`, bottom border:
  - [x] Breadcrumb **ClearWin / {Page title}** (titles: Dashboard, Cleanup,
        Browsers, Applications, Disk Analyzer, Startup, Reports, Settings).
  - [x] Right: accent dot + **Local only** (10 muted), vertical divider,
        compact **EN/RU/UK** language switch, theme toggle icon button
        (sun in dark / moon in light, label **Toggle theme**).
  - [x] Language switch: segmented EN (a11y label English) / RU (a11y label
        Русский), height 28; role radio-group label **Language**, segments role
        radio-button, keyboard Left/Right/Space/Return; changes
        `language`, persists, and re-renders the entire UI immediately.
  - [x] Theme toggle: flips `dark-theme`, calls theme-changed, persists;
        bridge remains source of truth and writes back `dark-theme`.
- [x] Global shortcuts (active while inside app, bubbles from focused
      controls): **Ctrl+1..8** → pages 0..7; **F5** → refresh live system data
      (same as Dashboard Refresh / `refresh-requested`). Unhandled keys are
      rejected/ignored. Do not intercept standard text editing keys inside
      inputs. Follow `desktop-keyboard` skill (Windows uses Ctrl, not ⌘).
- [x] Global status banner (rendered in Settings status card in current UI;
      status message/error states also set by all callbacks):
      - [x] `status-message` non-empty displays banner with success/error
            styling (danger-soft/danger border + info icon vs accent-soft/accent
            border + check icon); `status-is-error` switches style and color.
      - [x] All bridge `report_error` / `persist` success messages must still
            appear (errors visible; success statuses like "Theme saved.",
            "Preview discarded. Nothing was removed.", etc.).
- [x] Routing: page state 0–7; switching pages unmounts previous page (so
      page-local scroll/focus resets); no URL routing. Pages with explicit
      **Dashboard** footer button: Analyzer, Startup, Reports (→ page 0).
      Dashboard hero button **Open cleanup** → page 1.
- [x] Page content layout baseline: padding **32**, vertical gap **24**;
      cards surface/border radius 10 padding 20–24; two-column side panels
      fixed width **248**; standard control height 36 (compact 30, large 40);
      radii 10 panel / 8 inner rows / 6 controls; 1px borders; no gradients,
      glass, or drop shadows.

### 1.3 Themes and design tokens to preserve / adapt

- [x] Both **dark** and **light** themes deliberately designed (dark is not an
      inversion). Current reference palette (dark | light):
  - bg `#0e1013 | #f3f4f6`; sidebar `#12151a | #eceef1`;
    surface `#161a1f | #ffffff`; surface-raised `#1c2128 | #f6f7f9`;
    hover `#232a33 | #e8ebef`; track `rgba(255,255,255,.07) | rgba(20,25,34,.07)`.
  - border `rgba(255,255,255,.08) | rgba(20,25,34,.10)`;
    border-strong `rgba(255,255,255,.15) | rgba(20,25,34,.17)`.
  - text `#eef0f3 | #171b21`; text-secondary `#c2c8d0 | #4c545f`;
    text-muted `#858d99 | #7a828e`.
  - accent `#93a9c6 | #3e5c7c`; accent-strong `#aec1d8 | #2f4864`;
    accent-text `#0d141d | #ffffff`;
    accent-soft `rgba(147,169,198,.14) | rgba(62,92,124,.09)`.
  - danger `#d98984 | #a84843`; danger-strong `#e6a29d | #8f3a36`; danger-text `#1d0f0e | #ffffff`;
    danger-soft `rgba(217,137,132,.13) | rgba(168,72,67,.08)`.
  - warning `#d3a75f | #8a611b`; warning-soft `rgba(211,167,95,.13) | rgba(138,97,27,.09)`;
    info `#8fb4dd | #356089`; info-soft `rgba(143,180,221,.13) | rgba(53,96,137,.08)`.
  - Radius scale 10/8/6; spacing steps 4,8,12,16,20,24,32,40,48; type scale
    micro 9, caption 10, small 11, body 12, lead 13, heading 14, subhead 18,
    metric 20, title 22, stat 24, display 28; mono `Cascadia Mono`.
- [x] Accent marks selection, primary action, focus; rows neutral; semantic
      colors only for status/meaning. Focus-visible rings 2px accent with
      control radius; disabled opacity .5; hover/pressed transitions in
      current UI 80–140ms (respect reduced motion).
- [x] Icons are 24×24 stroke paths (current SVG path data in `icons.slint`:
      shield, dashboard, scan, trash, globe, grid, disk, bolt, sliders,
      refresh, arrow-right, folder, check, info, cpu, memory, clock, file,
      arrow-up, power, search, sun, moon); Tauri port uses Lucide selectively
      with matching tone/weight; no emoji, no decorative icons beside every label.

### 1.4 Settings (`SettingsPage`)

- [x] Page header: eyebrow **PREFERENCES**, title **Settings**, subtitle
      **Local preferences, stored in a plain TOML file you can inspect and move.**
- [x] Status banner as above when `status-message` present.
- [x] **Appearance** card: subtitle **ClearWin uses its own theme and never
      changes your Windows theme.** Theme options **Dark** / **Light** as
      selected preview cards (48×48 preview swatch with mini bars, label,
      check circle when selected); selecting calls `theme-changed(dark)`;
      selected state comes from backend `dark-theme`.
- [x] **Language** card: subtitle **Interface language. The journal and reports
      keep the language they were recorded in.** Choice chips **English**,
      **Русский**, **Українська**; selected from backend `language`
      (`en`/`ru`/`uk`); click calls `language-changed("en"|"ru"|"uk")`.
- [x] **Safety & confirmations** card: subtitle **Cleanup always requires a
      preview that you build and review first.**
  - [x] Toggle **Confirm before deleting** (description: **Add a final approval
        card after the preview. When off, choosing Remove permanently starts
        deletion immediately.**) — checked=`confirm-before-delete`; toggled sends
        new boolean via `confirm-changed`.
  - [x] Toggle **Start cleanups in preview mode** (description: **Recheck every
        planned file through an open handle and report what would be removed,
        without deleting anything.**) — checked=`dry-run-default`; sends
        `dry-run-changed(!checked)`/new value.
  - [x] Info strip: **A preview is always required. Approved files are deleted
        permanently; the Recycle Bin is never used.**
- [x] **Diagnostics** card: subtitle **Local logs help diagnose filesystem
      permission and locked-file issues.**
  - [x] Label **Log level**, helper **Changes take effect after restarting
        ClearWin.** Choice chips in 2×2 grid: **Errors** (`error`),
        **Warnings** (`warn`), **Normal** (`info`), **Verbose** (`debug`);
        selected from `log-level`; click calls `log-level-changed(key)`;
        backend persists and status says restart required.
  - [x] **Log folder** row: displays `log-dir` and button **Open logs** (folder
        icon) → `open-log-folder`.
- [x] **Data & portability** card: subtitle **Everything ClearWin stores stays
      on this computer.**
  - [x] **Configuration file** row: folder icon, badge **PORTABLE** if portable
        else **USER PROFILE**, path `config-file`, compact **Open** button →
        `open-config-folder`.
  - [x] **History, reports, and logs** row: disk icon, path `data-dir`, compact
        **Open** button → `open-data-folder`.
  - [x] Portable paragraph: portable → **Portable mode is active: ClearWin
        writes settings and logs next to the executable, so the whole folder can
        move to a USB drive.**; otherwise → **The executable folder is read-only,
        so ClearWin stores settings in your roaming profile and data in your
        local profile.**
- [x] **About ClearWin** card: shield tile, **ClearWin**, **A safety-first,
      portable Windows cleaner**, info rows **Version**/app-version,
      **Build**/build-profile (Debug/Release), **License**/MIT, **Network
      access**/None required, **Telemetry**/None.
  - [x] Divider + **Reset returns every preference to its safe default. No
        files or logs are deleted.** + button **Reset settings** →
        `reset-settings`; bridge restores `Settings::default()`, reapplies
        theme/language/translation, saves, status "Settings reset to safe
        defaults.".
- [x] Settings persistence errors shown in status banner; every successful
      setting save emits its existing success message.

### 1.5 Localization

- [x] English, Russian, and Ukrainian, runtime switch with no restart; language
      persisted in `[appearance] language`.
- [x] All static UI text translated from the `ru.txt` and `uk.txt` catalogs
      (`English ||| Russian` / `English ||| Ukrainian`; missing entries fall
      back to English).
- [x] All dynamic Rust strings (counts, bytes, durations, skip reasons,
      selection summaries, statuses, headlines, errors, warnings, pending
      confirm texts, sample captions, etc.) translated with the existing exact
      + `{}` template reverse-matcher, including Russian and Ukrainian plural
      forms and locative/genitive adjustments, path-safe captured values,
      comma/and list handling. Journal/report records and generated reports
      remain untranslated audit records.
- [x] Language change updates every visible page including already-loaded
      data/rows (backend re-emits translated views or equivalent in Tauri).

### 1.6 Shared control & component inventory

- [x] **PrimaryButton** (height 36, compact 30, label, disabled, accent fill,
      accent-text, hover accent-strong, pressed opacity .86, focus ring, role
      button, Space/Return).
- [x] **DangerButton** (danger fill, danger-text, hover danger-strong,
      disabled, focus ring, role button).
- [x] **SecondaryButton** (transparent/border, optional icon, compact variant,
      disabled, focus ring).
- [x] **IconButton** (32×32, icon, accessible label, muted tone, hover/pressed,
      disabled).
- [x] **NavItem** (selected/active state, icon, role tab).
- [x] **Card** (title, optional subtitle, padding 20 default, optional raised
      surface, 1px border, radius 10).
- [x] **PageScroll** (vertical scroll with slim themed scrollbar/thumb).
- [x] **PageHeader** (eyebrow uppercase accent, title 28/600, subtitle 12 muted
      wrap max width 720).
- [x] **SettingRow** (title 12/550, description 11 muted, right control).
- [x] **ToggleSwitch** (40×24 track, 18px knob, checked accent, label,
      role switch, Space/Return).
- [x] **Badge** (uppercase label 9/600; tone/fill variants accent, muted,
      warning, info; translated).
- [x] **UsageBar** (4px track, fill accent normally / danger when value > 0.9,
      animated width 300ms or reduced-motion equivalent).
- [x] **Divider** (1px border).
- [x] **InfoRow** (label 11 muted left, value 11/550 right elided).
- [x] **Bullet** (16px check/info circle tile + text 11 secondary; positive vs
      warning tone).
- [x] **EmptyState** (48px icon tile, title 13/550, body 11 muted, centered).
- [x] **ChoiceChip** (height 30, selected accent-soft + accent border/accent
      text, role radio-button/checkable, keyboard Space/Return; used as filters,
      sort, language, log level, report format, List/Grid view).
- [x] **LanguageSwitch** (segmented EN/RU/UK, role radio-group, keyboard).
- [x] **TextField** (height 36, optional search icon, focus accent border,
      placeholder translated, accessible label = placeholder, emits on edit;
      used for catalog search).
- [x] **FocusRing** behavior on all interactive controls (`:focus-visible`),
      hover/pressed states, disabled states; Space/Return activation where
      currently supported.
- [x] **AppGlyph/Icon** (app icon in rounded track tile; placeholder grid icon
      when icon unavailable; retains aspect ratio, never stretches).
- [x] **ThemeOption preview** (dark/light preview swatch for Settings).

### 1.7 Data, persistence and safety invariants (cross-cutting checks)

- [x] Uses existing `clearwin-core` paths/store formats: `clearwin.toml`,
      `data\last_scan.json`, `data\last_cleanup.json`, `data\history.jsonl`,
      `data\reports\clearwin-report-*`, `data\logs\`, portable vs per-user
      fallback.
- [x] No mock/simulated data; every value comes from Rust/core.
- [x] Destructive operations guarded in Rust and UI: preview required,
      confirmation per settings, dry-run mode, permanent deletion (no Recycle
      Bin), explicit approval; no privileged JS filesystem/registry access.
- [x] Overlap/busy rules and selection invalidation preserved (see
      `BACKEND_INTEGRATION.md` §3.1).
- [x] Existing journal/report language, timestamps, escaping, caps preserved.
- [x] No network/telemetry; offline by design.

---

## 2. Dashboard (`DashboardPage`)

Purpose: factual overview of the PC and entry point to cleanup.

- [x] Header: eyebrow **OVERVIEW**, title **Dashboard**, subtitle **A factual
      overview of this PC. Nothing changes without your approval.**; secondary
      button **Refresh** (icon refresh, min width 116, label **Refreshing…**
      while refreshing, disabled while refreshing) → dashboard refresh (F5).
- [x] Hero card:
  - [x] Eyebrow **CLEANUP** with accent dot, headline **See what can be safely
        reclaimed**, subtitle **Scan approved temporary locations and caches,
        measure recoverable space, then review every item before anything is
        removed.**
  - [x] Metrics: **Recoverable** (`reclaimable-text`), **Files found**
        (`detected-files-text`), **Last scan** (`last-scan-text`).
  - [x] Primary button **Open cleanup** → navigate to Cleanup page.
  - [x] Right safety column (248): shield tile, **Safety first**, **Policies
        enforced by the core engine — not just the interface.**, bullets:
        **Only approved cleanup locations**, **No registry cleaning, ever**,
        **Preview and confirm before delete**, **Personal folders are protected**.
- [x] **Storage** card: title **Storage**, subtitle **Live capacity of every
      detected volume**.
  - [x] Empty state when no volumes: **No volumes detected** + **ClearWin could
        not read volume information. Try Refresh.**
  - [x] Volume rows: mount point, volume name (if different), kind badge
        (HDD/SSD/Disk) + **REMOVABLE** warning badge when removable; right text
        **{free} free of {total}**; usage bar (used percent); footer file system
        (or **Unknown filesystem**) and **Running low on space** when ≥90% else
        **Healthy capacity**.
  - [x] Multi-volume summary: divider, **All fixed volumes**, total
        `fixed-storage-text` (non-removable only), fixed usage bar, note
        **Removable drives are listed above but excluded from this summary.
        ClearWin reads capacity only — it does not index personal files here.**
- [x] **This system** card: title **This system**, subtitle **Reported by
      Windows at capture time**; info rows **Operating system**, **OS version**,
      **Computer**, **Processor**, **Cores**, **Memory** (+ usage bar),
      **Uptime**; divider + refresh icon + **Values refresh on demand**.
- [x] **Recent activity** card: title **Recent activity**, subtitle **A local
      journal of scans and cleanups. Never uploaded.**; empty state clock icon
      **No activity yet** + **Completed scans and cleanups appear here. Removal
      always starts from a reviewed preview.**; otherwise rows with status dot
      (accent success / danger failure), title, optional detail, right relative
      time; last 6 entries from journal on startup and refresh.
- [x] Footer note: shield + **ClearWin inspects only approved temporary
      locations. Windows, Program Files, and personal folders are protected by
      policy.**
- [x] Data refresh behavior: initial worker refresh on startup; `refreshing`
      flag prevents overlap; disk/memory percentages from real `SystemSnapshot`;
      last scan summary restored from `ScanStore` (or reset text **Rescan
      needed** after cleanup, **Never** before scan).

---

## 3. Cleanup (`CleanupPage`) — unified scan + cleanup workspace

Purpose: scan approved categories, select, validated preview, confirm, execute
(dry run or permanent), review report.

### 3.1 Header and mode actions

- [x] Header: eyebrow **CLEANUP**, title **Cleanup**, subtitle **Scan, review,
      and clean in one place. Nothing is removed without your approval.**
- [x] Action buttons by state:
  - [x] scanning: **Cancel scan** (secondary, info icon) → `cancel-scan`.
  - [x] cleanup planning: **Cancel preview** → `cancel-preview` (sets cancel
        flag with cancelling UI, not discard).
  - [x] cleanup running: **Cancel cleanup** → `cleanup-cancel`.
  - [x] has plan and not confirming: **Discard preview** → `cancel-preview`.
  - [x] has scan result and no cleanup mode: **Scan again** (refresh icon) →
        `start-scan`.
  - [x] idle: primary **Start scan** → `start-scan`.

### 3.2 Main status/preview card

- [x] Status line: dot tone + status text (`scan-status`/`cleanup-status`) +
      category progress when present; right badge **DRY RUN** (info) or
      **PERMANENT** (warning) when has-plan/running/has-report and applicable.
- [x] Headline (22/600) and detail (12 muted) switch between scan and cleanup
      mode (derived: cleanup mode when planning, running, has-plan, has-report,
      or confirming).
- [x] Metrics: total (label **Selected** cleanup / **Validated so far** while
      planning / **Measured so far** scanning / **Recoverable** scan results),
      files (label **Files** / **Files so far** / **Files found**), duration
      (**Duration**); while handling results also show right column **Selected**
      with selected total, selected file count and primary **Clean selected**
      (disabled until `cleanup-selected-count > 0`) → preview request.
- [x] Progress block visible while scanning, planning, or running: progress bar
      (0–1), current path/category line, skipped-items warning while running
      (from `cleanup-skipped-text`).
- [x] Selection summary line (`cleanup-selection`) when results/planning/plan/
      running; sensitive-category warning note (`cleanup-sensitive-note`) when
      sensitive categories are selected:
      **Includes sensitive categories: {titles}. They can contain private data;
      review them separately.** (localized).
- [x] Category selector visible when idle or scan results mode:
  - [x] Title **Scan results** (results) / **Categories** (idle); description
        **Select the categories to clean. Safe categories start selected;
        sensitive categories start off.** (results) or **ClearWin measures these
        approved locations only.** (idle).
  - [x] Built-in safe categories cover user temp, Windows temp, Explorer
        thumbnail/icon cache, and NVIDIA/AMD/Intel driver shader caches; crash
        dumps are marked sensitive. Built-in category roots are exact approved
        cache/temp leaves only.
  - [x] Category rows: title, description, note, skipped note, safety badge
        (**SAFE**/**SENSITIVE**), size, file count, selected checkbox; only
        togglable when selector enabled and category present; whole row is
        checkbox role with keyboard Space/Return. Selected rows accent-soft
        background; non-present/unmeasured badge **NOT FOUND**/**NOT MEASURED**;
        sensitive icon info/warning; unselectable row shows check/info icon
        instead of checkbox. `present`/`measured` distinction preserved.
  - [x] Note when results: **Sensitive categories can contain private data and
        are never selected automatically.**; when idle: **Only approved
        temporary locations are measured. Every file is checked again before
        removal.**
- [x] Plan/report summary visible when has-plan or has-report:
  - [x] Title **Preview breakdown** / **Preview result** (dry-run report) /
        **Cleanup result** (permanent report); description **These files passed
        the safety checks. Nothing has been removed yet.** or **Persisted
        locally in data\last_cleanup.json. No file list is uploaded or retained
        in the report.** (localized path text).
  - [x] Summary rows per category: icon, title, SENSITIVE badge if applicable,
        note (e.g. skipped count), file count, size (— when absent, **Not on
        this PC** note muted; skipped notes warning), present flag handling.
  - [x] Sample paths block: caption (e.g. **Showing 8 of N files in this
        preview:** / **All N files in this preview:**) + monospace list of up to
        8 real candidate paths (display path) when samples present.
  - [x] Skipped reasons text (`preview skipped N items: ...`; includes
        truncation suffix when plan reached 200k file limit) and plan truncation
        disclosure.
  - [x] Decision block when has-plan and not confirming: title **Preview mode
        is on** (dry-run default) or **Permanent deletion**; explanation text
        depending on dry-run-default and confirm-before-delete; buttons
        **Discard** (secondary) + **Run dry run** (primary, enabled
        `cleanup-can-remove`) or **Remove permanently** (danger, enabled
        `cleanup-can-remove`) → `cleanup-request-confirm`.
  - [x] Inline confirmation block when confirming (danger-soft panel): icon
        info, title **This action cannot be undone**, text **Files are removed
        permanently and are not moved to the Recycle Bin.**, buttons **Cancel**
        → `cancel-confirm`, danger **Delete permanently** → `confirm`. Confirm
        headline from Rust: **Remove {count} files permanently?** and detail
        **{bytes} from {categories} categories. This cannot be undone and files
        are not moved to the Recycle Bin.**
  - [x] When has-report: suggestion **Run a new scan to measure what remains.**
        + primary **Scan again** → `start-scan`.
- [x] Footer note: shield + **Cleanup is deny-by-default: approved roots only,
      no reparse traversal, and no removal without an explicit preview and
      approval.**

### 3.3 Cleanup states and transitions (checklist)

- [x] Idle initial state: status READY, headline **Ready to scan**, detail
      **ClearWin inspects approved temporary folders and caches only.**, default
      selected categories (safe categories selected, sensitive off), last scan
      results restored if `last_scan.json` exists.
- [x] Start scan: clears old plan, sets scanning flags/status/headline/detail,
      progress events update category/path/total/files/category-progress; scan
      completion persists `last_scan.json`, appends scan journal record, updates
      dashboard and category sizes; cancelled scan keeps partial measurements
      and shows cancelled state; new scan clears preview.
- [x] Cancel scan: sets cancel flag, shows **CANCELLING** state and **Stopping
      the scan…** copy "Finishing the current file, then keeping every
      measurement taken so far."
- [x] Selection toggle: blocked during cleanup busy; unknown id ignored; clears
      preview, resets cleanup UI, updates selection summary/status
      **Category selection changed. Build a new preview before removing
      anything.**
- [x] Preview: requires non-empty selection and no scan/cleanup busy; blocks
      during running; sets planning UI; progress events; on finish stores
      in-memory `CleanupPlan` (not persisted), shows summary/samples/skip/truncation,
      enables removal only if plan non-empty (`cleanup-can-remove`), cancelled
      planning cannot execute.
- [x] Cancel preview while planning: sets cancel flag and cancelling text
      **Finishing the current file. Nothing has been removed.**; when not
      planning: discards plan, restores overview/idle, status **Preview
      discarded. Nothing was removed.**
- [x] Request confirm: refused while busy/scanning; requires plan with
      `total_files > 0`; if `dry_run_by_default` or `!confirm_before_delete`
      starts cleanup immediately; otherwise shows inline confirmation; status
      **Review the confirmation. Nothing is removed until you approve it.**
- [x] Confirm: takes plan and starts `cleaner::execute` with `dry_run` from
      settings at that moment; cancel-confirm returns to plan with status
      **Deletion cancelled. Nothing was removed.**
- [x] Running cleanup: shows progress, current path, skipped text, cancelling
      state **Finishing the current file. Files already removed stay removed.**;
      real cleanup appends journal, saves `last_cleanup.json`, and if real
      removal with files>0 clears `last_scan.json`/dashboard totals and shows
      rescan-needed state; dry run keeps scan, report flagged dry run; cancelled
      report shows partial totals and cancelled flag.
- [x] Report view: summary rows from `CleanupReport` with per-category files,
      size, skipped notes; dry-run/permanent badge; category selector remains
      disabled in cleanup mode; footer/main card shows result.
- [x] All error messages from Rust surface via global status banner (e.g. wait
      for operation, select at least one category, build preview first, no
      eligible files).

---

## 4. Browsers (`BrowserPage`) — cache-only browser cleaner

Purpose: detect Chrome/Edge/Firefox profiles, measure cache-only roots, preview,
confirm, clean; running browsers blocked.

### 4.1 Layout and content

- [x] Header: eyebrow **BROWSERS**, title **Browser Cleaner**, subtitle
      **Rebuildable Chrome, Edge, and Firefox caches. Never credentials.**
  - [x] Action buttons (compact): while executing **Cancel cleanup**;
        planning **Cancel preview**; measuring **Cancel measuring**; otherwise:
        **Refresh** (disabled while detecting; label **Detecting…** when
        detecting) → `refresh`, and **Measure caches** / **Measure again** /
        **Detecting…** (disk icon; enabled only when not detecting and
        profiles.length > 0) → `measure`; when has-plan: **Back to preview**
        while confirming else **Discard preview** → cancel-confirm/cancel-preview;
        when not has-plan: primary **Preview again** (has-report) / **Build
        preview** (enabled when not detecting and selected-count > 0) → preview.
- [x] Status hero card:
  - [x] Status dot/tone + status text + category progress; badge **DRY RUN**
        (info) or **PERMANENT** (warning) for plan/running/report.
  - [x] Headline, detail text, metrics **Measured**/**Cache files**/**Duration**.
  - [x] Progress bar + current path while measuring/planning/executing;
        selection summary line; running-browser warning note
        (`browser-running-note`: **Running now: {names}. Their profiles stay
        unselectable until the browser is closed.**).
  - [x] Right security panel (248): tile icon shield/info; title **Cache only**
        or **Confirm deletion** when confirming; confirm text **This permanently
        removes {files} cache files ({total}). Files are not moved to the Recycle
        Bin.** or normal text **Only cache folders are selected. Sign-in data,
        cookies, history, passwords, bookmarks, local storage, sessions, and
        extensions are outside this feature by design.**; bullets **Detects
        running browsers first**, **Revalidates every file by handle**, **No
        Recycle Bin, no registry**.
  - [x] Inline final confirmation panel when confirming: **This action cannot
        be undone**, **Only browser cache files are affected. Approve only if
        the preview matches what you expect.**, **Cancel** → cancel-confirm,
        danger **Delete cache** → confirm. Page scrolls to top when confirming.
- [x] **Detected browsers** card: title **Detected browsers**, subtitle
      **Profile folders are read from the standard per-user locations. Running
      browsers are never touched.**; empty text **Looking for Chrome, Edge, and
      Firefox…** while detecting else **No supported browsers were detected.**
      Rows for each detected/not-found browser: tile icon globe, name, detail,
      profiles count, status badge (**READY** accent, **RUNNING** warning,
      **NO CACHE**, **NOT FOUND** muted); dimensions/colors and wording from
      `browser_row`; rows not interactive.
- [x] **Cache profiles** card: title **Cache profiles**, subtitle **Select
      individual profiles. Sizes appear after measuring and are revalidated by
      the preview.**; empty text by detected state:
      **No browser profiles with supported cache folders were found. Open a
      browser once, then refresh.** / **Detection has not finished yet.**
  - [x] Rows: checkbox (disabled for running/detecting/measuring/planning/
        executing), browser short-name overline, profile title, optional
        **CLOSE BROWSER** badge when running, right size + file count, folder
        list (cache folder names joined " · "); measured/unmeasured states:
        size/files real or **No cache files**/**0 files**/**Not measured**/
        **Measure to see size**; selected accent-soft; running warning-soft.
  - [x] Note when not measured and profiles exist: **Cache sizes are not
        measured yet. Measuring is read-only and only reads cache folders.**
- [x] Preview/result card when has-plan or has-report: title **Cache cleanup
      result** (report) / **Cache preview**; subtitle **Recorded locally in the
      activity journal. No cache file list is uploaded.** / **These cache files
      passed the safety checks. Nothing has been removed yet.**; summary rows
      (globe icon, profile title, files, size; absent categories muted); samples
      caption + monospace paths; skipped text; decision block:
      **Preview mode is on** / **Permanent deletion**, explanation, **Discard**,
      **Run dry run** (primary) or **Remove cache** (danger), enabled when
      `can-remove && !detecting`; report view shows **Measure again** and
      **Preview again** buttons.
- [x] **Never touched by this page** card: title/subtitle **Never touched by
      this page** / **Browser data that is personal, security-sensitive, or
      required to stay signed in.**; bullets: **Cookies, site storage,
      IndexedDB, and service-worker data**, **Browsing history, downloads, and
      session restore files**, **Saved passwords, passkeys, autofill, and
      sign-in tokens**, **Bookmarks, extensions, and browser profile settings**;
      paragraph **Only Chrome, Edge, and Firefox are supported. Other browsers
      are reported honestly and never guessed. No cache folder is deleted while
      its browser is running.**
- [x] Footer note: shield + **Browser cleanup uses the same deny-by-default
      policy as the Cleanup page: detected cache roots only, revalidated by
      handle, and no removal without an explicit preview and approval.**

### 4.2 Browser workflow behaviors

- [x] Refresh/detect runs on worker after window shown and on demand; blocked
      while browser busy/measuring/detecting or cleanup busy/scanning; resets
      page to detecting state; detection inspects only Chrome/Edge/Firefox
      standard locations and never invents missing browsers; running flags from
      process names.
- [x] Measure: spans all detected profiles/cache-only categories with
      policy extended only for those roots; resets plan/confirm/report; progress
      from scanner; journal scan record and `last_scan`/dashboard behavior
      preserved (port bridge `spawn_browser_measure`/`finish_browser_measure`);
      cancelled measurement keeps partial real values with cancelled state.
- [x] Toggle profile: gating above; running profile rejected with error
      **Close {name} before selecting its cache for cleanup.**; unknown id
      ignored; toggling clears plan and resets overview; status **Browser
      selection changed. Build a new preview before removing anything.**
- [x] Preview requires selected profiles; requires detection/measurement/scan/
      cleanup not busy; uses `browser_categories(selected)` (profile order) and
      extended policy; stores in-memory plan; shows plan summary/samples/skips;
      cancel preview / discard plan behavior mirrors Cleanup.
- [x] Request confirm / confirm / cancel confirm / cancel execute: same
      settings-driven dry-run/confirm logic as Cleanup; confirm executes plan
      through `cleaner::execute`; report saves `last_cleanup.json`, journal,
      and invalidates cached measurement after real removal with files>0;
      cancelled execution preserves partial report; progress events.
- [x] ~Unused props/callbacks: `browser-measuring-cancelled`, `navigate(int)`
      declared in page but no visible control invokes them; do not add new
      visible navigation unless required by design (feature parity means keep
      current affordances).

---

## 5. Applications (`AppsPage`) — cache cleaner + catalog

Two cooperating layers on one page: installed-applications catalog
(discovery/details/uninstall/leftovers) and cache-only application cleaner.

### 5.1 Header and cache-cleaner hero/status

- [x] Header: eyebrow **APPLICATIONS**, title **Applications**, subtitle
      **Every installed application Windows reports, with safe cache cleanup,
      official uninstall, and reviewed leftovers.**
- [x] Actions (compact): executing **Cancel cleanup**; planning **Cancel
      preview**; measuring **Cancel measuring**; otherwise **Refresh** (label
      **Scanning…** when catalog-detecting? source shows `catalog-detecting ?
      "Scanning…" : "Refresh"`, disabled `!detecting && !catalog-detecting`) →
      app refresh; **Measure caches** / **Measure again** / **Detecting…**
      enabled `!detecting && cache-app-count > 0` → measure; when has-plan:
      **Back to preview** / **Discard preview**; when not has-plan: primary
      **Preview again** / **Build preview** enabled `!detecting &&
      selected-count > 0` → preview.
- [x] Section label **CACHE CLEANUP** + text **Only documented cache folders.
      Never messages, profiles, saves, or projects.**
- [x] Status hero card (same structure as Browser): status line/category
      progress, DRY RUN/PERMANENT badge, headline/detail, metrics
      **Measured**/**Cache files**/**Duration**, progress bar/current path,
      selection summary, running-app note; security side panel with
      **Cache only** / **Confirm deletion**, matching copy and bullets **Detects
      running applications first**, **Revalidates every file by handle**, **No
      Recycle Bin, no registry**; inline final confirmation **This action cannot
      be undone** / **Only application cache files are affected. Approve only if
      the preview matches what you expect.** / **Cancel** / **Delete cache**
      (scroll page to top on confirming).
- [x] **Cache-capable applications** card: title **Cache-capable
      applications**, subtitle **Only standard per-user and program-files
      locations are checked. Running applications are never modified or
      cleaned.**; empty text **Looking for supported applications…** while
      detecting else **No supported applications were detected.**
  - [x] Rows for all 10 supported apps (Discord, Discord PTB, Discord Canary,
        Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop,
        Spotify, Microsoft Teams) or detected installs per bridge
        (`app-rows` includes all install states): checkbox (enabled only if
        installed && !running && !detecting && !measuring && !planning &&
        !executing; readonly when not READY per source nuance), 30×30 tile icon
        grid, name, optional **CLOSE APP** badge when running, right size/files,
        status badge (READY/RUNNING/NO CACHE/NOT FOUND), detail line (folder
        counts/names or status explanation from `app_row`).
  - [x] Note when not measured and apps exist: **Cache sizes are not measured
        yet. Measuring is read-only and only reads known cache folders.**
- [x] Preview/result card when has-plan or has-report: title **Application
      cleanup result** / **Cache preview**; subtitle **Recorded locally in the
      activity journal. No cache file list is uploaded.** / **These cache files
      passed the safety checks. Nothing has been removed yet.**; summary rows
      with grid icon; samples/skipped; decision block **Preview mode is on** /
      **Permanent deletion** with **Discard**, **Run dry run** / **Remove
      cache**; report view **Measure again** / **Preview again**.
- [x] **Never touched by cache cleanup** card: title/subtitle **Never touched
      by cache cleanup** / **Application data that is personal,
      security-sensitive, or required to keep working.**; bullets **Messages,
      chats, attachments, and cached media you saved**, **Accounts, sign-in
      state, tokens, and session files**, **Settings, local databases, and user
      profiles**, **Installed games, game saves, workshop content, and cloud
      saves**, **Editor settings, extensions, workspace storage, and local
      history**; paragraph about documented cache folders, official uninstall,
      review-only leftovers, browser profiles on Browsers page.
- [x] Footer note: shield + **Application cleanup uses the same deny-by-default
      policy as the Cleanup page: detected cache roots only, revalidated by
      handle, and no removal without an explicit preview and approval. Uninstall
      and leftover scans never delete anything by themselves.**

### 5.2 Installed applications catalog panel

- [x] Card title **Installed applications**; subtitle `catalog-detail`
      (discovery coverage text: application record count from registry, Store,
      per-user folders, no inference; or "Windows did not report any installed
      applications."); right side **SCANNING** status when detecting +
      `catalog-count-text` (**N of M applications**).
- [x] Search field: TextField with search icon, placeholder **Search name,
      publisher, version, or path**; bound to `catalog-search`; edits call
      `catalog-search-changed`; filtering performed in Rust via
      `filter_sort` (name/publisher/version/kind/path term matching).
- [x] View toggle ChoiceChips **List** / **Grid** (local `catalog-view` state,
      no backend callback).
- [x] Filter chips: **All** (`all`), **Win32** (`win32`), **Store** (`store`),
      **Portable** (`portable`), **Large** (`large`), **Has cache** (`cleanup`);
      selected from backend filter; click calls `catalog-filter-changed`.
- [x] Sort control: label **Sort** + ChoiceChips **Name** (`name`), **Size**
      (`size`), **Publisher** (`publisher`), **Installed** (`installed`);
      click calls `catalog-sort-changed`.
- [x] List view rows (AppListCard height 60): app glyph/icon (real icon via
      backend, placeholder when absent), name, `publisher · version` (or not
      recorded fallbacks), badges **RUNNING** (warning), cleanup cache size
      (accent), kind badge (Win32/Microsoft Store/Portable); right columns size
      (estimated) and install date (or **Not recorded** equivalents from
      `application_row`); selected accent-soft; click selects/detail; disabled
      while catalog busy? (`busy: catalog-detecting`) — preserve.
- [x] Grid view (two columns, items split into `catalog-grid-a`/`b` by Rust
      index order): taller cards (min-height 132) with glyph, name, publisher,
      kind/cleanup/running chips, size, `version · install-date`; click selects.
- [x] Empty state in list view: **Reading installed applications…** while
      detecting else **No applications match the current search and filters.**
      (Grid view has no explicit empty text in current markup; preserve parity
      or keep equivalent empty feedback.)
- [x] Detail panel replaces/overlays the list area when an app is selected
      (`catalog-detail-open` from Rust):
  - [x] Header: glyph (46px), name (18/600), `publisher · version`, status
        badge (**READY** accent; others warning), close IconButton
        (`Close details` → `catalog-close`).
  - [x] Status note when present (missing path/incomplete explanation from
        core).
  - [x] Info rows: left **Install type**, **Scope** (Current user/All users),
        **Architecture** (or **Not recorded**), **Installed** (install date),
        **Size on disk**; right **Install location**, **Detected by** (source),
        **Uninstall method** (Windows Installer/Microsoft Store/Application
        uninstaller/Not recorded), **Cache cleanup** (supported? cleanup folder
        names : **Not supported by ClearWin**), and if supported **Cache size**.
  - [x] Actions: secondary **Open install folder** (folder icon, enabled only
        when `has-address`) → `catalog-open-folder(address)`; if not running and
        not uninstall-running, danger **Uninstall…** (enabled
        `uninstall-enabled`) → `catalog-uninstall-request(id)`; while uninstall
        running **UNINSTALL RUNNING** warning badge; right-side helper text:
        **Cache cleanup is available in the cache section below.** or
        **Close this application before cleaning its cache.**; when no usable
        uninstaller: **Windows does not record a usable uninstall command for
        this entry. ClearWin never deletes the install folder as a substitute.**
  - [x] Uninstall status line (`catalog-uninstall-status`) after actions
        (including running/cancelled/timeout/verification messages from bridge).
  - [x] Inline uninstall confirmation when `catalog-uninstall-confirming`:
        text **This uses the official Windows uninstall mechanism. ClearWin does
        not delete the application folder itself.**; exact shell-free command
        displayed in monospace; **Cancel** → uninstall-cancel; danger **Start
        uninstall** enabled `uninstall-enabled && !uninstall-running` →
        uninstall-confirm. Confirm spawns program+args directly with 180s
        timeout/400ms polling, rediscovers applications afterwards, never
        deletes install folder.
  - [x] Leftovers section: title **Leftovers after uninstall**; summary line
        if present; scanning → **Cancel** → leftovers-cancel; else secondary
        **Scan leftovers** / **Scan again** (search icon, min 138) →
        `leftovers-scan(detail.id)`; status text (`leftovers-status`); helper
        text when not ready/scanning: **Scans AppData (Local and Roaming),
        ProgramData, and the recorded install folder. Directories are proposed
        for review only; nothing is removed automatically.**; with results,
        leftover cards: folder icon, name, `origin · path`, confidence badge
        (**VERIFIED** warning-soft / **REVIEW** muted; from core `label()`),
        size, folder icon button **Open leftover folder** (enabled if path
        non-empty) → leftovers-open(path). Empty-ready text: **No leftover
        folders were found. Reviewing is complete for this application.**
        Leftover scan is read-only/cancellable; never deletes.
- [x] Catalog discovery runs on worker after startup; seed icon cache;
      background failure/warnings handled as bridge (catalog status/empty
      states, no fabricated metadata). Uninstall rediscovery refreshes rows and
      selected detail; leftovers cleared as bridge. Catalog query state persists
      across page navigation in Rust (not across restart).

### 5.3 Application cache cleaner workflow

- [x] Refresh/detect: `apps::detect_apps` on worker, renders 10 entries incl.
      missing as NOT FOUND; resets cache cleaner UI and measured data; blocked
      while busy/active.
- [x] Measure: measures all detected app cache roots with policy extended for
      those roots; scanner progress events; journal scan record + `last_scan`
      persistence/ dashboard update (port bridge); cancelled measurement keeps
      partial real values; resets plan/confirm/report.
- [x] Toggle app: requires known app id, installed, not running, not busy;
      running error **Close {name} before selecting its cache for cleanup.**
      (port exact bridge message); clears preview; resets overview; status
      selection changed message; running note lists only apps with cache folders.
- [x] Preview/confirm/execute/cancel/dry-run/report flows mirror Browser page
      including `last_cleanup.json`, journal, scan/dashboard invalidation after
      real removal, partial cancelled results, and selection-change plan
      invalidation.
- [x] ~Unused props/callbacks: `app-measuring-cancelled`, `catalog-ready`,
      `catalog-count`, `navigate(int)` are declared but not rendered/invoked;
      preserve behavior without adding new visible controls.

---

## 6. Disk Analyzer (`AnalyzerPage`)

Purpose: read-only folder-size/large-file analysis with drill-down.

- [x] Header: eyebrow **STORAGE**, title **Disk Analyzer**, subtitle
      **Understand where storage is used, folder by folder. Read-only.**
  - [x] Actions (compact): while running **Cancel analysis** → cancel; when not
        running and has report: **Up one folder** (arrow-up, enabled `can-up`)
        → up; **Analyze again** (refresh) → refresh.
- [x] Status hero card:
  - [x] Status line dot/tone + status; while running badge **READ ONLY**
        (info); headline; detail; metrics **Measured** (`total`), **Files**
        (`file-total`), **Skipped** (`skipped`), **Duration** (`duration`).
  - [x] While running with current path: path line; note **No percentage is
        shown while walking because the total is measured, not estimated. You
        can cancel at any time.**
  - [x] Skipped warning text when `skipped-text` non-empty (0/1/n forms from
        bridge: unreadable items excluded, untouched).
  - [x] Right safety panel (248): disk tile, **Read-only by design**, **The
        analyzer only reads metadata. It cannot delete, move, or rename a file,
        and it does not follow junctions or symbolic links.**; bullets **Real
        sizes from readable files only**, **Unreadable items are counted, not
        guessed**, **Nothing leaves this computer**.
- [x] **Start here** card: title **Start here**, subtitle **Only folders that
      exist on this computer are listed. Every measurement is read-only.**
  - [x] Empty: **No standard user folders were found. Use a drive below.**
  - [x] Shortcut rows from Rust (`analyzer_shortcuts`): Home folder, Desktop,
        Documents, Downloads, Local application data, Program Files, Windows;
        folder icon tile, label, display path, **UNAVAILABLE** badge and
        disabled/opacity .5 when path not a dir; enabled and not running on
        click → `analyzer-start(key)`.
- [x] **Storage overview** card: title **Storage overview**, subtitle
      **Reported by Windows. Click a drive to analyze its root folder.**
  - [x] Empty: **No volumes were reported by Windows.**
  - [x] Volume rows: tile disk, mount, kind · filesystem, usage bar, right
        `{free} free` + total; click when not running → `analyze("volume:" +
        mount)`.
- [x] **Current location** card when has-report: root path (display path,
      monospace), loose-files text (`{files} directly in this folder`) when
      non-empty.
- [x] **Folders in this location** card when has-report: title/subtitle
      **Largest first. Click a folder to analyze it. Sizes include everything
      below that folder.**; empty state folder **No subfolders here** + **This
      folder may contain only files. Large files are listed separately below.**
  - [x] Folder rows: folder tile, name, display path, share bar + text
        (`{percent:.1}% of measured`), size, file count, arrow; sorted largest
        first; click enabled when not running → `analyzer-open(path)`.
  - [x] Truncation note (`folder-note`) when more than 250 folders: **Showing
        the largest {n} of {total} folders. Analyze a folder to see its own
        contents.**
- [x] **Largest files** card when has-report: title/subtitle **Across this
      folder and everything below it, largest first. Click a file to open its
      containing folder.**; empty state file **No files found** + **No readable
      regular files were found in this location.**
  - [x] File rows: file icon tile, name, folder display path, modified time
        (or —), size; rows remain clickable while running per current markup →
        `analyzer-reveal(path)` (opens containing folder with file revealed).
- [x] **What this page does not do** card: title/subtitle **What this page does
      not do** / **The analyzer is intentionally separate from cleanup.**;
      bullets **It never deletes, moves, compresses, or renames a file.**, **It
      never follows junctions, symbolic links, or other reparse points.**, **It
      does not estimate unreadable folders. They are counted as skipped.**, **It
      does not upload paths, sizes, or file names anywhere.**; paragraph
      **Cleanup lives on the Cleanup page; browser and application caches are
      handled on their own pages. Every file is revalidated by handle, and
      removal requires an explicit preview and approval.**
- [x] Footer note: shield + **Disk analysis is local-only and read-only.
      ClearWin keeps no background index and performs no network access.**;
      compact secondary **Dashboard** → navigate 0.
- [x] Workflow/state: start/open/up/refresh validate root via
      `analyzer_root_for_key`/disk analyze; worker `disk::analyze` with progress
      events (bytes/files/current path; no percentage); cancel flag; cancelled
      report tone warning with partial measurements; errors reported via
      status; shortcuts/volumes/folders disabled while running; folders sorted
      and limits (250 folders, 100 large files) surfaced; drill-down sets root
      to clicked folder; up uses parent.

---

## 7. Startup (`StartupPage`)

Purpose: review startup entries from 6 documented locations and safely
enable/disable via StartupApproved status with confirmation.

- [x] Header: eyebrow **STARTUP**, title **Startup**, subtitle **Inspect what
      starts with Windows and change its status safely.**; badge **APPLYING
      CHANGE** (warning) while busy; compact secondary **Refresh** (label
      **Reading…** while loading, enabled `!loading && !busy`) → refresh.
- [x] Status hero card:
  - [x] Status line dot/tone + status; while loading badge **READ ONLY**
        (info); headline; detail; metrics **Entries** (`entry-total`),
        **Enabled** (`enabled-total`, accent), **Disabled** (`disabled-total`,
        warning); summary line (e.g. **{enabled} enabled · {disabled} disabled ·
        Run keys and Startup folders only**); warnings line if present.
  - [x] Right safety panel (248): power tile, **Never removed**, **Disabling
        uses the same StartupApproved status as Windows Task Manager. The
        startup entry itself is kept.**; bullets **Explicit confirmation for
        every change**, **Applies at the next sign-in**, **No registry cleaning**.
  - [x] Inline confirmation panel when confirming (warning-soft): power icon,
        pending title, pending detail, **Cancel** → cancel-confirm, primary
        button label = `pending-action` (**Disable** or **Enable**) → confirm.
        Page scrolls to top when confirming. Pending text is produced by bridge
        (entry name/command, effect, next sign-in note, admin caveat for
        machine entries).
- [x] **Startup entries** card: title **Startup entries**, subtitle **Per-user
      and machine Run keys plus both Startup folders. Scheduled tasks and
      services are not shown.**
  - [x] While loading and empty: **Reading startup entries from Windows…**
  - [x] Loaded and empty: empty state bolt **No startup entries found** +
        **Windows reported no entries in the Run keys or Startup folders.**
  - [x] Entry rows: bolt icon tile (accent if enabled, track/muted if disabled;
        disabled row opacity .82), name (13/600), publisher or **Publisher
        unavailable**, scope badge **USER** or **MACHINE** (info tone for
        machine), status badge **ENABLED** (accent) / **DISABLED** (warning),
        secondary compact button **Disable** / **Enable** (enabled
        `!loading && !busy && !confirming`) → `startup-toggle(id)` (shows
        confirmation; no write yet); optional description line; command line in
        monospace; location in muted small text; optional note (e.g. target
        missing/unresolved shortcut) in warning text.
- [x] **What this page does not change** card: title/subtitle **What this page
      does not change** / **Only the documented startup locations are
      inspected.**; bullets **Startup entries are never deleted or removed from
      their Run key.**, **Disabling writes only the StartupApproved status used
      by Task Manager.**, **Scheduled tasks, services, drivers, and logon
      scripts are out of scope.**, **Machine-wide changes may require
      administrator permission; failures are reported, not hidden.**; paragraph
      **A change takes effect the next time you sign in. Already running
      applications are not stopped. Publisher and description are read from the
      version resource of the executable when present.**
- [x] Footer note: shield + **Startup inspection is local-only. ClearWin never
      removes an entry automatically and never edits the Run keys themselves.**;
      compact secondary **Dashboard** → navigate 0.
- [x] Workflow/state: startup detection on worker at startup and refresh;
      entries sorted enabled first then name; toggle request sets pending
      confirmation details without modifying anything; confirm runs
      `startup::set_enabled` on worker, journals attempt (success/failure),
      re-detects entries, reports admin-permission failures; cancel clears
      pending; all buttons disabled during loading/busy/confirming as above.
- [x] ~Unused props: `startup-entry-count`, `enabled-count`, `disabled-count`
      exist but are not rendered (totals strings are used instead).

---

## 8. Reports (`ReportsPage`)

Purpose: generate and open local Markdown/HTML reports from the operation
journal and last cleanup report.

- [x] Header: eyebrow **REPORTS**, title **Reports**, subtitle **Audit what
      ClearWin has measured and removed, entirely on this computer.**; badge
      **WRITING** (warning) while generating; compact secondary **Refresh**
      (enabled `!generating`) → refresh.
- [x] Status hero card:
  - [x] Status line dot/tone + status; badge **LOCAL ONLY** (info) always;
        headline; detail; metrics **Recorded operations** (`records-text`),
        **Scans** (`scans-text`), **Removed by last cleanup** (`removed-text`,
        accent when known; **—** when unknown), **Saved reports**
        (`saved-text`).
  - [x] Coverage text (`coverage-text`) from core when non-empty (discloses
        2,000-record cap).
  - [x] Last cleanup datetime line: **Last cleanup: {value}** (or None yet).
  - [x] Right safety panel (248): file tile, **Straight from the journal**,
        **Reports contain only operations ClearWin actually recorded. Missing
        or malformed journal lines are skipped, never invented.**; bullets **No
        scripts or remote resources**, **Existing reports are never overwritten**,
        **Nothing leaves this computer**.
- [x] **Create a report** card: title **Create a report**, subtitle **Choose a
      format, then write a dated file into the reports folder.**
  - [x] Label **Format**; ChoiceChips **Markdown** / **HTML** selected from
        backend `report-format`; click → `report-format-changed("markdown"|"html")`.
  - [x] Primary button **Generate report** (label **Generating…** while busy,
        enabled `!generating`, min 164) → `report-generate`.
  - [x] Divider; reports folder row: folder icon, `report-reports-dir`, compact
        secondary **Open folder** (folder icon, min 142) → report-open-folder.
  - [x] Last generated line (`report-last-generated`, e.g. **Saved
        clearwin-report-….md (Markdown).**) when non-empty.
- [x] **Saved reports** card: title **Saved reports**, subtitle **Newest first.
      Only files written by ClearWin are listed.**
  - [x] Empty state file **No reports yet** + **Generate a report to keep a
        dated Markdown or HTML copy of the operation journal.**
  - [x] Rows: file tile, name (monospace 12/600), modified datetime, format
        badge (**Markdown**/**HTML** info), size, compact secondary **Open**
        → `report-open(path)`. List newest first, up to cap 100, only
        `clearwin-report-*` regular .md/.html files.
- [x] **What a report contains** card: title/subtitle **What a report contains**
      / **Everything is derived from files ClearWin already stores locally.**;
      bullets **Every valid line in the operation journal, newest first.**,
      **Summary counts for scans, cleanups, dry runs, startup changes, and
      failures.**, **The last cleanup report, including per-category totals and
      skip reasons.**, **A clear notice when only the most recent operations fit
      in one report.**; paragraph **A report is an audit record, not a backup or
      rollback journal. It cannot restore removed files, and it never includes
      file contents.**
- [x] Footer note: shield + **Reports are generated locally and written only to
      the ClearWin data folder. No network request is made.**; compact secondary
      **Dashboard** → navigate 0.
- [x] Workflow/state: overview loads on page open and refresh from
      `HistoryStore` + `CleanupStore` + `ReportStore`; generate runs on worker
      with app version, portable flag, current UTC/local data (bridge uses
      `Utc::now().timestamp()` and `ReportInput`), newest ≤2000 records plus
      total count, last cleanup report, format render, exclusive report write;
      success updates status, last generated text, reports view, dashboard
      activity? (bridge updates reports overview only + global status); failure
      reports error and status ERROR; open validates canonical path inside
      reports dir + prefix + regular file before shell open; invalid path shows
      exact bridge errors (**That report is no longer available. Refresh the
      list.** / **That file is not a ClearWin report.** / **Reports folder is
      unavailable: …**); refresh disabled while generating; rows remain list.

---

## 9. Cross-screen data & formatting behaviors to verify

- [x] All raw data comes from Rust/core; the frontend computes only layout and
      local view state (`current-page`, catalog list/grid view, scroll/focus,
      input composition). No JS time/size formatting, no JS search/filter/sort,
      no fake progress/values.
- [x] Existing string/formatting semantics preserved (port from bridge with
      tests): `format::bytes` binary units with adaptive precision; `count`
      thousands separators; `local_datetime`; `relative_time`; `uptime`;
      duration format (`84 ms`, `1.5 s`, `1m 5s`); file counts singular/plural;
      browser/app profile/cache counts; selection summaries; skip reason
      aggregation strings; plan sample captions; truncation notices;
      per-category summaries; report coverage/removed metrics; dry-run zero
      removed bytes; last cleanup removed metric; missing value em-dash **—**.
- [x] English literal logic traps handled in Rust, never via fragile localized
      string comparison in TS: `"Not on this PC"`, `"READY"`, `"VERIFIED"`,
      `"MACHINE"`, `"markdown"/"html"`, `"en"/"ru"/"uk"`, `"list"/"grid"`, filter
      keys `all|win32|store|portable|large|cleanup`, sort keys
      `name|size|publisher|installed`, log levels `error|warn|info|debug`,
      analyzer key `"volume:<mount>"`.
- [x] Confirmation cards and destructive buttons remain disabled until backend
      flags say ready; running processes keep browser profiles/app rows locked;
      selection changes discard plans; cancelled operations keep real partial
      results; no success claims on failures/cancellations/timeouts.
- [x] Journal writes append on scans/cleanups/startup changes only; reports
      list and generate from journal; uninstall/leftover scans don't journal.
- [x] Page navigation does not reset backend state (selections/plans/catalog
      query persist across page switches within session, matching Slint
      AppWindow-held state); pages remount and re-read current state when
      returned to.
- [x] Error states: every error path currently reported via status banner (or
      page status) remains visible and translated; logging still records
      warnings/errors to `data\logs`.

## 10. Known current limitations / quirks to preserve (not silently "fix")

- No modal dialogs/dropdowns/accordions; confirmation flows are inline panels
  and pages scroll to top on Browser/Apps/Startup confirm.
- No Recycle Bin, no registry cleaning, no elevation, no network/update, no
  scheduled task/service management.
- Steam detected only in standard Program Files locations; supported app list
  is fixed to 10 apps; browsers only Chrome/Edge/Firefox.
- Log level changes apply next launch (stated in Settings).
- Catalog selected detail persists while switching pages; catalog search/filter/
  sort live in backend state; list/grid view is local UI state only.
- Reports format defaults to Markdown each app launch; report format is not
  persisted in settings (preserve or document deliberate change if migrated).
- Some callbacks/props are declared but not visibly wired in Slint (listed per
  page above); do not invent new features, but ensure adapter inventory stays
  consistent.
- Accessibility baseline must be preserved or improved: existing custom
  controls have roles/labels/keyboard; missing roles on ThemeOption, profile/app
  cache rows, analyzer rows, report rows, leftover cards, app list/grid cards
  should be implemented accessibly in React (documented as improvement, no
  behavior change) per prompt requirement for keyboard/accessibility.
- English/Russian/Ukrainian only; audit records/reports not translated.
- Portable mode preserves existing paths/format; WebView2 dependency and
  clean-machine portability must be investigated and honestly reported.
