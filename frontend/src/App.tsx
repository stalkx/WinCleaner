import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertCircle,
  CheckCircle2,
  Moon,
  ShieldCheck,
  Sun,
} from "lucide-react";
import { I18nContext, normalizeKey, type Translator } from "./i18n";
import {
  commands,
  errorMessage,
  listenAll,
  onAnalyzerUpdated,
  onAppsUpdated,
  onBrowsersUpdated,
  onCleanupUpdated,
  onDashboardUpdated,
  onReportsUpdated,
  onSettingsUpdated,
  onStartupUpdated,
  onStatusUpdated,
} from "./lib/ipc";
import type {
  AnalyzerView,
  AppsView,
  Bootstrap,
  BrowserView,
  CleanupView,
  DashboardView,
  ReportsView,
  SettingsView,
  StartupView,
  StatusView,
} from "./lib/types";
import { AnalyzerPage } from "./pages/AnalyzerPage";
import {
  ApplicationsPage,
  type CatalogFilter,
  type CatalogLayout,
  type CatalogSort,
} from "./pages/ApplicationsPage";
import { BrowsersPage } from "./pages/BrowsersPage";
import { CleanupPage } from "./pages/CleanupPage";
import { DashboardPage } from "./pages/DashboardPage";
import { ReportsPage } from "./pages/ReportsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { StartupPage } from "./pages/StartupPage";
import { TooltipLayer } from "./components/TooltipLayer";
import { Badge } from "./components/ui";

const PAGE_KEYS = [
  "Dashboard",
  "Cleanup",
  "Browsers",
  "Applications",
  "Disk Analyzer",
  "Startup",
  "Reports",
  "Settings",
] as const;

const PAGE_HINTS: Record<(typeof PAGE_KEYS)[number], string> = {
  Dashboard: "Overview of disks, system information, and recent local activity.",
  Cleanup: "Scan approved temporary folders and caches, review a preview, then clean.",
  Browsers: "Clean rebuildable cache folders for Chrome, Edge, and Firefox profiles.",
  Applications:
    "Browse installed applications, review cache cleanup, uninstall officially, and scan leftovers.",
  "Disk Analyzer": "Read-only folder-by-folder view of what uses disk space.",
  Startup: "Inspect startup entries and enable or disable them with confirmation.",
  Reports: "Generate and open local Markdown or HTML audit reports.",
  Settings: "Appearance, language, safety preferences, logs, and data locations.",
};

const PAGE_SEPARATORS_BEFORE = new Set([4, 7]);

function isEditable(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))
  );
}

function makeTranslator(language: "en" | "ru", dictionary: Record<string, string>): Translator {
  if (language !== "ru") {
    return (english) => english;
  }
  return (english) => dictionary[normalizeKey(english)] ?? english;
}

