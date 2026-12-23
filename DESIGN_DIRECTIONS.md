# ClearWin — Tauri UI Design Directions

Status: **Complete — Direction A (Instrument Ledger) implemented for all 8
pages in the Tauri 2 + React frontend; verified in light/dark and EN/RU.**

This document records the design exploration required by
`ClearWin_Tauri_UI_Migration_Prompt.md` §4 before the full Tauri UI was built.
It is grounded in the existing application's purpose and feature inventory
(`FEATURE_INVENTORY.md`) and in the desktop-feel skill pack used for this
migration (see `MIGRATION_PLAN.md` §1.4). Sections below are the original
direction study; the implemented tokens live in `frontend/src/styles/`.

ClearWin is a Windows utility for cautious people: it scans approved temporary
locations, shows real numbers, asks for approval, and deletes only what was
previewed. The interface must communicate **precision, restraint, and visible
accountability** — not entertainment, not "growth dashboard", and not a
component-library showcase.

The anti-AI prohibitions applied to every direction below: no generic
sidebar + topbar + statistic-card grid, no gradients or glass, no glow or
decorative blobs, no oversized headings with tiny copy, no pill clusters or
rounded rectangles everywhere, no icons beside every label, no fake charts, no
generic SaaS spacing.

---

## Direction A — Instrument Ledger (selected)

**Idea.** Treat the application like a well-printed technical ledger or
instrument panel: ruled sheets, tabular figures, hairline separators, index
tabs across the top, and a permanent status rail. Navigation is a compact
command strip rather than a sidebar. Content sections are ledger sheets divided
by 1px rules and background tone, with square (2px) corners. ClearWin's
identity comes from a **graphite-and-paper** neutral range, a single
desaturated **steel-blue ink** accent, and `Cascadia Mono` for paths and figures.
Nothing floats: there are no shadows, no ornamental icons, and no repeated
rounded cards.

**Structure.**
- Native Windows title bar (system-controlled).
- 48px command strip: squared shield mark + wordmark; eight indexed tabs in two
  groups separated by hairlines; right side `Local only`, EN/RU/UK segmented
  switch and theme toggle. Selected tab has an ink underline and no pill.
- Page region is the only scroller (fixed shell, fixed status rail).
- 28px bottom status rail: local-by-design note on the left, or the latest
  operation/status message with success/error tone; version and
  `PORTABLE`/`INSTALLED` marker on the right.
- Page header: uppercase eyebrow, 24px page title, one-line subtitle, actions
  aligned right.
- Dashboard is a ledger spread: a full-width cleanup summary sheet with a
  248px safety column ruled off on the right; below it a 2-column spread with
  Storage ledger on the left and "This system" + "Recent activity" ledgers on
  the right; a ruled footer note.

**Strengths.**
- Immediately distinguishable from a SaaS dashboard; feels like a tool made by
  people who care about auditability.
- Excellent density: 13px body, 28–30px controls, rows of real values, tabular
  numerals, no wasted vertical space.
- Scales naturally to all eight pages without forcing every page into the same
  card template: Cleanup/Browsers/Apps use status sheets with ruled side
  columns; Catalog/Analyzer/Reports use true tables; Settings uses a two-column
  key/control ledger.
- Both themes can be deliberate: light is warm drafting paper, dark is
  blue-graphite (not an inverted light theme).
- No sidebars means wider working area for tables at the 1180px minimum width;
  keyboard shortcuts (`Ctrl+1..8`) map to visible index numbers.

**Weaknesses / mitigations.**
- Can feel cold if overdone → warm paper light theme, humane copy, generous
  section spacing (24px), restrained accent used only for selection/action.
- Horizontal navigation has to fit 1180px → fixed short labels, measured tab
  widths, no icons in tabs, right-side controls kept compact.
- Square geometry can look harsh if borders are heavy → 1px low-contrast rules,
  hover fills, and an accent underline for active state; switches keep a
  functional pill shape.

**Mapping to the eight pages.**
1. **Dashboard** — ledger spread described above.
2. **Cleanup** — status sheet with metrics as a ruled strip; categories as a
   selectable ledger table with safety marks; preview breakdown and sample
   paths in a ruled detail sheet; inline confirmation as a red-ruled block.
3. **Browsers** — detected-browsers ledger + cache-profiles ledger with
   checkbox rows and right-aligned measured values; preview/result evidence
   sheet; safety side column.
4. **Applications** — same cache-cleaner sheet plus a dedicated catalog
   workspace: search/filter/sort toolbar, dense list table or 2-column grid,
   and a ruled detail inspector for install metadata, uninstall confirmation,
   and leftovers.
5. **Disk Analyzer** — start locations and volumes as compact ledgers; result
   view with folder/file tables and proportional share bars; read-only side
   column.
