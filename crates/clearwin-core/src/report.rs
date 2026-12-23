//! Local activity reports in Markdown and HTML.
//!
//! A report is built only from data ClearWin already stores locally: the
//! append-only operation journal and, when present, the last cleanup report.
//! Nothing is fetched, uploaded, or estimated. Reports are written into the
//! application's own `reports` directory with an exclusive-create write so an
//! existing file is never overwritten.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::cleaner::CleanupReport;
use crate::error::{CoreError, Result};
use crate::format;
use crate::history::{OperationKind, OperationRecord};

/// Upper bound on the number of journal entries included in one report.
pub const MAX_REPORT_RECORDS: usize = 2_000;

/// Upper bound on the number of existing report files listed in the interface.
pub const MAX_LISTED_REPORTS: usize = 100;

/// Prefix used for every report file ClearWin writes.
pub const REPORT_PREFIX: &str = "clearwin-report-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportFormat {
    Markdown,
    Html,
}

impl ReportFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Html => "HTML",
        }
    }

    /// Parse the stable identifier used by the interface.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "markdown" | "md" => Some(Self::Markdown),
            "html" => Some(Self::Html),
            _ => None,
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "md" => Some(Self::Markdown),
            "html" => Some(Self::Html),
            _ => None,
        }
    }
}

/// Totals derived from the journal records included in a report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportSummary {
    pub total_operations: u64,
    pub scans: u64,
    pub cleanups: u64,
    pub dry_runs: u64,
    pub startup_changes: u64,
    pub restores: u64,
    pub failed: u64,
    pub cancelled: u64,
    pub removed_files: u64,
    pub removed_bytes: u64,
    pub measured_files: u64,
    pub measured_bytes: u64,
}

impl ReportSummary {
    pub fn from_records(records: &[OperationRecord]) -> Self {
        let mut summary = Self::default();

        for record in records {
            summary.total_operations += 1;
            if !record.success {
                summary.failed += 1;
            }
            if record.cancelled {
                summary.cancelled += 1;
            }

            match record.kind {
                OperationKind::Scan => {
                    summary.scans += 1;
                    summary.measured_files = summary.measured_files.saturating_add(record.files);
                    summary.measured_bytes = summary.measured_bytes.saturating_add(record.bytes);
                }
                OperationKind::Cleanup => {
                    summary.cleanups += 1;
                    if record.dry_run {
                        summary.dry_runs += 1;
                    } else {
                        summary.removed_files = summary.removed_files.saturating_add(record.files);
                        summary.removed_bytes = summary.removed_bytes.saturating_add(record.bytes);
                    }
                }
                OperationKind::Restore => summary.restores += 1,
                OperationKind::StartupChange => summary.startup_changes += 1,
            }
        }

        summary
    }
}

/// Everything a report needs. Borrowed so building a report allocates only the
/// rendered text, not another copy of the journal.
pub struct ReportInput<'a> {
    pub app_version: &'a str,
    pub portable: bool,
    pub generated_at_unix: i64,
    /// Number of valid records in the journal, which may exceed `records.len()`.
    pub total_records: usize,
    pub records: &'a [OperationRecord],
    pub last_cleanup: Option<&'a CleanupReport>,
}

impl ReportInput<'_> {
    pub fn summary(&self) -> ReportSummary {
        ReportSummary::from_records(self.records)
    }

    pub fn truncated(&self) -> bool {
        self.total_records > self.records.len()
    }
}

/// Render a report in the requested format. The output contains no scripts,
/// external stylesheets, or network references.
pub fn render(format: ReportFormat, input: &ReportInput<'_>) -> String {
    match format {
        ReportFormat::Markdown => render_markdown(input),
        ReportFormat::Html => render_html(input),
    }
}

