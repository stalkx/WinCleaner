# Security Policy

ClearWin is a cleaner, so a defect can destroy data. Security and safety reports
are treated as the highest priority.

## Reporting a vulnerability

Please **do not open a public issue** for a vulnerability that could lead to data
loss, arbitrary file deletion, privilege escalation, or code execution.

Instead, contact the maintainers privately (for example through the repository's
private security advisory feature) with:

- the ClearWin version and Windows build,
- a description of the issue and its impact,
- reproduction steps or a proof of concept,
- any relevant log excerpt with personal paths redacted.

You will receive an acknowledgement as soon as possible. Please allow time for a
fix before public disclosure.

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes (development preview) |

ClearWin is pre-1.0; only the latest release receives security fixes.

## Security model

- **No network code.** ClearWin has no HTTP client, updater, telemetry, or crash
  reporting. Anything that looks like a network call is a bug.
- **Least-privilege desktop webview.** The Tauri 2 webview is granted only
  `core:event:allow-listen`, `core:event:allow-unlisten`, and
  `core:window:allow-is-focused`; no filesystem, shell, dialog, process, opener,
  or HTTP plugin is present. `withGlobalTauri` is off, a restrictive CSP is set,
  and all privileged actions go through narrow typed Rust commands that
  validate arguments and call `clearwin-core`.
- **No background processes or services.** The application runs only while its
  window is open.
- **No registry cleaning.** ClearWin never cleans, removes, or backs up registry
  entries. The startup manager's only registry write is the documented
  `StartupApproved` binary status used by Windows Task Manager, applied after an
  explicit confirmation; the startup entry itself is never modified or removed.
- **Bounded startup scope.** Only the per-user and machine `Run` keys, their
  32-bit variants, and the per-user and common Startup folders are inspected.
  Scheduled tasks, services, drivers, and logon scripts are not modified.
- **Safety policy in the core.** Cleanup candidates must pass
  `clearwin_core::safety::SafetyPolicy::check`, which rejects relative paths,
  parent traversal, reparse-point targets, critical Windows locations, protected
  personal/system locations, and anything outside explicitly approved cleanup
  roots.
- **Read-only scanning and analysis.** The cleanup scan canonicalizes and validates
  every category root, never follows symbolic links, junctions, or other reparse
  points, and only reads file metadata. Unreadable entries are excluded from
  reported sizes. The disk analyzer is also read-only: it rejects reparse-point
  roots, never descends into a reparse point, has no deletion or rename code
  path, and reports skipped items instead of estimating them.
- **Two-phase cleanup.** Deletion requires a preview first. The preview opens
  candidates with delete access but removes nothing and keeps the plan in memory
  only. Execution reopens each path, compares file identity, size, and final
  handle path with the preview, verifies the path is still inside the approved
  category root, and only then deletes through that verified handle with
  `SetFileInformationByHandle`. Locked, read-only, changed, moved, or inaccessible
  files are skipped with a recorded reason.
- **Preview mode (dry run).** The same revalidation runs without deleting
  anything. The Recycle Bin is never used; approved deletion is permanent.
- **Cache-only browser cleanup.** The browser cleaner detects Chrome, Edge, and
  Firefox profiles read-only. Only Chromium `Cache`, `Code Cache`, and `GPUCache`
  and Firefox `cache2` and `startupCache` folders are eligible. Cookies, history,
  downloads, passwords, passkeys, autofill, bookmarks, local storage, IndexedDB,
  service workers, sessions, extensions, and sign-in data are never included in a
  detected root and cannot be selected in the interface.
- **Scoped browser policy.** Browser cache roots are approved with
  `SafetyPolicy::with_extra_approved` for the specific operation. The global
  approved-root list is not broadened, and reparse-point, protected-root, and
  containment checks still apply to every browser candidate.
- **Running browsers block cleanup.** If a browser process is running, its
  profiles are unselectable and a preview or execution that would touch them is
  refused, so ClearWin does not race a live cache.
- **Cache-only application cleanup.** The application cleaner detects Discord,
  Slack, Visual Studio Code, Steam, Epic Games Launcher, Telegram Desktop,
  Spotify, and Microsoft Teams read-only. Only their known rebuildable cache
  folders are eligible. Messages, accounts, settings, local databases, saved
  downloads, installed games, workshop content, cloud saves, extensions,
  workspace storage, and session files are never included in a detected root and
  cannot be selected.
- **Read-only application inventory.** Application discovery reads uninstall
  registry keys, Store package metadata, and executable version resources. It
  does not write to those sources, does not guess a missing install path, and
  labels incomplete or missing records instead of hiding them.
- **Official uninstall only.** Uninstall always uses Windows' own mechanism
  (`msiexec /x`, `Remove-AppxPackage`, or the registered uninstaller), shown in
  full and confirmed first. ClearWin starts no shell, never synthesizes an
  uninstall command, and never deletes the install folder as a substitute.
  Afterwards it re-runs discovery to verify whether Windows still lists the
  application; failures, cancellation, and timeouts are reported honestly.
- **Review-only leftovers.** Leftover scanning is read-only and cancellable. It
  measures `%LOCALAPPDATA%`, `%APPDATA%`, `ProgramData`, and the recorded install
  folder, matches folder names conservatively, and labels candidates Verified
  or Review. No leftover directory is removed automatically, and ambiguous
  matches remain review-only so personal files are preserved.
- **Scoped application policy.** Application cache roots are approved with
  `SafetyPolicy::with_extra_approved` for the specific operation. The global
  approved-root list is not broadened, and reparse-point, protected-root, and
  containment checks still apply to every application candidate.
- **Running applications block cleanup.** If a supported application process is
  running, its cache is unselectable and a preview or execution that would touch
  it is refused.
- **Local data only.** Configuration, logs, reports, and history are stored beside
  the executable or in the current user's profile. Logs can contain local file
  paths and error messages. Cleanup reports store totals and bounded skip samples,
  not the full candidate list.
- **Safe report output.** Markdown and HTML reports are rendered from the local
  journal and last cleanup report with HTML escaping. They contain no scripts,
  external styles, fonts, or remote URLs. New files are created exclusively inside
  `data\reports\`, so an existing file is never overwritten, and opening a report
  re-canonicalizes the path and requires it to remain inside that folder with the
  ClearWin report prefix. Reports never include file contents and cannot restore
  files.

## Non-goals / out of scope

- Attacks that require an attacker to already have code execution or write access
  to the ClearWin data directory.
- Denial of service caused by an extremely large or malicious filesystem.
- Issues in third-party crates that do not affect ClearWin's behaviour (please
  report those upstream as well).
- The absence of features that are documented as not implemented.

## Safe testing

When testing cleanup functionality, use a disposable virtual machine or a
dedicated temporary directory, ideally with `TEMP`, `TMP`, and `LOCALAPPDATA`
pointed at fixture folders. Never point a developmental build at a real profile
or system drive. ClearWin logs into its own data directory; review those files
before sharing them, since they may include full paths. Generated reports also
contain local paths and operation details; treat them as private audit files.
