// The numbers and plain sentences behind the Overview page.

import type { Live, ProcessRow } from "./types";

export interface AppGroup {
  /** The app's name as Finder shows it, or the process name. */
  name: string;
  /** A member's path, for the app icon. */
  path: string | null;
  pids: number[];
  /** A search that finds the group's processes in the lists. */
  query: string;
  cpu: number;
  memory: number;
  energy: number;
}

/** The outermost `.app` bundle a path lives in, so helpers count toward their app. */
export function outerBundle(path: string | null | undefined): string | null {
  if (!path) return null;
  const i = path.indexOf(".app/");
  return i >= 0 ? path.slice(0, i + 4) : null;
}

/**
 * Adds each app's helper processes into the app (Chrome's renderers count as
 * Chrome). Processes outside an app bundle group by name.
 */
export function groupByApp(rows: ProcessRow[]): AppGroup[] {
  const groups = new Map<string, AppGroup>();
  for (const r of rows) {
    const bundle = outerBundle(r.path);
    const key = bundle ? `app:${bundle}` : `proc:${r.name}`;
    let g = groups.get(key);
    if (!g) {
      const name = bundle ? bundle.slice(bundle.lastIndexOf("/") + 1, -4) : r.name;
      g = { name, path: r.path, pids: [], query: r.name, cpu: 0, memory: 0, energy: 0 };
      groups.set(key, g);
    }
    g.pids.push(r.pid);
    if (r.name.includes(g.name)) g.query = g.name;
    g.cpu += r.cpuPct ?? 0;
    g.memory += r.memory ?? 0;
    g.energy += r.energyImpact ?? 0;
  }
  return [...groups.values()];
}

/** The `n` biggest groups by `key`, skipping ones that use nothing. */
export function top(groups: AppGroup[], key: "cpu" | "memory" | "energy", n = 3): AppGroup[] {
  return groups
    .filter((g) => g[key] > 0)
    .sort((a, b) => b[key] - a[key])
    .slice(0, n);
}

/** What well-known macOS background processes are doing, in everyday words. */
const DOING: Record<string, string> = {
  mediaanalysisd: "Photos scanning your library",
  photoanalysisd: "Photos finding people and places",
  photolibraryd: "Photos updating your library",
  mds: "Spotlight indexing your files",
  mds_stores: "Spotlight indexing your files",
  mdworker: "Spotlight indexing your files",
  mdworker_shared: "Spotlight indexing your files",
  mdbulkimport: "Spotlight indexing your files",
  corespotlightd: "Spotlight indexing your apps",
  backupd: "Time Machine backing up",
  kernel_task: "macOS slowing the processor to cool it",
  WindowServer: "drawing everything on screen",
  softwareupdated: "downloading a macOS update",
  cloudd: "iCloud syncing",
  bird: "iCloud Drive syncing",
  fileproviderd: "syncing cloud files",
  nsurlsessiond: "downloading in the background",
  XprotectService: "checking apps for malware",
  XProtect: "checking apps for malware",
  syspolicyd: "checking apps you open",
  coreaudiod: "playing sound",
  suggestd: "Siri learning from your apps",
};

export function doing(name: string): string | null {
  return DOING[name] ?? null;
}

export type Level = "ok" | "busy" | "warning" | "critical";

export interface Issue {
  level: "warning" | "critical";
  text: string;
}

export interface Summary {
  level: Level;
  headline: string;
  /** The busiest app, if one stands out. */
  busiest: AppGroup | null;
  issues: Issue[];
}

export const cpuBusy = (live: Live) => Math.max(0, Math.min(100, 100 - live.system.cpuIdle));
export const diskFreeShare = (live: Live) => (live.system.diskTotal > 0 ? live.system.diskFree / live.system.diskTotal : 1);

/** "Is my Mac OK?" in one line, plus the reasons. */
export function summarize(live: Live, groups = groupByApp(live.rows)): Summary {
  const s = live.system;
  const issues: Issue[] = [];
  const free = diskFreeShare(live);
  if (s.pressureLevel >= 4) issues.push({ level: "critical", text: "Memory is running out, so apps will slow down." });
  else if (s.pressureLevel >= 2) issues.push({ level: "warning", text: "Memory is tight." });
  if (free < 0.05) issues.push({ level: "critical", text: "The disk is almost full." });
  else if (free < 0.1) issues.push({ level: "warning", text: "The disk is getting full." });
  const temp = live.sensors.cpuTempC;
  if (temp != null && temp >= 95) issues.push({ level: "critical", text: "The processor is very hot." });
  else if (temp != null && temp >= 85) issues.push({ level: "warning", text: "The processor is hot." });
  const busy = cpuBusy(live);
  if (busy >= 90) issues.push({ level: "warning", text: "The processor is maxed out." });

  const busiest = top(groups, "cpu", 1)[0] ?? null;
  const critical = issues.some((i) => i.level === "critical");
  const level: Level = critical ? "critical" : issues.length ? "warning" : busy >= 50 ? "busy" : "ok";
  const headline =
    level === "critical"
      ? "Your Mac needs attention"
      : level === "warning"
        ? issues.length === 1
          ? "Your Mac is OK, with one thing to watch"
          : `Your Mac is OK, with ${issues.length} things to watch`
        : level === "busy"
          ? "Your Mac is busy but fine"
          : "Your Mac is fine";
  return { level, headline, busiest: busiest && busiest.cpu >= 25 ? busiest : null, issues };
}

/** Battery or power state in a few words. */
export function powerLine(live: Live): string {
  const b = live.system.battery;
  if (!b) return "On power adapter";
  if (b.charging) return b.timeToFullMin ? `Charging, full in ${minutes(b.timeToFullMin)}` : "Charging";
  if (!b.onBattery) return "On power adapter";
  return b.timeToEmptyMin ? `${minutes(b.timeToEmptyMin)} left` : "On battery";
}

/** "44 min", "3 hr 5 min". */
export function minutes(m: number): string {
  const h = Math.floor(m / 60);
  const r = Math.round(m % 60);
  if (h === 0) return `${r} min`;
  return r ? `${h} hr ${r} min` : `${h} hr`;
}
