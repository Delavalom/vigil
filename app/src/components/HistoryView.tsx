import { useMemo, useState } from "react";
import { api } from "../lib/api";
import { canRelaunch } from "../lib/filters";
import * as f from "../lib/format";
import { useAsync, useLive } from "../lib/hooks";
import type { Insight, ProcAggregate } from "../lib/types";
import { AppIcon } from "./AppIcon";
import { Segmented } from "./Segmented";
import { Symbol, Weight } from "./Symbol";
import { TimeChart } from "./TimeChart";

type Range = "1h" | "24h" | "7d";
const RANGES: { id: Range; label: string; secs: number }[] = [
  { id: "1h", label: "Last Hour", secs: 3600 },
  { id: "24h", label: "24 Hours", secs: 86400 },
  { id: "7d", label: "7 Days", secs: 7 * 86400 },
];

const SEVERITY: Record<Insight["severity"], { symbol: string; color: string }> = {
  critical: { symbol: "exclamationmark.octagon.fill", color: "var(--red)" },
  warning: { symbol: "exclamationmark.triangle.fill", color: "var(--orange)" },
  info: { symbol: "info.circle.fill", color: "var(--blue)" },
};

const KIND_SYMBOL: Record<string, string> = {
  energy: "bolt.fill",
  hot: "thermometer.high",
  busy: "cpu",
  memory: "memorychip",
  leak: "drop.fill",
  fans: "fan.fill",
  battery: "battery.25percent",
  swap: "internaldrive",
  quiet: "checkmark.circle.fill",
};

