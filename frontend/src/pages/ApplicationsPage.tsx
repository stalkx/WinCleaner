import {
  Check,
  Folder,
  HardDrive,
  Info,
  LayoutGrid,
  RefreshCw,
  Search,
  ShieldCheck,
  X,
} from "lucide-react";
import { useT, type Translator } from "../i18n";
import type {
  AppLeftoverRowView,
  AppRowView,
  ApplicationDetailView,
  ApplicationRowView,
  AppsView,
  CatalogView,
  CleanupSummaryRowView,
} from "../lib/types";
import { Badge, Bar, Button, ChoiceChip, IconButton, Sheet } from "../components/ui";

export type CatalogFilter = "all" | "win32" | "store" | "portable" | "large" | "cleanup";
export type CatalogSort = "name" | "size" | "publisher" | "installed";
export type CatalogLayout = "list" | "grid";

export interface ApplicationsPageProps {
  view: AppsView;
  catalogSearch: string;
  catalogFilter: CatalogFilter;
  catalogSort: CatalogSort;
  catalogView: CatalogLayout;
  onCatalogSearch: (value: string) => void;
  onCatalogFilter: (value: CatalogFilter) => void;
  onCatalogSort: (value: CatalogSort) => void;
  onCatalogView: (value: CatalogLayout) => void;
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
  onCatalogSelect: (id: string) => void;
  onCatalogClose: () => void;
  onCatalogOpenFolder: (path: string) => void;
  onCatalogUninstallRequest: (id: string) => void;
  onCatalogUninstallConfirm: () => void;
  onCatalogUninstallCancel: () => void;
  onLeftoversScan: (id: string) => void;
  onLeftoversCancel: () => void;
  onLeftoversOpen: (path: string) => void;
}

const FILTERS: Array<{ id: CatalogFilter; label: string }> = [
  { id: "all", label: "All" },
  { id: "win32", label: "Win32" },
  { id: "store", label: "Store" },
  { id: "portable", label: "Portable" },
  { id: "large", label: "Large" },
  { id: "cleanup", label: "Has cache" },
];

const SORTS: Array<{ id: CatalogSort; label: string }> = [
  { id: "name", label: "Name" },
  { id: "size", label: "Size" },
  { id: "publisher", label: "Publisher" },
  { id: "installed", label: "Installed" },
];

function filterHint(id: CatalogFilter, t: Translator): string {
  switch (id) {
    case "all":
      return t("Show every installed application.");
    case "win32":
      return t("Show classic Win32 desktop applications.");
    case "store":
      return t("Show Microsoft Store applications.");
    case "portable":
      return t("Show portable applications found in program folders.");
    case "large":
      return t("Show applications of 512 MB or larger.");
    case "cleanup":
      return t("Show applications with supported cache folders.");
  }
}

function sortHint(id: CatalogSort, t: Translator): string {
  switch (id) {
    case "name":
      return t("Sort alphabetically by application name.");
    case "size":
      return t("Sort by reported size, largest first.");
    case "publisher":
      return t("Sort alphabetically by publisher.");
    case "installed":
      return t("Sort by install date, newest first.");
  }
}

function AppGlyph({
  dataUrl,
  hasIcon,
  size,
}: {
  dataUrl: string;
  hasIcon: boolean;
  size: number;
}) {
  const sizeClass = size >= 46 ? " is-hero" : size >= 36 ? " is-large" : "";
  return (
    <span
      className={`app-glyph${sizeClass}`}
      style={{ width: size, height: size }}
      aria-hidden="true"
    >
      {hasIcon ? <img src={dataUrl} alt="" draggable={false} /> : <LayoutGrid />}
    </span>
  );
}

function InfoRow({ label, value, hint }: { label: string; value: string; hint?: string | undefined }) {
  return (
    <div className="apps-info-row" data-tooltip={hint}>
      <span className="apps-info-label">{label}</span>
      <span className="apps-info-value selectable" title={value}>
        {value}
      </span>
      {hint ? <span className="sr-only">{hint}</span> : null}
    </div>
  );
}

