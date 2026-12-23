import { useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  Folder,
  HardDrive,
  ShieldCheck,
} from "lucide-react";
import { useT, type Translator } from "../i18n";
import type { Bootstrap, InterfaceLanguage, SettingsView, StatusView } from "../lib/types";
import { Badge, Button, ChoiceChip, Sheet, Toggle } from "../components/ui";

export interface SettingsPageProps {
  settings: SettingsView;
  status: StatusView;
  boot: Bootstrap;
  onSetTheme: (dark: boolean) => void;
  onSetLanguage: (language: InterfaceLanguage) => void;
  onSetConfirmBeforeDelete: (value: boolean) => void;
  onSetDryRunDefault: (value: boolean) => void;
  onSetLogLevel: (level: SettingsView["logLevel"]) => void;
  onOpenFolder: (location: "config" | "data" | "logs" | "reports") => void;
  onReset: () => Promise<unknown> | void;
}

const LOG_LEVELS = [
  { id: "error", label: "Errors" },
  { id: "warn", label: "Warnings" },
  { id: "info", label: "Normal" },
  { id: "debug", label: "Verbose" },
] as const;

function logLevelHint(id: (typeof LOG_LEVELS)[number]["id"], t: Translator): string {
  switch (id) {
    case "error":
      return t("Write only errors to the local log.");
    case "warn":
      return t("Write errors and warnings to the local log.");
    case "info":
      return t("Write errors, warnings, and key actions to the local log.");
    case "debug":
      return t("Write detailed diagnostic entries to the local log.");
  }
}

