import { useState } from "react";
import { Check, Folder, Info, RefreshCw, ShieldCheck } from "lucide-react";
import { useT } from "../i18n";
import type {
  BrowserView,
  CleanupCategoryRowView,
  CleanupSummaryRowView,
  CleanupView,
} from "../lib/types";
import { Badge, Bar, Button } from "../components/ui";
import {
  BrowserCleanupActions,
  BrowserCleanupPanel,
  type BrowserCleanupActionHandlers,
} from "./BrowserCleanup";

export interface CleanupSystemActions {
  onStartScan: () => void;
  onCancelScan: () => void;
  onToggle: (id: string) => void;
  onPreview: () => void;
  onCancelPreview: () => void;
  onRequestConfirm: () => void;
  onConfirm: () => void;
  onCancelConfirm: () => void;
  onCancelCleanup: () => void;
}

export interface CleanupPageProps {
  cleanup: CleanupView;
  browsers: BrowserView;
  systemActions: CleanupSystemActions;
  browserActions: BrowserCleanupActionHandlers;
}

function CategoryRow({
  row,
  selectable,
  onToggle,
}: {
  row: CleanupCategoryRowView;
  selectable: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  return (
    <div
      role="checkbox"
      aria-checked={row.selected}
      aria-disabled={!selectable}
      aria-label={row.title}
      aria-description={row.description}
      data-tooltip={row.description}
      tabIndex={selectable ? 0 : -1}
      className={`category-row${row.selected ? " is-selected" : ""}${selectable ? "" : " is-locked"}`}
      onClick={() => {
        if (selectable) onToggle();
      }}
      onKeyDown={(event) => {
        if (!selectable) return;
        if (event.key === " " || event.key === "Enter") {
          event.preventDefault();
          onToggle();
        }
      }}
    >
      {selectable ? (
        <span
          className={`category-check${row.selected ? " is-checked" : ""}`}
          aria-hidden="true"
        >
          {row.selected ? <Check /> : null}
        </span>
      ) : (
        <span
          className={`category-state${row.present ? (row.sensitive ? " is-warning" : " is-accent") : " is-muted"}`}
          aria-hidden="true"
        >
          {row.sensitive ? <Info /> : <Check />}
        </span>
      )}

      <div className="category-copy">
        <div className="category-title-line">
          <span className="category-title">{row.title}</span>
          <Badge tone={row.sensitive ? "warning" : "muted"}>{row.safety}</Badge>
          {!row.present ? (
            <Badge tone="muted">{row.measured ? t("NOT FOUND") : t("NOT MEASURED")}</Badge>
          ) : null}
        </div>
        {row.note !== "" ? <p className="category-note">{row.note}</p> : null}
        {row.skipped !== "" ? <p className="category-skipped">{row.skipped}</p> : null}
      </div>

      <div className="category-figures">
        <span className={`category-size${row.present ? " is-present" : ""}`}>{row.size}</span>
        <span className="category-files">{row.files}</span>
      </div>
    </div>
  );
}

function SummaryRow({ row }: { row: CleanupSummaryRowView }) {
  const t = useT();
  const isMissing = row.note !== "" && row.note === t("Not on this PC");
  return (
    <div className="summary-row">
      <span
        className={`summary-icon${row.sensitive ? " is-warning" : row.present ? " is-accent" : " is-muted"}`}
        aria-hidden="true"
      >
        {row.sensitive ? <Info /> : <Check />}
      </span>
      <div className="summary-copy">
        <div className="summary-title-line">
          <span className="summary-title">{row.title}</span>
          {row.sensitive ? <Badge tone="warning">{t("SENSITIVE")}</Badge> : null}
        </div>
        {row.note !== "" ? (
          <p className={isMissing ? "summary-note is-muted" : "summary-note"}>{row.note}</p>
        ) : null}
      </div>
      <span className="summary-files">{row.files}</span>
      <span className={`summary-size${row.present ? "" : " is-muted"}`}>{row.size}</span>
    </div>
  );
}

function SystemCleanupActions({
  view: v,
  actions,
}: {
  view: CleanupView;
  actions: CleanupSystemActions;
}) {
  const t = useT();
  const cleanupMode =
    v.cleanupPlanning ||
    v.cleanupRunning ||
    v.cleanupHasPlan ||
    v.cleanupHasReport ||
    v.cleanupConfirming;
  const idle = !v.scanning && !v.scanHasResult && !cleanupMode;
  const results = !v.scanning && v.scanHasResult && !cleanupMode;

  return (
    <>
      {v.scanning ? (
        <Button
          variant="secondary"
          onClick={actions.onCancelScan}
          hint={t("Stop the scan now and keep every measurement already taken.")}
        >
          {t("Cancel scan")}
        </Button>
      ) : null}
      {v.cleanupPlanning ? (
        <Button
          variant="secondary"
          onClick={actions.onCancelPreview}
          hint={t("Stop building the preview. Nothing is deleted.")}
        >
          {t("Cancel preview")}
        </Button>
      ) : null}
      {v.cleanupRunning ? (
        <Button
          variant="secondary"
          onClick={actions.onCancelCleanup}
          hint={t("Stop cleanup after the current file. Files already removed stay removed.")}
        >
          {t("Cancel cleanup")}
        </Button>
      ) : null}
      {v.cleanupHasPlan && !v.cleanupConfirming ? (
        <Button
          variant="secondary"
          onClick={actions.onCancelPreview}
          hint={t("Close this preview without deleting anything.")}
        >
          {t("Discard preview")}
        </Button>
      ) : null}
      {results ? (
        <Button
          variant="secondary"
          onClick={actions.onStartScan}
          hint={t("Scan approved locations again for a fresh measurement.")}
          icon={<RefreshCw aria-hidden="true" />}
        >
          {t("Scan again")}
        </Button>
      ) : null}
      {idle ? (
        <Button
          variant="primary"
          onClick={actions.onStartScan}
          hint={t("Scan approved temporary folders and caches. Nothing is removed.")}
        >
          {t("Start scan")}
        </Button>
      ) : null}
    </>
  );
}

function SystemCleanupPanel({
  view: v,
  actions,
}: {
  view: CleanupView;
  actions: CleanupSystemActions;
}) {
  const t = useT();

  const cleanupMode =
    v.cleanupPlanning ||
    v.cleanupRunning ||
    v.cleanupHasPlan ||
    v.cleanupHasReport ||
    v.cleanupConfirming;
  const idle = !v.scanning && !v.scanHasResult && !cleanupMode;
  const results = !v.scanning && v.scanHasResult && !cleanupMode;
  const selectorVisible = idle || results;
  const selectorEnabled =
    results &&
    !v.cleanupPlanning &&
    !v.cleanupRunning &&
    !v.cleanupHasPlan &&
    !v.cleanupHasReport &&
    !v.cleanupConfirming;
  const progressVisible = v.scanning || v.cleanupPlanning || v.cleanupRunning;
  const summaryVisible = v.cleanupHasPlan || v.cleanupHasReport;

  const statusText = cleanupMode ? v.cleanupStatus : v.scanStatus;
  const headlineText = cleanupMode ? v.cleanupHeadline : v.scanHeadline;
  const detailText = cleanupMode ? v.cleanupDetail : v.scanDetail;
  const metricTotal = cleanupMode ? v.cleanupTotal : v.scanTotal;
  const metricFiles = cleanupMode ? v.cleanupFiles : v.scanFiles;
  const metricDuration = cleanupMode ? v.cleanupDuration : v.scanDuration;
  const metricTotalLabel = cleanupMode
    ? v.cleanupTotalLabel
    : v.scanning
      ? t("Measured so far")
      : t("Recoverable");
  const metricFilesLabel = cleanupMode ? v.cleanupFilesLabel : t("Files found");
  const progressValue = v.scanning ? v.scanProgress : v.cleanupProgress;
  const progressCount = v.scanning ? v.scanCategoryProgress : v.cleanupCategoryProgress;
  const progressPath = v.scanning
    ? v.scanCurrentCategory !== ""
      ? v.scanCurrentPath !== ""
        ? `${v.scanCurrentCategory} · ${v.scanCurrentPath}`
        : v.scanCurrentCategory
      : v.scanCurrentPath
    : v.cleanupCurrentPath;

  const statusTone = cleanupMode
    ? v.cleanupConfirming
      ? "is-danger"
      : v.cleanupLastCancelled
        ? "is-warning"
        : "is-accent"
    : v.scanning
      ? "is-accent"
      : v.scanLastCancelled
        ? "is-warning"
        : v.scanHasResult
          ? "is-accent"
          : "is-muted";

  const dryRunBadge =
    v.cleanupDryRun || (v.cleanupHasPlan && v.dryRunDefault);

  const selectorHint = results
    ? t(
        "Select the categories to clean. Safe categories start selected; sensitive categories start off and are never selected automatically.",
      )
    : t("ClearWin measures only approved temporary locations. Every file is checked again before removal.");

  const summaryHint = v.cleanupHasReport
    ? t(
        "Persisted locally in data\\last_cleanup.json. No file list is uploaded or retained in the report.",
      )
    : t("These files passed the safety checks. Nothing has been removed yet.");

  const decisionNote = v.dryRunDefault
    ? t(
        "The next step validates every file and deletes nothing. Turn off preview mode in Settings to clean for real.",
      )
    : v.confirmBeforeDelete
      ? t("You will see one final confirmation before any file is removed.")
      : t("The next step starts permanent deletion. The preview itself is always required.");

  return (
    <>
      <section className="sheet cleanup-workspace" aria-live="polite">
        <div className="cleanup-workspace-body">
          <div className="phase-line">
            <div className="phase-left">
              <span className={`status-dot ${statusTone}`} aria-hidden="true" />
              <span className={`phase-status ${statusTone}`}>{statusText}</span>
              {progressCount !== "" ? (
                <span className="phase-count">{progressCount}</span>
              ) : null}
            </div>
            {v.cleanupHasPlan || v.cleanupRunning || v.cleanupHasReport ? (
              <Badge
                tone={dryRunBadge ? "info" : "warning"}
                hint={
                  dryRunBadge
                    ? t("Preview mode: every file is validated but nothing is deleted.")
                    : t(
                        "Permanent deletion: approved files are deleted and are not moved to the Recycle Bin.",
                      )
                }
              >
                {dryRunBadge ? t("DRY RUN") : t("PERMANENT")}
              </Badge>
            ) : null}
          </div>

          <h2 className="workspace-headline">{headlineText}</h2>
          <p className="workspace-detail">{detailText}</p>

          <div className="workspace-metrics">
            <div className="metric-strip cleanup-metrics">
              <div className="metric">
                <div className="metric-value numeric selectable">{metricTotal}</div>
                <div className="metric-label">{metricTotalLabel}</div>
              </div>
              <div className="metric">
                <div className="metric-value numeric selectable">{metricFiles}</div>
                <div className="metric-label">{metricFilesLabel}</div>
              </div>
              <div className="metric">
                <div className="metric-value numeric selectable">{metricDuration}</div>
                <div className="metric-label">{t("Duration")}</div>
              </div>
            </div>

            {results ? (
              <div className="selected-summary">
                <div className="selected-copy">
                  <span className="selected-label">{t("Selected")}</span>
                  <span className="selected-total numeric selectable">{v.cleanupSelectedTotal}</span>
                  <span className="selected-files">{v.cleanupSelectedFiles}</span>
                </div>
                <Button
                  variant="primary"
                  onClick={actions.onPreview}
                  disabled={v.cleanupSelectedCount <= 0}
                  hint={t("Build a preview of the selected categories. No files are removed yet.")}
                >
                  {t("Clean selected")}
                </Button>
              </div>
            ) : null}
          </div>

          {progressVisible ? (
            <div className="workspace-progress">
              <Bar percent={Math.round(progressValue * 100)} label={statusText} />
              {progressPath !== "" ? (
                <div className="progress-path">
                  <Folder size={12} aria-hidden="true" />
                  <span className="mono selectable">{progressPath}</span>
                </div>
              ) : null}
              {v.cleanupRunning && v.cleanupSkippedText !== "" ? (
                <p className="progress-warning">{v.cleanupSkippedText}</p>
              ) : null}
            </div>
          ) : null}

          {results || v.cleanupPlanning || v.cleanupHasPlan || v.cleanupRunning ? (
            <p className="workspace-selection">{v.cleanupSelection}</p>
          ) : null}

          {v.cleanupSensitiveNote !== "" ? (
            <p className="workspace-sensitive">{v.cleanupSensitiveNote}</p>
          ) : null}

          {selectorVisible ? (
            <div className="selector-section">
              <div className="section-rule" aria-hidden="true" />
              <div className="section-heading">
                <h3 className="section-title" data-tooltip={selectorHint}>
                  {results ? t("Scan results") : t("Categories")}
                  <span className="sr-only">. {selectorHint}</span>
                </h3>
              </div>

              <div className="category-list">
                {v.categories.map((row) => (
                  <CategoryRow
                    key={row.id}
                    row={row}
                    selectable={selectorEnabled && row.present}
                    onToggle={() => actions.onToggle(row.id)}
                  />
                ))}
              </div>
            </div>
          ) : null}

          {summaryVisible ? (
            <div className="summary-section">
              <div className="section-rule" aria-hidden="true" />
              <div className="section-heading">
                <h3 className="section-title" data-tooltip={summaryHint}>
                  {v.cleanupHasReport
                    ? v.cleanupDryRun
                      ? t("Preview result")
                      : t("Cleanup result")
                    : t("Preview breakdown")}
                  <span className="sr-only">. {summaryHint}</span>
                </h3>
              </div>

              <div className="summary-list">
                {v.summary.map((row, index) => (
                  <SummaryRow key={`${row.title}-${index}`} row={row} />
                ))}
              </div>

              {v.cleanupSampleCaption !== "" && v.samples.length > 0 ? (
                <div className="sample-block">
                  <div className="sample-caption">{v.cleanupSampleCaption}</div>
                  <div className="sample-list">
                    {v.samples.map((sample, index) => (
                      <div className="sample-row mono selectable" key={`${sample}-${index}`}>
                        {sample}
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}

              {v.cleanupSkippedText !== "" ? (
                <p className="summary-skipped">{v.cleanupSkippedText}</p>
              ) : null}

              {v.cleanupHasPlan && !v.cleanupConfirming ? (
                <div className="decision-row">
                  <div className="decision-copy" data-tooltip={decisionNote}>
                    <div className="decision-title">
                      {v.dryRunDefault ? t("Preview mode is on") : t("Permanent deletion")}
                    </div>
                    <span className="sr-only">{decisionNote}</span>
                  </div>
                  <Button
                    variant="secondary"
                    onClick={actions.onCancelPreview}
                    hint={t("Close this preview without deleting anything.")}
                  >
                    {t("Discard")}
                  </Button>
                  {v.dryRunDefault ? (
                    <Button
                      variant="primary"
                      onClick={actions.onRequestConfirm}
                      disabled={!v.cleanupCanRemove}
                      hint={t("Validate every planned file and report what would be removed. Nothing is deleted.")}
                    >
                      {t("Run dry run")}
                    </Button>
                  ) : (
                    <Button
                      variant="danger"
                      onClick={actions.onRequestConfirm}
                      disabled={!v.cleanupCanRemove}
                      hint={t("Permanently delete the planned files. A final confirmation is shown when enabled.")}
                    >
                      {t("Remove permanently")}
                    </Button>
                  )}
                </div>
              ) : null}

              {v.cleanupConfirming ? (
                <div className="confirm-panel" role="alert">
                  <span className="confirm-icon" aria-hidden="true">
                    <Info />
                  </span>
                  <div className="confirm-copy">
                    <div className="confirm-title">{t("This action cannot be undone")}</div>
                    <p className="confirm-description">
                      {t("Files are removed permanently and are not moved to the Recycle Bin.")}
                    </p>
                  </div>
                  <Button
                    variant="secondary"
                    onClick={actions.onCancelConfirm}
                    hint={t("Cancel the deletion. Nothing is changed.")}
                  >
                    {t("Cancel")}
                  </Button>
                  <Button
                    variant="danger"
                    onClick={actions.onConfirm}
                    hint={t("Permanently delete the validated files now. This cannot be undone.")}
                  >
                    {t("Delete permanently")}
                  </Button>
                </div>
              ) : null}

              {v.cleanupHasReport ? (
                <div className="report-next-row">
                  <Button
                    variant="primary"
                    onClick={actions.onStartScan}
                    hint={t("Run a new scan to measure what remains.")}
                  >
                    {t("Scan again")}
                  </Button>
                </div>
              ) : null}
            </div>
          ) : null}
        </div>
      </section>

      <footer className="page-note">
        <span
          className="page-note-hint"
          role="note"
          tabIndex={0}
          aria-label={t(
            "Cleanup is deny-by-default: approved roots only, no reparse traversal, and no removal without an explicit preview and approval.",
          )}
          data-tooltip={t(
            "Cleanup is deny-by-default: approved roots only, no reparse traversal, and no removal without an explicit preview and approval.",
          )}
        >
          <ShieldCheck size={14} aria-hidden="true" />
        </span>
      </footer>
    </>
  );
}

export function CleanupPage({
  cleanup,
  browsers,
  systemActions,
  browserActions,
}: CleanupPageProps) {
  const t = useT();
  const [mode, setMode] = useState<"system" | "browsers">("system");

  return (
    <div className="page cleanup-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("CLEANUP")}</div>
          <h1
            className="page-title"
            data-tooltip={t("Scan, review, and clean in one place. Nothing is removed without your approval.")}
          >
            {t("Cleanup")}
            <span className="sr-only">
              . {t("Scan, review, and clean in one place. Nothing is removed without your approval.")}
            </span>
          </h1>
        </div>
        <div className="page-actions">
          <div
            className="segmented cleanup-mode-switch"
            role="radiogroup"
            aria-label={t("Cleanup section")}
          >
            <button
              type="button"
              className="segmented-option"
              role="radio"
              aria-checked={mode === "system"}
              aria-label={t("System")}
              aria-description={t("System cleanup")}
              data-tooltip={t("System cleanup")}
              onClick={() => setMode("system")}
            >
              {t("System")}
            </button>
            <button
              type="button"
              className="segmented-option"
              role="radio"
              aria-checked={mode === "browsers"}
              aria-label={t("Browsers")}
              aria-description={t("Browser cleanup")}
              data-tooltip={t("Browser cleanup")}
              onClick={() => setMode("browsers")}
            >
              {t("Browsers")}
            </button>
          </div>
          {mode === "system" ? (
            <SystemCleanupActions view={cleanup} actions={systemActions} />
          ) : (
            <BrowserCleanupActions view={browsers} actions={browserActions} />
          )}
        </div>
      </header>

      {mode === "system" ? (
        <SystemCleanupPanel view={cleanup} actions={systemActions} />
      ) : (
        <BrowserCleanupPanel view={browsers} actions={browserActions} />
      )}
    </div>
  );
}