6. **Startup** — entry ledger with scope/status marks, command lines in mono,
   inline confirmation block, explanatory side column.
7. **Reports** — summary metric strip, format chooser, saved-reports table with
   monospace filenames, safety side column.
8. **Settings** — two-column preference ledger: labels/descriptions on the
   left, controls on the right; theme preview tiles, segmented language, log
   options, path rows, about table, reset block.

---

## Direction B — Quiet Workshop Sidebar

**Idea.** A more polished descendant of the current Slint UI: an always-present
left navigation rail with brand and safety note, a slim top context bar, and
softly inset panels on a neutral canvas. A muted forest/teal accent replaces
slate blue; panels are lightly bordered with 8–10px radii and no shadows.

**Strengths.**
- Lowest visual migration risk; closely mirrors existing Slint information
  architecture and the "calm Windows utility" tone.
- Sidebar gives room for the safety footer note and version/portable badge.
- Comfortable for users who expect a classic desktop admin tool.

**Weaknesses.**
- Structurally identical to the prohibited "sidebar + topbar + cards"
  dashboard archetype; even with excellent tokens it reads as a cleaned-up
  template.
- Repetitive panel containers eat working width at 1180px, especially in the
  Applications catalog and Cleanup preview.
- Harder to give ClearWin a memorable identity; dark/light themes tend toward
  generic admin-tool aesthetics.

---

## Direction C — Split-Pane Console

**Idea.** A technical operator console: a persistent left-hand scrollback rail
showing live journal/activity, with the active page in a right-hand work pane.
Monospace dominates, dark is the primary theme with a high-contrast cyan accent
and amber warnings; light theme is a secondary inverse. Panels are separated by
thick rules and splitter bars.

**Strengths.**
- Strong personality for power users; the persistent activity rail reinforces
  the journal/local-only story.
- Very dense; good for scanning and monitoring.
- Natural for real-time progress output.

**Weaknesses.**
- Duplicates information already on Dashboard/Settings and adds a feature the
  Slint app does not have; risks violating "don't invent features".
- Dark-first harsh palette conflicts with the calm/trustworthy target and is
  poor for long-form Settings/confirmation reading; light theme feels bolted on.
- Console aesthetics can make destructive operations feel casual; clearer to
  keep confirmation flows in a restrained document-like surface.
- The persistent rail steals width from the data-heavy catalog and analyzer.

---

## Selection and rationale

**Direction A — Instrument Ledger** is selected.

1. It is the only direction that both removes the generic SaaS sidebar/card
   silhouette and still maps cleanly onto every existing screen without
   inventing features or discarding information.
2. Its horizontal command strip returns width to dense, real data tables at the
   1180×640 minimum window size, while the fixed bottom status rail gives
   global status messages a permanent, native-feeling home (the Slint app
   surfaced them only inside Settings).
3. Its visual language — ruled sheets, hairline separators, squared geometry,
   paper/graphite neutrals, steel-blue ink, system Segoe UI Variable + Cascadia
   Mono — is distinctive without decoration and reads as an audit-oriented
   Windows tool.
4. It adapts to light/dark and EN/RU without patching: both themes have their
   own tone and contrast choices, and Russian labels have room in the tab strip
   and ledger columns because controls are compact and layouts are asymmetric.

**Preserved usability improvement (documented):** the new shell shows global
status messages in the bottom rail on every page (previously only in Settings),
and makes row/card controls keyboard-operable with explicit roles. Both
preserve behavior and only increase visibility/accessibility.

---

## Design tokens (implemented in `frontend/src/styles/tokens.css`)

### Surfaces and ink

| Token | Light (drafting paper) | Dark (blue graphite) |
|---|---|---|
| `--bg` | `#f1f0eb` | `#0d1115` |
| `--surface` | `#f9f8f4` | `#12171c` |
| `--surface-2` | `#ffffff` | `#171d23` |
| `--surface-hover` | `#e9e7e0` | `#1d242b` |
| `--track` | `rgba(23,27,31,.08)` | `rgba(233,237,241,.08)` |
| `--line` | `rgba(23,27,31,.14)` | `rgba(233,237,241,.11)` |
| `--line-strong` | `rgba(23,27,31,.28)` | `rgba(233,237,241,.22)` |
| `--ink` | `#171a1e` | `#e9edf1` |
| `--ink-2` | `#48515a` | `#b7c1ca` |
| `--ink-3` | `#707982` | `#7f8b96` |
| `--accent` | `#2e5d7c` | `#8bb3d0` |
| `--accent-strong` | `#234a63` | `#a9c8dd` |
| `--accent-ink` | `#ffffff` | `#0c141a` |
| `--accent-soft` | `rgba(46,93,124,.11)` | `rgba(139,179,208,.15)` |
| `--danger` | `#a43e39` | `#e08c86` |
| `--danger-strong` | `#88322e` | `#eea6a0` |
| `--danger-ink` | `#ffffff` | `#1b0d0c` |
| `--danger-soft` | `rgba(164,62,57,.09)` | `rgba(224,140,134,.14)` |
| `--warning` | `#80601a` | `#d7ad66` |
| `--warning-soft` | `rgba(128,96,26,.10)` | `rgba(215,173,102,.14)` |
| `--info` | `#2f6387` | `#8fb9da` |
| `--info-soft` | `rgba(47,99,135,.09)` | `rgba(143,185,218,.14)` |
| `--ring` | `#2e5d7c` | `#9cc0d9` |

