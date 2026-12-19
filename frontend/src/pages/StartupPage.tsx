import { Power, RefreshCw, ShieldCheck, Zap } from "lucide-react";
import { useT } from "../i18n";
import type { StartupRowView, StartupView } from "../lib/types";
import { Badge, Button, EmptyState, Sheet } from "../components/ui";

export interface StartupPageProps {
  view: StartupView;
  onRefresh: () => void;
  onToggle: (id: string) => void;
  onConfirm: () => void;
  onCancelConfirm: () => void;
  onDashboard: () => void;
}

function StartupEntryRow({
  row,
  locked,
  onToggle,
}: {
  row: StartupRowView;
  locked: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  const machine = row.scope === t("MACHINE");
  return (
    <div className={`startup-row${row.enabled ? "" : " is-disabled"}`}>
      <div className="startup-row-head">
        <span
          className={`startup-tile${row.enabled ? " is-accent" : " is-muted"}`}
          aria-hidden="true"
        >
          <Zap />
        </span>
        <div className="startup-row-copy">
          <div
            className="startup-row-name truncate"
            data-tooltip={row.description !== "" ? row.description : undefined}
          >
            {row.name}
          </div>
          <div className="startup-row-publisher truncate selectable">
            {row.publisher !== "" ? row.publisher : t("Publisher unavailable")}
          </div>
        </div>
        <Badge
          tone={machine ? "info" : "muted"}
          hint={
            machine
              ? t("Applies to all users on this computer.")
              : t("Applies only to the current user.")
          }
        >
          {row.scope}
        </Badge>
        <Badge tone={row.enabled ? "accent" : "warning"}>{row.status}</Badge>
        <Button
          variant="secondary"
          compact
          className="startup-toggle-btn"
          disabled={locked}
          onClick={onToggle}
          hint={
            row.enabled
              ? t("Disable this startup entry after confirmation. The entry itself is kept and can be enabled again.")
              : t("Enable this startup entry after confirmation.")
          }
        >
          {row.enabled ? t("Disable") : t("Enable")}
        </Button>
      </div>
      <div className="startup-row-command mono truncate selectable" title={row.command}>
        {row.command}
      </div>
      <div className="startup-row-location truncate selectable" title={row.location}>
        {row.location}
      </div>
      {row.note !== "" ? <p className="startup-row-note">{row.note}</p> : null}
    </div>
  );
}

export function StartupPage({
  view: v,
  onRefresh,
  onToggle,
  onConfirm,
  onCancelConfirm,
  onDashboard,
}: StartupPageProps) {
  const t = useT();

  const statusTone = v.loading || v.busy ? "is-accent" : v.confirming ? "is-warning" : "is-muted";

  const titleHint = `${t("Inspect what starts with Windows and change its status safely.")} ${t(
    "Only the documented startup locations are inspected.",
  )} ${t("Startup entries are never deleted or removed from their Run key.")} ${t(
    "Disabling writes only the StartupApproved status used by Task Manager.",
  )} ${t("Scheduled tasks, services, drivers, and logon scripts are out of scope.")}`;

  const heroHint = `${t(
    "Disabling uses the same StartupApproved status as Windows Task Manager. The startup entry itself is kept.",
  )} ${t("Explicit confirmation for every change")}. ${t("Applies at the next sign-in")}. ${t(
    "No registry cleaning",
  )}.`;

  const footerHint = `${t(
    "Startup inspection is local-only. ClearWin never removes an entry automatically and never edits the Run keys themselves.",
  )} ${t(
    "A change takes effect the next time you sign in. Already running applications are not stopped. Publisher and description are read from the version resource of the executable when present.",
  )} ${t("Machine-wide changes may require administrator permission; failures are reported, not hidden.")}`;

  return (
    <div className="page startup-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("STARTUP")}</div>
          <h1 className="page-title" data-tooltip={titleHint}>
            {t("Startup")}
            <span className="sr-only">. {titleHint}</span>
          </h1>
        </div>
        <div className="page-actions">
          {v.busy ? <Badge tone="warning">{t("APPLYING CHANGE")}</Badge> : null}
          <Button
            variant="secondary"
            compact
            disabled={v.loading || v.busy}
            icon={<RefreshCw aria-hidden="true" className={v.loading ? "spin" : undefined} />}
            onClick={onRefresh}
            hint={t("Re-read startup entries from the Run keys and Startup folders.")}
          >
            {v.loading ? t("Reading…") : t("Refresh")}
          </Button>
        </div>
      </header>

      <section className="sheet startup-hero" aria-live="polite">
        <div className="startup-main">
          <div className="startup-phase-line">
            <span className={`status-dot ${statusTone}`} aria-hidden="true" />
            <span className={`phase-status ${statusTone}`}>{v.status}</span>
            {v.loading ? <Badge tone="info">{t("READ ONLY")}</Badge> : null}
          </div>

          <h2 className="workspace-headline" data-tooltip={heroHint}>
            {v.headline}
            <span className="sr-only">. {heroHint}</span>
          </h2>
          <p className="workspace-detail">{v.detail}</p>

          <div className="startup-metrics metric-strip">
            <div className="metric" data-tooltip={t("Total startup entries read from Windows.")}>
              <div className="metric-value numeric selectable">{v.entryTotal}</div>
              <div className="metric-label">{t("Entries")}</div>
            </div>
            <div className="metric" data-tooltip={t("Entries currently enabled at sign-in.")}>
              <div className="metric-value numeric selectable startup-tone-accent">
                {v.enabledTotal}
              </div>
              <div className="metric-label">{t("Enabled")}</div>
            </div>
            <div className="metric" data-tooltip={t("Entries currently disabled for sign-in.")}>
              <div className="metric-value numeric selectable startup-tone-warning">
                {v.disabledTotal}
              </div>
              <div className="metric-label">{t("Disabled")}</div>
            </div>
          </div>

          {v.summary !== "" ? <p className="startup-summary">{v.summary}</p> : null}
          {v.warning !== "" ? <p className="startup-warning">{v.warning}</p> : null}
        </div>
      </section>

      {v.confirming ? (
        <section className="startup-confirm" role="alert">
          <Power className="startup-confirm-icon" aria-hidden="true" />
          <div className="startup-confirm-copy">
            <div className="startup-confirm-title">{v.pendingTitle}</div>
            <p className="startup-confirm-detail">{v.pendingDetail}</p>
          </div>
          <Button
            variant="secondary"
            onClick={onCancelConfirm}
            hint={t("Cancel the startup change. Nothing is modified.")}
          >
            {t("Cancel")}
          </Button>
          <Button
            variant="primary"
            onClick={onConfirm}
            hint={t("Apply this startup change. The entry itself is kept.")}
          >
            {v.pendingAction}
          </Button>
        </section>
      ) : null}

      <Sheet
        title={t("Startup entries")}
        hint={t(
          "Per-user and machine Run keys plus both Startup folders. Scheduled tasks and services are not shown.",
        )}
        bodyClassName="startup-list-body"
      >
        {v.loading && v.entries.length === 0 ? (
          <p className="startup-empty">{t("Reading startup entries from Windows…")}</p>
        ) : null}
        {v.loaded && v.entries.length === 0 ? (
          <EmptyState
            icon={<Zap />}
            title={t("No startup entries found")}
            body={t("Windows reported no entries in the Run keys or Startup folders.")}
          />
        ) : null}
        {v.entries.length > 0 ? (
          <div className="startup-list">
            {v.entries.map((entry) => (
              <StartupEntryRow
                key={entry.id}
                row={entry}
                locked={v.loading || v.busy || v.confirming}
                onToggle={() => onToggle(entry.id)}
              />
            ))}
          </div>
        ) : null}
      </Sheet>

      <footer className="page-note startup-footer">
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
