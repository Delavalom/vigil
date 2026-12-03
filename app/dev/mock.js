// Browser stand-in for the Tauri bridge, for layout work in a normal browser:
//   VIGIL_MOCK=1 pnpm dev   →  http://localhost:1430
// Live data is one real sample (dev/live.json, from `cargo run --example
// dump_live`) with small random motion added. History is generated.
(() => {
  const callbacks = new Map();
  const listeners = new Map();
  let nextId = 1;
  let live = null;
  let watching = false;
  const ticks = [];
  const now = () => Date.now() / 1000;

  const jitter = (v, amt) => Math.max(0, v * (1 + (Math.random() - 0.5) * amt));
  function step() {
    if (!live) return;
    live = structuredClone(live);
    live.at = now();
    for (const r of live.rows) if (r.cpuPct != null) r.cpuPct = jitter(r.cpuPct, 0.4);
    const s = live.system;
    s.cpuUser = jitter(s.cpuUser || 10, 0.3);
    s.cpuSystem = jitter(s.cpuSystem || 5, 0.3);
    s.cpuIdle = Math.max(0, 100 - s.cpuUser - s.cpuSystem);
    s.cores = s.cores.map((c) => Math.min(100, jitter(c || 5, 0.6)));
    const t = {
      at: live.at, cpuUser: s.cpuUser, cpuSystem: s.cpuSystem, pressurePct: s.pressurePct, pressureLevel: s.pressureLevel,
      energy: s.energyImpactTotal, diskRead: jitter(s.diskReadRate || 1e5, 1), diskWrite: jitter(s.diskWriteRate || 1e5, 1),
      diskReadOps: 10, diskWriteOps: 10, netRx: jitter(s.netRxRate || 2e4, 1), netTx: jitter(s.netTxRate || 1e4, 1),
      netRxPackets: 10, netTxPackets: 10, gpu: live.sensors.gpuActivePct, cpuPower: live.sensors.cpuPowerW,
      gpuPower: live.sensors.gpuPowerW, cpuTemp: live.sensors.cpuTempC,
    };
    ticks.push(t);
    if (ticks.length > 300) ticks.shift();
    for (const [id, ev] of listeners) if (ev === "tick") callbacks.get(id)?.({ event: "tick", id, payload: t });
    if (watching) for (const [id, ev] of listeners) if (ev === "live") callbacks.get(id)?.({ event: "live", id, payload: live });
  }

  function series(from, to, n) {
    const out = [];
    for (let i = 0; i < n; i++) {
      const at = from + ((to - from) * i) / (n - 1);
      const h = new Date(at * 1000).getHours();
      const busy = h >= 14 && h <= 15 ? 1 : 0;
      out.push({
        at, cpu: 12 + 50 * busy + 8 * Math.sin(i / 7), memUsed: 18e9, memTotal: 36e9, swapUsed: 0, pressureLevel: 1,
        pressurePct: 30 + 10 * Math.sin(i / 20), diskReadRate: 2e5, diskWriteRate: 1e5, netRxRate: 4e4 + 3e4 * Math.sin(i / 5),
        netTxRate: 1e4, energyTotal: 40 + 120 * busy, cpuPowerW: 2 + 12 * busy, gpuPowerW: 0.3 + 2 * busy, gpuPct: 5,
        cpuTempC: 48 + 40 * busy, gpuTempC: 45, fanPct: busy ? 70 : null, batteryPct: null, onBattery: false,
      });
    }
    return out;
  }

  const handlers = {
    live: () => live,
    recent_ticks: () => ticks,
    watch_live: ({ on }) => {
      watching = on;
    },
    history_series: ({ from, to, points }) => series(from, to, Math.min(points, 240)),
    history_insights: ({ from, to }) => [
      { kind: "hot", severity: "warning", title: "Your Mac ran hot from 2:05 to 3:40 PM", detail: "The processor reached 92 °C. Xcode used the most power then (61% of the energy).", from: from + (to - from) * 0.6, to: from + (to - from) * 0.66, name: "Xcode", path: "/Applications/Xcode.app/Contents/MacOS/Xcode" },
      { kind: "energy", severity: "info", title: "Xcode used the most energy", detail: "About 41% of everything your apps used in this period.", from, to, name: "Xcode", path: "/Applications/Xcode.app/Contents/MacOS/Xcode" },
    ],
    history_top: () => [
      { name: "Xcode", path: "/Applications/Xcode.app/Contents/MacOS/Xcode", samples: 300, avgCpu: 40, maxCpu: 300, avgEnergy: 50, energyScore: 41, maxMemory: 4e9, firstMemory: 2e9, lastMemory: 3e9, firstAt: 0, lastAt: 0 },
      { name: "Google Chrome", path: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", samples: 300, avgCpu: 10, maxCpu: 90, avgEnergy: 20, energyScore: 22, maxMemory: 2e9, firstMemory: 1e9, lastMemory: 1e9, firstAt: 0, lastAt: 0 },
      { name: "WindowServer", path: null, samples: 300, avgCpu: 8, maxCpu: 30, avgEnergy: 10, energyScore: 12, maxMemory: 5e8, firstMemory: 5e8, lastMemory: 5e8, firstAt: 0, lastAt: 0 },
    ],
    history_moment: ({ at }) => live.rows.filter((r) => r.cpuPct != null).sort((a, b) => b.cpuPct - a.cpuPct).slice(0, 8)
      .map((r) => ({ at, pid: r.pid, name: r.name, path: r.path, cpu: r.cpuPct, memory: r.memory ?? 0, energy: r.energyImpact ?? 0, diskRate: 0, netRate: 0, gpu: 0 })),
    history_oldest: () => now() - 3 * 86400,
    alerts: () => [
      { id: 2, at: now() - 120, kind: "runawayCpu", pid: 501, name: "Mail", path: "/System/Applications/Mail.app/Contents/MacOS/Mail", title: "Mail has used 100% CPU for 3 minutes", body: "It may be stuck. Restarting it usually fixes this.", fixes: ["restart", "quit", "forceQuit"], resolvedAt: null, resolution: null },
      { id: 1, at: now() - 7200, kind: "hot", pid: null, name: null, path: null, title: "Your Mac is hot", body: "The processor stayed above 95 °C for a minute.", fixes: [], resolvedAt: now() - 7000, resolution: "dismissed" },
    ],
    get_settings: () => ({ updateIntervalS: 2, historyDays: 7, menuBarExtra: true, launchAtLogin: false, notifications: true, autoUpdate: true, alerts: { enabled: true, runawayCpu: true, runawayCpuPct: 90, runawayCpuSeconds: 120, memoryLeak: true, leakGrowthBytes: 1073741824, leakWindowSeconds: 900, memoryPressure: true, pressureSeconds: 60, hot: true, hotCelsius: 95, hotSeconds: 60, fans: true, fansPct: 85, fansSeconds: 180, batteryHog: true, batteryHogEnergy: 60, batteryHogSeconds: 300, diskFull: true, diskFreePct: 5, cooldownSeconds: 1800 } }),
    set_settings: ({ value }) => value,
    update_status: () => ({ current: "0.4.0", available: null, checkedAt: now() - 600, error: null, installing: false }),
    check_update: () => ({ current: "0.4.0", available: null, checkedAt: now(), error: null, installing: false }),
    helper_status: () => ({ status: "notInstalled", version: null, connected: false, bundled: "0.3.0" }),
    inspect: ({ pid }) => ({ pid, row: live.rows.find((r) => r.pid === pid) ?? null, parentName: "launchd", pgid: pid, usage: null, openFiles: null, memoryHistory: [], bundle: null, isApp: false }),
    app_icon: () => null,
    symbol: () => null,
  };

  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback(cb) {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    async invoke(cmd, args = {}) {
      if (cmd === "plugin:event|listen") {
        listeners.set(args.handler, args.event);
        return args.handler;
      }
      if (cmd === "plugin:event|unlisten") return null;
      if (!live) live = await (await fetch("/dev/live.json")).json();
      const h = handlers[cmd];
      if (!h) {
        console.debug("[mock] unhandled", cmd, args);
        return null;
      }
      return h(args);
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  fetch("/dev/live.json").then((r) => r.json()).then((l) => {
    live = l;
    for (let i = 0; i < 120; i++) step();
    setInterval(step, 2000);
  });
})();
