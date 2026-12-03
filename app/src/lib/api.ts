import { invoke } from "@tauri-apps/api/core";
import type { AlertRecord, HelperInfo, Insight, Live, ProcAggregate, ProcPoint, ProcessDetail, Settings, SystemPoint, Tick, UpdateStatus } from "./types";

export const api = {
  live: () => invoke<Live | null>("live"),
  recentTicks: () => invoke<Tick[]>("recent_ticks"),
  watchLive: (on: boolean) => invoke<void>("watch_live", { on }),
  historySeries: (from: number, to: number, points: number) =>
    invoke<SystemPoint[]>("history_series", { from, to, points }),
  historyTop: (from: number, to: number, order: "energy" | "cpu" | "memory", limit: number) =>
    invoke<ProcAggregate[]>("history_top", { from, to, order, limit }),
  historyMoment: (at: number) => invoke<ProcPoint[]>("history_moment", { at }),
  historyInsights: (from: number, to: number) => invoke<Insight[]>("history_insights", { from, to }),
  historyOldest: () => invoke<number | null>("history_oldest"),
  /** `peek` reads without marking alerts as seen. */
  alerts: (peek = false) => invoke<AlertRecord[]>("alerts", { peek }),
  resolveAlert: (id: number, resolution: string) => invoke<void>("resolve_alert", { id, resolution }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (value: Settings) => invoke<Settings>("set_settings", { value }),
  appIcon: (path: string) => invoke<string | null>("app_icon", { path }),
  symbol: (name: string, size: number, weight: number) => invoke<string | null>("symbol", { name, size, weight }),
  quitProcess: (pid: number, name: string, ask = true) =>
    invoke<{ done: boolean; message: string | null }>("quit_process", { pid, name, ask }),
  fixProcess: (pid: number, fix: string, path: string | null, alertId: number | null) =>
    invoke<void>("fix_process", { pid, fix, path, alertId }),
  sendSignal: (pid: number, signal: number) => invoke<void>("send_signal", { pid, signal }),
  inspect: (pid: number) => invoke<ProcessDetail>("inspect", { pid }),
  sampleProcess: (pid: number) => invoke<string>("sample_process", { pid }),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  openInspector: (pid: number, name: string) => invoke<void>("open_inspector", { pid, name }),
  openSettings: () => invoke<void>("open_settings"),
  helperStatus: () => invoke<HelperInfo>("helper_status"),
  helperInstall: () => invoke<HelperInfo>("helper_install"),
  helperUninstall: () => invoke<HelperInfo>("helper_uninstall"),
  contextMenu: (pid: number, name: string, isApp: boolean, path: string | null) =>
    invoke<void>("context_menu", { pid, name, isApp, path }),
  setViewMenu: (filter: string, tab: string) => invoke<void>("set_view_menu", { filter, tab }),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  checkUpdate: () => invoke<UpdateStatus>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
};
