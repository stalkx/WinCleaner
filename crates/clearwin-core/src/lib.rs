//! Core engine for **ClearWin**.
//!
//! This crate intentionally contains no user-interface code. It owns the
//! safety-critical pieces of the application:
//!
//! * [`safety`] — the protected-path policy that every destructive operation
//!   must pass through.
//! * [`config`] — typed, portable settings persistence.
//! * [`paths`] — portable-vs-installed data locations.
//! * [`system`] — real system and volume reporting (no fabricated values).
//! * [`scanner`] — read-only, cancellable measurement of approved cleanup
//!   categories. Every root is validated by the safety policy first.
//! * [`browsers`] — read-only discovery of Chrome, Edge, and Firefox profiles
//!   and their cache-only folders.
//! * [`apps`] — read-only discovery of supported desktop applications and their
//!   cache-only folders.
//! * [`disk`] — read-only folder-size analysis and large-file discovery.
//! * [`startup`] — read-only startup inspection with explicit, reversible
//!   enable/disable through the Windows StartupApproved mechanism.
//! * [`cleaner`] — preview and permanent removal of validated files. Every
//!   candidate is re-checked through an open handle immediately before deletion.
//! * [`history`] — an append-only operation journal.
//! * [`report`] — local Markdown and HTML activity reports built from the
//!   journal. Nothing is uploaded and no value is estimated.
//!
//! Keeping these modules independent from Slint makes them testable and
//! reusable, and prevents UI code from ever bypassing the safety layer.

pub mod apps;
pub mod browsers;
pub mod cleaner;
pub mod config;
pub mod disk;
pub mod error;
pub mod format;
pub mod history;
pub mod logging;
pub mod paths;
pub mod report;
pub mod safety;
pub mod scanner;
pub mod startup;
pub mod system;

pub use cleaner::{
    CleanupCategoryResult, CleanupOptions, CleanupPlan, CleanupReport, CleanupStore, SkipCount,
    SkipReason, SkippedItem, execute, plan,
};
pub use config::{Language, LogLevel, Settings, Theme};
pub use error::{CoreError, Result};
pub use paths::AppPaths;
pub use report::{
    MAX_LISTED_REPORTS, MAX_REPORT_RECORDS, REPORT_PREFIX, ReportFile, ReportFormat, ReportInput,
    ReportStore, ReportSummary, render,
};
pub use scanner::{
    CategoryResult, CategorySafety, CleanupCategory, ScanProgress, ScanReport, ScanStore, scan,
};