fn render_markdown(input: &ReportInput<'_>) -> String {
    let summary = input.summary();
    let mut out = String::new();

    out.push_str("# ClearWin activity report\n\n");
    out.push_str(&format!(
        "- **Generated:** {}\n",
        datetime_utc(input.generated_at_unix)
    ));
    out.push_str(&format!(
        "- **Application:** ClearWin {} ({})\n",
        input.app_version,
        if input.portable {
            "portable"
        } else {
            "installed"
        }
    ));
    out.push_str(&format!(
        "- **Coverage:** {}\n",
        coverage_text(input.total_records, input.records.len())
    ));
    out.push_str(
        "- **Privacy:** Generated locally from ClearWin's operation journal. Nothing was uploaded.\n\n",
    );

    out.push_str("## Summary\n\n");
    out.push_str("| Metric | Value |\n| --- | --- |\n");
    out.push_str(&format!(
        "| Recorded operations | {} |\n",
        format::count(summary.total_operations)
    ));
    out.push_str(&format!("| Scans | {} |\n", format::count(summary.scans)));
    out.push_str(&format!(
        "| Cleanups | {} |\n",
        format::count(summary.cleanups)
    ));
    out.push_str(&format!(
        "| Dry runs | {} |\n",
        format::count(summary.dry_runs)
    ));
    out.push_str(&format!(
        "| Startup changes | {} |\n",
        format::count(summary.startup_changes)
    ));
    out.push_str(&format!(
        "| Restores | {} |\n",
        format::count(summary.restores)
    ));
    out.push_str(&format!(
        "| Failed operations | {} |\n",
        format::count(summary.failed)
    ));
    out.push_str(&format!(
        "| Cancelled operations | {} |\n",
        format::count(summary.cancelled)
    ));
    out.push_str(&format!(
        "| Files removed | {} |\n",
        format::count(summary.removed_files)
    ));
    out.push_str(&format!(
        "| Space removed | {} |\n",
        format::bytes(summary.removed_bytes)
    ));
    out.push_str(&format!(
        "| Files measured by scans | {} |\n",
        format::count(summary.measured_files)
    ));
    out.push_str(&format!(
        "| Space measured by scans | {} |\n\n",
        format::bytes(summary.measured_bytes)
    ));

    if let Some(cleanup) = input.last_cleanup {
        out.push_str("## Last cleanup\n\n");
        out.push_str(&format!(
            "- **Started:** {}\n",
            datetime_utc(cleanup.started_at_unix)
        ));
        out.push_str(&format!(
            "- **Finished:** {}\n",
            datetime_utc(cleanup.finished_at_unix)
        ));
        out.push_str(&format!("- **Duration:** {} ms\n", cleanup.duration_ms));
        out.push_str(&format!(
            "- **Mode:** {}\n",
            if cleanup.dry_run {
                "Dry run (validated, nothing removed)"
            } else {
                "Permanent removal"
            }
        ));
        out.push_str(&format!(
            "- **Result:** {}\n",
            if cleanup.cancelled {
                "Cancelled"
            } else {
                "Completed"
            }
        ));
        out.push_str(&format!(
            "- **Planned:** {} files · {}\n",
            format::count(cleanup.planned_files),
            format::bytes(cleanup.planned_bytes)
        ));
        out.push_str(&format!(
            "- **{}:** {} files · {}\n",
            if cleanup.dry_run {
                "Would remove"
            } else {
                "Removed"
            },
            format::count(cleanup.files),
            format::bytes(cleanup.bytes)
        ));
        out.push_str(&format!(
            "- **Skipped:** {}\n\n",
            format::count(cleanup.skipped_total())
        ));

        if !cleanup.categories.is_empty() {
            out.push_str("| Category | Files | Size | Skipped |\n| --- | --- | --- | --- |\n");
            for category in &cleanup.categories {
                out.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    md_cell(&category.title),
                    format::count(category.files),
                    format::bytes(category.bytes),
                    format::count(category.skipped)
                ));
            }
            out.push('\n');
        }

        if !cleanup.skipped.is_empty() {
            out.push_str("| Skip reason | Count |\n| --- | --- |\n");
            for reason in &cleanup.skipped {
                out.push_str(&format!(
                    "| {} | {} |\n",
                    md_cell(reason.reason.label()),
                    format::count(reason.count)
                ));
            }
            out.push('\n');
        }

        if !cleanup.skipped_samples.is_empty() {
            out.push_str("### Skipped samples\n\n");
            for item in &cleanup.skipped_samples {
                out.push_str(&format!(
                    "- `{}` — {}\n",
                    md_cell(&item.path),
                    item.reason.label()
                ));
            }
            out.push('\n');
        }
    }

    out.push_str("## Operation history\n\n");
    if input.records.is_empty() {
        out.push_str("No operations have been recorded yet.\n");
        return out;
    }

    out.push_str(
        "| Time (UTC) | Kind | Operation | Detail | Files | Size | Result |\n| --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for record in input.records {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            datetime_utc(record.timestamp_unix),
            kind_label(record),
            md_cell(&record.title),
            md_cell(&record.detail),
            count_or_dash(record.files),
            size_or_dash(record),
            outcome_label(record)
        ));
    }
    out.push('\n');
    out.push_str(
        "This report is an audit record, not a restore or rollback journal. It is stored only on this computer.\n",
    );
    out
}

