import { describe, expect, it } from "vitest";
import { filterRows, matchesFilter } from "./filters";
import { flattenTree } from "./tree";
import type { ProcessRow } from "./types";

function row(p: Partial<ProcessRow> & { pid: number }): ProcessRow {
  return {
    ppid: 1,
    uid: 501,
    user: "me",
    name: `p${p.pid}`,
    path: null,
    kind: "Apple",
    sandboxed: null,
    full: true,
    started: 0,
    cpuPct: 0,
    cpuTimeS: 0,
    threads: 1,
    idleWakeups: 0,
    memory: 0,
    realMemory: 0,
    peakMemory: 0,
    compressed: null,
    ports: null,
    energyImpact: 0,
    powerW: 0,
    preventingSleep: false,
    appNap: null,
    diskRead: 0,
    diskWritten: 0,
    diskReadRate: 0,
    diskWriteRate: 0,
    netRx: null,
    netTx: null,
    netRxPackets: null,
    netTxPackets: null,
    netRxRate: null,
    netTxRate: null,
    gpuPct: null,
    gpuTimeS: null,
    ...p,
  };
}

const ctx = { myUid: 501, windowed: new Set([10]), recentApps: new Set(["Safari"]) };

describe("filters", () => {
  const rows = [
    row({ pid: 1, ppid: 0, uid: 0, name: "launchd", full: false, cpuPct: null }),
    row({ pid: 10, name: "Safari", path: "/Applications/Safari.app/Contents/MacOS/Safari", cpuPct: 3 }),
    row({ pid: 11, name: "zsh" }),
    row({ pid: 12, uid: 502, name: "other" }),
  ];
  it("splits by owner", () => {
    expect(filterRows(rows, "mine", ctx, "").map((r) => r.pid)).toEqual([10, 11]);
    expect(filterRows(rows, "system", ctx, "").map((r) => r.pid)).toEqual([1]);
    expect(filterRows(rows, "other", ctx, "").map((r) => r.pid)).toEqual([1, 12]);
  });
  it("active, windowed and recent apps", () => {
    expect(filterRows(rows, "active", ctx, "").map((r) => r.pid)).toEqual([10]);
    expect(matchesFilter(rows[0], "inactive", ctx)).toBe(false); // hidden usage isn't "inactive"
    expect(filterRows(rows, "windowed", ctx, "").map((r) => r.pid)).toEqual([10]);
    expect(filterRows(rows, "recent", ctx, "").map((r) => r.pid)).toEqual([10]);
  });
  it("searches name and pid", () => {
    expect(filterRows(rows, "all", ctx, "saf").map((r) => r.pid)).toEqual([10]);
    expect(filterRows(rows, "all", ctx, "12").map((r) => r.pid)).toEqual([12]);
  });
});

describe("tree", () => {
  const rows = [
    row({ pid: 1, ppid: 0, name: "launchd" }),
    row({ pid: 50, ppid: 1, name: "Terminal" }),
    row({ pid: 51, ppid: 50, name: "zsh" }),
    row({ pid: 52, ppid: 51, name: "vim" }),
    row({ pid: 60, ppid: 1, name: "Finder" }),
  ];
  const byName = (a: ProcessRow, b: ProcessRow) => a.name.localeCompare(b.name);
  it("nests children under parents", () => {
    const t = flattenTree(rows, byName, new Set());
    expect(t.map((r) => `${r.depth}:${r.row.name}`)).toEqual(["0:launchd", "1:Finder", "1:Terminal", "2:zsh", "3:vim"]);
  });
  it("collapses", () => {
    const t = flattenTree(rows, byName, new Set([50]));
    expect(t.map((r) => r.row.name)).toEqual(["launchd", "Finder", "Terminal"]);
    expect(t[2].hasChildren && !t[2].expanded).toBe(true);
  });
  it("search keeps ancestors", () => {
    const t = flattenTree(rows, byName, new Set([50]), new Set([52]));
    expect(t.map((r) => r.row.name)).toEqual(["launchd", "Terminal", "zsh", "vim"]);
  });
  it("survives a parent loop", () => {
    const loop = [row({ pid: 5, ppid: 6 }), row({ pid: 6, ppid: 5 })];
    expect(flattenTree(loop, byName, new Set()).length).toBeLessThanOrEqual(2);
  });
});

import { canRelaunch } from "./filters";

describe("canRelaunch", () => {
  it("accepts top-level apps and rejects nested helpers and tools", () => {
    expect(canRelaunch("/Applications/Mail.app/Contents/MacOS/Mail")).toBe(true);
    expect(
      canRelaunch("/Applications/Google Chrome.app/Contents/Frameworks/X.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"),
    ).toBe(false);
    expect(canRelaunch("/usr/bin/top")).toBe(false);
    expect(canRelaunch(null)).toBe(false);
  });
});
