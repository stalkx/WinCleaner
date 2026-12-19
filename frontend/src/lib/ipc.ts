// Thin typed wrappers around Tauri invoke/events. No business logic lives here.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AnalyzerView,
  ApiError,
  AppsView,
  Bootstrap,
  BrowserView,
  CleanupView,
  CommandAck,
  DashboardView,
  ReportsView,
  SettingsView,
  StartupView,
  StatusView,
} from "./types";

export function errorMessage(reason: unknown): string {
  if (typeof reason === "string") return reason;
  if (reason && typeof reason === "object" && "message" in reason) {
    const message = (reason as { message?: unknown }).message;
    if (typeof message === "string") return message;
  }
  if (reason instanceof Error) return reason.message;
  return "Unknown error";
}

export function apiErrorCode(reason: unknown): string | undefined {
  if (reason && typeof reason === "object" && "code" in reason) {
    const code = (reason as Partial<ApiError>).code;
    return typeof code === "string" ? code : undefined;
  }
  return undefined;
}

export const commands = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  startBackgroundTasks: () => invoke<CommandAck>("start_background_tasks"),
  refreshDashboard: () => invoke<CommandAck>("refresh_dashboard"),
  setTheme: (dark: boolean) => invoke<CommandAck>("set_theme", { dark }),
  setLanguage: (language: "en" | "ru") => invoke<CommandAck>("set_language", { language }),
  setConfirmBeforeDelete: (value: boolean) =>
    invoke<CommandAck>("set_confirm_before_delete", { value }),
  setDryRunDefault: (value: boolean) => invoke<CommandAck>("set_dry_run_default", { value }),
  setLogLevel: (level: string) => invoke<CommandAck>("set_log_level", { level }),
  resetSettings: () => invoke<CommandAck>("reset_settings"),
  openFolder: (location: "config" | "data" | "logs" | "reports") =>
    invoke<CommandAck>("open_folder", { location }),
  showMainWindow: () => invoke<CommandAck>("show_main_window"),
  startScan: () => invoke<CommandAck>("start_scan"),
  cancelScan: () => invoke<CommandAck>("cancel_scan"),
  cleanupToggle: (id: string) => invoke<CommandAck>("cleanup_toggle", { id }),
  cleanupPreview: () => invoke<CommandAck>("cleanup_preview"),
  cleanupCancelPreview: () => invoke<CommandAck>("cleanup_cancel_preview"),
  cleanupRequestConfirm: () => invoke<CommandAck>("cleanup_request_confirm"),
  cleanupConfirm: () => invoke<CommandAck>("cleanup_confirm"),
  cleanupCancelConfirm: () => invoke<CommandAck>("cleanup_cancel_confirm"),
  cleanupCancel: () => invoke<CommandAck>("cleanup_cancel"),
  browserRefresh: () => invoke<CommandAck>("browser_refresh"),
  browserMeasure: () => invoke<CommandAck>("browser_measure"),
  browserCancelMeasure: () => invoke<CommandAck>("browser_cancel_measure"),
  browserToggle: (id: string) => invoke<CommandAck>("browser_toggle", { id }),
  browserPreview: () => invoke<CommandAck>("browser_preview"),
  browserCancelPreview: () => invoke<CommandAck>("browser_cancel_preview"),
  browserRequestConfirm: () => invoke<CommandAck>("browser_request_confirm"),
  browserConfirm: () => invoke<CommandAck>("browser_confirm"),
  browserCancelConfirm: () => invoke<CommandAck>("browser_cancel_confirm"),
  browserCancel: () => invoke<CommandAck>("browser_cancel"),
  appRefresh: () => invoke<CommandAck>("app_refresh"),
  appMeasure: () => invoke<CommandAck>("app_measure"),
  appCancelMeasure: () => invoke<CommandAck>("app_cancel_measure"),
  appToggle: (id: string) => invoke<CommandAck>("app_toggle", { id }),
  appPreview: () => invoke<CommandAck>("app_preview"),
  appCancelPreview: () => invoke<CommandAck>("app_cancel_preview"),
  appRequestConfirm: () => invoke<CommandAck>("app_request_confirm"),
  appConfirm: () => invoke<CommandAck>("app_confirm"),
  appCancelConfirm: () => invoke<CommandAck>("app_cancel_confirm"),
  appCancel: () => invoke<CommandAck>("app_cancel"),
  catalogSearchChanged: (value: string) =>
    invoke<CommandAck>("catalog_search_changed", { value }),
  catalogFilterChanged: (value: string) =>
    invoke<CommandAck>("catalog_filter_changed", { value }),
  catalogSortChanged: (value: string) => invoke<CommandAck>("catalog_sort_changed", { value }),
  catalogSelect: (id: string) => invoke<CommandAck>("catalog_select", { id }),
  catalogClose: () => invoke<CommandAck>("catalog_close"),
  catalogOpenFolder: (path: string) => invoke<CommandAck>("catalog_open_folder", { path }),
  catalogUninstallRequest: (id: string) =>
    invoke<CommandAck>("catalog_uninstall_request", { id }),
  catalogUninstallCancel: () => invoke<CommandAck>("catalog_uninstall_cancel"),
  catalogUninstallConfirm: () => invoke<CommandAck>("catalog_uninstall_confirm"),
  leftoversScan: (id: string) => invoke<CommandAck>("leftovers_scan", { id }),
  leftoversCancel: () => invoke<CommandAck>("leftovers_cancel"),
  leftoversOpen: (path: string) => invoke<CommandAck>("leftovers_open", { path }),
  analyzerStart: (key: string) => invoke<CommandAck>("analyzer_start", { key }),
  analyzerOpen: (path: string) => invoke<CommandAck>("analyzer_open", { path }),
  analyzerUp: () => invoke<CommandAck>("analyzer_up"),
  analyzerRefresh: () => invoke<CommandAck>("analyzer_refresh"),
  analyzerCancel: () => invoke<CommandAck>("analyzer_cancel"),
  analyzerReveal: (path: string) => invoke<CommandAck>("analyzer_reveal", { path }),
  startupRefresh: () => invoke<CommandAck>("startup_refresh"),
  startupToggle: (id: string) => invoke<CommandAck>("startup_toggle", { id }),
  startupConfirm: () => invoke<CommandAck>("startup_confirm"),
  startupCancelConfirm: () => invoke<CommandAck>("startup_cancel_confirm"),
  reportGenerate: () => invoke<CommandAck>("report_generate"),
  reportRefresh: () => invoke<CommandAck>("report_refresh"),
  reportFormatChanged: (value: string) => invoke<CommandAck>("report_format_changed", { value }),
  reportOpenFolder: () => invoke<CommandAck>("report_open_folder"),
  reportOpen: (path: string) => invoke<CommandAck>("report_open", { path }),
};