fn render_html(input: &ReportInput<'_>) -> String {
    let summary = input.summary();
    let mut out = String::new();

    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta name=\"generator\" content=\"ClearWin\">\n");
    out.push_str("<title>ClearWin activity report</title>\n<style>\n");
    out.push_str(
        ":root{color-scheme:light}body{margin:0;padding:40px 24px;background:#f4f6f9;color:#101828;font-family:\"Segoe UI\",system-ui,-apple-system,sans-serif;line-height:1.5}main{max-width:1080px;margin:0 auto;background:#fff;border:1px solid #e4e7ec;border-radius:14px;padding:32px 36px}h1{font-size:26px;margin:0 0 4px}h2{font-size:17px;margin:28px 0 10px;padding-top:18px;border-top:1px solid #eef2f6}h2:first-of-type{border-top:0;padding-top:0}p{margin:8px 0}.muted{color:#667085;font-size:13px}.meta{margin:14px 0 0;padding:0;list-style:none;font-size:13px;color:#475467}.meta li{margin:4px 0}.meta strong{color:#101828}table{width:100%;border-collapse:collapse;margin:12px 0;font-size:13px}th{background:#f2f4f7;text-align:left;font-weight:600;color:#344054;padding:8px 10px;border:1px solid #e4e7ec}td{padding:8px 10px;border:1px solid #e4e7ec;vertical-align:top}tbody tr:nth-child(even) td{background:#fbfcfd}.num{text-align:right;white-space:nowrap}.path{font-family:Consolas,\"Cascadia Mono\",monospace;font-size:12px}.ok{color:#087443;font-weight:600}.warn{color:#b54708;font-weight:600}.bad{color:#b42318;font-weight:600}footer{margin-top:26px;padding-top:14px;border-top:1px solid #eef2f6;color:#667085;font-size:12px}\n",
    );
    out.push_str("</style>\n</head>\n<body>\n<main>\n");
    out.push_str("<h1>ClearWin activity report</h1>\n");
    out.push_str(&format!(
        "<p class=\"muted\">Generated {} · ClearWin {} ({})</p>\n",
        html(&datetime_utc(input.generated_at_unix)),
        html(input.app_version),
        if input.portable {
            "portable"
        } else {
            "installed"
        }
    ));
    out.push_str("<ul class=\"meta\">\n");
    out.push_str(&format!(
        "<li><strong>Coverage:</strong> {}</li>\n",
        html(&coverage_text(input.total_records, input.records.len()))
    ));
    out.push_str(
        "<li><strong>Privacy:</strong> Generated locally from ClearWin's operation journal. Nothing was uploaded.</li>\n",
    );
    out.push_str("</ul>\n");

    out.push_str("<h2>Summary</h2>\n<table><tbody>\n");
    html_metric(
        &mut out,
        "Recorded operations",
        &format::count(summary.total_operations),
    );
    html_metric(&mut out, "Scans", &format::count(summary.scans));
    html_metric(&mut out, "Cleanups", &format::count(summary.cleanups));
    html_metric(&mut out, "Dry runs", &format::count(summary.dry_runs));
    html_metric(
        &mut out,
        "Startup changes",
        &format::count(summary.startup_changes),
    );
    html_metric(&mut out, "Restores", &format::count(summary.restores));
    html_metric(
        &mut out,
        "Failed operations",
        &format::count(summary.failed),
    );
    html_metric(
        &mut out,
        "Cancelled operations",
        &format::count(summary.cancelled),
    );
    html_metric(
        &mut out,
        "Files removed",
        &format::count(summary.removed_files),
    );
    html_metric(
        &mut out,
        "Space removed",
        &format::bytes(summary.removed_bytes),
    );
    html_metric(
        &mut out,
        "Files measured by scans",
        &format::count(summary.measured_files),
    );
    html_metric(
        &mut out,
        "Space measured by scans",
        &format::bytes(summary.measured_bytes),
    );
    out.push_str("</tbody></table>\n");

    if let Some(cleanup) = input.last_cleanup {
        out.push_str("<h2>Last cleanup</h2>\n<table><tbody>\n");
        html_metric(&mut out, "Started", &datetime_utc(cleanup.started_at_unix));
        html_metric(
            &mut out,
            "Finished",
            &datetime_utc(cleanup.finished_at_unix),
        );
        html_metric(&mut out, "Duration", &format!("{} ms", cleanup.duration_ms));
        html_metric(
            &mut out,
            "Mode",
            if cleanup.dry_run {
                "Dry run (validated, nothing removed)"
            } else {
                "Permanent removal"
            },
        );
        html_metric(
            &mut out,
            "Result",
            if cleanup.cancelled {
                "Cancelled"
            } else {
                "Completed"
            },
        );
        html_metric(
            &mut out,
            "Planned",
            &format!(
                "{} files · {}",
                format::count(cleanup.planned_files),
                format::bytes(cleanup.planned_bytes)
            ),
        );
        html_metric(
            &mut out,
            if cleanup.dry_run {
                "Would remove"
            } else {
                "Removed"
            },
            &format!(
                "{} files · {}",
                format::count(cleanup.files),
                format::bytes(cleanup.bytes)
            ),
        );
        html_metric(&mut out, "Skipped", &format::count(cleanup.skipped_total()));
        out.push_str("</tbody></table>\n");

        if !cleanup.categories.is_empty() {
            out.push_str(
                "<table><thead><tr><th>Category</th><th class=\"num\">Files</th><th class=\"num\">Size</th><th class=\"num\">Skipped</th></tr></thead><tbody>\n",
            );
            for category in &cleanup.categories {
                out.push_str(&format!(
                    "<tr><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td></tr>\n",
                    html(&category.title),
                    format::count(category.files),
                    format::bytes(category.bytes),
                    format::count(category.skipped)
                ));
            }
            out.push_str("</tbody></table>\n");
        }

        if !cleanup.skipped.is_empty() {
            out.push_str(
                "<table><thead><tr><th>Skip reason</th><th class=\"num\">Count</th></tr></thead><tbody>\n",
            );
            for reason in &cleanup.skipped {
                out.push_str(&format!(
                    "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
                    html(reason.reason.label()),
                    format::count(reason.count)
                ));
            }
            out.push_str("</tbody></table>\n");
        }

        if !cleanup.skipped_samples.is_empty() {
            out.push_str("<h2>Skipped samples</h2>\n<table><thead><tr><th>Path</th><th>Reason</th></tr></thead><tbody>\n");
            for item in &cleanup.skipped_samples {
                out.push_str(&format!(
                    "<tr><td class=\"path\">{}</td><td>{}</td></tr>\n",
                    html(&item.path),
                    html(item.reason.label())
                ));
            }
            out.push_str("</tbody></table>\n");
        }
    }

    out.push_str("<h2>Operation history</h2>\n");
    if input.records.is_empty() {
        out.push_str("<p class=\"muted\">No operations have been recorded yet.</p>\n");
    } else {
        out.push_str("<table><thead><tr><th>Time (UTC)</th><th>Kind</th><th>Operation</th><th>Detail</th><th class=\"num\">Files</th><th class=\"num\">Size</th><th>Result</th></tr></thead><tbody>\n");
        for record in input.records {
            out.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"{}\">{}</td></tr>\n",
                html(&datetime_utc(record.timestamp_unix)),
                html(kind_label(record)),
                html(&record.title),
                html(&record.detail),
                count_or_dash(record.files),
                size_or_dash(record),
                outcome_class(record),
                outcome_label(record)
            ));
        }
        out.push_str("</tbody></table>\n");
    }

    out.push_str("<footer>This report is an audit record, not a restore or rollback journal. It is stored only on this computer.</footer>\n");
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