export function App() {
  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [status, setStatus] = useState<StatusView | null>(null);
  const [dashboard, setDashboard] = useState<DashboardView | null>(null);
  const [cleanup, setCleanup] = useState<CleanupView | null>(null);
  const [browsers, setBrowsers] = useState<BrowserView | null>(null);
  const [apps, setApps] = useState<AppsView | null>(null);
  const [analyzer, setAnalyzer] = useState<AnalyzerView | null>(null);
  const [startup, setStartup] = useState<StartupView | null>(null);
  const [reports, setReports] = useState<ReportsView | null>(null);
  const [catalogSearch, setCatalogSearch] = useState("");
  const [catalogFilter, setCatalogFilter] = useState<CatalogFilter>("all");
  const [catalogSort, setCatalogSort] = useState<CatalogSort>("name");
  const [catalogView, setCatalogView] = useState<CatalogLayout>("list");
  const [fatal, setFatal] = useState<string | null>(null);
  const [page, setPage] = useState(0);

  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  useEffect(() => {
    let disposed = false;
    const cleanups: Array<() => void> = [];

    const setup = async () => {
      try {
        const value = await commands.bootstrap();
        if (disposed) return;

        // Apply the saved theme before the window is revealed so the first
        // painted frame matches the native title bar and avoids a flash.
        document.documentElement.dataset.theme = value.settings.theme;
        document.documentElement.lang = value.settings.language;
        setBoot(value);
        setSettings(value.settings);
        setStatus(value.status);
        setDashboard(value.dashboard);
        setCleanup(value.cleanup);
        setBrowsers(value.browsers);
        setApps(value.apps);
        setAnalyzer(value.analyzer);
        setStartup(value.startup);
        setReports(value.reports);
        void commands.showMainWindow().catch(() => {});

        const stopListening = await listenAll([
          async (add) =>
            add(
              await onStatusUpdated((next) => {
                if (!disposed) setStatus(next);
              }),
            ),
          async (add) =>
            add(
              await onSettingsUpdated((next) => {
                if (!disposed) setSettings(next);
              }),
            ),
          async (add) =>
            add(
              await onDashboardUpdated((next) => {
                if (!disposed) setDashboard(next);
              }),
            ),
          async (add) =>
            add(
              await onCleanupUpdated((next) => {
                if (!disposed) setCleanup(next);
              }),
            ),
          async (add) =>
            add(
              await onBrowsersUpdated((next) => {
                if (!disposed) setBrowsers(next);
              }),
            ),
          async (add) =>
            add(
              await onAppsUpdated((next) => {
                if (!disposed) setApps(next);
              }),
            ),
          async (add) =>
            add(
              await onAnalyzerUpdated((next) => {
                if (!disposed) setAnalyzer(next);
              }),
            ),
          async (add) =>
            add(
              await onStartupUpdated((next) => {
                if (!disposed) setStartup(next);
              }),
            ),
          async (add) =>
            add(
              await onReportsUpdated((next) => {
                if (!disposed) setReports(next);
              }),
            ),
        ]);
        if (disposed) {
          stopListening();
          return;
        }
        cleanups.push(stopListening);

        // Only start workers after every listener is registered.
        if (disposed) return;
        await commands.startBackgroundTasks();
      } catch (reason: unknown) {
        if (!disposed) {
          setFatal(errorMessage(reason));
          void commands.showMainWindow().catch(() => {});
        }
      }
    };

    void setup();
    return () => {
      disposed = true;
      for (const cleanup of cleanups.splice(0)) {
        cleanup();
      }
    };
  }, []);

  const language = settings?.language ?? "en";
  const translator = useMemo<Translator>(
    () => makeTranslator(language, boot?.translations ?? {}),
    [language, boot],
  );

  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    root.dataset.theme = settings.theme;
    root.lang = settings.language;
  }, [settings]);

  // Window focus state mirrored onto the document root (DN-18).
  useEffect(() => {
    let disposed = false;
    let cleanup: () => void = () => {};

    const install = async () => {
      try {
        const window = getCurrentWindow();
        const focused = await window.isFocused();
        if (disposed) return;
        document.documentElement.dataset.windowFocused = String(focused);
        const unlisten = await window.onFocusChanged(({ payload }) => {
          document.documentElement.dataset.windowFocused = String(payload);
        });
        if (disposed) {
          unlisten();
        } else {
          cleanup = unlisten;
        }
      } catch {
        const update = () => {
          document.documentElement.dataset.windowFocused = String(document.hasFocus());
        };
        update();
        window.addEventListener("focus", update);
        window.addEventListener("blur", update);
        if (disposed) {
          window.removeEventListener("focus", update);
          window.removeEventListener("blur", update);
        } else {
          cleanup = () => {
            window.removeEventListener("focus", update);
            window.removeEventListener("blur", update);
          };
        }
      }
    };

    void install();
    return () => {
      disposed = true;
      cleanup();
    };
  }, []);

  const reportIpcError = useCallback((reason: unknown) => {
    setStatus((current) => ({
      message: errorMessage(reason),
      isError: true,
      revision: (current?.revision ?? 0) + 1,
    }));
  }, []);

  const runCommand = useCallback(
    (action: () => Promise<unknown>) => {
      void action().catch(reportIpcError);
    },
    [reportIpcError],
  );

  const refreshDashboard = useCallback(() => {
    runCommand(commands.refreshDashboard);
  }, [runCommand]);

  const release = boot?.buildProfile === "Release";

  // Global app shortcuts and release-mode browser-behavior guards.
  useEffect(() => {
    if (!boot) return;

    const onKeyDown = (event: KeyboardEvent) => {
      const ctrlOnly = event.ctrlKey && !event.metaKey && !event.altKey;
      const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;

      if (plain && event.key === "F5") {
        event.preventDefault();
        refreshDashboard();
        return;
      }

      if (ctrlOnly && !event.shiftKey && /^[1-8]$/.test(event.key)) {
        event.preventDefault();
        setPage(Number(event.key) - 1);
        return;
      }

      if (!release) return;
      const key = event.key.toLowerCase();
      const browserShortcut =
        (ctrlOnly && ["r", "p", "f", "g", "u", "+", "-", "=", "0"].includes(key)) ||
        (ctrlOnly && key === "f5");
      if (browserShortcut) {
        event.preventDefault();
      }
    };

    const onContextMenu = (event: MouseEvent) => {
      if (!release) return;
      if (isEditable(event.target)) return;
      if (window.getSelection()?.toString()) return;
      event.preventDefault();
    };

    const swallowFileDrop = (event: DragEvent) => {
      if (event.dataTransfer?.types.includes("Files") && !event.defaultPrevented) {
        event.preventDefault();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    document.addEventListener("contextmenu", onContextMenu);
    document.addEventListener("dragover", swallowFileDrop);
    document.addEventListener("drop", swallowFileDrop);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("contextmenu", onContextMenu);
      document.removeEventListener("dragover", swallowFileDrop);
      document.removeEventListener("drop", swallowFileDrop);
    };
  }, [boot, release, refreshDashboard]);

  useEffect(() => {
    const scroller = scrollerRef.current;
    if (scroller) scroller.scrollTop = 0;
  }, [page]);

  // Startup confirmation scrolls the page to the top so the pending action is
  // visible next to the status hero.
  useEffect(() => {
    if (page === 5 && startup?.confirming) {
      const scroller = scrollerRef.current;
      if (scroller) scroller.scrollTop = 0;
    }
  }, [page, startup?.confirming]);

  const navigate = useCallback((index: number) => {
    if (index >= 0 && index < PAGE_KEYS.length) {
      setPage(index);
    }
  }, []);

  const setTheme = useCallback(
    (dark: boolean) => {
      runCommand(() => commands.setTheme(dark));
    },
    [runCommand],
  );

  const setLanguage = useCallback(
    (next: "en" | "ru") => {
      if (!settings || settings.language === next) return;
      runCommand(() => commands.setLanguage(next));
    },
    [runCommand, settings],
  );

  const toggleTheme = () => {
    if (!settings) return;
    setTheme(settings.theme !== "dark");
  };

  const onLanguageKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!settings) return;
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    setLanguage(settings.language === "en" ? "ru" : "en");
  };

  const onTabKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>, index: number) => {
    let next: number | null = null;
    if (event.key === "ArrowRight") next = (index + 1) % PAGE_KEYS.length;
    else if (event.key === "ArrowLeft") next = (index - 1 + PAGE_KEYS.length) % PAGE_KEYS.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = PAGE_KEYS.length - 1;
    if (next === null) return;
    event.preventDefault();
    navigate(next);
    tabRefs.current[next]?.focus();
  };

  if (fatal) {
    return (
      <main className="boot-screen">
        <div className="brand-mark" aria-hidden="true">
          <ShieldCheck />
        </div>
        <div className="boot-error" role="alert">
          Could not start ClearWin: <span className="selectable">{fatal}</span>
        </div>
      </main>
    );
  }

  if (
    !boot ||
    !settings ||
    !status ||
    !dashboard ||
    !cleanup ||
    !browsers ||
    !apps ||
    !analyzer ||
    !startup ||
    !reports
  ) {
    return (
      <main className="boot-screen" aria-busy="true">
        <div className="brand-mark" aria-hidden="true">
          <ShieldCheck />
        </div>
        <p>Starting ClearWin…</p>
      </main>
    );
  }

  const hasStatus = status.message.trim() !== "";
  const statusClass = ["status-rail", status.isError ? "is-error" : "", hasStatus ? "is-success" : ""]
    .filter(Boolean)
    .join(" ");

  return (
    <I18nContext.Provider value={{ language: settings.language, t: translator }}>
      <div className="app-shell">
        <header className="app-bar">
          <div className="title-strip">
            <div className="brand" data-tooltip={translator("Safe Windows cleanup")}>
              <span className="brand-mark" aria-hidden="true">
                <ShieldCheck />
              </span>
              <span className="brand-name">ClearWin</span>
              <span className="sr-only">. {translator("Safe Windows cleanup")}</span>
            </div>
            <div className="title-tools">
              <span
                className="local-note"
                data-tooltip={translator("No telemetry, accounts, or background service.")}
              >
                <span className="local-dot" aria-hidden="true" />
                <span className="local-label">{translator("Local only")}</span>
                <span className="sr-only">
                  : {translator("No telemetry, accounts, or background service.")}
                </span>
              </span>
              <div
                className="segmented"
                role="radiogroup"
                aria-label={translator("Language")}
                onKeyDown={onLanguageKeyDown}
              >
                <button
                  type="button"
                  className="segmented-option"
                  role="radio"
                  aria-checked={settings.language === "en"}
                  aria-label={translator("English")}
                  aria-description={translator("Switch the interface language to English.")}
                  data-tooltip={translator("Switch the interface language to English.")}
                  onClick={() => setLanguage("en")}
                >
                  EN
                </button>
                <button
                  type="button"
                  className="segmented-option"
                  role="radio"
                  aria-checked={settings.language === "ru"}
                  aria-label={translator("Русский")}
                  aria-description={translator("Switch the interface language to Russian.")}
                  data-tooltip={translator("Switch the interface language to Russian.")}
                  onClick={() => setLanguage("ru")}
                >
                  RU
                </button>
              </div>
              <button
                type="button"
                className="icon-btn"
                aria-label={translator("Toggle theme")}
                aria-description={
                  settings.theme === "dark"
                    ? translator("Switch to the light theme.")
                    : translator("Switch to the dark theme.")
                }
                data-tooltip={
                  settings.theme === "dark"
                    ? translator("Switch to the light theme.")
                    : translator("Switch to the dark theme.")
                }
                onClick={toggleTheme}
              >
                {settings.theme === "dark" ? <Sun aria-hidden="true" /> : <Moon aria-hidden="true" />}
              </button>
            </div>
          </div>

          <nav className="tab-strip" role="tablist" aria-label="ClearWin">
            {PAGE_KEYS.map((key, index) => (
              <span key={key} style={{ display: "contents" }}>
                {PAGE_SEPARATORS_BEFORE.has(index) ? (
                  <span className="tab-separator" aria-hidden="true" />
                ) : null}
                <button
                  type="button"
                  role="tab"
                  id={`tab-${index}`}
                  aria-selected={page === index}
                  aria-controls={`page-${index}`}
                  aria-keyshortcuts={`Control+${index + 1}`}
                  aria-description={translator(PAGE_HINTS[key])}
                  data-tooltip={translator(PAGE_HINTS[key])}
                  tabIndex={page === index ? 0 : -1}
                  ref={(element) => {
                    tabRefs.current[index] = element;
                  }}
                  className="tab"
                  onClick={() => navigate(index)}
                  onKeyDown={(event) => onTabKeyDown(event, index)}
                >
                  <span className="tab-index" aria-hidden="true">
                    {index + 1}
                  </span>
                  <span>{translator(key)}</span>
                </button>
              </span>
            ))}
          </nav>
        </header>

        <main className="app-main">
          <div className="page-scroller scroll-region" ref={scrollerRef}>
            <div
              role="tabpanel"
              id={`page-${page}`}
              aria-labelledby={`tab-${page}`}
              key={page}
            >
              {page === 0 ? (
                <DashboardPage
                  view={dashboard}
                  onRefresh={refreshDashboard}
                  onOpenCleanup={() => navigate(1)}
                />
              ) : page === 1 ? (
                <CleanupPage
                  view={cleanup}
                  onStartScan={() => runCommand(commands.startScan)}
                  onCancelScan={() => runCommand(commands.cancelScan)}
                  onToggle={(id) => runCommand(() => commands.cleanupToggle(id))}
                  onPreview={() => runCommand(commands.cleanupPreview)}
                  onCancelPreview={() => runCommand(commands.cleanupCancelPreview)}
                  onRequestConfirm={() => runCommand(commands.cleanupRequestConfirm)}
                  onConfirm={() => runCommand(commands.cleanupConfirm)}
                  onCancelConfirm={() => runCommand(commands.cleanupCancelConfirm)}
                  onCancelCleanup={() => runCommand(commands.cleanupCancel)}
                />
              ) : page === 2 ? (
                <BrowsersPage
                  view={browsers}
                  onRefresh={() => runCommand(commands.browserRefresh)}
                  onMeasure={() => runCommand(commands.browserMeasure)}
                  onCancelMeasure={() => runCommand(commands.browserCancelMeasure)}
                  onToggle={(id) => runCommand(() => commands.browserToggle(id))}
                  onPreview={() => runCommand(commands.browserPreview)}
                  onCancelPreview={() => runCommand(commands.browserCancelPreview)}
                  onRequestConfirm={() => runCommand(commands.browserRequestConfirm)}
                  onConfirm={() => runCommand(commands.browserConfirm)}
                  onCancelConfirm={() => runCommand(commands.browserCancelConfirm)}
                  onCancelCleanup={() => runCommand(commands.browserCancel)}
                />
              ) : page === 3 ? (
                <ApplicationsPage
                  view={apps}
                  catalogSearch={catalogSearch}
                  catalogFilter={catalogFilter}
                  catalogSort={catalogSort}
                  catalogView={catalogView}
                  onCatalogSearch={(value) => {
                    setCatalogSearch(value);
                    runCommand(() => commands.catalogSearchChanged(value));
                  }}
                  onCatalogFilter={(value) => {
                    setCatalogFilter(value);
                    runCommand(() => commands.catalogFilterChanged(value));
                  }}
                  onCatalogSort={(value) => {
                    setCatalogSort(value);
                    runCommand(() => commands.catalogSortChanged(value));
                  }}
                  onCatalogView={setCatalogView}
                  onRefresh={() => runCommand(commands.appRefresh)}
                  onMeasure={() => runCommand(commands.appMeasure)}
                  onCancelMeasure={() => runCommand(commands.appCancelMeasure)}
                  onToggle={(id) => runCommand(() => commands.appToggle(id))}
                  onPreview={() => runCommand(commands.appPreview)}
                  onCancelPreview={() => runCommand(commands.appCancelPreview)}
                  onRequestConfirm={() => runCommand(commands.appRequestConfirm)}
                  onConfirm={() => runCommand(commands.appConfirm)}
                  onCancelConfirm={() => runCommand(commands.appCancelConfirm)}
                  onCancelCleanup={() => runCommand(commands.appCancel)}
                  onCatalogSelect={(id) => runCommand(() => commands.catalogSelect(id))}
                  onCatalogClose={() => runCommand(commands.catalogClose)}
                  onCatalogOpenFolder={(path) =>
                    runCommand(() => commands.catalogOpenFolder(path))
                  }
                  onCatalogUninstallRequest={(id) =>
                    runCommand(() => commands.catalogUninstallRequest(id))
                  }
                  onCatalogUninstallConfirm={() => runCommand(commands.catalogUninstallConfirm)}
                  onCatalogUninstallCancel={() => runCommand(commands.catalogUninstallCancel)}
                  onLeftoversScan={(id) => runCommand(() => commands.leftoversScan(id))}
                  onLeftoversCancel={() => runCommand(commands.leftoversCancel)}
                  onLeftoversOpen={(path) => runCommand(() => commands.leftoversOpen(path))}
                />
              ) : page === 4 ? (
                <AnalyzerPage
                  view={analyzer}
                  volumes={dashboard.disks}
                  onAnalyze={(key) => runCommand(() => commands.analyzerStart(key))}
                  onOpen={(path) => runCommand(() => commands.analyzerOpen(path))}
                  onUp={() => runCommand(commands.analyzerUp)}
                  onRefresh={() => runCommand(commands.analyzerRefresh)}
                  onCancel={() => runCommand(commands.analyzerCancel)}
                  onReveal={(path) => runCommand(() => commands.analyzerReveal(path))}
                  onDashboard={() => navigate(0)}
                />
              ) : page === 5 ? (
                <StartupPage
                  view={startup}
                  onRefresh={() => runCommand(commands.startupRefresh)}
                  onToggle={(id) => runCommand(() => commands.startupToggle(id))}
                  onConfirm={() => runCommand(commands.startupConfirm)}
                  onCancelConfirm={() => runCommand(commands.startupCancelConfirm)}
                  onDashboard={() => navigate(0)}
                />
              ) : page === 6 ? (
                <ReportsPage
                  view={reports}
                  onGenerate={() => runCommand(commands.reportGenerate)}
                  onRefresh={() => runCommand(commands.reportRefresh)}
                  onFormatChanged={(value) =>
                    runCommand(() => commands.reportFormatChanged(value))
                  }
                  onOpenFolder={() => runCommand(commands.reportOpenFolder)}
                  onOpen={(path) => runCommand(() => commands.reportOpen(path))}
                  onDashboard={() => navigate(0)}
                />
              ) : page === 7 ? (
                <SettingsPage
                  settings={settings}
                  status={status}
                  boot={boot}
                  onSetTheme={setTheme}
                  onSetLanguage={setLanguage}
                  onSetConfirmBeforeDelete={(value) =>
                    runCommand(() => commands.setConfirmBeforeDelete(value))
                  }
                  onSetDryRunDefault={(value) => runCommand(() => commands.setDryRunDefault(value))}
                  onSetLogLevel={(level) => runCommand(() => commands.setLogLevel(level))}
                  onOpenFolder={(location) => runCommand(() => commands.openFolder(location))}
                  onReset={() => runCommand(commands.resetSettings)}
                />
              ) : null}
            </div>
          </div>
        </main>

        <footer className={statusClass}>
          <div className="status-rail-left">
            {hasStatus ? (
              <>
                {status.isError ? (
                  <AlertCircle size={12} aria-hidden="true" />
                ) : (
                  <CheckCircle2 size={12} aria-hidden="true" />
                )}
                <span
                  className="status-message"
                  role={status.isError ? "alert" : "status"}
                  title={status.message}
                >
                  {status.message}
                </span>
              </>
            ) : (
              <>
                <ShieldCheck size={12} aria-hidden="true" />
                <span
                  className="safety-copy"
                  data-tooltip={translator("No telemetry, accounts, or background service.")}
                >
                  {translator("Local by design")}
                  <span className="sr-only">
                    : {translator("No telemetry, accounts, or background service.")}
                  </span>
                </span>
              </>
            )}
          </div>
          <div className="status-rail-right">
            <span className="status-version" data-tooltip={translator("ClearWin version")}>
              v{boot.version}
            </span>
            <Badge
              tone={boot.portable ? "accent" : "muted"}
              hint={
                boot.portable
                  ? translator("Portable mode: settings and logs are stored next to the executable.")
                  : translator("Installed mode: settings and data are stored in your user profile.")
              }
            >
              {boot.portable ? translator("PORTABLE") : translator("INSTALLED")}
            </Badge>
          </div>
        </footer>
        <TooltipLayer />
      </div>
    </I18nContext.Provider>
  );
}
