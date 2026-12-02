import { useEffect } from "react";
import { api } from "../lib/api";
import * as f from "../lib/format";
import { useAsync, useTauriEvent } from "../lib/hooks";
import type { AlertRecord } from "../lib/types";
import { AppIcon, bundleOf } from "./AppIcon";
import { Symbol, Weight } from "./Symbol";

const FIX_LABEL: Record<string, string> = { quit: "Quit", forceQuit: "Force Quit", restart: "Restart" };

const KIND_SYMBOL: Record<string, string> = {
  runawayCpu: "cpu",
  memoryLeak: "memorychip",
  batteryHog: "battery.25percent",
  memoryPressure: "memorychip",
  hot: "thermometer.high",
  fans: "fan",
  diskFull: "internaldrive",
};

export interface AlertsState {
  items: AlertRecord[];
  active: AlertRecord[];
  reload: () => void;
}

/**
 * The alert list, kept fresh as alerts arrive. `peek` reads without marking
 * them seen (the sidebar and Overview); the Alerts page marks them seen.
 */
export function useAlerts(peek: boolean): AlertsState {
  const list = useAsync(() => api.alerts(peek), [peek]);
  useTauriEvent("alert", () => list.reload());
  useTauriEvent("alert-resolved", () => list.reload());
  const items = list.value ?? [];
  return { items, active: items.filter((a) => a.resolvedAt == null), reload: list.reload };
}

/** The app's icon when there is an app, otherwise a symbol for the kind of problem. */
function AlertGlyph({ a, size }: { a: AlertRecord; size: number }) {
  if (bundleOf(a.path)) return <AppIcon path={a.path} size={size} />;
  return (
    <span className="alert-glyph" style={{ width: size, height: size }} aria-hidden>
      <Symbol name={KIND_SYMBOL[a.kind] ?? "exclamationmark.triangle"} size={Math.round(size * 0.62)} />
    </span>
  );
}

/** One open alert with its fixes. */
export function AlertCard({ a, onChange, banner }: { a: AlertRecord; onChange: () => void; banner?: boolean }) {
  const act = async (fix: string) => {
    if (a.pid != null) await api.fixProcess(a.pid, fix, a.path, a.id).catch(() => {});
    onChange();
  };
  const dismiss = async () => {
    await api.resolveAlert(a.id, "dismissed").catch(() => {});
    onChange();
  };
  return (
    <article className={`alert ${banner ? "banner" : ""}`}>
      <AlertGlyph a={a} size={banner ? 24 : 28} />
      <div className="alert-text">
        <header>
          <h4>{a.title}</h4>
          <time className="secondary small">{f.ago(a.at)}</time>
        </header>
        <p>{a.body}</p>
      </div>
      <div className="alert-actions">
        {a.fixes.map((fix, i) => (
          <button key={fix} type="button" className={`push small ${i === 0 ? "primary" : ""}`} onClick={() => act(fix)}>
            {FIX_LABEL[fix] ?? fix}
          </button>
        ))}
        <button type="button" className="push small" onClick={dismiss}>
          Dismiss
        </button>
      </div>
    </article>
  );
}

/** The Alerts page: what needs attention now, then the last week. */
export function AlertsView({ onChange }: { onChange: () => void }) {
  const { items, active, reload } = useAlerts(false);
  // Opening the page marks alerts seen; let the sidebar badge catch up.
  useEffect(() => {
    if (items.length) onChange();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [items.length]);
  const past = items.filter((a) => a.resolvedAt != null).slice(0, 30);
  const changed = () => {
    reload();
    onChange();
  };

  return (
    <div className="alerts-page">
      {items.length === 0 ? (
        <div className="alerts-empty">
          <Symbol name="checkmark.circle" size={32} weight={Weight.medium} />
          <h3>Nothing needs your attention</h3>
          <p className="secondary">Vigil tells you when an app runs away with the processor, leaks memory, or makes your Mac hot.</p>
        </div>
      ) : null}
      {active.length ? <h3 className="page-section">Needs attention</h3> : null}
      {active.map((a) => (
        <AlertCard key={a.id} a={a} onChange={changed} />
      ))}
      {past.length ? <h3 className="page-section">Last 7 days</h3> : null}
      {past.map((a) => (
        <article key={a.id} className="alert past">
          <AlertGlyph a={a} size={20} />
          <div className="alert-text">
            <header>
              <h4>{a.title}</h4>
              <time className="secondary small">{f.ago(a.at)}</time>
            </header>
            <p className="secondary small">
              {a.resolution === "dismissed"
                ? "Dismissed"
                : a.resolution === "repeated"
                  ? "Happened again later"
                  : a.resolution
                    ? `Fixed: ${FIX_LABEL[a.resolution] ?? a.resolution}`
                    : "Resolved"}
            </p>
          </div>
        </article>
      ))}
    </div>
  );
}