fn html_metric(out: &mut String, label: &str, value: &str) {
    out.push_str(&format!(
        "<tr><td>{}</td><td>{}</td></tr>\n",
        html(label),
        html(value)
    ));
}

pub fn coverage_text(total: usize, included: usize) -> String {
    if total == 0 {
        "No operations have been recorded yet.".to_string()
    } else if total > included {
        format!(
            "Showing the most recent {} of {} recorded operations. The summary covers the listed operations.",
            format::count(included as u64),
            format::count(total as u64)
        )
    } else {
        format!(
            "All {} recorded operations are included.",
            format::count(total as u64)
        )
    }
}

fn kind_label(record: &OperationRecord) -> &'static str {
    match record.kind {
        OperationKind::Scan => "Scan",
        OperationKind::Cleanup if record.dry_run => "Cleanup (dry run)",
        OperationKind::Cleanup => "Cleanup",
        OperationKind::Restore => "Restore",
        OperationKind::StartupChange => "Startup change",
    }
}

fn outcome_label(record: &OperationRecord) -> &'static str {
    if record.cancelled {
        "Cancelled"
    } else if record.success {
        "Completed"
    } else {
        "Failed"
    }
}

fn outcome_class(record: &OperationRecord) -> &'static str {
    if record.cancelled {
        "warn"
    } else if record.success {
        "ok"
    } else {
        "bad"
    }
}

