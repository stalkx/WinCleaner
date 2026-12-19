import { Check, Globe, HardDrive, Info, RefreshCw, ShieldCheck } from "lucide-react";
import { useT } from "../i18n";
import type {
  BrowserProfileRowView,
  BrowserRowView,
  BrowserView,
  CleanupSummaryRowView,
} from "../lib/types";
import { Badge, Bar, Button, Sheet } from "../components/ui";

export interface BrowsersPageProps {
  view: BrowserView;
  onRefresh: () => void;
  onMeasure: () => void;
  onCancelMeasure: () => void;
  onToggle: (id: string) => void;
  onPreview: () => void;
  onCancelPreview: () => void;
  onRequestConfirm: () => void;
  onConfirm: () => void;
  onCancelConfirm: () => void;
  onCancelCleanup: () => void;
}

function DetectedBrowserRow({ row }: { row: BrowserRowView }) {
  return (
    <div className={`browser-row${row.running ? " is-running" : ""}`}>
      <span
        className={`browser-tile${row.installed ? (row.running ? " is-warning" : " is-accent") : " is-muted"}`}
        aria-hidden="true"
      >
        <Globe />
      </span>
      <div className="browser-copy">
        <div className={`browser-name${row.installed ? "" : " is-muted"}`}>{row.name}</div>
        <div className="browser-detail">{row.detail}</div>
      </div>
      <span className="browser-profiles">{row.profiles}</span>
      <Badge
        tone={row.running ? "warning" : row.installed ? "accent" : "muted"}
      >
        {row.status}
      </Badge>
    </div>
  );
}

