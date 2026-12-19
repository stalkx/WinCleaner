import {
  ArrowRight,
  File as FileIcon,
  FileText,
  Folder,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { useT } from "../i18n";
import type { ReportsView } from "../lib/types";
import { Badge, Button, ChoiceChip, EmptyState, Sheet } from "../components/ui";

export interface ReportsPageProps {
  view: ReportsView;
  onGenerate: () => void;
  onRefresh: () => void;
  onFormatChanged: (value: "markdown" | "html") => void;
  onOpenFolder: () => void;
  onOpen: (path: string) => void;
  onDashboard: () => void;
}

export function ReportsPage({
  view: v,
  onGenerate,
  onRefresh,
  onFormatChanged,
  onOpenFolder,
  onOpen,
  onDashboard,
}: ReportsPageProps) {
  const t = useT();
  const statusTone = v.generating ? "is-warning" : "is-accent";

  const titleHint = `${t(
    "Audit what ClearWin has measured and removed, entirely on this computer.",
  )} ${t(
    "Reports contain only operations ClearWin actually recorded. Missing or malformed journal lines are skipped, never invented.",
  )} ${t(
    "A report is an audit record, not a backup or rollback journal. It cannot restore removed files, and it never includes file contents.",
  )}`;

  const heroHint = `${t(
    "Reports contain only operations ClearWin actually recorded. Missing or malformed journal lines are skipped, never invented.",
  )} ${t("No scripts or remote resources")}. ${t("Existing reports are never overwritten")}. ${t(
    "Nothing leaves this computer",
  )}.`;

  const footerHint = t(
    "Reports are generated locally and written only to the ClearWin data folder. No network request is made.",
  );

  return (
    <div className="page reports-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("REPORTS")}</div>
          <h1 className="page-title" data-tooltip={titleHint}>
            {t("Reports")}
            <span className="sr-only">. {titleHint}</span>
          </h1>
        </div>
        <div className="page-actions">
          {v.generating ? <Badge tone="warning">{t("WRITING")}</Badge> : null}
          <Button
            variant="secondary"
            compact
            disabled={v.generating}
            icon={<RefreshCw aria-hidden="true" />}
            onClick={onRefresh}
            hint={t("Reload the saved reports list from the reports folder.")}
          >
            {t("Refresh")}
          </Button>
        </div>
      </header>

      <section className="sheet reports-hero" aria-live="polite">
        <div className="reports-main">
          <div className="reports-phase-line">
            <div className="reports-phase-left">
              <span className={`status-dot ${statusTone}`} aria-hidden="true" />
              <span className={`phase-status ${statusTone}`}>{v.status}</span>
            </div>
            <Badge tone="info" hint={footerHint}>
              {t("LOCAL ONLY")}
            </Badge>
          </div>

          <h2 className="workspace-headline" data-tooltip={heroHint}>
            {v.headline}
            <span className="sr-only">. {heroHint}</span>
          </h2>
          <p className="workspace-detail">{v.detail}</p>

          <div className="reports-metrics metric-strip">
            <div
              className="metric"
              data-tooltip={t("Total valid operation journal entries available for reports.")}
            >
              <div className="metric-value numeric selectable">{v.recordsText}</div>
              <div className="metric-label">{t("Recorded operations")}</div>
            </div>
            <div className="metric" data-tooltip={t("Scan operations recorded in the journal.")}>
              <div className="metric-value numeric selectable">{v.scansText}</div>
              <div className="metric-label">{t("Scans")}</div>
            </div>
            <div
              className="metric"
              data-tooltip={t("Files removed by the most recent recorded cleanup.")}
            >
              <div
                className={`metric-value numeric selectable${v.removedKnown ? " reports-tone-accent" : " reports-tone-muted"}`}
              >
                {v.removedText}
              </div>
              <div className="metric-label">{t("Removed by last cleanup")}</div>
            </div>
            <div className="metric" data-tooltip={t("ClearWin reports currently stored locally.")}>
              <div className="metric-value numeric selectable">{v.savedText}</div>
              <div className="metric-label">{t("Saved reports")}</div>
            </div>
          </div>

          {v.coverageText !== "" ? <p className="reports-coverage">{v.coverageText}</p> : null}
          <p className="reports-last-cleanup">
            {t("Last cleanup:")} {v.lastCleanupText}
          </p>
        </div>
      </section>

      <Sheet
        title={t("Create a report")}
        hint={t("Choose a format, then write a dated file into the reports folder.")}
      >
        <div className="reports-create-row">
          <span className="reports-format-label">{t("Format")}</span>
          <div className="chip-row" role="radiogroup" aria-label={t("Format")}>
            <ChoiceChip
              selected={v.format === "markdown"}
              onClick={() => onFormatChanged("markdown")}
              hint={t("Plain-text Markdown report, easy to read or diff.")}
            >
              {t("Markdown")}
            </ChoiceChip>
            <ChoiceChip
              selected={v.format === "html"}
              onClick={() => onFormatChanged("html")}
              hint={t("Self-contained HTML report that opens in your browser.")}
            >
              {t("HTML")}
            </ChoiceChip>
          </div>
          <span className="reports-create-spacer" />
          <Button
            variant="primary"
            disabled={v.generating}
            onClick={onGenerate}
            hint={t(
              "Generate a new dated report in the selected format. Existing reports are never overwritten, and a report is an audit record, not a backup or rollback journal.",
            )}
          >
            {v.generating ? t("Generating…") : t("Generate report")}
          </Button>
        </div>

        <div className="reports-divider" aria-hidden="true" />

        <div className="reports-dir-row">
          <Folder className="reports-dir-icon" aria-hidden="true" />
          <span className="reports-dir-path mono truncate selectable" title={v.reportsDir}>
            {v.reportsDir}
          </span>
          <Button
            variant="secondary"
            compact
            icon={<Folder aria-hidden="true" />}
            onClick={onOpenFolder}
            hint={t("Open the reports folder in File Explorer.")}
          >
            {t("Open folder")}
          </Button>
        </div>

        {v.lastGenerated !== "" ? (
          <p className="reports-last-generated selectable">{v.lastGenerated}</p>
        ) : null}
      </Sheet>

      <Sheet
        title={t("Saved reports")}
        hint={t("Newest first. Only files written by ClearWin are listed.")}
        bodyClassName="reports-list-body"
      >
        {!v.hasReports ? (
          <EmptyState
            icon={<FileText />}
            title={t("No reports yet")}
            body={t(
              "Generate a report to keep a dated Markdown or HTML copy of the operation journal.",
            )}
          />
        ) : (
          <div className="reports-list">
            {v.rows.map((row) => (
              <div className="reports-row" key={row.path}>
                <span className="reports-row-tile" aria-hidden="true">
                  <FileIcon />
                </span>
                <div className="reports-row-copy">
                  <div className="reports-row-name mono truncate selectable" title={row.name}>
                    {row.name}
                  </div>
                  <div className="reports-row-when selectable">{row.when}</div>
                </div>
                <Badge tone="info">{row.format}</Badge>
                <span className="reports-row-size numeric selectable">{row.size}</span>
                <Button
                  variant="secondary"
                  compact
                  icon={<ArrowRight aria-hidden="true" />}
                  onClick={() => onOpen(row.path)}
                  hint={t("Open this report with its default application.")}
                >
                  {t("Open")}
                </Button>
              </div>
            ))}
          </div>
        )}
      </Sheet>

      <footer className="page-note reports-footer">
        <span
          className="page-note-hint"
          role="note"
          tabIndex={0}
          aria-label={footerHint}
          data-tooltip={footerHint}
        >
          <ShieldCheck size={14} aria-hidden="true" />
        </span>
        <Button
          variant="secondary"
          compact
          onClick={onDashboard}
          hint={t("Return to the Dashboard overview.")}
        >
          {t("Dashboard")}
        </Button>
      </footer>
    </div>
  );
}
