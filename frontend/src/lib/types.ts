// Typed IPC contract mirrored from src-tauri/src/dto.rs.
// All presentation-ready strings are produced and translated in Rust.

export interface ApiError {
  code: string;
  message: string;
}

export type InterfaceLanguage = "en" | "ru" | "uk";

export type TranslationCatalog = Record<"ru" | "uk", Record<string, string>>;

export interface CommandAck {
  ok: boolean;
}

export interface StatusView {
  message: string;
  isError: boolean;
  revision: number;
}

export interface SettingsView {
  theme: "dark" | "light";
  language: InterfaceLanguage;
  confirmBeforeDelete: boolean;
  dryRunDefault: boolean;
  logLevel: "off" | "error" | "warn" | "info" | "debug" | "trace";
  portable: boolean;
  configFile: string;
  dataDir: string;
  logDir: string;
  reportsDir: string;
}

export interface DiskRowView {
  name: string;
  mount: string;
  fileSystem: string;
  kind: string;
  total: string;
  free: string;
  capacityText: string;
  usedPercent: number;
  removable: boolean;
}

export interface ActivityRowView {
  title: string;
  detail: string;
  when: string;
  success: boolean;
}

export interface DashboardView {
  hostName: string;
  osName: string;
  osVersion: string;
  cpuName: string;
  coresText: string;
  memoryText: string;
  uptimeText: string;
  reclaimableText: string;
  detectedFilesText: string;
  fixedStorageText: string;
  memoryPercent: number;
  fixedStoragePercent: number;
  lastScanText: string;
  disks: DiskRowView[];
  activity: ActivityRowView[];
  refreshing: boolean;
  revision: number;
}

export interface Bootstrap {
  version: string;
  buildProfile: "Debug" | "Release";
  portable: boolean;
  configFile: string;
  dataDir: string;
  logDir: string;
  settings: SettingsView;
  status: StatusView;
  translations: TranslationCatalog;
  dashboard: DashboardView;
  cleanup: CleanupView;
  browsers: BrowserView;
  startup: StartupView;
  reports: ReportsView;
}

export interface StartupRowView {
  id: string;
  name: string;
  publisher: string;
  description: string;
  location: string;
  command: string;
  source: string;
  scope: string;
  status: string;
  enabled: boolean;
  note: string;
}

export interface StartupView {
  loading: boolean;
  loaded: boolean;
  busy: boolean;
  confirming: boolean;
  status: string;
  detail: string;
  headline: string;
  entryCount: number;
  enabledCount: number;
  disabledCount: number;
  entryTotal: string;
  enabledTotal: string;
  disabledTotal: string;
  summary: string;
  warning: string;
  pendingTitle: string;
  pendingDetail: string;
  pendingAction: string;
  entries: StartupRowView[];
  revision: number;
}

export interface ReportRowView {
  name: string;
  format: string;
  size: string;
  when: string;
  path: string;
}

export interface ReportsView {
  generating: boolean;
  status: string;
  headline: string;
  detail: string;
  recordsText: string;
  scansText: string;
  removedText: string;
  removedKnown: boolean;
  lastCleanupText: string;
  savedText: string;
  coverageText: string;
  format: string;
  reportsDir: string;
  lastGenerated: string;
  hasReports: boolean;
  rows: ReportRowView[];
  revision: number;
}

export interface BrowserRowView {
  name: string;
  status: string;
  detail: string;
  installed: boolean;
  running: boolean;
  profiles: string;
}

export interface BrowserProfileRowView {
  id: string;
  browser: string;
  title: string;
  folders: string;
  size: string;
  files: string;
  measured: boolean;
  selected: boolean;
  running: boolean;
}

export interface BrowserView {
  detecting: boolean;
  detected: boolean;
  measuring: boolean;
  measured: boolean;
  measuringCancelled: boolean;
  planning: boolean;
  executing: boolean;
  hasPlan: boolean;
  confirming: boolean;
  hasReport: boolean;
  lastCancelled: boolean;
  dryRun: boolean;
  canRemove: boolean;
  progress: number;
  status: string;
  headline: string;
  detail: string;
  currentPath: string;
  categoryProgress: string;
  total: string;
  files: string;
  totalLabel: string;
  filesLabel: string;
  duration: string;
  selection: string;
  selectedCount: number;
  runningNote: string;
  skippedText: string;
  sampleCaption: string;
  confirmSideText: string;
  browsers: BrowserRowView[];
  profiles: BrowserProfileRowView[];
  summary: CleanupSummaryRowView[];
  samples: string[];
  confirmBeforeDelete: boolean;
  dryRunDefault: boolean;
  revision: number;
}

export interface CleanupCategoryRowView {
  id: string;
  title: string;
  description: string;
  note: string;
  safety: string;
  size: string;
  files: string;
  skipped: string;
  measured: boolean;
  selected: boolean;
  present: boolean;
  sensitive: boolean;
}

export interface CleanupSummaryRowView {
  title: string;
  files: string;
  size: string;
  note: string;
  safety: string;
  sensitive: boolean;
  present: boolean;
}

export interface CleanupView {
  scanning: boolean;
  scanHasResult: boolean;
  scanLastCancelled: boolean;
  scanProgress: number;
  scanStatus: string;
  scanHeadline: string;
  scanDetail: string;
  scanCurrentCategory: string;
  scanCurrentPath: string;
  scanCategoryProgress: string;
  scanTotal: string;
  scanFiles: string;
  scanDuration: string;
  scanLastCompleted: string;

  cleanupPlanning: boolean;
  cleanupHasPlan: boolean;
  cleanupConfirming: boolean;
  cleanupRunning: boolean;
  cleanupHasReport: boolean;
  cleanupLastCancelled: boolean;
  cleanupDryRun: boolean;
  cleanupCanRemove: boolean;
  cleanupProgress: number;
  cleanupStatus: string;
  cleanupHeadline: string;
  cleanupDetail: string;
  cleanupCurrentPath: string;
  cleanupCategoryProgress: string;
  cleanupTotal: string;
  cleanupFiles: string;
  cleanupTotalLabel: string;
  cleanupFilesLabel: string;
  cleanupDuration: string;
  cleanupSelection: string;
  cleanupSensitiveNote: string;
  cleanupSkippedText: string;
  cleanupSampleCaption: string;
  cleanupSelectedCount: number;
  cleanupSelectedTotal: string;
  cleanupSelectedFiles: string;

  categories: CleanupCategoryRowView[];
  summary: CleanupSummaryRowView[];
  samples: string[];
  confirmBeforeDelete: boolean;
  dryRunDefault: boolean;
  revision: number;
}
