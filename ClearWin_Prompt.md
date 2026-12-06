# Project: ClearWin — Modern Portable Windows Cleaner

You are an expert software development team consisting of senior Rust engineers, UI/UX designers, Windows systems engineers, and cybersecurity specialists.

Your mission is to design and build **ClearWin**, a modern, lightweight, secure, and portable Windows cleaning application inspired by CCleaner, but with a significantly better user experience, modern design, and a strong focus on security and reliability.

The final product should feel like a polished commercial application, not a basic utility or a programming experiment.

---

# 1. Technology Stack

Use the following technologies as the preferred foundation:

### Core Development
- **Rust** — primary programming language.
- **Slint** — modern native graphical user interface.
- **windows-rs** — Windows API integration.
- **Cargo** — dependency and project management.

### Supporting Libraries
- **Serde** — data serialization and configuration management.
- **TOML** — application settings and configuration.
- **WalkDir** — filesystem traversal.
- **Rayon** — parallel processing where appropriate.
- **Sysinfo** — system information and resource monitoring.
- **Tracing** — structured logging.
- **Thiserror** and **Anyhow** — reliable error handling.
- **UUID** — unique operation identifiers.

You may introduce additional libraries when they provide a clear benefit, but prioritize lightweight dependencies, security, maintainability, and performance.

Avoid unnecessary frameworks, excessive dependencies, and technologies that increase application size without meaningful benefits.

---

# 2. Product Vision

ClearWin is a portable Windows maintenance utility designed to help users safely manage unnecessary files and understand how their disk space is being used.

The application should provide:

- Temporary file cleanup.
- Windows cache cleanup.
- Browser cache management.
- Application cache cleanup.
- Disk space analysis.
- Large file discovery.
- Startup application management.
- Privacy-related cleanup options.
- Detailed cleanup reports.

The application must support Windows 10 and Windows 11 x64.

Its main priorities are:

1. Security.
2. Performance.
3. User experience.
4. Portability.
5. Reliability.

Never sacrifice user safety for performance or additional features.

---

# 3. UI/UX Design

Create a premium, modern desktop application inspired by the design philosophy of Windows 11, Linear, Raycast, and other high-quality desktop applications.

### Visual Style

- Dark theme by default.
- Optional light theme.
- Minimalist design.
- Clean typography.
- Subtle animations.
- Smooth transitions.
- Consistent spacing.
- Beautiful icons.
- Carefully designed cards and panels.
- Clear visual hierarchy.
- Modern progress indicators.
- Professional charts and statistics.

Avoid outdated Windows utility designs.

Do not overuse gradients, shadows, bright colors, or unnecessary visual effects.

The interface should feel elegant, fast, and responsive.

Design every screen as part of one consistent design system.

---

# 4. Application Structure

## Dashboard

The main screen should provide a clear overview of the computer.

Display:

- Total disk capacity.
- Used and available storage.
- Potentially recoverable disk space.
- Last scan information.
- System overview.
- Main scanning action.
- Recent cleanup activity.

Keep the dashboard informative without overwhelming the user.

## Smart Scan

Create an intelligent scanning experience.

The scanner should:

- Analyze supported cleanup categories.
- Identify potentially unnecessary files.
- Estimate recoverable storage.
- Count detected files.
- Display scanning progress.
- Explain why files are considered unnecessary.
- Distinguish between safe and potentially sensitive cleanup operations.

The user must always be able to review the results before anything is deleted.

## Cleaner

Provide separate cleanup categories:

- Windows temporary files.
- User temporary files.
- Windows thumbnail cache.
- Temporary installation files.
- Recycle Bin.
- Browser caches.
- Application caches.
- Gaming platform caches.

Each category should display its estimated size, number of files, description, and selection state.

## Browser Cleaner

Support:

- Google Chrome.
- Microsoft Edge.
- Mozilla Firefox.

Allow users to select individual cleanup categories.

Cookies, browsing history, saved passwords, and authentication data must never be removed without explicit user consent.

## Application Cleaner

Support popular applications:

- Discord.
- Telegram.
- Steam.
- Epic Games Launcher.
- Other commonly used applications.

Clearly distinguish temporary cache from personal application data.

Never assume that every large application directory contains unnecessary files.

## Disk Analyzer

Create an intuitive disk analysis tool.

Features:

- Folder size analysis.
- Large file discovery.
- Directory size visualization.
- Sorting by file size.
- Storage usage overview.
- Easy directory navigation.

Make it easy to understand where storage space is being consumed.

## Startup Manager

Allow users to inspect applications that start with Windows.

Display:

- Application name.
- Publisher, when available.
- File location.
- Startup status.
- Relevant application information.

Allow users to enable or disable startup entries.

Never automatically remove startup entries.

## Settings

Include:

- Theme selection.
- Language selection.
- Cleanup preferences.
- Confirmation settings.
- Logging preferences.
- Portable mode settings.
- Application information.
- Version information.