function CatalogListRow({
  entry,
  busy,
  onSelect,
}: {
  entry: ApplicationRowView;
  busy: boolean;
  onSelect: () => void;
}) {
  const t = useT();
  const hint = t("Open details, uninstall options, and leftover scanning for this application.");
  return (
    <div
      role="button"
      tabIndex={busy ? -1 : 0}
      aria-disabled={busy}
      aria-pressed={entry.selected}
      aria-description={hint}
      data-tooltip={hint}
      className={`app-list-row${entry.selected ? " is-selected" : ""}${busy ? " is-locked" : ""}`}
      onClick={() => {
        if (!busy) onSelect();
      }}
      onKeyDown={(event) => {
        if (busy) return;
        if (event.key === " " || event.key === "Enter") {
          event.preventDefault();
          onSelect();
        }
      }}
    >
      <AppGlyph dataUrl={entry.iconDataUrl} hasIcon={entry.hasIcon} size={32} />
      <div className="app-list-copy">
        <div className="app-list-name truncate">{entry.name}</div>
        <div className="app-list-meta truncate selectable">
          {entry.publisher} · {entry.version}
        </div>
      </div>
      <div className="app-list-badges">
        {entry.running ? <Badge tone="warning">{t("RUNNING")}</Badge> : null}
        {entry.cleanup ? <Badge tone="accent">{entry.cleanupSize}</Badge> : null}
        <Badge tone="muted">{entry.kind}</Badge>
      </div>
      <span className="app-list-size numeric selectable" title={entry.size}>
        {entry.size}
      </span>
      <span className="app-list-date selectable" title={entry.installDate}>
        {entry.installDate}
      </span>
    </div>
  );
}

function CatalogGridCard({
  entry,
  busy,
  onSelect,
}: {
  entry: ApplicationRowView;
  busy: boolean;
  onSelect: () => void;
}) {
  const t = useT();
  const hint = t("Open details, uninstall options, and leftover scanning for this application.");
  return (
    <div
      role="button"
      tabIndex={busy ? -1 : 0}
      aria-disabled={busy}
      aria-pressed={entry.selected}
      aria-description={hint}
      data-tooltip={hint}
      className={`app-grid-card${entry.selected ? " is-selected" : ""}${busy ? " is-locked" : ""}`}
      onClick={() => {
        if (!busy) onSelect();
      }}
      onKeyDown={(event) => {
        if (busy) return;
        if (event.key === " " || event.key === "Enter") {
          event.preventDefault();
          onSelect();
        }
      }}
    >
      <div className="app-grid-head">
        <AppGlyph dataUrl={entry.iconDataUrl} hasIcon={entry.hasIcon} size={38} />
        <div className="app-grid-copy">
          <div className="app-grid-name truncate">{entry.name}</div>
          <div className="app-grid-publisher truncate selectable">{entry.publisher}</div>
        </div>
      </div>
      <div className="app-grid-badges">
        <Badge tone="muted">{entry.kind}</Badge>
        {entry.cleanup ? <Badge tone="accent">{entry.cleanupSize}</Badge> : null}
        {entry.running ? <Badge tone="warning">{t("RUNNING")}</Badge> : null}
        <span className="app-grid-spacer" />
        <span className="app-grid-size numeric selectable">{entry.size}</span>
      </div>
      <div className="app-grid-meta truncate selectable">
        {entry.version} · {entry.installDate}
      </div>
    </div>
  );
}

function LeftoverCard({
  entry,
  onOpen,
}: {
  entry: AppLeftoverRowView;
  onOpen: (path: string) => void;
}) {
  const t = useT();
  const verified = entry.confidence === t("VERIFIED");
  return (
    <div className="app-leftover-row">
      <Folder className="app-leftover-icon" aria-hidden="true" />
      <div className="app-leftover-copy">
        <div className="app-leftover-name truncate">{entry.name}</div>
        <div className="app-leftover-meta truncate selectable" title={`${entry.origin} · ${entry.path}`}>
          {entry.origin} · {entry.path}
        </div>
      </div>
      <Badge
        tone={verified ? "warning" : "muted"}
        hint={t(
          "How strongly this folder is linked to the application. Leftovers are never removed automatically.",
        )}
      >
        {entry.confidence}
      </Badge>
      <span className="app-leftover-size numeric selectable">{entry.size}</span>
      <IconButton
        label={t("Open leftover folder")}
        disabled={entry.path === ""}
        onClick={() => onOpen(entry.path)}
      >
        <Folder aria-hidden="true" />
      </IconButton>
    </div>
  );
}