/** "What did my Mac do?" — charts, plain answers and the apps behind them. */
export function HistoryView() {
  const live = useLive();
  const [range, setRange] = useState<Range>("24h");
  const [cursor, setCursor] = useState<number | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  // Snap "now" to the minute so the queries don't refire on every live tick.
  const nowMin = Math.floor((live?.at ?? Date.now() / 1000) / 60) * 60 + 60;
  const secs = RANGES.find((r) => r.id === range)!.secs;
  const from = nowMin - secs;
  const to = nowMin;

  const series = useAsync(() => api.historySeries(from, to, 360), [from, to]);
  const insights = useAsync(() => api.historyInsights(from, to), [from, to]);
  const top = useAsync(() => api.historyTop(from, to, "energy", 8), [from, to]);
  const oldest = useAsync(() => api.historyOldest(), [range]);
  const moment = useAsync(() => (picked != null ? api.historyMoment(picked) : Promise.resolve([])), [picked]);

  const pts = series.value ?? [];
  const col = <K extends keyof (typeof pts)[number]>(k: K, scale = 1) =>
    pts.map((p) => ({ at: p.at, v: p[k] == null ? null : (p[k] as unknown as number) * scale }));
  const marks = useMemo(
    () =>
      (insights.value ?? [])
        .filter((i) => i.kind !== "energy" && i.kind !== "quiet" && i.to > i.from)
        .map((i) => ({ from: i.from, to: i.to, color: SEVERITY[i.severity].color })),
    [insights.value],
  );
  const totalScore = (top.value ?? []).reduce((a, b) => a + b.energyScore, 0) || 1;
  const chartProps = { from, to, cursor, onCursor: setCursor, onPick: setPicked, marks };
  const noData = pts.length === 0;
  const since = oldest.value ? f.clock(oldest.value) : null;

  return (
    <div className="history">
      <div className="history-bar">
        <Segmented label="Time range" size="small" items={RANGES} value={range} onChange={(r) => { setRange(r); setPicked(null); }} />
        <span className="secondary small">
          {since ? `Vigil has been recording since ${since}.` : "Vigil records while it’s open or in the menu bar."}
        </span>
      </div>

      <div className="history-body">
        <div className="history-main">
          <section aria-label="What happened" className="insights">
            {(insights.value ?? []).map((ins, i) => (
              <InsightCard key={i} ins={ins} onShow={() => setPicked((ins.from + ins.to) / 2)} />
            ))}
            {insights.value && insights.value.length === 0 ? (
              <p className="empty-note">No history yet. Leave Vigil running and check back in a few minutes.</p>
            ) : null}
          </section>

          {noData ? null : (
            <section className="charts" aria-label="Charts">
              <TimeChart title="CPU" unit={(v) => `${v.toFixed(0)}%`} max={100} series={[{ label: "Busy", color: "var(--blue)", points: col("cpu") }]} {...chartProps} />
              <TimeChart
                title="Memory"
                unit={(v) => `${v.toFixed(0)}%`}
                max={100}
                series={[{ label: "Pressure", color: "var(--green)", points: col("pressurePct") }]}
                {...chartProps}
              />
              <TimeChart
                title="Energy"
                unit={(v) => f.watts(v)}
                series={[
                  { label: "CPU", color: "var(--blue)", points: col("cpuPowerW") },
                  { label: "GPU", color: "var(--purple)", points: col("gpuPowerW") },
                ]}
                {...chartProps}
              />
              <TimeChart
                title="Temperature"
                unit={(v) => `${v.toFixed(0)}°`}
                series={[
                  { label: "CPU", color: "var(--orange)", points: col("cpuTempC") },
                  { label: "GPU", color: "var(--purple)", points: col("gpuTempC") },
                ]}
                {...chartProps}
              />
              {pts.some((p) => p.fanPct != null) ? (
                <TimeChart title="Fans" unit={(v) => `${v.toFixed(0)}%`} max={100} series={[{ label: "Speed", color: "var(--teal)", points: col("fanPct") }]} {...chartProps} />
              ) : null}
              <TimeChart
                title="Network"
                unit={(v) => f.rate(v)}
                series={[
                  { label: "In", color: "var(--blue)", points: col("netRxRate") },
                  { label: "Out", color: "var(--red)", points: col("netTxRate") },
                ]}
                {...chartProps}
              />
              {pts.some((p) => p.batteryPct != null) ? (
                <TimeChart title="Battery" unit={(v) => `${v.toFixed(0)}%`} max={100} series={[{ label: "Charge", color: "var(--green)", points: col("batteryPct") }]} {...chartProps} />
              ) : null}
            </section>
          )}
        </div>

        <aside className="history-side" aria-label="Details">
          {picked != null ? (
            <section className="moment">
              <header className="side-head">
                <h3>At {f.clock(picked)}</h3>
                <button type="button" className="push small" onClick={() => setPicked(null)}>
                  Clear
                </button>
              </header>
              {(moment.value ?? []).length === 0 ? <p className="secondary small">Nothing recorded near this time.</p> : null}
              <ol className="ranked">
                {(moment.value ?? []).map((p) => (
                  <li key={`${p.pid}-${p.name}`}>
                    <AppIcon path={p.path} />
                    <span className="ranked-name">{p.name}</span>
                    <span className="ranked-val num secondary">{p.cpu.toFixed(0)}% · {f.bytes(p.memory)}</span>
                  </li>
                ))}
              </ol>
            </section>
          ) : (
            <p className="hint secondary small">Click a chart to see which apps were busy at that moment.</p>
          )}
          <section>
            <h3 className="side-title">Used the most energy</h3>
            <ol className="ranked">
              {(top.value ?? []).map((a: ProcAggregate) => {
                const share = (100 * a.energyScore) / totalScore;
                return (
                  <li key={a.name}>
                    <AppIcon path={a.path} />
                    <span className="ranked-name">{a.name}</span>
                    <span className="bar" aria-hidden>
                      <span style={{ transform: `scaleX(${share / 100})` }} />
                    </span>
                    <span className="ranked-val num secondary">{share.toFixed(0)}%</span>
                  </li>
                );
              })}
            </ol>
          </section>
        </aside>
      </div>
    </div>
  );
}

function InsightCard({ ins, onShow }: { ins: Insight; onShow: () => void }) {
  const sev = SEVERITY[ins.severity];
  const live = useLive();
  const running = ins.name ? live?.rows.find((r) => r.name === ins.name && r.uid === live.myUid) : undefined;
  const canRestart = canRelaunch(running?.path);
  return (
    <article className={`insight ${ins.severity}`}>
      <span className="insight-icon" style={{ color: ins.kind === "quiet" ? "var(--green)" : sev.color }}>
        <Symbol name={KIND_SYMBOL[ins.kind] ?? sev.symbol} size={17} weight={Weight.medium} />
      </span>
      <div className="insight-text">
        <h4>{ins.title}</h4>
        <p>{ins.detail}</p>
      </div>
      <div className="insight-actions">
        {ins.to > ins.from && ins.kind !== "energy" && ins.kind !== "quiet" ? (
          <button type="button" className="push small" onClick={onShow}>
            Show
          </button>
        ) : null}
        {running && (ins.kind === "leak" || ins.kind === "busy" || ins.kind === "hot") ? (
          <button
            type="button"
            className="push small"
            onClick={() => (canRestart ? api.fixProcess(running.pid, "restart", running.path, null) : api.quitProcess(running.pid, running.name))}
          >
            {canRestart ? "Restart" : "Quit…"}
          </button>
        ) : null}
      </div>
    </article>
  );
}