fn count_or_dash(value: u64) -> String {
    if value == 0 {
        "—".to_string()
    } else {
        format::count(value)
    }
}

fn size_or_dash(record: &OperationRecord) -> String {
    if record.bytes == 0 {
        "—".to_string()
    } else {
        format::bytes(record.bytes)
    }
}

fn datetime_utc(timestamp_unix: i64) -> String {
    DateTime::from_timestamp(timestamp_unix, 0)
        .map(|value| value.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| "Unknown time".to_string())
}

fn md_cell(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
        .replace('|', "\\|")
        .trim()
        .to_string()
}

fn html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// One report file present in the reports directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportFile {
    pub name: String,
    pub path: PathBuf,
    pub format: ReportFormat,
    pub bytes: u64,
    pub modified_unix: i64,
}

/// Writes reports into an application-owned directory and lists them back.
#[derive(Debug, Clone)]
pub struct ReportStore {
    dir: PathBuf,
}

impl ReportStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Write `contents` under a timestamped name. An existing file is never
    /// overwritten: a numeric suffix is used instead.
    pub fn write(
        &self,
        format: ReportFormat,
        contents: &str,
        timestamp_unix: i64,
    ) -> Result<ReportFile> {
        fs::create_dir_all(&self.dir).map_err(|error| CoreError::io(self.dir.clone(), error))?;

        let base = format!(
            "{REPORT_PREFIX}{}",
            DateTime::from_timestamp(timestamp_unix, 0)
                .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
                .format("%Y%m%d-%H%M%S")
        );
        let extension = format.extension();

        for attempt in 0..1_000u32 {
            let name = if attempt == 0 {
                format!("{base}.{extension}")
            } else {
                format!("{base}-{}.{extension}", attempt + 1)
            };
            let path = self.dir.join(&name);

            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(CoreError::io(path, error)),
            };

            file.write_all(contents.as_bytes())
                .map_err(|error| CoreError::io(path.clone(), error))?;
            file.flush()
                .map_err(|error| CoreError::io(path.clone(), error))?;

            let metadata =
                fs::metadata(&path).map_err(|error| CoreError::io(path.clone(), error))?;
            return Ok(ReportFile {
                name,
                path: path.clone(),
                format,
                bytes: metadata.len(),
                modified_unix: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs() as i64)
                    .unwrap_or(timestamp_unix),
            });
        }

        Err(CoreError::Config(
            "too many report files share the same timestamp".into(),
        ))
    }

    /// Newest first. Only regular files written by ClearWin are listed;
    /// symbolic links and unrelated files are ignored.
    pub fn list(&self) -> Vec<ReportFile> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(_) => return Vec::new(),
        };

        let mut files = Vec::new();
        for entry in entries.flatten() {
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => continue,
            };
            if !file_type.is_file() {
                continue;
            }

            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !name.starts_with(REPORT_PREFIX) {
                continue;
            }
            let Some(format) = path
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(ReportFormat::from_extension)
            else {
                continue;
            };

            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            files.push(ReportFile {
                name: name.to_string(),
                path,
                format,
                bytes: metadata.len(),
                modified_unix: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs() as i64)
                    .unwrap_or(0),
            });
        }

        files.sort_by(|left, right| {
            right
                .modified_unix
                .cmp(&left.modified_unix)
                .then_with(|| right.name.cmp(&left.name))
        });
        files.truncate(MAX_LISTED_REPORTS);
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cleaner::{CleanupCategoryResult, SkipCount, SkipReason, SkippedItem};
    use crate::scanner::CategorySafety;

    fn record(
        kind: OperationKind,
        files: u64,
        bytes: u64,
        success: bool,
        cancelled: bool,
        dry_run: bool,
    ) -> OperationRecord {
        let mut record = OperationRecord::new(kind, "Operation", "Detail", files, bytes, success);
        record.timestamp_unix = 1_700_000_000;
        record.cancelled = cancelled;
        record.dry_run = dry_run;
        record
    }

    fn cleanup_report() -> CleanupReport {
        CleanupReport {
            started_at_unix: 1_700_000_000,
            finished_at_unix: 1_700_000_002,
            duration_ms: 2_000,
            dry_run: false,
            cancelled: false,
            plan_truncated: false,
            planned_files: 5,
            planned_bytes: 5_120,
            processed_files: 5,
            files: 4,
            bytes: 4_096,
            categories: vec![CleanupCategoryResult {
                id: "user-temp".into(),
                title: "Your temporary files".into(),
                safety: CategorySafety::Safe,
                files: 4,
                bytes: 4_096,
                skipped: 1,
            }],
            skipped: vec![SkipCount {
                reason: SkipReason::InUse,
                count: 1,
            }],
            skipped_samples: vec![SkippedItem {
                path: r"C:\Users\Example\AppData\Local\Temp\locked.tmp".into(),
                reason: SkipReason::InUse,
            }],
        }
    }

    fn input<'a>(
        records: &'a [OperationRecord],
        cleanup: Option<&'a CleanupReport>,
    ) -> ReportInput<'a> {
        ReportInput {
            app_version: "0.1.0",
            portable: true,
            generated_at_unix: 1_700_000_100,
            total_records: records.len(),
            records,
            last_cleanup: cleanup,
        }
    }

    #[test]
    fn summary_counts_each_kind_and_excludes_dry_run_removals() {
        let records = vec![
            record(OperationKind::Scan, 10, 1_024, true, false, false),
            record(OperationKind::Cleanup, 3, 512, true, false, false),
            record(OperationKind::Cleanup, 9, 9_999, true, false, true),
            record(OperationKind::Cleanup, 0, 0, false, false, false),
            record(OperationKind::StartupChange, 0, 0, true, false, false),
            record(OperationKind::Scan, 2, 100, false, true, false),
        ];

        let summary = ReportSummary::from_records(&records);
        assert_eq!(summary.total_operations, 6);
        assert_eq!(summary.scans, 2);
        assert_eq!(summary.cleanups, 3);
        assert_eq!(summary.dry_runs, 1);
        assert_eq!(summary.startup_changes, 1);
        assert_eq!(summary.failed, 2);
        assert_eq!(summary.cancelled, 1);
        assert_eq!(summary.removed_files, 3);
        assert_eq!(summary.removed_bytes, 512);
        assert_eq!(summary.measured_files, 12);
        assert_eq!(summary.measured_bytes, 1_124);
    }

    #[test]
    fn markdown_contains_summary_and_escapes_table_cells() {
        let mut item = record(OperationKind::Cleanup, 1, 10, true, false, false);
        item.title = "Odd | title".into();
        item.detail = "line one\nline two".into();
        let records = [item];
        let text = render(ReportFormat::Markdown, &input(&records, None));

        assert!(text.starts_with("# ClearWin activity report"));
        assert!(text.contains("| Recorded operations | 1 |"));
        assert!(text.contains("Odd \\| title"));
        assert!(text.contains("line one line two"));
        assert!(text.contains("2023-11-14 22:13:20 UTC"));
        assert!(text.contains("Completed"));
    }

    #[test]
    fn html_escapes_untrusted_text_and_has_no_scripts() {
        let mut item = record(OperationKind::Scan, 1, 10, true, false, false);
        item.title = "<script>alert('x')</script>".into();
        item.detail = "A & B".into();
        let records = [item];
        let text = render(ReportFormat::Html, &input(&records, None));

        assert!(text.contains("<!DOCTYPE html>"));
        assert!(text.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
        assert!(text.contains("A &amp; B"));
        assert!(!text.contains("<script>alert"));
        assert!(!text.contains("http://") && !text.contains("https://"));
    }

    #[test]
    fn empty_history_is_reported_honestly() {
        let text = render(ReportFormat::Markdown, &input(&[], None));
        assert!(text.contains("No operations have been recorded yet."));
        assert!(text.contains("| Scans | 0 |"));
    }

    #[test]
    fn last_cleanup_section_lists_categories_and_skips() {
        let cleanup = cleanup_report();
        let records = [record(OperationKind::Cleanup, 4, 4_096, true, false, false)];
        let text = render(ReportFormat::Markdown, &input(&records, Some(&cleanup)));

        assert!(text.contains("## Last cleanup"));
        assert!(text.contains("Your temporary files"));
        assert!(text.contains("in use by another app"));
        assert!(text.contains("locked.tmp"));
        assert!(text.contains("- **Removed:** 4 files · 4.00 KB"));
    }

    #[test]
    fn truncation_is_disclosed() {
        let records = [record(OperationKind::Scan, 1, 10, true, false, false)];
        let mut report_input = input(&records, None);
        report_input.total_records = 5_000;
        let text = render(ReportFormat::Markdown, &report_input);

        assert!(text.contains("Showing the most recent 1 of 5,000 recorded operations."));
    }

    #[test]
    fn report_formats_parse_aliases() {
        assert_eq!(ReportFormat::parse("md"), Some(ReportFormat::Markdown));
        assert_eq!(
            ReportFormat::parse("Markdown"),
            Some(ReportFormat::Markdown)
        );
        assert_eq!(ReportFormat::parse("HTML"), Some(ReportFormat::Html));
        assert_eq!(ReportFormat::parse("pdf"), None);
        assert_eq!(ReportFormat::Markdown.extension(), "md");
        assert_eq!(ReportFormat::Html.extension(), "html");
    }

    #[test]
    fn report_store_writes_unique_files_and_lists_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReportStore::new(dir.path().join("reports"));

        let first = store
            .write(ReportFormat::Markdown, "# first", 1_700_000_000)
            .unwrap();
        assert_eq!(first.name, "clearwin-report-20231114-221320.md");
        assert_eq!(first.bytes, 7);

        let second = store
            .write(ReportFormat::Markdown, "# second", 1_700_000_000)
            .unwrap();
        assert_eq!(second.name, "clearwin-report-20231114-221320-2.md");

        let html = store
            .write(ReportFormat::Html, "<html></html>", 1_700_000_000)
            .unwrap();
        assert_eq!(html.name, "clearwin-report-20231114-221320.html");

        fs::write(store.dir().join("notes.txt"), "unrelated").unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 3);
        assert!(
            listed
                .iter()
                .all(|file| file.name.starts_with(REPORT_PREFIX))
        );
    }

    #[test]
    fn report_store_lists_newest_first_and_ignores_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReportStore::new(dir.path());
        store
            .write(ReportFormat::Markdown, "old", 1_600_000_000)
            .unwrap();
        store
            .write(ReportFormat::Markdown, "new", 1_700_000_000)
            .unwrap();

        let listed = store.list();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "clearwin-report-20231114-221320.md");
        assert!(listed[0].modified_unix >= listed[1].modified_unix);
    }

    #[test]
    fn empty_store_lists_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReportStore::new(dir.path().join("missing"));
        assert!(store.list().is_empty());
    }
}