export function onCleanupUpdated(handler: (view: CleanupView) => void): Promise<UnlistenFn> {
  return listen<CleanupView>("cleanup-updated", (event) => handler(event.payload));
}

export function onBrowsersUpdated(handler: (view: BrowserView) => void): Promise<UnlistenFn> {
  return listen<BrowserView>("browsers-updated", (event) => handler(event.payload));
}

export function onAppsUpdated(handler: (view: AppsView) => void): Promise<UnlistenFn> {
  return listen<AppsView>("apps-updated", (event) => handler(event.payload));
}

export function onAnalyzerUpdated(handler: (view: AnalyzerView) => void): Promise<UnlistenFn> {
  return listen<AnalyzerView>("analyzer-updated", (event) => handler(event.payload));
}

export function onStartupUpdated(handler: (view: StartupView) => void): Promise<UnlistenFn> {
  return listen<StartupView>("startup-updated", (event) => handler(event.payload));
}

export function onReportsUpdated(handler: (view: ReportsView) => void): Promise<UnlistenFn> {
  return listen<ReportsView>("reports-updated", (event) => handler(event.payload));
}

export function onStatusUpdated(handler: (view: StatusView) => void): Promise<UnlistenFn> {
  return listen<StatusView>("status-updated", (event) => handler(event.payload));
}

export function onSettingsUpdated(handler: (view: SettingsView) => void): Promise<UnlistenFn> {
  return listen<SettingsView>("settings-updated", (event) => handler(event.payload));
}

export function onDashboardUpdated(
  handler: (view: DashboardView) => void,
): Promise<UnlistenFn> {
  return listen<DashboardView>("dashboard-updated", (event) => handler(event.payload));
}

/**
 * Register listeners as a group. The returned promise resolves only once every
 * listener is active, so background workers cannot emit into a gap.
 */
export async function listenAll(
  registrations: Array<(add: (unlisten: UnlistenFn) => void) => Promise<unknown> | void>,
): Promise<() => void> {
  const unlisteners: UnlistenFn[] = [];
  const add = (unlisten: UnlistenFn) => {
    unlisteners.push(unlisten);
  };
  try {
    await Promise.all(registrations.map((register) => register(add)));
  } catch (reason) {
    for (const unlisten of unlisteners.splice(0)) {
      unlisten();
    }
    throw reason;
  }
  return () => {
    for (const unlisten of unlisteners.splice(0)) {
      unlisten();
    }
  };
}
