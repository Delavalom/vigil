import type { RefObject } from "react";
import { Symbol, Weight } from "./Symbol";

interface Props {
  title: string;
  subtitle: string;
  sidebar: boolean;
  onSidebar: () => void;
  /** Process actions, on the list pages. */
  actions: boolean;
  canAct: boolean;
  onStop: () => void;
  onInfo: () => void;
  onMore: () => void;
  showSearch: boolean;
  search: string;
  onSearch: (q: string) => void;
  searchRef: RefObject<HTMLInputElement | null>;
}

/**
 * The unified toolbar of a macOS 26 window, to the right of the sidebar: the
 * sidebar button, the page title, glass button groups and the search field.
 */
export function Toolbar(p: Props) {
  return (
    <header className={`toolbar ${p.sidebar ? "" : "no-sidebar"}`} data-tauri-drag-region>
      <button type="button" className="tool-button glass" aria-label={p.sidebar ? "Hide Sidebar" : "Show Sidebar"} title={p.sidebar ? "Hide Sidebar" : "Show Sidebar"} onClick={p.onSidebar}>
        <Symbol name="sidebar.left" size={15} weight={Weight.medium} />
      </button>

      <div className="title" data-tauri-drag-region>
        <h1 data-tauri-drag-region>{p.title}</h1>
        <span className="subtitle" data-tauri-drag-region>
          {p.subtitle}
        </span>
      </div>

      <div className="spacer" data-tauri-drag-region />

      {p.actions ? (
        <div className="group glass" role="toolbar" aria-label="Process actions">
          <button type="button" className="tool-button" aria-label="Quit the selected process" title="Quit Process" disabled={!p.canAct} onClick={p.onStop}>
            <Symbol name="xmark.octagon" size={16} weight={Weight.medium} />
          </button>
          <button type="button" className="tool-button" aria-label="Inspect the selected process" title="Inspect Process" disabled={!p.canAct} onClick={p.onInfo}>
            <Symbol name="info.circle" size={16} weight={Weight.medium} />
          </button>
          <button type="button" className="tool-button" aria-label="More actions" title="More" disabled={!p.canAct} onClick={p.onMore}>
            <Symbol name="ellipsis.circle" size={16} weight={Weight.medium} />
          </button>
        </div>
      ) : null}

      <label className={`search glass ${p.showSearch ? "" : "hidden"}`}>
        <Symbol name="magnifyingglass" size={13} weight={Weight.medium} />
        <span className="visually-hidden">Search processes</span>
        <input
          ref={p.searchRef}
          type="search"
          placeholder="Search processes"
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
