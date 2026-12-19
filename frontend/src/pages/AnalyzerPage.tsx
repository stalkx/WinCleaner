import {
  ArrowRight,
  ArrowUp,
  File as FileIcon,
  Folder,
  HardDrive,
  Info,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { useT } from "../i18n";
import type { AnalyzerView, DiskRowView } from "../lib/types";
import { Badge, Bar, Button, EmptyState, Sheet } from "../components/ui";

export interface AnalyzerPageProps {
  view: AnalyzerView;
  volumes: DiskRowView[];
  onAnalyze: (key: string) => void;
  onOpen: (path: string) => void;
  onUp: () => void;
  onRefresh: () => void;
  onCancel: () => void;
  onReveal: (path: string) => void;
  onDashboard: () => void;
}

export function AnalyzerPage({
  view: v,
  volumes,
  onAnalyze,
  onOpen,
  onUp,
  onRefresh,
  onCancel,
  onReveal,
  onDashboard,
}: AnalyzerPageProps) {
  const t = useT();

  const statusTone = v.cancelled
    ? "is-warning"
    : v.running || v.hasReport
      ? "is-accent"
      : "is-muted";

  const waitHint = t("Wait for the current operation to finish.");
  const progressHint = t(
    "No percentage is shown while walking because the total is measured, not estimated. You can cancel at any time.",
  );
  const scopeHint = `${t(
    "Disk analysis is local-only and read-only. ClearWin keeps no background index and performs no network access.",
  )} ${t(
    "Scope: metadata only. Never deletes, moves, compresses, or renames a file; never follows junctions or symbolic links; counts unreadable folders as skipped instead of estimating; never uploads paths, sizes, or file names. Cleanup is separate and requires an explicit preview and approval.",
  )}`;

  return (
    <div className="page analyzer-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("STORAGE")}</div>
          <h1
            className="page-title"
            data-tooltip={t("Understand where storage is used, folder by folder. Read-only.")}
          >
            {t("Disk Analyzer")}
            <span className="sr-only">
              . {t("Understand where storage is used, folder by folder. Read-only.")}
            </span>
          </h1>
        </div>
        <div className="page-actions">
          {v.running ? (
            <Button
              variant="secondary"
              compact
              icon={<Info aria-hidden="true" />}
              onClick={onCancel}
              hint={t("Stop the read-only analysis now and keep measurements already taken.")}
            >
              {t("Cancel analysis")}
            </Button>
          ) : null}
          {!v.running && v.hasReport ? (
            <Button
              variant="secondary"
              compact
              disabled={!v.canUp}
              icon={<ArrowUp aria-hidden="true" />}
              onClick={onUp}
              hint={t("Analyze the parent folder of the current location.")}
            >
              {t("Up one folder")}
            </Button>
          ) : null}
          {!v.running && v.hasReport ? (
            <Button
              variant="secondary"
              compact
              icon={<RefreshCw aria-hidden="true" />}
              onClick={onRefresh}
              hint={t("Analyze the current location again from scratch. Read-only.")}
            >
              {t("Analyze again")}
            </Button>
          ) : null}
        </div>
      </header>

      <section className="sheet analyzer-hero" aria-live="polite">
        <div className="analyzer-main">
          <div className="analyzer-phase-line">
            <div
              className="analyzer-phase-left"
              data-tooltip={v.running ? progressHint : undefined}
            >
              <span className={`status-dot ${statusTone}`} aria-hidden="true" />
              <span className={`phase-status ${statusTone}`}>{v.status}</span>
            </div>
            {v.running ? (
              <Badge
                tone="info"
                hint={t("Read-only: nothing is modified while the analyzer runs.")}
              >
                {t("READ ONLY")}
              </Badge>
            ) : null}
          </div>

          <h2
            className="workspace-headline"
            data-tooltip={t(
              "The analyzer only reads metadata. It cannot delete, move, or rename a file, and it does not follow junctions or symbolic links.",
            )}
          >
            {v.headline}
            <span className="sr-only">
              .{" "}
              {t(
                "The analyzer only reads metadata. It cannot delete, move, or rename a file, and it does not follow junctions or symbolic links.",
              )}
            </span>
          </h2>
          <p className="workspace-detail">{v.detail}</p>

          <div className="analyzer-metrics metric-strip">
            <div
              className="metric"
              data-tooltip={t("Total size of readable files measured so far.")}
            >
              <div className="metric-value numeric selectable">{v.total}</div>
              <div className="metric-label">{t("Measured")}</div>
            </div>
            <div className="metric" data-tooltip={t("Readable files measured so far.")}>
              <div className="metric-value numeric selectable">{v.fileTotal}</div>
              <div className="metric-label">{t("Files")}</div>
            </div>
            <div
              className="metric"
              data-tooltip={t("Items skipped because they were unreadable or excluded.")}
            >
              <div className="metric-value numeric selectable">{v.skipped}</div>
              <div className="metric-label">{t("Skipped")}</div>
            </div>
            <div className="metric" data-tooltip={t("Time spent measuring this location.")}>
              <div className="metric-value numeric selectable">{v.duration}</div>
              <div className="metric-label">{t("Duration")}</div>
            </div>
          </div>

          {v.running && v.currentPath !== "" ? (
            <div className="analyzer-current-path mono truncate selectable" title={v.currentPath}>
              {v.currentPath}
            </div>
          ) : null}

          {v.skippedText !== "" ? <p className="analyzer-warning">{v.skippedText}</p> : null}
        </div>
      </section>

      <Sheet
        title={t("Start here")}
        hint={t("Only folders that exist on this computer are listed. Every measurement is read-only.")}
        bodyClassName="analyzer-list-body"
      >
        {v.shortcuts.length === 0 ? (
          <p className="analyzer-empty">
            {t("No standard user folders were found. Use a drive below.")}
          </p>
        ) : (
          <div className="analyzer-list">
            {v.shortcuts.map((shortcut) => {
              const hint = !shortcut.available
                ? t("This folder does not exist on this computer.")
                : v.running
                  ? waitHint
                  : t("Analyze this folder and everything below it. Read-only.");
              return (
                <button
                  key={shortcut.key}
                  type="button"
                  className={`analyzer-shortcut-row${shortcut.available ? "" : " is-unavailable"}`}
                  disabled={!shortcut.available || v.running}
                  data-tooltip={hint}
                  aria-description={hint}
                  onClick={() => onAnalyze(shortcut.key)}
                >
                  <span
                    className={`analyzer-tile${shortcut.available ? " is-accent" : " is-muted"}`}
                    aria-hidden="true"
                  >
                    <Folder />
                  </span>
                  <span className="analyzer-row-copy">
                    <span className="analyzer-row-title">{shortcut.label}</span>
                    <span className="analyzer-row-path mono truncate" title={shortcut.path}>
                      {shortcut.path}
                    </span>
                  </span>
                  {!shortcut.available ? (
                    <Badge tone="muted">{t("UNAVAILABLE")}</Badge>
                  ) : (
                    <ArrowRight className="analyzer-row-arrow" aria-hidden="true" />
                  )}
                </button>
              );
            })}
          </div>
        )}
      </Sheet>

      <Sheet
        title={t("Storage overview")}
        hint={t("Reported by Windows. Click a drive to analyze its root folder.")}
        bodyClassName="analyzer-list-body"
      >
        {volumes.length === 0 ? (
          <p className="analyzer-empty">{t("No volumes were reported by Windows.")}</p>
        ) : (
          <div className="analyzer-list">
            {volumes.map((volume) => {
              const hint = v.running
                ? waitHint
                : t("Analyze this drive's root folder. Read-only.");
              return (
                <button
                  key={`${volume.mount}-${volume.name}`}
                  type="button"
                  className="analyzer-volume-row"
                  disabled={v.running}
                  data-tooltip={hint}
                  aria-description={hint}
                  onClick={() => onAnalyze(`volume:${volume.mount}`)}
                >
                  <span className="analyzer-tile is-accent" aria-hidden="true">
                    <HardDrive />
                  </span>
                  <span className="analyzer-volume-copy">
                    <span className="analyzer-row-title mono selectable">{volume.mount}</span>
                    <span
                      className="analyzer-row-path truncate"
                      title={`${volume.kind} · ${volume.fileSystem}`}
                    >
                      {volume.kind} · {volume.fileSystem}
                    </span>
                  </span>
                  <span className="analyzer-volume-bar">
                    <Bar percent={volume.usedPercent} label={volume.mount} />
                  </span>
                  <span className="analyzer-volume-free selectable">
                    {volume.free} {t("free")}
                  </span>
                  <span className="analyzer-volume-total numeric selectable">{volume.total}</span>
                  <ArrowRight className="analyzer-row-arrow" aria-hidden="true" />
                </button>
              );
            })}
          </div>
        )}
      </Sheet>

      {v.hasReport ? (
        <Sheet
          title={t("Current location")}
          hint={t("The folder that produced the results below.")}
        >
          <div className="analyzer-location">
            <Folder className="analyzer-location-icon" aria-hidden="true" />
            <span className="analyzer-location-path mono truncate selectable" title={v.rootPath}>
              {v.rootPath}
            </span>
            {v.looseText !== "" ? <span className="analyzer-location-loose">{v.looseText}</span> : null}
          </div>
        </Sheet>
      ) : null}

      {v.hasReport ? (
        <Sheet
          title={t("Folders in this location")}
          hint={t(
            "Largest first. Click a folder to analyze it. Sizes include everything below that folder.",
          )}
          bodyClassName="analyzer-list-body"
        >
          {v.folders.length === 0 ? (
            <EmptyState
              icon={<Folder />}
              title={t("No subfolders here")}
              body={t("This folder may contain only files. Large files are listed separately below.")}
            />
          ) : (
            <div className="analyzer-list">
              {v.folders.map((folder) => {
                const hint = v.running
                  ? waitHint
                  : t("Open this folder in the analyzer. Sizes include everything below it.");
                return (
                  <button
                    key={folder.path}
                    type="button"
                    className="analyzer-folder-row"
                    disabled={v.running}
                    data-tooltip={hint}
                    aria-description={hint}
                    onClick={() => onOpen(folder.path)}
                  >
                    <span className="analyzer-tile is-accent" aria-hidden="true">
                      <Folder />
                    </span>
                    <span className="analyzer-row-copy">
                      <span className="analyzer-row-title truncate">{folder.name}</span>
                      <span className="analyzer-row-path mono truncate" title={folder.path}>
                        {folder.path}
                      </span>
                    </span>
                    <span className="analyzer-folder-share">
                      <Bar
                        percent={Math.round(folder.share * 100)}
                        label={folder.shareText}
                      />
                      <span className="analyzer-folder-share-text">{folder.shareText}</span>
                    </span>
                    <span className="analyzer-folder-figures">
                      <span className="analyzer-row-size numeric selectable">{folder.size}</span>
                      <span className="analyzer-row-meta">{folder.files}</span>
                    </span>
                    <ArrowRight className="analyzer-row-arrow" aria-hidden="true" />
                  </button>
                );
              })}
            </div>
          )}
          {v.folderNote !== "" ? <p className="analyzer-footnote">{v.folderNote}</p> : null}
        </Sheet>
      ) : null}

      {v.hasReport ? (
        <Sheet
          title={t("Largest files")}
          hint={t(
            "Across this folder and everything below it, largest first. Click a file to open its containing folder.",
          )}
          bodyClassName="analyzer-list-body"
        >
          {v.files.length === 0 ? (
            <EmptyState
              icon={<FileIcon />}
              title={t("No files found")}
              body={t("No readable regular files were found in this location.")}
            />
          ) : (
            <div className="analyzer-list">
              {v.files.map((file) => {
                const hint = t(
                  "Open the containing folder in File Explorer. The file is not opened or changed.",
                );
                return (
                  <button
                    key={file.path}
                    type="button"
                    className="analyzer-file-row"
                    data-tooltip={hint}
                    aria-description={hint}
                    onClick={() => onReveal(file.path)}
                  >
                    <span className="analyzer-tile is-muted" aria-hidden="true">
                      <FileIcon />
                    </span>
                    <span className="analyzer-row-copy">
                      <span className="analyzer-row-title truncate">{file.name}</span>
                      <span className="analyzer-row-path mono truncate" title={file.folder}>
                        {file.folder}
                      </span>
                    </span>
                    <span className="analyzer-file-modified selectable">{file.modified}</span>
                    <span className="analyzer-file-size numeric selectable">{file.size}</span>
                  </button>
                );
              })}
            </div>
          )}
        </Sheet>
      ) : null}

      <footer className="page-note analyzer-footer">
        <span
          className="page-note-hint"
          role="note"
          tabIndex={0}
          aria-label={scopeHint}
          data-tooltip={scopeHint}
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
