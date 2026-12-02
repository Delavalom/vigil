import { StrictMode, useEffect, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Symbol, Weight } from "./components/Symbol";
import { api } from "./lib/api";
import { useAsync, useTauriEvent } from "./lib/hooks";
import type { AlertConfig, HelperInfo, Settings, UpdateStatus } from "./lib/types";
import "./styles/base.css";
import "./styles/app.css";

type Pane = "general" | "alerts" | "helper";
const PANES: { id: Pane; label: string; symbol: string }[] = [
  { id: "general", label: "General", symbol: "gearshape" },
  { id: "alerts", label: "Alerts", symbol: "bell.badge" },
  { id: "helper", label: "Helper", symbol: "lock.shield" },
];

const GB = 1024 ** 3;

function Group({ title, children, footer }: { title?: string; children: ReactNode; footer?: string }) {
  return (
    <section className="form-group">
      {title ? <h2>{title}</h2> : null}
      <div className="form-box">{children}</div>
      {footer ? <p className="form-footer">{footer}</p> : null}
    </section>
  );
}

function Line({ label, children, detail }: { label: string; children: ReactNode; detail?: string }) {
  return (
    <label className="form-line">
      <span className="form-label">
        {label}
        {detail ? <span className="form-detail">{detail}</span> : null}
      </span>
      <span className="form-control">{children}</span>
    </label>
  );
}

function Num({ value, onChange, min, max, step = 1, unit }: { value: number; onChange: (v: number) => void; min: number; max: number; step?: number; unit: string }) {
  return (
    <span className="num-field">
      <input
        type="number"
        min={min}
        max={max}
        step={step}
        value={Number(value.toFixed(2))}
        onChange={(e) => {
          const v = Number(e.target.value);
          if (Number.isFinite(v)) onChange(Math.min(max, Math.max(min, v)));
        }}
      />
      <span className="secondary">{unit}</span>
    </span>
  );
}

