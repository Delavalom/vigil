import type { Filter, ProcessRow } from "./types";

export interface FilterContext {
  myUid: number;
  windowed: Set<number>;
  recentApps: Set<string>;
}

export const FILTER_LABELS: Record<Filter, string> = {
  all: "All Processes",
  tree: "All Processes, Hierarchically",
  mine: "My Processes",
  system: "System Processes",
  other: "Other User Processes",
  active: "Active Processes",
  inactive: "Inactive Processes",
  windowed: "Windowed Processes",
  recent: "Applications in Last 12 Hours",
};

/** A top-level app (not a helper nested in another bundle): one Vigil can relaunch. */
export function canRelaunch(path: string | null | undefined): boolean {
  return !!path && path.includes(".app/Contents/MacOS/") && path.split(".app/").length === 2;
}

const isApp = (r: ProcessRow) => canRelaunch(r.path);

export function matchesFilter(r: ProcessRow, f: Filter, ctx: FilterContext): boolean {
  switch (f) {
    case "all":
    case "tree":
      return true;
    case "mine":
      return r.uid === ctx.myUid;
    case "system":
      return r.uid < 500 && r.uid !== ctx.myUid;
    case "other":
      return r.uid !== ctx.myUid;
    case "active":
      return (r.cpuPct ?? 0) > 0.05;
    case "inactive":
      return r.full && (r.cpuPct ?? 0) <= 0.05;
    case "windowed":
      return ctx.windowed.has(r.pid);
    case "recent":
      return isApp(r) && ctx.recentApps.has(r.name);
  }
}

export function matchesSearch(r: ProcessRow, q: string): boolean {
  if (!q) return true;
  const s = q.trim().toLowerCase();
  if (!s) return true;
  return r.name.toLowerCase().includes(s) || String(r.pid).startsWith(s) || r.user.toLowerCase() === s;
}

export function filterRows(rows: ProcessRow[], f: Filter, ctx: FilterContext, q: string): ProcessRow[] {
  return rows.filter((r) => matchesFilter(r, f, ctx) && matchesSearch(r, q));
}
