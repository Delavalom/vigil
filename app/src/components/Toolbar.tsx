import type { RefObject } from "react";
import { FILTER_LABELS } from "../lib/filters";
import type { Filter, Tab } from "../lib/types";
import { AlertsPopover } from "./AlertsPopover";
import { Segmented } from "./Segmented";
import { Symbol, Weight } from "./Symbol";

const TABS: { id: Tab; label: string }[] = [
  { id: "cpu", label: "CPU" },
  { id: "memory", label: "Memory" },
  { id: "energy", label: "Energy" },
  { id: "disk", label: "Disk" },
  { id: "network", label: "Network" },
  { id: "gpu", label: "GPU" },
  { id: "history", label: "History" },
];

interface Props {
  tab: Tab;
  onTab: (t: Tab) => void;
  filter: Filter;
  search: string;
  onSearch: (q: string) => void;
  searchRef: RefObject<HTMLInputElement | null>;
  canAct: boolean;
  onStop: () => void;
  onInfo: () => void;
  onMore: () => void;
  alertsOpen: boolean;
  onAlertsOpen: (o: boolean) => void;
  unread: number;
}

/**
 * The unified title bar + toolbar of a macOS 26 window: traffic lights on
 * the left, the window title, glass button groups and the search field.
 */
export function Toolbar(p: Props) {
  const history = p.tab === "history";
  return (
    <header className="toolbar" data-tauri-drag-region>
      <div className="title" data-tauri-drag-region>
        <h1 data-tauri-drag-region>Vigil</h1>
        <span className="subtitle" data-tauri-drag-region>
          {history ? "What your Mac did" : FILTER_LABELS[p.filter]}
        </span>
      </div>

      <div className="group glass" role="toolbar" aria-label="Process actions">
        <button type="button" className="tool-button" aria-label="Quit the selected process" title="Quit Process" disabled={!p.canAct || history} onClick={p.onStop}>
          <Symbol name="xmark.octagon" size={16} weight={Weight.medium} />
        </button>
        <button type="button" className="tool-button" aria-label="Inspect the selected process" title="Inspect Process" disabled={!p.canAct || history} onClick={p.onInfo}>
          <Symbol name="info.circle" size={16} weight={Weight.medium} />
        </button>
        <button type="button" className="tool-button" aria-label="More actions" title="More" disabled={!p.canAct || history} onClick={p.onMore}>
          <Symbol name="ellipsis.circle" size={16} weight={Weight.medium} />
        </button>
      </div>

      <div className="spacer" data-tauri-drag-region />

      <Segmented label="View" items={TABS} value={p.tab} onChange={p.onTab} />

      <div className="spacer" data-tauri-drag-region />

      <AlertsPopover open={p.alertsOpen} onOpenChange={p.onAlertsOpen} unread={p.unread} />

      <label className={`search glass ${history ? "hidden" : ""}`}>
        <Symbol name="magnifyingglass" size={13} weight={Weight.medium} />
        <span className="visually-hidden">Search processes</span>
        <input
          ref={p.searchRef}
          type="search"
          placeholder="Search"
          value={p.search}
          spellCheck={false}
          autoCorrect="off"
          onChange={(e) => p.onSearch(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              p.onSearch("");
              e.currentTarget.blur();
            }
          }}
        />
      </label>
    </header>
  );
}
