import { describe, expect, it } from "vitest";
import { short } from "./format";
import { groupByApp, minutes, outerBundle, summarize, top } from "./overview";
import type { Live, ProcessRow } from "./types";

const row = (p: Partial<ProcessRow> & { pid: number; name: string }) =>
  ({ path: null, cpuPct: 0, memory: 0, energyImpact: 0, ...p }) as ProcessRow;

const CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const HELPER =
  "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/1/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)";

function live(over: Partial<Live["system"]> = {}, rows: ProcessRow[] = [], cpuTempC: number | null = 50): Live {
  return {
    rows,
    system: { cpuIdle: 80, pressureLevel: 1, diskFree: 200e9, diskTotal: 500e9, battery: null, ...over },
    sensors: { cpuTempC },
  } as unknown as Live;
}

describe("groupByApp", () => {
  it("counts helpers toward their app", () => {
    const groups = groupByApp([
      row({ pid: 1, name: "Google Chrome", path: CHROME, cpuPct: 10, memory: 100 }),
      row({ pid: 2, name: "Google Chrome Helper (Renderer)", path: HELPER, cpuPct: 30, memory: 300 }),
      row({ pid: 3, name: "node", cpuPct: 5 }),
      row({ pid: 4, name: "node", cpuPct: 7 }),
    ]);
    const chrome = groups.find((g) => g.name === "Google Chrome")!;
    expect(chrome.pids).toEqual([1, 2]);
    expect(chrome.cpu).toBe(40);
    expect(chrome.memory).toBe(400);
    expect(chrome.query).toBe("Google Chrome");
    expect(groups.find((g) => g.name === "node")!.cpu).toBe(12);
    expect(top(groups, "cpu", 1)[0].name).toBe("Google Chrome");
  });

  it("finds the outermost bundle", () => {
    expect(outerBundle(HELPER)).toBe("/Applications/Google Chrome.app");
    expect(outerBundle("/usr/libexec/trustd")).toBeNull();
  });

  it("searches by a member's name when the app name differs", () => {
    const [code] = groupByApp([row({ pid: 1, name: "Code Helper", path: "/Applications/Visual Studio Code.app/Contents/Frameworks/x/Code Helper" })]);
    expect(code.name).toBe("Visual Studio Code");
    expect(code.query).toBe("Code Helper");
  });

  it("skips groups that use nothing", () => {
    expect(top(groupByApp([row({ pid: 1, name: "idle" })]), "cpu")).toEqual([]);
  });
});

describe("summarize", () => {
  it("says fine when nothing stands out", () => {
    const s = summarize(live());
    expect(s.level).toBe("ok");
    expect(s.headline).toBe("Your Mac is fine");
    expect(s.busiest).toBeNull();
  });

  it("names the busy app", () => {
    const s = summarize(live({ cpuIdle: 40 }, [row({ pid: 9, name: "mediaanalysisd", cpuPct: 91 })]));
    expect(s.level).toBe("busy");
    expect(s.busiest?.name).toBe("mediaanalysisd");
  });

  it("raises disk, memory and heat problems", () => {
    expect(summarize(live({ diskFree: 21e9, diskTotal: 494e9 })).issues).toEqual([{ level: "critical", text: "The disk is almost full." }]);
    const s = summarize(live({ pressureLevel: 2, diskFree: 40e9 }, [], 88));
    expect(s.level).toBe("warning");
    expect(s.headline).toBe("Your Mac is OK, with 3 things to watch");
  });
});

describe("formats", () => {
  it("short sizes", () => {
    expect(short(13.6 * 1024 ** 3)).toBe("13.6 GB");
    expect(short(478 * 1024 ** 2)).toBe("478 MB");
    expect(short(212 * 1024 ** 3)).toBe("212 GB");
    expect(short(96 * 1024)).toBe("96 KB");
  });

  it("minutes", () => {
    expect(minutes(44)).toBe("44 min");
    expect(minutes(185)).toBe("3 hr 5 min");
    expect(minutes(120)).toBe("2 hr");
  });
});
