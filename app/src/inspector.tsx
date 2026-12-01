import { StrictMode, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { AppIcon } from "./components/AppIcon";
import { Segmented } from "./components/Segmented";
import { TimeChart } from "./components/TimeChart";
import { api } from "./lib/api";
import * as f from "./lib/format";
import { useAsync, useLive, useTauriEvent } from "./lib/hooks";
import type { ProcessDetail } from "./lib/types";
import "./styles/base.css";
import "./styles/app.css";

type Pane = "memory" | "statistics" | "files" | "sample";
const PANES: { id: Pane; label: string }[] = [
  { id: "memory", label: "Memory" },
  { id: "statistics", label: "Statistics" },
  { id: "files", label: "Open Files" },
  { id: "sample", label: "Sample" },
];
const QOS = ["Default", "Maintenance", "Background", "Utility", "Legacy", "User Initiated", "User Interactive"];
const pid = Number(new URLSearchParams(location.search).get("pid"));

function Row({ label, value }: { label: string; value: string | null | undefined }) {
  return (
    <div className="kv">
      <dt>{label}</dt>
      <dd className="num">{value ?? "–"}</dd>
    </div>
  );
}

/** Activity Monitor's "Inspect Process" window. */
function Inspector() {
  const live = useLive();
  const [pane, setPane] = useState<Pane>("memory");
  const [sample, setSample] = useState<{ busy: boolean; text: string | null; error: string | null }>({ busy: false, text: null, error: null });
  // Refresh on every live tick (rounded so StrictMode double-renders don't double-fetch).
  const tick = live ? Math.round(live.at) : 0;
  const d = useAsync(() => api.inspect(pid), [tick]);
  useTauriEvent<string>("inspector-tab", (t) => {
    if (t === "sample") {
      setPane("sample");
      runSample();
    }
  });

  const detail: ProcessDetail | undefined = d.value;
  const r = detail?.row ?? null;
  const u = detail?.usage ?? null;
  const gone = !!live && detail && !r;
  const name = r?.name ?? "Process";
  document.title = `${name} (${pid})`;

  const runSample = async () => {
    setSample({ busy: true, text: null, error: null });
    try {
      setSample({ busy: false, text: await api.sampleProcess(pid), error: null });
    } catch (e) {
      setSample({ busy: false, text: null, error: String(e) });
    }
  };

  const mem = useMemo(() => (detail?.memoryHistory ?? []).map((p) => ({ at: p.at, v: p.memory })), [detail?.memoryHistory]);
  const memFrom = mem[0]?.at ?? (live?.at ?? 0) - 3600;
  const memTo = live?.at ?? memFrom + 1;
  const [cursor, setCursor] = useState<number | null>(null);
  const qosTotal = u ? u.qos_ns.reduce((a, b) => a + b, 0) : 0;

  return (
    <div className="inspector">
      <header className="insp-head" data-tauri-drag-region>
        <AppIcon path={r?.path ?? null} size={40} />
        <div data-tauri-drag-region>
          <h1 data-tauri-drag-region>{name}</h1>
          <p className="secondary small" data-tauri-drag-region>
            {gone ? "This process has quit." : `${r?.user ?? ""} · PID ${pid}${detail?.parentName ? ` · opened by ${detail.parentName}` : ""}`}
          </p>
        </div>
      </header>

      <dl className="insp-summary">
        <Row label="% CPU" value={r ? f.percent(r.cpuPct) : null} />
        <Row label="Memory" value={r ? f.bytes(r.memory) : null} />
        <Row label="Energy Impact" value={r ? f.percent(r.energyImpact) : null} />
        <Row label="Threads" value={r ? f.count(r.threads) : null} />
        <Row label="CPU Time" value={r ? f.cpuTime(r.cpuTimeS) : null} />
        <Row label="Sandbox" value={r?.sandboxed == null ? "–" : r.sandboxed ? "Yes" : "No"} />
        <Row label="Kind" value={r?.kind} />
        <Row label="Preventing Sleep" value={r ? (r.preventingSleep ? "Yes" : "No") : null} />
        <Row label="App Nap" value={r?.appNap == null ? "–" : r.appNap ? "Yes" : "No"} />
      </dl>

      <div className="insp-tabs">
        <Segmented label="Details" size="small" items={PANES} value={pane} onChange={setPane} />
      </div>

      <section className="insp-pane" aria-label={PANES.find((p) => p.id === pane)!.label}>
        {pane === "memory" ? (
          <>
            <dl className="kv-grid">
              <Row label="Memory (footprint)" value={u ? f.bytes(u.footprint) : null} />
              <Row label="Real Memory" value={u ? f.bytes(u.resident) : null} />
              <Row label="Peak Memory" value={u ? f.bytes(u.peak_footprint) : null} />
              <Row label="Compressed" value={r?.compressed != null ? f.bytes(r.compressed) : "–"} />
              <Row label="Ports" value={r?.ports != null ? f.count(r.ports) : "–"} />
              <Row label="Virtual Memory" value={u?.virtual_size != null ? f.bytes(u.virtual_size) : null} />
              <Row label="Page Faults" value={u?.faults != null ? f.count(u.faults) : null} />
              <Row label="Pageins" value={u ? f.count(u.pageins) : null} />
            </dl>
            {mem.length > 1 ? (
              <TimeChart
                title="Memory over time"
                unit={(v) => f.bytes(v)}
                series={[{ label: "Memory", color: "var(--green)", points: mem }]}
                from={memFrom}
                to={memTo}
                cursor={cursor}
                onCursor={setCursor}
                onPick={() => {}}
              />
            ) : (
              <p className="secondary small">Vigil keeps a memory history for the busiest processes. This one hasn’t been recorded yet.</p>
            )}
          </>
        ) : null}

        {pane === "statistics" ? (
          !u ? (
            <p className="secondary small">macOS doesn’t let Vigil read this process’s statistics without the helper.</p>
          ) : (
            <>
              <dl className="kv-grid">
                <Row label="User Time" value={f.cpuTime(u.user_ns / 1e9)} />
                <Row label="System Time" value={f.cpuTime(u.system_ns / 1e9)} />
                <Row label="Context Switches" value={u.context_switches != null ? f.count(u.context_switches) : null} />
                <Row label="System Calls" value={u.syscalls != null ? f.count(u.syscalls) : null} />
                <Row label="Mach Messages In" value={u.messages_received != null ? f.count(u.messages_received) : null} />
                <Row label="Mach Messages Out" value={u.messages_sent != null ? f.count(u.messages_sent) : null} />
                <Row label="Idle Wake Ups" value={f.count(u.idle_wakeups)} />
                <Row label="Interrupt Wake Ups" value={f.count(u.interrupt_wakeups)} />
                <Row label="Instructions per Cycle" value={u.cycles ? (u.instructions / u.cycles).toFixed(2) : null} />
                <Row label="Energy Used" value={`${(u.energy_nj / 1e9).toFixed(1)} J`} />
                <Row label="Disk Read" value={f.bytes(u.disk_read)} />
                <Row label="Disk Written" value={f.bytes(u.disk_written)} />
              </dl>
              {qosTotal > 0 ? (
                <div className="qos">
                  <h3 className="box-title">TIME BY PRIORITY</h3>
                  {u.qos_ns.map((ns, i) =>
                    ns > 0 ? (
                      <div key={i} className="qos-row">
                        <span>{QOS[i]}</span>
                        <span className="bar" aria-hidden>
                          <span style={{ transform: `scaleX(${ns / qosTotal})` }} />
                        </span>
                        <span className="num secondary">{f.percent((100 * ns) / qosTotal, 0)}%</span>
                      </div>
                    ) : null,
                  )}
                </div>
              ) : null}
            </>
          )
        ) : null}

        {pane === "files" ? (
          detail?.openFiles == null ? (
            <p className="secondary small">macOS doesn’t let Vigil list this process’s files without the helper.</p>
          ) : detail.openFiles.length === 0 ? (
            <p className="secondary small">No open files.</p>
          ) : (
            <ul className="files mono">
              {detail.openFiles.map((p, i) => (
                <li key={i} title={p}>
                  {p}
                </li>
              ))}
            </ul>
          )
        ) : null}

        {pane === "sample" ? (
          <div className="sample">
            {sample.busy ? (
              <p className="secondary small">
                <span className="spinner small" aria-hidden /> Sampling for 3 seconds…
              </p>
            ) : sample.text ? (
              <pre className="mono">{sample.text}</pre>
            ) : sample.error ? (
              <p className="secondary small">{sample.error}</p>
            ) : (
              <p className="secondary small">A sample records what every thread is doing for 3 seconds. It helps a developer see why an app is stuck or busy.</p>
            )}
          </div>
        ) : null}
      </section>

      <footer className="insp-foot">
        {pane === "sample" && sample.text ? (
          <button type="button" className="push" onClick={() => navigator.clipboard.writeText(sample.text!)}>
            Copy
          </button>
        ) : null}
        <button type="button" className="push" disabled={sample.busy || !!gone} onClick={() => { setPane("sample"); runSample(); }}>
          Sample
        </button>
        {detail?.bundle ? (
          <button type="button" className="push" onClick={() => api.reveal(detail.bundle!)}>
            Show in Finder
          </button>
        ) : null}
        <span className="spacer" />
        <button type="button" className="push" disabled={!r} onClick={() => r && api.quitProcess(r.pid, r.name)}>
          Quit…
        </button>
      </footer>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Inspector />
  </StrictMode>,
);
