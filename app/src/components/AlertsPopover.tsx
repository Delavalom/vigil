import { Button, Dialog, DialogTrigger, Heading, Popover } from "react-aria-components";
import { api } from "../lib/api";
import * as f from "../lib/format";
import { useAsync, useTauriEvent } from "../lib/hooks";
import type { AlertRecord } from "../lib/types";
import { AppIcon } from "./AppIcon";
import { Symbol, Weight } from "./Symbol";

const FIX_LABEL: Record<string, string> = { quit: "Quit", forceQuit: "Force Quit", restart: "Restart" };

/** The bell in the toolbar and the list of alerts it opens. */
export function AlertsPopover({ open, onOpenChange, unread }: { open: boolean; onOpenChange: (o: boolean) => void; unread: number }) {
  const list = useAsync(() => (open ? api.alerts() : Promise.resolve(undefined as AlertRecord[] | undefined)), [open]);
  useTauriEvent("alert", () => open && list.reload());
  useTauriEvent("alert-resolved", () => open && list.reload());
  const items = list.value ?? [];
  const active = items.filter((a) => a.resolvedAt == null);
  const past = items.filter((a) => a.resolvedAt != null).slice(0, 20);

  const act = async (a: AlertRecord, fix: string) => {
    if (a.pid != null) await api.fixProcess(a.pid, fix, a.path, a.id).catch(() => {});
    list.reload();
  };
  const dismiss = async (a: AlertRecord) => {
    await api.resolveAlert(a.id, "dismissed");
    list.reload();
  };

  return (
    <DialogTrigger isOpen={open} onOpenChange={onOpenChange}>
      <Button className="tool-button glass bell" aria-label={unread ? `Alerts, ${unread} new` : "Alerts"}>
        <Symbol name={unread ? "bell.badge" : "bell"} size={15} weight={Weight.medium} />
        {unread ? <span className="badge num">{unread > 9 ? "9+" : unread}</span> : null}
      </Button>
      <Popover placement="bottom end" offset={8} className="popover">
        <Dialog className="alerts" aria-label="Alerts">
          <Heading slot="title" className="popover-title">
            Alerts
          </Heading>
          {items.length === 0 ? (
            <div className="alerts-empty">
              <Symbol name="checkmark.circle" size={28} />
              <p>Nothing needs your attention.</p>
              <p className="secondary small">Vigil tells you when an app runs away with the processor, leaks memory, or makes your Mac hot.</p>
            </div>
          ) : null}
          {active.map((a) => (
            <article key={a.id} className="alert">
              <AppIcon path={a.path} size={28} />
              <div className="alert-text">
                <header>
                  <h4>{a.title}</h4>
                  <time className="secondary small">{f.ago(a.at)}</time>
                </header>
                <p>{a.body}</p>
                <div className="alert-actions">
                  {a.fixes.map((fix, i) => (
                    <button key={fix} type="button" className={`push small ${i === 0 ? "primary" : ""}`} onClick={() => act(a, fix)}>
                      {FIX_LABEL[fix] ?? fix}
                    </button>
                  ))}
                  <button type="button" className="push small" onClick={() => dismiss(a)}>
                    Dismiss
                  </button>
                </div>
              </div>
            </article>
          ))}
          {past.length ? <h5 className="alerts-section">Earlier</h5> : null}
          {past.map((a) => (
            <article key={a.id} className="alert past">
              <AppIcon path={a.path} size={20} />
              <div className="alert-text">
                <header>
                  <h4>{a.title}</h4>
                  <time className="secondary small">{f.ago(a.at)}</time>
                </header>
                <p className="secondary small">{a.resolution === "dismissed" ? "Dismissed" : a.resolution ? `Fixed: ${FIX_LABEL[a.resolution] ?? a.resolution}` : "Resolved"}</p>
              </div>
            </article>
          ))}
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}