---

# 5. Security and Reliability

Security is the most important requirement.

ClearWin must be designed with a strict safety-first philosophy.

### Absolute Safety Rules

- Never delete critical Windows system files.
- Never modify the Windows Registry for cleaning purposes.
- Never delete drivers or essential operating system components.
- Never automatically remove Windows update components.
- Never clean Downloads, Documents, Desktop, or personal folders.
- Never remove saved passwords or authentication information.
- Never delete files currently being used by applications.
- Never follow symbolic links or directory junctions outside approved cleanup locations.
- Never perform destructive operations without user confirmation.

### Safety Features

Implement:

- Dry Run mode.
- Cleanup preview.
- File validation.
- Protected directory rules.
- Safe cleanup profiles.
- Locked-file handling.
- Cancellation support.
- Detailed operation history.
- Clear error reporting.

When a file cannot be confidently classified as safe to delete, skip it.

Do not require administrator privileges for ordinary scanning or user-level cleanup.

Only request elevated permissions when a specific operation genuinely requires them.

---

# 6. Performance Requirements

ClearWin must be extremely lightweight and responsive.

Prioritize:

- Fast application startup.
- Low memory consumption.
- Minimal CPU usage.
- Efficient filesystem scanning.
- Responsive UI during background operations.
- Controlled parallel processing.
- Minimal unnecessary allocations.
- Efficient handling of large directories.
- Support for both SSD and HDD systems.

Avoid unnecessary background activity.

Scanning must be cancellable and should never freeze the interface.

Performance optimizations must be based on real measurements rather than assumptions.

---

# 7. Portable Architecture

The application must primarily operate as a standalone portable executable.

Requirements:

- Single portable EXE distribution where practical.
- No mandatory installation.
- No Windows services.
- No unnecessary background processes.
- No automatic startup.
- No mandatory internet connection.
- No telemetry.
- No advertisements.
- No account registration.
- No collection of personal information.

Support portable configuration storage alongside the executable, with a fallback to a user-local configuration directory when appropriate.

The application should be usable from a USB drive.

---

# 8. Privacy

Privacy must be treated as a core product feature.

ClearWin must:

- Operate locally.
- Avoid collecting personal information.
- Avoid sending system information to external servers.
- Avoid unnecessary network connections.
- Clearly explain what information is stored locally.
- Never upload scanned file lists.

The application should remain fully functional without an internet connection.

---

# 9. Code Quality and Architecture

Maintain a clean, modular, maintainable project structure.

Separate the graphical interface, scanning engine, cleanup logic, safety validation, system integration, and configuration management.

Keep components independent where practical.

Follow Rust best practices.

Write readable, maintainable code.

Avoid unnecessary complexity and premature optimization.

Handle filesystem errors gracefully.

Never silently ignore critical errors.

All important features must have appropriate tests.

Prioritize correctness and maintainability over simply generating large amounts of code.

---

# 10. Development Strategy

Develop ClearWin incrementally.

Start by establishing:

1. Project foundation.
2. Application structure.
3. Design system.
4. Main navigation.
5. Dashboard.
6. Settings.

Then gradually implement:

7. Filesystem scanning.
8. Cleanup preview.
9. Safe cleanup engine.
10. Browser cleanup.
11. Application cleanup.
12. Disk Analyzer.
13. Startup Manager.
14. Logging and reporting.

Test each major feature before moving to the next stage.

Do not implement fake functionality.

Do not use placeholder statistics or simulated scanning results in the final product.

Every visible interactive element must perform its intended action.

If a feature is not yet implemented, clearly indicate its development status.

---

# 11. Testing and Distribution

Before considering the application complete:

- Test on Windows 10 and Windows 11.
- Verify portable execution.
- Test without administrator privileges.
- Test restricted filesystem permissions.
- Test locked files.
- Test cancellation during scanning.
- Verify that protected files are never deleted.
- Measure startup time and memory consumption.
- Check for unexpected network activity.
- Verify application stability.

Prepare a professional GitHub repository with:

- README.md.
- Installation and usage instructions.
- Feature documentation.
- Screenshots.
- Security policy.
- License.
- Changelog.
- Build instructions.

Consider code signing and release integrity verification for public distribution.

---

# 12. Final Product Goal

Build ClearWin into a trustworthy, modern Windows utility that users can confidently run on their primary computers.

It should combine the convenience of CCleaner, the visual quality of modern desktop applications, and the safety philosophy of professional system utilities.

Do not build a suspicious Windows optimizer that promises unrealistic performance improvements.

Build a transparent, lightweight, privacy-focused tool that does exactly what it promises.

**The most important product principle: User trust is more valuable than the number of files deleted.**

Start by analyzing the project requirements, proposing a maintainable architecture, and creating the initial application foundation. Then proceed incrementally, ensuring that every implemented feature is functional, tested, and safe.
