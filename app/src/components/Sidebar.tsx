import * as f from "../lib/format";
import { cpuBusy, diskFreeShare } from "../lib/overview";
import type { Live, Tab } from "../lib/types";
import { Symbol, Weight } from "./Symbol";

interface Item {
  id: Tab;
  label: string;
  symbol: string;
  color: string;
  value?: (l: Live) => { text: string; alert?: boolean } | null;
}

const NOW: Item[] = [
  { id: "cpu", label: "CPU", symbol: "cpu", color: "var(--blue)", value: (l) => ({ text: `${cpuBusy(l).toFixed(0)}%` }) },
  {
    id: "memory",
    label: "Memory",
    symbol: "memorychip",
    color: "var(--orange)",
    value: (l) => ({ text: f.short(l.system.memUsed), alert: l.system.pressureLevel >= 4 }),
  },
  {
    id: "energy",
    label: "Energy",
    symbol: "bolt.fill",
    color: "var(--green)",
    value: (l) => (l.system.battery ? { text: `${l.system.battery.percent.toFixed(0)}%`, alert: l.system.battery.onBattery && l.system.battery.percent < 10 } : null),
  },
  {
    id: "disk",
    label: "Disk",
    symbol: "internaldrive",
    color: "var(--red)",
    value: (l) => ({ text: f.short(l.system.diskFree), alert: diskFreeShare(l) < 0.1 }),
  },
  { id: "network", label: "Network", symbol: "network", color: "var(--teal)", value: (l) => ({ text: `${f.short(l.system.netRxRate)}/s` }) },
  {
    id: "gpu",
    label: "GPU & Sensors",
    symbol: "thermometer.medium",
    color: "var(--purple)",
    value: (l) => (l.sensors.cpuTempC == null ? null : { text: f.celsius(l.sensors.cpuTempC), alert: l.sensors.cpuTempC >= 95 }),
  },
];

const LATER: Item[] = [
  { id: "history", label: "History", symbol: "clock.arrow.circlepath", color: "var(--pink)" },
  { id: "alerts", label: "Alerts", symbol: "bell.fill", color: "var(--yellow)" },
];

/** The source list: Overview, each live view with its number, then history and alerts. */
export function Sidebar({ tab, onTab, live, activeAlerts, unread }: { tab: Tab; onTab: (t: Tab) => void; live: Live | null; activeAlerts: number; unread: number }) {
  const row = (it: Item) => {
    const v = live && it.value ? it.value(live) : null;
    const badge = it.id === "alerts" && activeAlerts > 0 ? activeAlerts : null;
    return (
      <li key={it.id}>
        <button type="button" className={`side-item ${tab === it.id ? "on" : ""}`} aria-current={tab === it.id ? "page" : undefined} onClick={() => onTab(it.id)}>
          <span className="side-icon" style={{ background: it.color }}>
            <Symbol name={it.symbol} size={11} weight={Weight.semibold} />
          </span>
          <span className="side-label">{it.label}</span>
          {v ? <span className={`side-value num ${v.alert ? "warn" : ""}`}>{v.text}</span> : null}
          {badge ? <span className={`side-badge num ${unread ? "new" : ""}`}>{badge}</span> : null}
        </button>
      </li>
    );
  };
  return (
    <nav className="sidebar" aria-label="Views">
      <div className="sidebar-top" data-tauri-drag-region />
      <ul className="side-list">{row({ id: "overview", label: "Overview", symbol: "square.grid.2x2.fill", color: "var(--accent)" })}</ul>
      <h2 className="side-head">Right Now</h2>
      <ul className="side-list">{NOW.map(row)}</ul>
      <h2 className="side-head">Over Time</h2>
      <ul className="side-list">{LATER.map(row)}</ul>
    </nav>
  );
}