/** The Settings window, macOS 26 style: icon tabs over grouped forms. */
function SettingsWindow() {
  const [pane, setPane] = useState<Pane>("general");
  const [s, setS] = useState<Settings | null>(null);
  const [helper, setHelper] = useState<HelperInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const loaded = useAsync(() => api.getSettings(), []);
  const h = useAsync(() => api.helperStatus(), [pane]);
  useEffect(() => {
    if (loaded.value) setS(loaded.value);
  }, [loaded.value]);
  useEffect(() => {
    if (h.value) setHelper(h.value);
  }, [h.value]);
  useTauriEvent<Settings>("settings", (v) => setS(v));
  const [upd, setUpd] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  useEffect(() => {
    api.updateStatus().then(setUpd).catch(() => {});
  }, []);
  useTauriEvent<UpdateStatus>("update", setUpd);
  const checkNow = async () => {
    setChecking(true);
    try {
      setUpd(await api.checkUpdate());
    } finally {
      setChecking(false);
    }
  };
  const installNow = async () => {
    setError(null);
    try {
      await api.installUpdate();
    } catch (e) {
      setError(String(e));
    }
  };
  useTauriEvent<string>("settings-tab", (t) => setPane(t as Pane));

  const save = async (next: Settings) => {
    setS(next);
    try {
      setS(await api.setSettings(next));
    } catch (e) {
      setError(String(e));
    }
  };
  const setAlert = <K extends keyof AlertConfig>(k: K, v: AlertConfig[K]) => s && save({ ...s, alerts: { ...s.alerts, [k]: v } });

  const helperAction = async (install: boolean) => {
    setBusy(true);
    setError(null);
    try {
      setHelper(install ? await api.helperInstall() : await api.helperUninstall());
    } catch (e) {
      const msg = String(e);
      if (!/cancel/i.test(msg)) setError(msg);
    } finally {
      setBusy(false);
    }
  };

  document.title = PANES.find((p) => p.id === pane)!.label;

  return (
    <div className="settings">
      <nav className="settings-tabs" data-tauri-drag-region aria-label="Settings">
        {PANES.map((p) => (
          <button key={p.id} type="button" className={`settings-tab ${pane === p.id ? "on" : ""}`} aria-current={pane === p.id ? "page" : undefined} onClick={() => setPane(p.id)}>
            <Symbol name={p.symbol} size={20} weight={Weight.regular} />
            <span>{p.label}</span>
          </button>
        ))}
      </nav>

      {!s ? null : (
        <main className="settings-body">
          {pane === "general" ? (
            <>
              <Group>
                <Line label="Update every">
                  <select value={s.updateIntervalS} onChange={(e) => save({ ...s, updateIntervalS: Number(e.target.value) })}>
                    <option value={1}>1 second</option>
                    <option value={2}>2 seconds</option>
                    <option value={5}>5 seconds</option>
                  </select>
                </Line>
                <Line label="Keep history for">
                  <select value={s.historyDays} onChange={(e) => save({ ...s, historyDays: Number(e.target.value) })}>
                    <option value={1}>1 day</option>
                    <option value={3}>3 days</option>
                    <option value={7}>7 days</option>
                    <option value={14}>14 days</option>
                    <option value={30}>30 days</option>
                  </select>
                </Line>
              </Group>
              <Group footer="With the menu bar icon on, closing the window keeps Vigil recording, so History and alerts keep working.">
                <Line label="Show in menu bar">
                  <input type="checkbox" role="switch" checked={s.menuBarExtra} onChange={(e) => save({ ...s, menuBarExtra: e.target.checked })} />
                </Line>
                <Line label="Open at login">
                  <input type="checkbox" role="switch" checked={s.launchAtLogin} onChange={(e) => save({ ...s, launchAtLogin: e.target.checked })} />
                </Line>
                <Line label="Notifications">
                  <input type="checkbox" role="switch" checked={s.notifications} onChange={(e) => save({ ...s, notifications: e.target.checked })} />
                </Line>
              </Group>
              <Group title="Updates" footer="Vigil looks for new versions on its GitHub Releases page. Each update is signed, and Vigil checks the signature before installing it.">
                <Line label="Check automatically">
                  <input type="checkbox" role="switch" checked={s.autoUpdate} onChange={(e) => save({ ...s, autoUpdate: e.target.checked })} />
                </Line>
                <div className="form-line actions">
                  <span className="form-label">
                    {upd == null
                      ? "Version"
                      : upd.available
                        ? `Version ${upd.available.version} is available. You have ${upd.current}.`
                        : `Version ${upd.current}${upd.checkedAt ? (upd.error ? " · couldn’t check for updates" : " · up to date") : ""}`}
                  </span>
                  {upd?.available ? (
                    <button type="button" className="push primary" disabled={upd.installing} onClick={installNow}>
                      {upd.installing ? "Installing…" : "Install and Relaunch"}
                    </button>
                  ) : (
                    <button type="button" className="push" disabled={checking} onClick={checkNow}>
                      {checking ? "Checking…" : "Check Now"}
                    </button>
                  )}
                </div>
              </Group>
            </>
          ) : null}

          {pane === "alerts" ? (
            <>
              <Group footer="Vigil never offers to quit system processes such as WindowServer or Finder.">
                <Line label="Watch for problems">
                  <input type="checkbox" role="switch" checked={s.alerts.enabled} onChange={(e) => setAlert("enabled", e.target.checked)} />
                </Line>
              </Group>
              <fieldset className="plain" disabled={!s.alerts.enabled}>
                <Group title="Apps">
                  <Line label="An app is stuck at full speed" detail="Above this CPU for this long">
                    <input type="checkbox" checked={s.alerts.runawayCpu} onChange={(e) => setAlert("runawayCpu", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.runawayCpuPct} min={50} max={800} step={10} unit="%" onChange={(v) => setAlert("runawayCpuPct", v)} />
                    <Num value={s.alerts.runawayCpuSeconds / 60} min={1} max={60} unit="min" onChange={(v) => setAlert("runawayCpuSeconds", v * 60)} />
                  </Line>
                  <Line label="An app keeps growing in memory" detail="Grows by this much within">
                    <input type="checkbox" checked={s.alerts.memoryLeak} onChange={(e) => setAlert("memoryLeak", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.leakGrowthBytes / GB} min={0.25} max={32} step={0.25} unit="GB" onChange={(v) => setAlert("leakGrowthBytes", Math.round(v * GB))} />
                    <Num value={s.alerts.leakWindowSeconds / 60} min={5} max={240} step={5} unit="min" onChange={(v) => setAlert("leakWindowSeconds", v * 60)} />
                  </Line>
                  <Line label="An app drains the battery" detail="Energy Impact on battery for">
                    <input type="checkbox" checked={s.alerts.batteryHog} onChange={(e) => setAlert("batteryHog", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.batteryHogEnergy} min={10} max={500} step={10} unit="" onChange={(v) => setAlert("batteryHogEnergy", v)} />
                    <Num value={s.alerts.batteryHogSeconds / 60} min={1} max={60} unit="min" onChange={(v) => setAlert("batteryHogSeconds", v * 60)} />
                  </Line>
                </Group>
                <Group title="This Mac">
                  <Line label="Memory is running out" detail="Pressure stays high for">
                    <input type="checkbox" checked={s.alerts.memoryPressure} onChange={(e) => setAlert("memoryPressure", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.pressureSeconds} min={10} max={600} step={10} unit="s" onChange={(v) => setAlert("pressureSeconds", v)} />
                  </Line>
                  <Line label="The processor is hot" detail="Above this for">
                    <input type="checkbox" checked={s.alerts.hot} onChange={(e) => setAlert("hot", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.hotCelsius} min={60} max={110} unit="°C" onChange={(v) => setAlert("hotCelsius", v)} />
                    <Num value={s.alerts.hotSeconds} min={10} max={600} step={10} unit="s" onChange={(v) => setAlert("hotSeconds", v)} />
                  </Line>
                  <Line label="The fans are loud" detail="Above this speed for">
                    <input type="checkbox" checked={s.alerts.fans} onChange={(e) => setAlert("fans", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.fansPct} min={30} max={100} step={5} unit="%" onChange={(v) => setAlert("fansPct", v)} />
                    <Num value={s.alerts.fansSeconds / 60} min={1} max={30} unit="min" onChange={(v) => setAlert("fansSeconds", v * 60)} />
                  </Line>
                  <Line label="The disk is almost full" detail="Less free space than">
                    <input type="checkbox" checked={s.alerts.diskFull} onChange={(e) => setAlert("diskFull", e.target.checked)} aria-label="Enabled" />
                    <Num value={s.alerts.diskFreePct} min={1} max={50} unit="%" onChange={(v) => setAlert("diskFreePct", v)} />
                  </Line>
                </Group>
                <Group>
                  <Line label="Don’t repeat an alert for">
                    <Num value={s.alerts.cooldownSeconds / 60} min={5} max={1440} step={5} unit="min" onChange={(v) => setAlert("cooldownSeconds", v * 60)} />
                  </Line>
                </Group>
              </fieldset>
            </>
          ) : null}

          {pane === "helper" ? (
            <>
              <Group footer="macOS only lets an app read its own user’s processes. The helper is a small background service, installed with your administrator password, that reads system and other users’ processes and can quit them when you ask. It only answers Vigil, for your user.">
                <Line label="Status">
                  <span className={`status-dot ${helper?.connected ? "on" : helper?.status === "notRunning" ? "warn" : ""}`} aria-hidden />
                  <span>
                    {helper == null
                      ? "Checking…"
                      : helper.connected
                        ? `Running${helper.version ? ` (version ${helper.version})` : ""}${helper.version && helper.version !== helper.bundled ? ` · version ${helper.bundled} is available` : ""}`
                        : helper.status === "notRunning"
                          ? "Installed, not running"
                          : "Not installed"}
                  </span>
                </Line>
                <div className="form-line actions">
                  {helper?.status === "notInstalled" ? (
                    <button type="button" className="push primary" disabled={busy} onClick={() => helperAction(true)}>
                      {busy ? "Installing…" : "Install Helper…"}
                    </button>
                  ) : (
                    <>
                      <button type="button" className={`push ${helper?.version && helper.version !== helper.bundled ? "primary" : ""}`} disabled={busy} onClick={() => helperAction(true)}>
                        {helper?.version && helper.version !== helper.bundled ? "Update…" : "Reinstall…"}
                      </button>
                      <button type="button" className="push destructive" disabled={busy} onClick={() => helperAction(false)}>
                        Uninstall…
                      </button>
                    </>
                  )}
                </div>
              </Group>
            </>
          ) : null}
          {error ? <p className="form-error" role="alert">{error}</p> : null}
        </main>
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SettingsWindow />
  </StrictMode>,
);
