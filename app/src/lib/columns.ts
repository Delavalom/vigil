import * as f from "./format";
import type { Live, ProcessRow, Tab } from "./types";

export interface Column {
  id: string;
  title: string;
  /** Pixel width; the name column flexes. */
  width: number;
  align: "left" | "right";
  /** Sort key. Missing values always sort last. */
  value: (r: ProcessRow, live: Live) => number | string | null;
  text: (r: ProcessRow, live: Live) => string;
  /** Default sort direction when the header is first clicked. */
  desc: boolean;
  help?: string;
}

const num = (
  id: string,
  title: string,
  width: number,
  value: (r: ProcessRow, l: Live) => number | null,
  text: (v: number | null) => string,
  help?: string,
): Column => ({ id, title, width, align: "right", value, text: (r, l) => text(value(r, l)), desc: true, help });

const NAME: Column = {
  id: "name",
  title: "Process Name",
  width: 0,
  align: "left",
  value: (r) => r.name.toLowerCase(),
  text: (r) => r.name,
  desc: false,
};
const PID = num("pid", "PID", 64, (r) => r.pid, (v) => String(v ?? ""));
PID.desc = false;
const USER: Column = { id: "user", title: "User", width: 92, align: "left", value: (r) => r.user, text: (r) => r.user, desc: false };
const KIND: Column = { id: "kind", title: "Kind", width: 64, align: "left", value: (r) => r.kind, text: (r) => r.kind, desc: false };
const THREADS = num("threads", "Threads", 70, (r) => r.threads, f.count);
const GPU = num("gpu", "% GPU", 72, (r) => r.gpuPct, (v) => f.percent(v));
const GPU_TIME = num("gpuTime", "GPU Time", 96, (r) => r.gpuTimeS, f.cpuTime);
const CPU = num("cpu", "% CPU", 74, (r) => r.cpuPct, (v) => f.percent(v));

export const COLUMNS: Record<Exclude<Tab, "history">, Column[]> = {
  cpu: [
    NAME,
    CPU,
    num("cpuTime", "CPU Time", 92, (r) => r.cpuTimeS, f.cpuTime),
    THREADS,
    num("wakeups", "Idle Wake Ups", 98, (r) => r.idleWakeups, f.count, "Times the process woke the processor from idle during the last update."),
    KIND,
    GPU,
    GPU_TIME,
    PID,
    USER,
  ],
  memory: [
    NAME,
    num("memory", "Memory", 96, (r) => r.memory, f.bytes, "Memory the process uses, including compressed and swapped memory."),
    num("real", "Real Mem", 96, (r) => r.realMemory, f.bytes, "Memory currently in RAM."),
    num("compressed", "Compressed Mem", 116, (r) => r.compressed, f.bytes, "Part of the process's memory that macOS compressed to save room."),
    num("peak", "Peak Mem", 96, (r) => r.peakMemory, f.bytes),
    THREADS,
    num("ports", "Ports", 64, (r) => r.ports, f.count, "Mach ports the process holds. A count that keeps growing can mean a leak."),
    KIND,
    PID,
    USER,
  ],
  energy: [
    NAME,
    num("energy", "Energy Impact", 104, (r) => r.energyImpact, (v) => f.percent(v), "How much energy the process uses right now. 100 is one busy processor core."),
    num("power12", "12 hr Power", 96, (r, l) => l.power12h[r.name] ?? null, (v) => f.percent(v, 2), "Average energy impact over the last 12 hours."),
    num("watts", "Power", 76, (r) => r.powerW, (v) => (v == null ? "–" : f.watts(v)), "Measured by the processor's energy counters."),
    {
      id: "sleep",
      title: "Preventing Sleep",
      width: 118,
      align: "left",
      value: (r) => (r.preventingSleep ? 1 : 0),
      text: (r) => (r.preventingSleep ? "Yes" : "No"),
      desc: true,
    },
    {
      id: "appNap",
      title: "App Nap",
      width: 72,
      align: "left",
      value: (r) => (r.appNap == null ? null : r.appNap ? 1 : 0),
      text: (r) => (r.appNap == null ? "–" : r.appNap ? "Yes" : "No"),
      desc: true,
      help: "macOS has slowed this app down because you can't see it, to save energy.",
    },
    KIND,
    PID,
    USER,
  ],
  disk: [
    NAME,
    num("written", "Bytes Written", 104, (r) => r.diskWritten, f.bytes),
    num("read", "Bytes Read", 104, (r) => r.diskRead, f.bytes),
    num("writeRate", "Write/s", 90, (r) => r.diskWriteRate, f.rate),
    num("readRate", "Read/s", 90, (r) => r.diskReadRate, f.rate),
    KIND,
    PID,
    USER,
  ],
  network: [
    NAME,
    num("sent", "Sent Bytes", 96, (r) => r.netTx, f.bytes),
    num("rcvd", "Rcvd Bytes", 96, (r) => r.netRx, f.bytes),
    num("sentPk", "Sent Packets", 96, (r) => r.netTxPackets, f.count),
    num("rcvdPk", "Rcvd Packets", 98, (r) => r.netRxPackets, f.count),
    num("rxRate", "Rcvd/s", 88, (r) => r.netRxRate, f.rate),
    PID,
    USER,
  ],
  gpu: [NAME, GPU, GPU_TIME, CPU, num("watts", "Power", 76, (r) => r.powerW, (v) => (v == null ? "–" : f.watts(v))), KIND, PID, USER],
};

export const DEFAULT_SORT: Record<Exclude<Tab, "history">, string> = {
  cpu: "cpu",
  memory: "memory",
  energy: "energy",
  disk: "written",
  network: "sent",
  gpu: "gpu",
};

export function comparator(col: Column, desc: boolean, live: Live) {
  return (a: ProcessRow, b: ProcessRow): number => {
    const va = col.value(a, live);
    const vb = col.value(b, live);
    if (va == null && vb == null) return a.pid - b.pid;
    if (va == null) return 1;
    if (vb == null) return -1;
    let c = typeof va === "string" ? va.localeCompare(vb as string) : (va as number) - (vb as number);
    if (desc) c = -c;
    return c !== 0 ? c : a.pid - b.pid;
  };
}