function DetailPanel({
  detail,
  catalog,
  onClose,
  onOpenFolder,
  onRequestUninstall,
  onConfirmUninstall,
  onCancelUninstall,
  onScanLeftovers,
  onCancelLeftovers,
  onOpenLeftover,
}: {
  detail: ApplicationDetailView;
  catalog: CatalogView;
  onClose: () => void;
  onOpenFolder: (path: string) => void;
  onRequestUninstall: (id: string) => void;
  onConfirmUninstall: () => void;
  onCancelUninstall: () => void;
  onScanLeftovers: (id: string) => void;
  onCancelLeftovers: () => void;
  onOpenLeftover: (path: string) => void;
}) {
  const t = useT();
  const ready = detail.status === t("READY");
  const leftovers = catalog.leftoversRows;

  const cleanupHint = !detail.cleanupSupported
    ? t("ClearWin has no documented cache cleanup for this application.")
    : detail.running
      ? t("Close this application before cleaning its cache.")
      : t("Cache cleanup is available in the cache section below.");

  const noUninstallNote = t(
    "Windows does not record a usable uninstall command for this entry. ClearWin never deletes the install folder as a substitute.",
  );

  const leftoversHint = t(
    "Scans AppData (Local and Roaming), ProgramData, and the recorded install folder. Directories are proposed for review only; nothing is removed automatically.",
  );

  return (
    <section className="apps-detail" aria-label={detail.name}>
      <div className="apps-detail-head">
        <AppGlyph dataUrl={detail.iconDataUrl} hasIcon={detail.hasIcon} size={46} />
        <div className="apps-detail-copy">
          <div className="apps-detail-name selectable" title={detail.name}>
            {detail.name}
          </div>
          <div className="apps-detail-meta truncate selectable">
            {detail.publisher} · {detail.version}
          </div>
        </div>
        <Badge tone={ready ? "accent" : "warning"}>{detail.status}</Badge>
        <IconButton label={t("Close details")} onClick={onClose}>
          <X aria-hidden="true" />
        </IconButton>
      </div>

      {detail.statusNote !== "" ? <p className="apps-status-note">{detail.statusNote}</p> : null}

      <div className="apps-info-grid">
        <div className="apps-info-col">
          <InfoRow label={t("Install type")} value={detail.kind} />
          <InfoRow label={t("Scope")} value={detail.scope} />
          <InfoRow
            label={t("Architecture")}
            value={detail.architecture === "" ? t("Not recorded") : detail.architecture}
          />
          <InfoRow label={t("Installed")} value={detail.installDate} />
          <InfoRow label={t("Size on disk")} value={detail.size} />
        </div>
        <div className="apps-info-col">
          <InfoRow label={t("Install location")} value={detail.installLocation} />
          <InfoRow label={t("Detected by")} value={detail.source} />
          <InfoRow
            label={t("Uninstall method")}
            value={detail.uninstallKind}
            hint={detail.uninstallEnabled ? undefined : noUninstallNote}
          />
          <InfoRow
            label={t("Cache cleanup")}
            value={
              detail.cleanupSupported ? detail.cleanupFolders : t("Not supported by ClearWin")
            }
            hint={cleanupHint}
          />
          {detail.cleanupSupported ? (
            <InfoRow label={t("Cache size")} value={detail.cleanupSize} />
          ) : null}
        </div>
      </div>

      <div className="apps-detail-actions">
        <Button
          variant="secondary"
          icon={<Folder aria-hidden="true" />}
          disabled={!detail.hasAddress}
          onClick={() => onOpenFolder(detail.address)}
          hint={t("Open the install folder in File Explorer.")}
        >
          {t("Open install folder")}
        </Button>
        {!detail.running && !catalog.uninstallRunning ? (
          <Button
            variant="danger"
            disabled={!detail.uninstallEnabled}
            onClick={() => onRequestUninstall(detail.id)}
            hint={
              detail.uninstallEnabled
                ? t("Start the official Windows uninstaller for this application.")
                : noUninstallNote
            }
          >
            {t("Uninstall…")}
          </Button>
        ) : null}
        {catalog.uninstallRunning ? <Badge tone="warning">{t("UNINSTALL RUNNING")}</Badge> : null}
        <span className="apps-detail-spacer" />
      </div>

      {catalog.uninstallStatus !== "" ? (
        <p className="apps-uninstall-status selectable">{catalog.uninstallStatus}</p>
      ) : null}

      {catalog.uninstallConfirming ? (
        <div className="apps-uninstall-confirm">
          <p className="apps-uninstall-copy">
            {t(
              "This uses the official Windows uninstall mechanism. ClearWin does not delete the application folder itself.",
            )}
          </p>
          <div className="apps-uninstall-command mono selectable">{detail.uninstallCommand}</div>
          <div className="apps-uninstall-actions">
            <Button
              variant="secondary"
              onClick={onCancelUninstall}
              hint={t("Cancel the uninstall. Nothing will be changed.")}
            >
              {t("Cancel")}
            </Button>
            <Button
              variant="danger"
              disabled={!detail.uninstallEnabled || catalog.uninstallRunning}
              onClick={onConfirmUninstall}
              hint={t("Run the official uninstall command shown above.")}
            >
              {t("Start uninstall")}
            </Button>
          </div>
        </div>
      ) : null}

      <div className="apps-divider" aria-hidden="true" />

      <div className="apps-leftovers">
        <div className="apps-leftovers-head">
          <h4 className="apps-leftovers-title" data-tooltip={leftoversHint}>
            {t("Leftovers after uninstall")}
            <span className="sr-only">. {leftoversHint}</span>
          </h4>
          {catalog.leftoversSummary !== "" ? (
            <span className="apps-leftovers-summary">{catalog.leftoversSummary}</span>
          ) : null}
          {catalog.leftoversScanning ? (
            <Button
              variant="secondary"
              onClick={onCancelLeftovers}
              hint={t("Cancel the leftover scan. Nothing is removed.")}
            >
              {t("Cancel")}
            </Button>
          ) : (
            <Button
              variant="secondary"
              icon={<Search aria-hidden="true" />}
              onClick={() => onScanLeftovers(detail.id)}
              hint={
                catalog.leftoversReady
                  ? t("Scan leftovers again for this application. Review only.")
                  : t("Scan common leftover locations for folders from this application. Review only.")
              }
            >
              {catalog.leftoversReady ? t("Scan again") : t("Scan leftovers")}
            </Button>
          )}
        </div>
        {catalog.leftoversStatus !== "" ? (
          <p className="apps-leftovers-status">{catalog.leftoversStatus}</p>
        ) : null}
        {leftovers.map((leftover) => (
          <LeftoverCard key={leftover.id} entry={leftover} onOpen={onOpenLeftover} />
        ))}
        {catalog.leftoversReady && leftovers.length === 0 ? (
          <p className="apps-leftovers-status">
            {t(
              "No leftover folders were found. Reviewing is complete for this application.",
            )}
          </p>
        ) : null}
      </div>
    </section>
  );
}

