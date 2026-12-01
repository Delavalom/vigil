import type { ReactNode } from "react";
import * as f from "../lib/format";
import { useTicks } from "../lib/hooks";
import type { Live, Tab, Tick } from "../lib/types";
import { Graph } from "./Graph";

function Stat({ label, value, color }: { label: string; value: string; color?: string }) {
  return (
    <div className="stat">
      <span className="stat-label" style={color ? { color } : undefined}>
        {label}:
      </span>
      <span className="stat-value num">{value}</span>
    </div>
  );
}

function Box({ title, children, wide }: { title?: string; children: ReactNode; wide?: boolean }) {
  return (
    <section className={`box ${wide ? "wide" : ""}`} aria-label={title}>
      {title ? <h3 className="box-title">{title}</h3> : null}
      {children}
    </section>
  );
}

const pick = (ticks: Tick[], k: keyof Tick) => ticks.map((t) => (t[k] as number | null) ?? null);
const PRESSURE_COLOR: Record<number, string> = { 1: "var(--green)", 2: "var(--yellow)", 4: "var(--red)" };

/** The strip under the table, one layout per tab, like Activity Monitor. */
export function BottomPanel({ tab, live }: { tab: Exclude<Tab, "history">; live: Live }) {
  const ticks = useTicks();
  const s = live.system;
  const sn = live.sensors;

  switch (tab) {
    case "cpu":
      return (
        <div className="panel">
          <Box>
            <Stat label="System" value={`${f.percent(s.cpuSystem, 2)}%`} color="var(--red)" />
            <Stat label="User" value={`${f.percent(s.cpuUser, 2)}%`} color="var(--blue)" />
            <Stat label="Idle" value={`${f.percent(s.cpuIdle, 2)}%`} />
          </Box>
          <Box title="CPU LOAD" wide>
            <Graph
              label="CPU load over the last few minutes"
              max={100}
              series={[
                { values: pick(ticks, "cpuSystem"), color: "var(--red)" },
                { values: pick(ticks, "cpuUser"), color: "var(--blue)" },
              ]}
            />
          </Box>
          <Box>
            <Stat label="Threads" value={f.count(s.threads)} />
            <Stat label="Processes" value={f.count(s.processes)} />
            <Stat label="Load" value={s.loadAvg.map((v) => v.toFixed(2)).join(", ")} />
            <Stat label="Up" value={f.uptime(s.uptimeS)} />
          </Box>
          <Box title="CORES">
            <div className="cores" aria-label="Per-core usage">
              {s.cores.map((c, i) => (
                <div key={i} className="core" title={`${i < s.efficiencyCores ? "Efficiency" : "Performance"} core ${i + 1}: ${c.toFixed(0)}%`}>
                  <div className="core-fill" style={{ transform: `scaleY(${Math.min(1, c / 100)})` }} />
                </div>
              ))}
            </div>
          </Box>
        </div>
      );
    case "memory": {
      const levelText = s.pressureLevel >= 4 ? "Critical" : s.pressureLevel >= 2 ? "Warning" : "Normal";
      return (
        <div className="panel">
          <Box title="MEMORY PRESSURE" wide>
            <Graph
              label={`Memory pressure: ${levelText}`}
              max={100}
              series={[{ values: pick(ticks, "pressurePct"), color: "var(--green)" }]}
              pointColors={ticks.map((t) => PRESSURE_COLOR[t.pressureLevel] ?? "var(--green)")}
            />
          </Box>
          <Box>
            <Stat label="Physical Memory" value={f.bytes(s.memTotal)} />
            <Stat label="Memory Used" value={f.bytes(s.memUsed)} />
            <Stat label="Cached Files" value={f.bytes(s.memCached)} />
            <Stat label="Swap Used" value={f.bytes(s.swapUsed)} />
          </Box>
          <Box>
            <Stat label="App Memory" value={f.bytes(s.memApp)} />
            <Stat label="Wired Memory" value={f.bytes(s.memWired)} />
            <Stat label="Compressed" value={f.bytes(s.memCompressed)} />
          </Box>
        </div>
      );
    }
    case "energy": {
      const b = s.battery;
      return (
        <div className="panel">
          <Box title="ENERGY IMPACT" wide>
            <Graph label="Total energy impact" max="auto" series={[{ values: pick(ticks, "energy"), color: "var(--green)" }]} />
          </Box>
          <Box>
            {b ? (
              <>
                <Stat label="Remaining charge" value={`${b.percent.toFixed(0)}%`} />
                <Stat label="Power source" value={b.onBattery ? "Battery" : "Power adapter"} />
                {b.onBattery ? (
                  <Stat label="Time remaining" value={f.hoursMinutes(b.timeToEmptyMin)} />
                ) : (
                  <Stat label="Time until full" value={b.charging ? f.hoursMinutes(b.timeToFullMin) : "Not charging"} />
                )}
              </>
            ) : (
              <Stat label="Power source" value="Power adapter" />
            )}
            <Stat label="Total impact" value={f.percent(s.energyImpactTotal)} />
          </Box>
          <Box title="POWER">
            <Graph
              label="Processor and graphics power"
              max="auto"
              height={60}
              series={[
                { values: pick(ticks, "cpuPower"), color: "var(--blue)" },
                { values: pick(ticks, "gpuPower"), color: "var(--purple)" },
              ]}
            />
            <div className="legend">
              <span style={{ color: "var(--blue)" }}>CPU {f.watts(sn.cpuPowerW)}</span>
              <span style={{ color: "var(--purple)" }}>GPU {f.watts(sn.gpuPowerW)}</span>
            </div>
          </Box>
        </div>
      );
    }
    case "disk":
      return (
        <div className="panel">
          <Box>
            <Stat label="Reads in" value={f.count(s.diskReadOps)} />
            <Stat label="Writes out" value={f.count(s.diskWriteOps)} />
            <Stat label="Reads in/sec" value={f.count(s.diskReadOpsRate)} color="var(--blue)" />
            <Stat label="Writes out/sec" value={f.count(s.diskWriteOpsRate)} color="var(--red)" />
          </Box>
          <Box title="DATA" wide>
            <Graph
              label="Disk reads and writes per second"
              max="auto"
              mirrored
              series={[
                { values: pick(ticks, "diskRead"), color: "var(--blue)" },
                { values: pick(ticks, "diskWrite"), color: "var(--red)" },
              ]}
            />
          </Box>
          <Box>
            <Stat label="Data read" value={f.bytes(s.diskReadBytes)} />
            <Stat label="Data written" value={f.bytes(s.diskWriteBytes)} />
            <Stat label="Data read/sec" value={f.rate(s.diskReadRate)} color="var(--blue)" />
            <Stat label="Data written/sec" value={f.rate(s.diskWriteRate)} color="var(--red)" />
            <Stat label="Free space" value={`${f.bytes(s.diskFree)} of ${f.bytes(s.diskTotal)}`} />
          </Box>
        </div>
      );
    case "network":
      return (
        <div className="panel">
          <Box>
            <Stat label="Packets in" value={f.count(s.netRxPackets)} />
            <Stat label="Packets out" value={f.count(s.netTxPackets)} />
            <Stat label="Packets in/sec" value={f.count(s.netRxPacketsRate)} color="var(--blue)" />
            <Stat label="Packets out/sec" value={f.count(s.netTxPacketsRate)} color="var(--red)" />
          </Box>
          <Box title="DATA" wide>
            <Graph
              label="Network data per second"
              max="auto"
              mirrored
              series={[
                { values: pick(ticks, "netRx"), color: "var(--blue)" },
                { values: pick(ticks, "netTx"), color: "var(--red)" },
              ]}
            />
          </Box>
          <Box>
            <Stat label="Data received" value={f.bytes(s.netRxBytes)} />
            <Stat label="Data sent" value={f.bytes(s.netTxBytes)} />
            <Stat label="Data received/sec" value={f.rate(s.netRxRate)} color="var(--blue)" />
            <Stat label="Data sent/sec" value={f.rate(s.netTxRate)} color="var(--red)" />
          </Box>
        </div>
      );
    case "gpu": {
      const fans = sn.fans;
      return (
        <div className="panel">
          <Box title="GPU" wide>
            <Graph label="Graphics processor usage" max={100} series={[{ values: pick(ticks, "gpu"), color: "var(--purple)" }]} />
          </Box>
          <Box>
            <Stat label="GPU" value={sn.gpuActivePct == null ? "–" : `${sn.gpuActivePct.toFixed(0)}%`} color="var(--purple)" />
            <Stat label="Frequency" value={sn.gpuFreqMhz == null ? "–" : `${sn.gpuFreqMhz.toFixed(0)} MHz`} />
            <Stat label="GPU power" value={f.watts(sn.gpuPowerW)} />
            <Stat label="CPU power" value={f.watts(sn.cpuPowerW)} />
            <Stat label="Whole Mac" value={f.watts(sn.systemPowerW)} />
          </Box>
          <Box title="TEMPERATURE">
            <Stat label="Processor" value={f.celsius(sn.cpuTempC)} color={tempColor(sn.cpuTempC)} />
            <Stat label="Graphics" value={f.celsius(sn.gpuTempC)} color={tempColor(sn.gpuTempC)} />
            <Graph label="Processor temperature" max={110} height={44} series={[{ values: pick(ticks, "cpuTemp"), color: "var(--orange)" }]} />
          </Box>
          <Box title="FANS">
            {fans.length === 0 ? <p className="secondary small">This Mac has no fans.</p> : null}
            {fans.map((fan) => (
              <div key={fan.id} className="fan">
                <Stat label={`Fan ${fan.id + 1}`} value={`${f.count(fan.rpm)} rpm`} />
                <meter min={fan.minRpm} max={fan.maxRpm} value={fan.rpm} aria-label={`Fan ${fan.id + 1} speed`} />
              </div>
            ))}
          </Box>
        </div>
      );
    }
  }
}

function tempColor(c: number | null) {
  if (c == null) return undefined;
  if (c >= 95) return "var(--red)";
  if (c >= 85) return "var(--orange)";
  return undefined;
}
