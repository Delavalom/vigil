import { useMemo, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import * as f from "../lib/format";
import { useAsync, useTicks } from "../lib/hooks";
import { cpuBusy, diskFreeShare, doing, groupByApp, powerLine, summarize, top, type AppGroup } from "../lib/overview";
import type { ListTab, Live, Tab, Tick } from "../lib/types";
import { AlertCard, type AlertsState } from "./Alerts";
import { AppIcon } from "./AppIcon";
import { TimeChart } from "./TimeChart";
import { Sparkline } from "./Sparkline";

interface Props {
  live: Live;
  alerts: AlertsState;
  onTab: (t: Tab) => void;
  /** Opens a list with a search for one app. */
  onFind: (t: ListTab, query: string) => void;
}

const pick = (ticks: Tick[], fn: (t: Tick) => number | null) => ticks.map(fn);
const SPARK_TICKS = 90;

/** The home page: is my Mac OK, what's using it, and how the day went. */
export function Overview({ live, alerts, onTab, onFind }: Props) {
  const ticks = useTicks().slice(-SPARK_TICKS);
  const s = live.system;
  const sn = live.sensors;
  const groups = useMemo(() => groupByApp(live.rows), [live.rows]);
  const sum = summarize(live, groups);
  const free = diskFreeShare(live);
  const busy = cpuBusy(live);
  const pressureColor = s.pressureLevel >= 4 ? "var(--red)" : s.pressureLevel >= 2 ? "var(--orange)" : "var(--green)";

  const apps = (key: "cpu" | "memory" | "energy", tab: ListTab, fmt: (g: AppGroup) => string) => (
    <ol className="top-apps">
      {top(groups, key).map((g) => (
        <li key={g.name}>
          <button
            type="button"
            title={g.pids.length > 1 ? `${g.name} and its ${g.pids.length - 1} helper processes` : g.name}
            onClick={(e) => {
              e.stopPropagation();
              onFind(tab, g.query);
            }}
          >
            <AppIcon path={g.path} />
            <span className="top-name">{g.name}</span>
            {g.pids.length > 1 ? <span className="top-count num">{g.pids.length}</span> : null}
            <span className="top-val num">{fmt(g)}</span>
          </button>
        </li>
      ))}
    </ol>
  );

  const fans = sn.fans;
  const fanText =
    fans.length === 0 ? "no fans" : fans.every((x) => x.rpm < 1) ? "fans off" : `fans ${f.count(Math.max(...fans.map((x) => x.rpm)))} rpm`;

  return (
    <div className="overview">
      <header className="ov-head">
        <h2>{sum.headline}</h2>
        <p className="ov-answer">
          {sum.busiest ? (
            <>
              <b>{sum.busiest.name}</b>
              {doing(sum.busiest.name) ? ` (${doing(sum.busiest.name)})` : ""} is using the most processor.{" "}
            </>
          ) : sum.issues.length === 0 ? (
            "Nothing is using much of the processor. "
          ) : null}
          {sum.issues.map((i) => i.text).join(" ")}
        </p>
      </header>

      {alerts.active.slice(0, 2).map((a) => (
        <AlertCard key={a.id} a={a} onChange={alerts.reload} banner />
      ))}
      {alerts.active.length > 2 ? (
        <button type="button" className="link more-alerts" onClick={() => onTab("alerts")}>
          Show all {alerts.active.length} alerts
        </button>
      ) : null}

      <div className="cards">
        <Card title="CPU" onOpen={() => onTab("cpu")}>
          <Big value={`${busy.toFixed(0)}%`} unit={` · ${s.cores.length} cores`} />
          <Sparkline label="CPU load, last few minutes" color="var(--blue)" max={100} values={pick(ticks, (t) => t.cpuUser + t.cpuSystem)} />
          {apps("cpu", "cpu", (g) => `${g.cpu.toFixed(0)}%`)}
        </Card>

        <Card title="Memory" onOpen={() => onTab("memory")}>
          <Big value={f.short(s.memUsed)} unit={` of ${f.short(s.memTotal)}`} />
          <Meter
            label="Memory use"
            parts={[
              { v: s.memApp, color: "var(--orange)", label: "App memory" },
              { v: s.memWired, color: "var(--yellow)", label: "Wired" },
              { v: s.memCompressed, color: "var(--purple)", label: "Compressed" },
            ]}
            total={s.memTotal}
          />
          <p className="card-note">
            Pressure <b style={{ color: pressureColor }}>{s.pressurePct.toFixed(0)}%</b>
            {s.swapUsed > 0 ? ` · Swap ${f.short(s.swapUsed)}` : " · No swap"}
          </p>
          {apps("memory", "memory", (g) => f.short(g.memory))}
        </Card>

        <Card title="Energy" onOpen={() => onTab("energy")}>
          {s.battery ? (
            <Big value={`${s.battery.percent.toFixed(0)}%`} unit={` · ${powerLine(live)}`} />
          ) : (
            <Big value={sn.systemPowerW != null ? f.watts(sn.systemPowerW) : s.energyImpactTotal.toFixed(0)} unit={sn.systemPowerW != null ? " whole Mac" : " energy impact"} />
          )}
          <Sparkline label="Energy impact, last few minutes" color="var(--green)" values={pick(ticks, (t) => t.energy)} />
          {apps("energy", "energy", (g) => g.energy.toFixed(1))}
        </Card>

        <Card title="Disk" onOpen={() => onTab("disk")}>
          <Big value={f.short(s.diskFree)} unit={` free of ${f.short(s.diskTotal)}`} tone={free < 0.05 ? "red" : free < 0.1 ? "orange" : undefined} />
          <Meter label="Disk used" parts={[{ v: s.diskTotal - s.diskFree, color: free < 0.1 ? "var(--red)" : "var(--blue)", label: "Used" }]} total={s.diskTotal} />
          <p className="card-note">
            Reading {f.short(s.diskReadRate)}/s · Writing {f.short(s.diskWriteRate)}/s
          </p>
          <Sparkline label="Disk reads and writes, last few minutes" color="var(--red)" values={pick(ticks, (t) => t.diskRead + t.diskWrite)} />
        </Card>

        <Card title="Network" onOpen={() => onTab("network")}>
          <Big value={`${f.short(s.netRxRate)}/s`} unit={` in · ${f.short(s.netTxRate)}/s out`} />
          <Sparkline label="Network data, last few minutes" color="var(--teal)" values={pick(ticks, (t) => t.netRx + t.netTx)} />
          <p className="card-note">
            {f.short(s.netRxBytes)} received and {f.short(s.netTxBytes)} sent since the Mac started
          </p>
        </Card>

        <Card title="Heat and GPU" onOpen={() => onTab("gpu")}>
          <Big value={f.celsius(sn.cpuTempC)} unit={` · ${fanText}`} tone={(sn.cpuTempC ?? 0) >= 95 ? "red" : (sn.cpuTempC ?? 0) >= 85 ? "orange" : undefined} />
          <Sparkline label="Processor temperature, last few minutes" color="var(--orange)" max={110} values={pick(ticks, (t) => t.cpuTemp)} />
          <p className="card-note">
            GPU {sn.gpuActivePct == null ? "–" : `${sn.gpuActivePct.toFixed(0)}%`}
            {sn.gpuTempC != null ? ` · ${f.celsius(sn.gpuTempC)}` : ""}
            {sn.systemPowerW != null && s.battery ? ` · Mac using ${f.watts(sn.systemPowerW)}` : ""}
          </p>
        </Card>
      </div>

      <DayStrip at={live.at} onOpen={() => onTab("history")} />
    </div>
  );
}

function Card({ title, onOpen, children }: { title: string; onOpen: () => void; children: ReactNode }) {
  return (
    <section className="card" aria-label={title} onClick={onOpen}>
      <button type="button" className="card-title" onClick={(e) => (e.stopPropagation(), onOpen())}>
        {title}
        <span className="chev" aria-hidden>
          ›
        </span>
      </button>
      {children}
    </section>
  );
}

function Big({ value, unit, tone }: { value: string; unit?: string; tone?: "red" | "orange" }) {
  return (
    <p className="big num">
      <span style={tone ? { color: `var(--${tone})` } : undefined}>{value}</span>
      {unit ? <small>{unit}</small> : null}
    </p>
  );
}

function Meter({ parts, total, label }: { parts: { v: number; color: string; label: string }[]; total: number; label: string }) {
  return (
    <div className="meter" role="img" aria-label={`${label}: ${parts.map((p) => `${p.label} ${f.short(p.v)}`).join(", ")} of ${f.short(total)}`}>
      {parts.map((p) => (
        <i key={p.label} style={{ width: `${Math.min(100, (100 * p.v) / (total || 1))}%`, background: p.color }} />
      ))}
    </div>
  );
}

/** The last 24 hours of CPU and memory, with what stood out; opens History. */
function DayStrip({ at, onOpen }: { at: number; onOpen: () => void }) {
  // Refresh every 5 minutes, not every tick.
  const to = Math.floor(at / 300) * 300 + 300;
  const from = to - 86400;
  const series = useAsync(() => api.historySeries(from, to, 288), [from]);
  const insights = useAsync(() => api.historyInsights(from, to), [from]);
  const oldest = useAsync(() => api.historyOldest(), [from]);
  const [cursor, setCursor] = useState<number | null>(null);
  const pts = series.value ?? [];
  const notable = (insights.value ?? []).filter((i) => i.kind !== "quiet");
  const marks = notable
    // Only problems get shaded; a day-long "busy" note would cover the whole strip.
    .filter((i) => i.severity !== "info" && i.to > i.from)
    .map((i) => ({ from: i.from, to: i.to, color: i.severity === "critical" ? "var(--red)" : "var(--orange)" }));
  const since = oldest.value != null && oldest.value > from ? oldest.value : null;

  return (
    <section className="card wide day" aria-label="Last 24 hours">
      <header className="day-head">
        <button type="button" className="card-title" onClick={onOpen}>
          Last 24 Hours
          <span className="chev" aria-hidden>
            ›
          </span>
        </button>
        <span className="secondary small">{since ? `Recording since ${f.clock(since)}` : null}</span>
      </header>
      {pts.length === 0 ? (
        <p className="card-note">Vigil records while it’s open or in the menu bar. Check back in a few minutes.</p>
      ) : (
        <TimeChart
          title=""
          unit={(v) => `${v.toFixed(0)}%`}
          max={100}
          from={from}
          to={to}
          cursor={cursor}
          onCursor={setCursor}
          onPick={onOpen}
          marks={marks}
          series={[
            { label: "CPU", color: "var(--blue)", points: pts.map((p) => ({ at: p.at, v: p.cpu })) },
            { label: "Memory pressure", color: "var(--green)", points: pts.map((p) => ({ at: p.at, v: p.pressurePct })) },
          ]}
        />
      )}
      {notable.length ? (
        <ul className="day-notes">
          {notable.slice(0, 3).map((i, n) => (
            <li key={n} className={i.severity}>
              {i.title}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