function CacheAppRow({
  row,
  selectable,
  onToggle,
}: {
  row: AppRowView;
  selectable: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  const ready = row.status === t("READY");
  return (
    <div
      role="checkbox"
      aria-checked={row.selected}
      aria-disabled={!selectable}
      aria-label={row.name}
      aria-description={row.detail}
      data-tooltip={row.detail}
      tabIndex={selectable ? 0 : -1}
      className={`apps-cache-row${row.selected ? " is-selected" : ""}${row.running ? " is-running" : ""}${selectable ? "" : " is-locked"}`}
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
      <div className="apps-cache-main">
        <span
          className={`apps-check${row.selected ? " is-checked" : ""}${row.running ? " is-running" : ""}${ready ? "" : " is-absent"}`}
          aria-hidden="true"
        >
          {row.selected ? <Check /> : null}
        </span>
        <span
          className={`apps-app-tile${row.installed ? (row.running ? " is-warning" : " is-accent") : " is-muted"}`}
          aria-hidden="true"
        >
          <LayoutGrid />
        </span>
        <span className={`apps-app-name${row.installed ? "" : " is-muted"}`}>{row.name}</span>
        {row.running ? <Badge tone="warning">{t("CLOSE APP")}</Badge> : null}
        <span className="apps-app-spacer" />
        <span className="apps-app-figures">
          <span className={`apps-app-size numeric selectable${row.measured ? "" : " is-muted"}`}>
            {row.size}
          </span>
          <span className="apps-app-files">{row.files}</span>
        </span>
        <Badge tone={row.running ? "warning" : row.installed ? "accent" : "muted"}>
          {row.status}
        </Badge>
      </div>
    </div>
  );
}

function SummaryRow({ row }: { row: CleanupSummaryRowView }) {
  return (
    <div className="apps-summary-row">
      <span
        className={`apps-summary-icon${row.present ? " is-accent" : " is-muted"}`}
        aria-hidden="true"
      >
        <LayoutGrid />
      </span>
      <span className="apps-summary-title">{row.title}</span>
      <span className="apps-summary-files">{row.files}</span>
      <span className={`apps-summary-size${row.present ? "" : " is-muted"}`}>{row.size}</span>
    </div>
  );
}

export function ApplicationsPage({
  view: v,
  catalogSearch,
  catalogFilter,
  catalogSort,
  catalogView,
  onCatalogSearch,
  onCatalogFilter,
  onCatalogSort,
  onCatalogView,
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
  onCatalogSelect,
  onCatalogClose,
  onCatalogOpenFolder,
  onCatalogUninstallRequest,
  onCatalogUninstallConfirm,
  onCatalogUninstallCancel,
  onLeftoversScan,
  onLeftoversCancel,
  onLeftoversOpen,
}: ApplicationsPageProps) {
  const t = useT();
  const catalog = v.catalog;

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
  const cacheRowSelectable = (row: AppRowView) =>
    row.installed &&
    !row.running &&
    !v.detecting &&
    !v.measuring &&
    !v.planning &&
    !v.executing;

  const gridA = catalog.rows.filter((_, index) => index % 2 === 0);
  const gridB = catalog.rows.filter((_, index) => index % 2 === 1);
  const catalogEmpty = catalog.detecting
    ? t("Reading installed applications…")
    : t("No applications match the current search and filters.");

  const cacheOnlyNote = t(
    "Only known cache folders are selected. Messages, accounts, settings, saves, installed games, and session data are never touched.",
  );

  const cacheSectionNote = t(
    "Only documented cache folders are cleaned. Messages, accounts, settings, saves, projects, and installed games are never touched.",
  );

  const decisionNote = v.dryRunDefault
    ? t(
        "The next step validates every cache file and deletes nothing. Turn off preview mode in Settings to clean for real.",
      )
    : v.confirmBeforeDelete
      ? t("You will see one final confirmation before any cache file is removed.")
      : t("Pressing the button starts permanent deletion. The preview is always required.");

  return (
    <div className="page apps-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("APPLICATIONS")}</div>
          <h1
            className="page-title"
            data-tooltip={t(
              "Every installed application Windows reports, with safe cache cleanup, official uninstall, and reviewed leftovers.",
            )}
          >
            {t("Applications")}
            <span className="sr-only">
              .{" "}
              {t(
                "Every installed application Windows reports, with safe cache cleanup, official uninstall, and reviewed leftovers.",
              )}
            </span>
          </h1>
        </div>
        <div className="page-actions">
          {v.executing ? (
            <Button
              variant="secondary"
              compact
              onClick={onCancelCleanup}
              hint={t("Stop cleanup after the current file. Files already removed stay removed.")}
            >
              {t("Cancel cleanup")}
            </Button>
          ) : null}
          {v.planning ? (
            <Button
              variant="secondary"
              compact
              onClick={onCancelPreview}
              hint={t("Stop building the preview. Nothing is deleted.")}
            >
              {t("Cancel preview")}
            </Button>
          ) : null}
          {v.measuring ? (
            <Button
              variant="secondary"
              compact
              onClick={onCancelMeasure}
              hint={t("Stop measuring application caches. Measurements already taken are kept.")}
            >
              {t("Cancel measuring")}
            </Button>
          ) : null}
          {idleActions ? (
            <Button
              variant="secondary"
              compact
              onClick={onRefresh}
              disabled={v.detecting || catalog.detecting}
              hint={t("Re-read installed applications and their cache folders from Windows.")}
              icon={<RefreshCw aria-hidden="true" className={catalog.detecting ? "spin" : undefined} />}
            >
              {catalog.detecting ? t("Scanning…") : t("Refresh")}
            </Button>
          ) : null}
          {idleActions ? (
            <Button
              variant="secondary"
              compact
              onClick={onMeasure}
              disabled={v.detecting || v.cacheAppCount <= 0}
              hint={t("Measure application cache sizes. Read-only; only cache folders are read.")}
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
              compact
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
              compact
              onClick={onPreview}
              disabled={v.detecting || v.selectedCount <= 0}
              hint={t("Check the selected application caches and build a preview. Nothing is deleted yet.")}
            >
              {v.hasReport ? t("Preview again") : t("Build preview")}
            </Button>
          ) : null}
        </div>
      </header>

      <Sheet
        className="apps-catalog-sheet"
        title={t("Installed applications")}
        hint={catalog.detail}
        actions={
          <>
            {catalog.detecting ? (
              <span className="apps-catalog-status">{catalog.status}</span>
            ) : null}
            <span className="apps-catalog-count">{catalog.countText}</span>
          </>
        }
        bodyClassName="apps-catalog-body"
      >
        <div className="apps-catalog-toolbar">
          <span
            className="field apps-search-field"
            data-tooltip={t("Search name, publisher, version, or path")}
          >
            <Search aria-hidden="true" />
            <input
              type="text"
              value={catalogSearch}
              spellCheck={false}
              autoComplete="off"
              aria-label={t("Search name, publisher, version, or path")}
              placeholder={t("Search name, publisher, version, or path")}
              onChange={(event) => onCatalogSearch(event.target.value)}
            />
          </span>
          <ChoiceChip
            selected={catalogView === "list"}
            onClick={() => onCatalogView("list")}
            hint={t("Show applications in a compact list.")}
          >
            {t("List")}
          </ChoiceChip>
          <ChoiceChip
            selected={catalogView === "grid"}
            onClick={() => onCatalogView("grid")}
            hint={t("Show applications as cards in two columns.")}
          >
            {t("Grid")}
          </ChoiceChip>
        </div>

        <div className="apps-catalog-filters">
          <div className="chip-row">
            {FILTERS.map((filter) => (
              <ChoiceChip
                key={filter.id}
                selected={catalogFilter === filter.id}
                onClick={() => onCatalogFilter(filter.id)}
                hint={filterHint(filter.id, t)}
              >
                {t(filter.label)}
              </ChoiceChip>
            ))}
          </div>
          <div className="apps-sort-group">
            <span className="apps-sort-label">{t("Sort")}</span>
            <div className="chip-row">
              {SORTS.map((sort) => (
                <ChoiceChip
                  key={sort.id}
                  selected={catalogSort === sort.id}
                  onClick={() => onCatalogSort(sort.id)}
                  hint={sortHint(sort.id, t)}
                >
                  {t(sort.label)}
                </ChoiceChip>
              ))}
            </div>
          </div>
        </div>

        {catalog.detailOpen ? (
          <DetailPanel
            detail={catalog.selected}
            catalog={catalog}
            onClose={onCatalogClose}
            onOpenFolder={onCatalogOpenFolder}
            onRequestUninstall={onCatalogUninstallRequest}
            onConfirmUninstall={onCatalogUninstallConfirm}
            onCancelUninstall={onCatalogUninstallCancel}
            onScanLeftovers={onLeftoversScan}
            onCancelLeftovers={onLeftoversCancel}
            onOpenLeftover={onLeftoversOpen}
          />
        ) : null}

        {catalogView === "list" ? (
          catalog.rows.length === 0 ? (
            <p className="apps-empty">{catalogEmpty}</p>
          ) : (
            <div className="apps-list">
              {catalog.rows.map((row) => (
                <CatalogListRow
                  key={row.id}
                  entry={row}
                  busy={catalog.detecting}
                  onSelect={() => onCatalogSelect(row.id)}
                />
              ))}
            </div>
          )
        ) : catalog.rows.length === 0 ? (
          <p className="apps-empty">{catalogEmpty}</p>
        ) : (
          <div className="apps-grid">
            <div className="apps-grid-col">
              {gridA.map((row) => (
                <CatalogGridCard
                  key={row.id}
                  entry={row}
                  busy={catalog.detecting}
                  onSelect={() => onCatalogSelect(row.id)}
                />
              ))}
            </div>
            <div className="apps-grid-col">
              {gridB.map((row) => (
                <CatalogGridCard
                  key={row.id}
                  entry={row}
                  busy={catalog.detecting}
                  onSelect={() => onCatalogSelect(row.id)}
                />
              ))}
            </div>
          </div>
        )}
      </Sheet>

      <div className="apps-section-rule">
        <span
          className="eyebrow apps-section-hint"
          role="note"
          tabIndex={0}
          aria-label={cacheSectionNote}
          data-tooltip={cacheSectionNote}
        >
          {t("CACHE CLEANUP")}
        </span>
      </div>

      <section
        className={`sheet apps-hero${v.confirming ? "" : " is-single"}`}
        aria-live="polite"
      >
        <div className="apps-hero-main">
          <div className="apps-phase-line">
            <div className="apps-phase-left">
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

          <div className="apps-metrics metric-strip">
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
            <div className="apps-progress">
              <Bar percent={Math.round(v.progress * 100)} label={v.status} />
              {v.currentPath !== "" ? (
                <div className="progress-path">
                  <Folder size={12} aria-hidden="true" />
                  <span className="mono selectable">{v.currentPath}</span>
                </div>
              ) : null}
            </div>
          ) : null}

          <p className="workspace-selection">{v.selection}</p>
          {v.runningNote !== "" ? <p className="apps-running-note">{v.runningNote}</p> : null}
        </div>

        {v.confirming ? (
          <aside className="apps-side is-confirming">
            <div className="apps-side-heading">
              <span className="apps-side-tile is-danger" aria-hidden="true">
                <Info />
              </span>
              <h3 className="apps-side-title">{t("Confirm deletion")}</h3>
            </div>
            <p className="apps-side-lead is-strong">{v.confirmSideText}</p>
          </aside>
        ) : null}
      </section>

      {v.confirming ? (
        <section className="confirm-panel apps-confirm-panel" role="alert">
          <span className="confirm-icon" aria-hidden="true">
            <Info />
          </span>
          <div className="confirm-copy">
            <div className="confirm-title">{t("This action cannot be undone")}</div>
            <p className="confirm-description">
              {t(
                "Only application cache files are affected. Approve only if the preview matches what you expect.",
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
        title={t("Cache-capable applications")}
        hint={t(
          "Only standard per-user and program-files locations are checked. Running applications are never modified or cleaned.",
        )}
        bodyClassName="apps-cache-body"
      >
        {v.apps.length === 0 ? (
          <p className="apps-empty">
            {v.detecting
              ? t("Looking for supported applications…")
              : t("No supported applications were detected.")}
          </p>
        ) : (
          <div className="apps-cache-list">
            {v.apps.map((row) => (
              <CacheAppRow
                key={row.id}
                row={row}
                selectable={cacheRowSelectable(row)}
                onToggle={() => onToggle(row.id)}
              />
            ))}
          </div>
        )}
      </Sheet>

      {v.hasPlan || v.hasReport ? (
        <Sheet
          title={v.hasReport ? t("Application cleanup result") : t("Cache preview")}
          hint={
            v.hasReport
              ? t("Recorded locally in the activity journal. No file list is uploaded.")
              : t("These cache files passed the safety checks. Nothing has been removed yet.")
          }
          bodyClassName="apps-result-body"
        >
          <div className="apps-summary-list">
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
                hint={t("Measure application cache sizes again. Read-only; only cache folders are read.")}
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
            "Application cleanup uses the same deny-by-default policy as the Cleanup page: detected cache roots only, revalidated by handle, and no removal without an explicit preview and approval. Uninstall and leftover scans never delete anything by themselves.",
          )}
          data-tooltip={t(
            "Application cleanup uses the same deny-by-default policy as the Cleanup page: detected cache roots only, revalidated by handle, and no removal without an explicit preview and approval. Uninstall and leftover scans never delete anything by themselves.",
          )}
        >
          <ShieldCheck size={14} aria-hidden="true" />
        </span>
      </footer>
    </div>
  );
}
