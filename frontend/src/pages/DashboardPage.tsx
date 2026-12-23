import { ArrowRight, Clock, HardDrive, RefreshCw, ShieldCheck } from "lucide-react";
import { useT } from "../i18n";
import type { DashboardView } from "../lib/types";
import { Badge, Bar, Button, EmptyState, Sheet } from "../components/ui";

export interface DashboardPageProps {
  view: DashboardView;
  onRefresh: () => void;
  onOpenCleanup: () => void;
}

export function DashboardPage({ view, onRefresh, onOpenCleanup }: DashboardPageProps) {
  const t = useT();

  return (
    <div className="page dashboard-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("OVERVIEW")}</div>
          <h1
            className="page-title"
            data-tooltip={t("A factual overview of this PC. Nothing changes without your approval.")}
          >
            {t("Dashboard")}
            <span className="sr-only">
              . {t("A factual overview of this PC. Nothing changes without your approval.")}
            </span>
          </h1>
        </div>
        <div className="page-actions">
          <Button
            variant="secondary"
            onClick={onRefresh}
            disabled={view.refreshing}
            hint={t("Re-read disks and system information.")}
            icon={<RefreshCw className={view.refreshing ? "spin" : undefined} aria-hidden="true" />}
          >
            {view.refreshing ? t("Refreshing…") : t("Refresh")}
          </Button>
        </div>
      </header>

      <section className="sheet hero-sheet is-single" aria-labelledby="dashboard-hero-title">
        <div className="hero-main">
          <div className="hero-kicker">
            <span className="hero-dot" aria-hidden="true" />
            <span className="eyebrow">{t("CLEANUP")}</span>
            <span
              className="hero-shield"
              role="note"
              tabIndex={0}
              aria-label={t(
                "Safety first: only approved cleanup locations, no registry cleaning, preview and confirm before delete, personal folders are protected.",
              )}
              data-tooltip={t(
                "Safety first: only approved cleanup locations, no registry cleaning, preview and confirm before delete, personal folders are protected.",
              )}
            >
              <ShieldCheck size={13} aria-hidden="true" />
            </span>
          </div>
          <h2
            id="dashboard-hero-title"
            className="hero-title"
            data-tooltip={t(
              "Scan approved temporary locations and caches, measure recoverable space, then review every item before anything is removed.",
            )}
          >
            {t("See what can be safely reclaimed")}
            <span className="sr-only">
              .{" "}
              {t(
                "Scan approved temporary locations and caches, measure recoverable space, then review every item before anything is removed.",
              )}
            </span>
          </h2>

          <div className="metric-strip hero-metrics">
            <div
              className="metric"
              data-tooltip={t("Space that passed the last scan and can be reviewed for cleanup.")}
            >
              <div className="metric-value numeric selectable">{view.reclaimableText}</div>
              <div className="metric-label">{t("Recoverable")}</div>
            </div>
            <div
              className="metric"
              data-tooltip={t("Files measured in approved locations during the last scan.")}
            >
              <div className="metric-value numeric selectable">{view.detectedFilesText}</div>
              <div className="metric-label">{t("Files found")}</div>
            </div>
            <div className="metric" data-tooltip={t("When the last scan finished.")}>
              <div className="metric-value selectable">{view.lastScanText}</div>
              <div className="metric-label">{t("Last scan")}</div>
            </div>
          </div>

          <div className="hero-actions">
            <Button
              variant="primary"
              onClick={onOpenCleanup}
              hint={t("Open Cleanup to scan approved locations and build a preview.")}
              icon={<ArrowRight aria-hidden="true" />}
            >
              {t("Open cleanup")}
            </Button>
          </div>
        </div>
      </section>

      <div className="dashboard-columns">
        <div className="dashboard-stack">
          <Sheet
            title={t("Storage")}
            hint={t("Live capacity of every detected volume")}
            bodyClassName="storage-body"
          >
            {view.disks.length === 0 ? (
              <EmptyState
                icon={<HardDrive />}
                title={t("No volumes detected")}
                body={t("ClearWin could not read volume information. Try Refresh.")}
              />
            ) : (
              <>
                <div className="volume-list">
                  {view.disks.map((disk) => {
                    const low = disk.usedPercent >= 90;
                    return (
                      <div className="volume-row" key={`${disk.mount}-${disk.name}`}>
                        <div className="volume-head">
                          <span className="volume-mount mono selectable">{disk.mount}</span>
                          {disk.name !== "" && disk.name !== disk.mount ? (
                            <span className="volume-name selectable">{disk.name}</span>
                          ) : null}
                          <Badge tone="muted">{disk.kind}</Badge>
                          {disk.removable ? <Badge tone="warning">{t("REMOVABLE")}</Badge> : null}
                          <span className="volume-capacity selectable">{disk.capacityText}</span>
                        </div>
                        <div className="volume-bar">
                          <Bar percent={disk.usedPercent} danger={low} label={`${disk.mount} ${t("usage")}`} />
                        </div>
                        <div className="volume-foot">
                          <span className="selectable">{disk.fileSystem}</span>
                          <span className={low ? "low-space" : undefined}>
                            {low ? t("Running low on space") : t("Healthy capacity")}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </div>

                {view.disks.length > 1 ? (
                  <div
                    className="fixed-summary"
                    data-tooltip={t(
                      "Removable drives are listed above but excluded from this summary. ClearWin reads capacity only — it does not index personal files here.",
                    )}
                  >
                    <div className="fixed-summary-head">
                      <span className="fixed-summary-title">{t("All fixed volumes")}</span>
                      <span className="fixed-summary-size selectable">{view.fixedStorageText}</span>
                    </div>
                    <Bar
                      percent={view.fixedStoragePercent}
                      danger={view.fixedStoragePercent >= 90}
                      label={t("All fixed volumes")}
                    />
                  </div>
                ) : null}
              </>
            )}
          </Sheet>
        </div>

        <div className="dashboard-stack">
          <Sheet
            title={t("This system")}
            hint={t("Reported by Windows at capture time")}
            bodyClassName="system-body"
          >
            <div className="kv-list system-list">
              <div className="kv-row">
                <span className="kv-label">{t("Operating system")}</span>
                <span className="kv-value selectable">{view.osName}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("OS version")}</span>
                <span className="kv-value selectable">{view.osVersion}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Computer")}</span>
                <span className="kv-value selectable">{view.hostName}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Processor")}</span>
                <span className="kv-value selectable">{view.cpuName}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Cores")}</span>
                <span className="kv-value selectable">{view.coresText}</span>
              </div>
              <div className="system-memory">
                <div className="kv-row">
                  <span className="kv-label">{t("Memory")}</span>
                  <span className="kv-value selectable">{view.memoryText}</span>
                </div>
                <Bar percent={view.memoryPercent} danger={view.memoryPercent >= 90} label={t("Memory")} />
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Uptime")}</span>
                <span className="kv-value selectable">{view.uptimeText}</span>
              </div>
            </div>
          </Sheet>

          <Sheet
            title={t("Recent activity")}
            hint={t("A local journal of scans and cleanups. Never uploaded.")}
            bodyClassName="activity-body"
          >
            {view.activity.length === 0 ? (
              <EmptyState
                icon={<Clock />}
                title={t("No activity yet")}
                body={t("Completed scans and cleanups appear here. Removal always starts from a reviewed preview.")}
              />
            ) : (
              <div className="activity-list">
                {view.activity.map((item, index) => (
                  <div className="activity-row" key={`${item.title}-${item.when}-${index}`}>
                    <span
                      className={item.success ? "status-dot" : "status-dot is-danger"}
                      aria-hidden="true"
                    />
                    <div className="activity-main">
                      <span className="sr-only">
                        {item.success ? t("completed") : t("failed")}
                      </span>
                      <div className="activity-title selectable">{item.title}</div>
                      {item.detail !== "" ? <div className="activity-detail selectable">{item.detail}</div> : null}
                    </div>
                    <span className="activity-when">{item.when}</span>
                  </div>
                ))}
              </div>
            )}
          </Sheet>
        </div>
      </div>

      <footer className="page-note">
        <span
          className="page-note-hint"
          role="note"
          tabIndex={0}
          aria-label={t(
            "ClearWin inspects only approved temporary locations. Windows, Program Files, and personal folders are protected by policy.",
          )}
          data-tooltip={t(
            "ClearWin inspects only approved temporary locations. Windows, Program Files, and personal folders are protected by policy.",
          )}
        >
          <ShieldCheck size={14} aria-hidden="true" />
        </span>
      </footer>
    </div>
  );
}