### Typography

- UI: `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`.
- Headings: `"Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", sans-serif`.
- Mono/paths/figures: `"Cascadia Mono", "Cascadia Code", Consolas, monospace`.
- Scale: micro 10, caption 11, small 12, body 13, lead 14, section 15,
  page title 24, metric 24–28. No web fonts; no display type above 28px.
- Numeric values/tables use `font-variant-numeric: tabular-nums`.

### Geometry and motion

- Radii: 2px controls and sheets; 3px badges/tiles. Switches/progress may be
  round; no large rounded containers, no pill clusters, no shadows.
- Spacing: 4px base; page padding 28px; section padding 18–20px; vertical
  rhythm 16–24px; two-column gap 20–24px; side column 248px.
- Controls: default 30px high (Windows desktop density), compact 26px, large
  34px; icon buttons 28px; inputs 30px; rows 34–44px.
- Borders: always 1px; focus ring 2px solid `--ring` with 1px offset on
  `:focus-visible`.
- Motion: 100–130ms ease for hover/selection; disabled under
  `prefers-reduced-motion`; no decorative animation.

### Component principles

- **Sheet** (`.sheet`): bordered surface with a ruled header band; used for real
  sections, never as a wrapper for everything.
- **Metric strip**: 2–4 metrics in a row separated by 1px vertical rules, label
  above, tabular value below; no nested cards.
- **Ledger table/rows**: hairline-separated rows with clear selected state
  (`aria-selected` / accent-soft + inset accent rule), faint hover, keyboard
  focus visible. Selection uses accent; semantic colors only for meaning.
- **Buttons**: primary (ink-filled), secondary (surface + 1px border), danger
  (danger fill), quiet (text/icon). Uppercase not used on buttons; sentence case
  matches source copy.
- **Badges**: 10px uppercase, squared, low-contrast tinted backgrounds; semantic
  only.
- **Tooltips**: non-essential explanatory prose (page intros, subtitles,
  asides, control notes) is not shown persistently; it lives in hover/focus
  tooltips. One global `TooltipLayer` (mounted once in `App.tsx`) resolves the
  nearest `[data-tooltip]` ancestor, opens after a 260ms hover delay or
  immediately on `:focus-visible`, and hides on leave, blur, pointer down,
  input, scroll, window blur, or `Escape`. The fixed bubble uses `surface-2`,
  1px `line-strong`, 2px radius, no shadow, 11.5px UI type, max
  `min(340px, 100vw - 16px)`, is clamped to the viewport, and prefers above
  the anchor with a below fallback. Hover is resolved from pointer coordinates
  with `elementFromPoint`, so disabled native controls (which do not dispatch
  mouse events in Chromium/WebView2) still explain themselves. Standalone
  shield hints are `role="note"` with `tabIndex={0}`, `cursor: help`, and a
  focus ring; ordinary controls keep their platform pointer cursor. Native
  `title` is reserved for revealing full truncated paths/values and is never
  stacked with a tooltip. Confirmations, warnings, status messages, counts,
  empty-state bodies, and backend headlines/details stay visible.
- **Inline confirmations**: danger/warning tinted ruled blocks inside the page
  flow (no modal), matching the existing confirmation model; page scrolls to top
  where the Slint app did.
- **Desktop shell rules**: no hand cursors on controls (the help cursor is used
  only on standalone hint affordances), chrome unselectable,
  values/paths/errors selectable, no reload/zoom/context-menu in release, no
  page-level scroll, fluent overlay scrollbars, theme-following `color-scheme`,
  inactive-window accent neutralization.

---

## Prototype and refinement (Phase 3 record)

The Dashboard page and application shell were implemented first against real
adapter data (`bootstrap`, `start_background_tasks`, `refresh_dashboard`,
`set_theme`, `set_language`) and inspected in the running Tauri window at
1200×720 in light/dark and EN/RU. Findings and refinements are recorded in the
Phase 3 completion report and reflected in the final UI.