export function SettingsPage({
  settings,
  status,
  boot,
  onSetTheme,
  onSetLanguage,
  onSetConfirmBeforeDelete,
  onSetDryRunDefault,
  onSetLogLevel,
  onOpenFolder,
  onReset,
}: SettingsPageProps) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const handleReset = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await onReset();
    } finally {
      if (mountedRef.current) setBusy(false);
    }
  };

  const confirmDeleteHint = t(
    "Add a final approval card after the preview. When off, choosing Remove permanently starts deletion immediately.",
  );
  const dryRunHint = t(
    "Recheck every planned file through an open handle and report what would be removed, without deleting anything.",
  );
  const portabilityHint = boot.portable
    ? t(
        "Portable mode is active: ClearWin writes settings and logs next to the executable, so the whole folder can move to a USB drive.",
      )
    : t(
        "The executable folder is read-only, so ClearWin stores settings in your roaming profile and data in your local profile.",
      );
  const safetySheetHint = `${t(
    "Cleanup always requires a preview that you build and review first.",
  )} ${t(
    "A preview is always required. Approved files are deleted permanently; the Recycle Bin is never used.",
  )}`;

  return (
    <div className="page settings-page">
      <header className="page-header">
        <div className="page-heading">
          <div className="eyebrow">{t("PREFERENCES")}</div>
          <h1
            className="page-title"
            data-tooltip={t("Local preferences, stored in a plain TOML file you can inspect and move.")}
          >
            {t("Settings")}
            <span className="sr-only">
              . {t("Local preferences, stored in a plain TOML file you can inspect and move.")}
            </span>
          </h1>
        </div>
      </header>

      {status.message.trim() !== "" ? (
        <div className={status.isError ? "banner is-error" : "banner"} role={status.isError ? "alert" : "status"}>
          {status.isError ? (
            <AlertCircle size={14} aria-hidden="true" />
          ) : (
            <CheckCircle2 size={14} aria-hidden="true" />
          )}
          <span>{status.message}</span>
        </div>
      ) : null}

      <div className="settings-columns">
        <div className="settings-stack">
          <Sheet
            title={t("Appearance")}
            hint={t("ClearWin uses its own theme and never changes your Windows theme.")}
          >
            <div className="theme-options" role="radiogroup" aria-label={t("Appearance")}>
              <button
                type="button"
                role="radio"
                aria-checked={settings.theme === "dark"}
                aria-description={t("Switch to the dark theme.")}
                data-tooltip={t("Switch to the dark theme.")}
                className="theme-option"
                onClick={() => onSetTheme(true)}
              >
                <span className="theme-preview is-dark" aria-hidden="true">
                  <span className="tp-bar is-title" />
                  <span className="tp-bar is-line is-wide" />
                  <span className="tp-bar is-line is-mid" />
                  <span className="tp-bar is-accent" />
                </span>
                <span className="theme-label">{t("Dark")}</span>
                {settings.theme === "dark" ? (
                  <span className="theme-check" aria-hidden="true">
                    <Check />
                  </span>
                ) : null}
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={settings.theme === "light"}
                aria-description={t("Switch to the light theme.")}
                data-tooltip={t("Switch to the light theme.")}
                className="theme-option"
                onClick={() => onSetTheme(false)}
              >
                <span className="theme-preview is-light" aria-hidden="true">
                  <span className="tp-bar is-title" />
                  <span className="tp-bar is-line is-wide" />
                  <span className="tp-bar is-line is-mid" />
                  <span className="tp-bar is-accent" />
                </span>
                <span className="theme-label">{t("Light")}</span>
                {settings.theme === "light" ? (
                  <span className="theme-check" aria-hidden="true">
                    <Check />
                  </span>
                ) : null}
              </button>
            </div>
          </Sheet>

          <Sheet
            title={t("Language")}
            hint={t("Interface language. The journal and reports keep the language they were recorded in.")}
          >
            <div className="chip-row" role="radiogroup" aria-label={t("Language")}>
              <ChoiceChip
                selected={settings.language === "en"}
                onClick={() => onSetLanguage("en")}
                hint={t("Switch the interface language to English.")}
              >
                {t("English")}
              </ChoiceChip>
              <ChoiceChip
                selected={settings.language === "ru"}
                onClick={() => onSetLanguage("ru")}
                hint={t("Switch the interface language to Russian.")}
              >
                {t("Русский")}
              </ChoiceChip>
              <ChoiceChip
                selected={settings.language === "uk"}
                onClick={() => onSetLanguage("uk")}
                hint={t("Switch the interface language to Ukrainian.")}
              >
                {t("Українська")}
              </ChoiceChip>
            </div>
          </Sheet>

          <Sheet
            title={t("Safety & confirmations")}
            hint={safetySheetHint}
            bodyClassName="settings-body-tight"
          >
            <div className="setting-row">
              <div className="setting-copy">
                <div className="control-title" data-tooltip={confirmDeleteHint}>
                  {t("Confirm before deleting")}
                </div>
              </div>
              <Toggle
                checked={settings.confirmBeforeDelete}
                onChange={onSetConfirmBeforeDelete}
                label={t("Confirm before deleting")}
                hint={confirmDeleteHint}
              />
            </div>

            <div className="setting-row">
              <div className="setting-copy">
                <div className="control-title" data-tooltip={dryRunHint}>
                  {t("Start cleanups in preview mode")}
                </div>
              </div>
              <Toggle
                checked={settings.dryRunDefault}
                onChange={onSetDryRunDefault}
                label={t("Start cleanups in preview mode")}
                hint={dryRunHint}
              />
            </div>
          </Sheet>
        </div>

        <div className="settings-stack">
          <Sheet
            title={t("Diagnostics")}
            hint={t("Local logs help diagnose filesystem permission and locked-file issues.")}
            bodyClassName="settings-body-tight"
          >
            <div className="log-level-block">
              <div
                className="control-title"
                data-tooltip={t("Changes take effect after restarting ClearWin.")}
              >
                {t("Log level")}
              </div>
              <div className="choice-grid" role="radiogroup" aria-label={t("Log level")}>
                {LOG_LEVELS.map((level) => (
                  <ChoiceChip
                    key={level.id}
                    selected={settings.logLevel === level.id}
                    onClick={() => onSetLogLevel(level.id)}
                    hint={logLevelHint(level.id, t)}
                    block
                  >
                    {t(level.label)}
                  </ChoiceChip>
                ))}
              </div>
            </div>

            <div className="path-row is-divided">
              <span className="path-glyph" aria-hidden="true">
                <Folder />
              </span>
              <div className="path-copy">
                <div className="control-title">{t("Log folder")}</div>
                <div className="path-value selectable" title={settings.logDir}>
                  {settings.logDir}
                </div>
              </div>
              <Button
                variant="secondary"
                compact
                icon={<Folder aria-hidden="true" />}
                onClick={() => onOpenFolder("logs")}
                hint={t("Open the folder containing ClearWin's local logs in File Explorer.")}
              >
                {t("Open logs")}
              </Button>
            </div>
          </Sheet>

          <Sheet
            title={t("Data & portability")}
            hint={t("Everything ClearWin stores stays on this computer.")}
            bodyClassName="settings-body-tight"
          >
            <div className="path-row">
              <span className="path-glyph" aria-hidden="true">
                <Folder />
              </span>
              <div className="path-copy">
                <div className="path-title-line">
                  <span className="control-title">{t("Configuration file")}</span>
                  <Badge
                    tone={boot.portable ? "accent" : "muted"}
                    hint={portabilityHint}
                  >
                    {boot.portable ? t("PORTABLE") : t("USER PROFILE")}
                  </Badge>
                </div>
                <div className="path-value selectable" title={boot.configFile}>
                  {boot.configFile}
                </div>
              </div>
              <Button
                variant="secondary"
                compact
                icon={<Folder aria-hidden="true" />}
                onClick={() => onOpenFolder("config")}
                hint={portabilityHint}
              >
                {t("Open")}
              </Button>
            </div>

            <div className="path-row">
              <span className="path-glyph" aria-hidden="true">
                <HardDrive />
              </span>
              <div className="path-copy">
                <div className="control-title">{t("History, reports, and logs")}</div>
                <div className="path-value selectable" title={boot.dataDir}>
                  {boot.dataDir}
                </div>
              </div>
              <Button
                variant="secondary"
                compact
                icon={<Folder aria-hidden="true" />}
                onClick={() => onOpenFolder("data")}
                hint={t("Open the folder containing history, reports, and logs in File Explorer.")}
              >
                {t("Open")}
              </Button>
            </div>
          </Sheet>

          <Sheet title={t("About ClearWin")} bodyClassName="settings-body-tight">
            <div className="about-brand">
              <span className="about-tile" aria-hidden="true">
                <ShieldCheck />
              </span>
              <div>
                <div
                  className="about-name"
                  data-tooltip={t("A safety-first, portable Windows cleaner")}
                >
                  {t("ClearWin")}
                </div>
              </div>
            </div>

            <div className="kv-list about-facts">
              <div className="kv-row">
                <span className="kv-label">{t("Version")}</span>
                <span className="kv-value selectable">{boot.version}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Build")}</span>
                <span className="kv-value selectable">{boot.buildProfile}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("License")}</span>
                <span className="kv-value">MIT</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Network access")}</span>
                <span className="kv-value">{t("None required")}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">{t("Telemetry")}</span>
                <span className="kv-value">{t("None")}</span>
              </div>
            </div>

            <div className="reset-row">
              <Button
                variant="secondary"
                compact
                onClick={handleReset}
                disabled={busy}
                hint={t("Reset returns every preference to its safe default. No files or logs are deleted.")}
              >
                {t("Reset settings")}
              </Button>
            </div>
          </Sheet>
        </div>
      </div>
    </div>
  );
}