function ProfileRow({
  row,
  selectable,
  onToggle,
}: {
  row: BrowserProfileRowView;
  selectable: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  const hint = row.running
    ? t("This browser is running. Close it before selecting cache folders to clean.")
    : !selectable
      ? t("Selection is locked until the current operation finishes.")
      : t(
          "Select this profile's cache folders to clean. Site data, history, passwords, and bookmarks are never touched.",
        );
  return (
    <div
      role="checkbox"
      aria-checked={row.selected}
      aria-disabled={!selectable}
      aria-label={`${row.browser} ${row.title}`}
      aria-description={hint}
      data-tooltip={hint}
      tabIndex={selectable ? 0 : -1}
      className={`profile-row${row.selected ? " is-selected" : ""}${row.running ? " is-running" : ""}${selectable ? "" : " is-locked"}`}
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
      <span
        className={`profile-check${row.selected ? " is-checked" : ""}${row.running ? " is-warning" : ""}`}
        aria-hidden="true"
      >
        {row.selected ? <Check /> : null}
      </span>
      <div className="profile-copy">
        <div className="profile-title-line">
          <span className="profile-browser">{row.browser}</span>
          <span className={`profile-title${row.running ? " is-muted" : ""}`}>{row.title}</span>
          {row.running ? <Badge tone="warning">{t("CLOSE BROWSER")}</Badge> : null}
        </div>
        <div className="profile-folders mono selectable" title={row.folders}>
          {row.folders}
        </div>
      </div>
      <div className="profile-figures">
        <span className={`profile-size${row.measured ? " is-measured" : ""}`}>{row.size}</span>
        <span className="profile-files">{row.files}</span>
      </div>
    </div>
  );
}

function SummaryRow({ row }: { row: CleanupSummaryRowView }) {
  return (
    <div className="browser-summary-row">
      <span
        className={`browser-summary-icon${row.present ? " is-accent" : " is-muted"}`}
        aria-hidden="true"
      >
        <Globe />
      </span>
      <span className="browser-summary-title">{row.title}</span>
      <span className="browser-summary-files">{row.files}</span>
      <span className={`browser-summary-size${row.present ? "" : " is-muted"}`}>{row.size}</span>
    </div>
  );
}

export function BrowsersPage({
  view: v,
  onRefresh,
  onMeasure,
  onCancelMeasure,
  onToggle,
  onPreview,
  onCancelPreview,
  onRequestConfirm,
  onConfirm,
  onCancelConfirm,
  onCancelCleanup,
}: BrowsersPageProps) {
  const t = useT();

  const idleActions = !v.executing && !v.planning && !v.measuring;
  const dryBadge = v.dryRun || (v.hasPlan && v.dryRunDefault);
  const statusTone = v.lastCancelled
    ? "is-warning"
    : v.confirming || (v.hasReport && !v.dryRun)
      ? "is-danger"
      : v.planning || v.executing || v.hasPlan || v.measuring || v.detecting
        ? "is-accent"
        : "is-muted";
  const progressVisible = v.measuring || v.planning || v.executing;
  const profileSelectable = (row: BrowserProfileRowView) =>
    !row.running && !v.detecting && !v.measuring && !v.planning && !v.executing;

  const cacheOnlyNote = t(
    "Only cache folders are selected. Cookies, history, passwords, bookmarks, sign-in data, and extensions are never touched.",
  );

  const decisionNote = v.dryRunDefault
    ? t(
        "The next step validates every cache file and deletes nothing. Turn off preview mode in Settings to clean for real.",
      )
    : v.confirmBeforeDelete
      ? t("You will see one final confirmation before any cache file is removed.")
      : t("Pressing the button starts permanent deletion. The preview is always required.");

  return (
    <div className="page browsers-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("BROWSERS")}</div>
          <h1
            className="page-title"
            data-tooltip={t("Rebuildable Chrome, Edge, and Firefox caches. Never credentials.")}
          >
            {t("Browser Cleaner")}
            <span className="sr-only">
              . {t("Rebuildable Chrome, Edge, and Firefox caches. Never credentials.")}
            </span>
          </h1>
        </div>
        <div className="page-actions">
          {v.executing ? (
            <Button
              variant="secondary"
              onClick={onCancelCleanup}
              hint={t("Stop cleanup after the current file. Files already removed stay removed.")}
            >
              {t("Cancel cleanup")}
            </Button>
          ) : null}
          {v.planning ? (
            <Button
              variant="secondary"
              onClick={onCancelPreview}
              hint={t("Stop building the preview. Nothing is deleted.")}
            >
              {t("Cancel preview")}
            </Button>
          ) : null}
          {v.measuring ? (
            <Button
              variant="secondary"
              onClick={onCancelMeasure}
              hint={t("Stop measuring cache folders. Measurements already taken are kept.")}
            >
              {t("Cancel measuring")}
            </Button>
          ) : null}
          {idleActions ? (
            <Button
              variant="secondary"
              onClick={onRefresh}
              disabled={v.detecting}
              hint={t("Detect Chrome, Edge, and Firefox installations and profiles again.")}
              icon={<RefreshCw aria-hidden="true" />}
            >
              {t("Refresh")}
            </Button>
          ) : null}
          {idleActions ? (
            <Button
              variant="secondary"
              onClick={onMeasure}
              disabled={v.detecting || v.profiles.length === 0}
              hint={t("Measure cache folder sizes. Read-only; only cache folders are read.")}
              icon={<HardDrive aria-hidden="true" />}
            >
              {v.detecting
                ? t("Detecting…")
                : v.measured
                  ? t("Measure again")
                  : t("Measure caches")}
            </Button>
          ) : null}
          {idleActions && v.hasPlan ? (
            <Button
              variant="secondary"
              onClick={() => {
                if (v.confirming) onCancelConfirm();
                else onCancelPreview();
              }}
              hint={
                v.confirming
                  ? t("Return to the preview without deleting anything.")
                  : t("Close this preview without deleting anything.")
              }
            >
              {v.confirming ? t("Back to preview") : t("Discard preview")}
            </Button>
          ) : null}
          {idleActions && !v.hasPlan ? (
            <Button
              variant="primary"
              onClick={onPreview}
              disabled={v.detecting || v.selectedCount <= 0}
              hint={t("Check the selected cache folders and build a preview. Nothing is deleted yet.")}
            >
              {v.hasReport ? t("Preview again") : t("Build preview")}
            </Button>
          ) : null}
        </div>
      </header>

      <section
        className={`sheet browser-hero${v.confirming ? "" : " is-single"}`}
        aria-live="polite"
      >
        <div className="browser-main">
          <div className="browser-phase-line">
            <div className="browser-phase-left">
              <span className={`status-dot ${statusTone}`} aria-hidden="true" />
              <span className={`phase-status ${statusTone}`}>{v.status}</span>
              {v.categoryProgress !== "" ? (
                <span className="phase-count">{v.categoryProgress}</span>
              ) : null}
            </div>
            {v.hasPlan || v.executing || v.hasReport ? (
              <Badge
                tone={dryBadge ? "info" : "danger"}
                hint={
                  dryBadge
                    ? t("Preview mode: every file is validated but nothing is deleted.")
                    : t(
                        "Permanent deletion: approved files are deleted and are not moved to the Recycle Bin.",
                      )
                }
              >
                {dryBadge ? t("DRY RUN") : t("PERMANENT")}
              </Badge>
            ) : null}
          </div>

          <h2 className="workspace-headline" data-tooltip={cacheOnlyNote}>
            {v.headline}
            <span className="sr-only">. {cacheOnlyNote}</span>
          </h2>
          <p className="workspace-detail">{v.detail}</p>

          <div className="browser-metrics metric-strip">
            <div className="metric">
              <div className="metric-value numeric selectable">{v.total}</div>
              <div className="metric-label">{v.totalLabel}</div>
            </div>
            <div className="metric">
              <div className="metric-value numeric selectable">{v.files}</div>
              <div className="metric-label">{v.filesLabel}</div>
            </div>
            <div className="metric">
              <div className="metric-value numeric selectable">{v.duration}</div>
              <div className="metric-label">{t("Duration")}</div>
            </div>
          </div>

          {progressVisible ? (
            <div className="browser-progress">
              <Bar percent={Math.round(v.progress * 100)} label={v.status} />
              {v.currentPath !== "" ? (
                <div className="progress-path">
                  <HardDrive size={12} aria-hidden="true" />
                  <span className="mono selectable">{v.currentPath}</span>
                </div>
              ) : null}
            </div>
          ) : null}

          <p className="workspace-selection">{v.selection}</p>
          {v.runningNote !== "" ? <p className="browser-running-note">{v.runningNote}</p> : null}
        </div>

        {v.confirming ? (
          <aside className="browser-side is-confirming">
            <div className="browser-side-heading">
              <span className="browser-side-tile is-danger" aria-hidden="true">
                <Info />
              </span>
              <h3 className="browser-side-title">{t("Confirm deletion")}</h3>
            </div>
            <p className="browser-side-lead is-strong">{v.confirmSideText}</p>
          </aside>
        ) : null}
      </section>

      {v.confirming ? (
        <section className="confirm-panel browser-confirm-panel" role="alert">
          <span className="confirm-icon" aria-hidden="true">
            <Info />
          </span>
          <div className="confirm-copy">
            <div className="confirm-title">{t("This action cannot be undone")}</div>
            <p className="confirm-description">
              {t(
                "Only browser cache files are affected. Approve only if the preview matches what you expect.",
              )}
            </p>
          </div>
          <Button
            variant="secondary"
            onClick={onCancelConfirm}
            hint={t("Cancel the deletion. Nothing is changed.")}
          >
            {t("Cancel")}
          </Button>
          <Button
            variant="danger"
            onClick={onConfirm}
            hint={t("Permanently delete the validated cache files now. This cannot be undone.")}
          >
            {t("Delete cache")}
          </Button>
        </section>
      ) : null}

      <Sheet
        title={t("Detected browsers")}
        hint={t(
          "Profile folders are read from the standard per-user locations. Running browsers are never touched.",
        )}
        bodyClassName="browser-list-body"
      >
        {v.browsers.length === 0 ? (
          <p className="browser-empty">
            {v.detecting
              ? t("Looking for Chrome, Edge, and Firefox…")
              : t("No supported browsers were detected.")}
          </p>
        ) : (
          <div className="browser-list">
            {v.browsers.map((row, index) => (
              <DetectedBrowserRow row={row} key={`${row.name}-${index}`} />
            ))}
          </div>
        )}
      </Sheet>

      <Sheet
        title={t("Cache profiles")}
        hint={t(
          "Select individual profiles. Sizes appear after measuring and are revalidated by the preview.",
        )}
        bodyClassName="profile-list-body"
      >
        {v.profiles.length === 0 ? (
          <p className="browser-empty">
            {v.detected
              ? t(
                  "No browser profiles with supported cache folders were found. Open a browser once, then refresh.",
                )
              : t("Detection has not finished yet.")}
          </p>
        ) : (
          <div className="profile-list">
            {v.profiles.map((row) => (
              <ProfileRow
                key={row.id}
                row={row}
                selectable={profileSelectable(row)}
                onToggle={() => onToggle(row.id)}
              />
            ))}
          </div>
        )}
      </Sheet>

      {v.hasPlan || v.hasReport ? (
        <Sheet
          title={v.hasReport ? t("Browser cleanup result") : t("Cache preview")}
          hint={
            v.hasReport
              ? t("Recorded locally in the activity journal. No cache file list is uploaded.")
              : t("These cache files passed the safety checks. Nothing has been removed yet.")
          }
          bodyClassName="browser-result-body"
        >
          <div className="browser-summary-list">
            {v.summary.map((row, index) => (
              <SummaryRow key={`${row.title}-${index}`} row={row} />
            ))}
          </div>

          {v.sampleCaption !== "" && v.samples.length > 0 ? (
            <div className="sample-block">
              <div className="sample-caption">{v.sampleCaption}</div>
              <div className="sample-list">
                {v.samples.map((sample, index) => (
                  <div className="sample-row mono selectable" key={`${sample}-${index}`}>
                    {sample}
                  </div>
                ))}
              </div>
            </div>
          ) : null}

          {v.skippedText !== "" ? <p className="summary-skipped">{v.skippedText}</p> : null}

          {v.hasPlan && !v.confirming ? (
            <div className="decision-row">
              <div className="decision-copy" data-tooltip={decisionNote}>
                <div className="decision-title">
                  {v.dryRunDefault ? t("Preview mode is on") : t("Permanent deletion")}
                </div>
                <span className="sr-only">{decisionNote}</span>
              </div>
              <Button
                variant="secondary"
                onClick={onCancelPreview}
                hint={t("Close this preview without deleting anything.")}
              >
                {t("Discard")}
              </Button>
              {v.dryRunDefault ? (
                <Button
                  variant="primary"
                  onClick={onRequestConfirm}
                  disabled={!v.canRemove || v.detecting}
                  hint={t("Validate every planned cache file and report what would be removed. Nothing is deleted.")}
                >
                  {t("Run dry run")}
                </Button>
              ) : (
                <Button
                  variant="danger"
                  onClick={onRequestConfirm}
                  disabled={!v.canRemove || v.detecting}
                  hint={t("Permanently delete the planned cache files. A final confirmation is shown when enabled.")}
                >
                  {t("Remove cache")}
                </Button>
              )}
            </div>
          ) : null}

          {v.hasReport ? (
            <div className="report-next-row">
              <Button
                variant="secondary"
                onClick={onMeasure}
                hint={t("Measure cache folder sizes again. Read-only; only cache folders are read.")}
                icon={<RefreshCw aria-hidden="true" />}
              >
                {t("Measure again")}
              </Button>
              <Button
                variant="primary"
                onClick={onPreview}
                hint={t("Rebuild the cache preview from the current selection.")}
              >
                {t("Preview again")}
              </Button>
            </div>
          ) : null}
        </Sheet>
      ) : null}

      <footer className="page-note">
        <span
          className="page-note-hint"
          role="note"
          tabIndex={0}
          aria-label={t(
            "Browser cleanup uses the same deny-by-default policy as the Cleanup page: detected cache roots only, revalidated by handle, and no removal without an explicit preview and approval.",
          )}
          data-tooltip={t(
            "Browser cleanup uses the same deny-by-default policy as the Cleanup page: detected cache roots only, revalidated by handle, and no removal without an explicit preview and approval.",
          )}
        >
          <ShieldCheck size={14} aria-hidden="true" />
        </span>
      </footer>
    </div>
  );
}
