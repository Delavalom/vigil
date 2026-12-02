import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BottomPanel } from "./components/BottomPanel";
import { HistoryView } from "./components/HistoryView";
import { ProcessTable } from "./components/ProcessTable";
import { Toolbar } from "./components/Toolbar";
import { api } from "./lib/api";
import { COLUMNS, DEFAULT_SORT, comparator } from "./lib/columns";
import { FILTER_LABELS, canRelaunch, filterRows, matchesSearch } from "./lib/filters";
import { useLive, useTauriEvent } from "./lib/hooks";
import { flattenTree, type TreeRow } from "./lib/tree";
import type { Filter, ProcessRow, Tab, UpdateStatus } from "./lib/types";

type TableTab = Exclude<Tab, "history">;
type Sort = { id: string; desc: boolean };

const TABS: Tab[] = ["cpu", "memory", "energy", "disk", "network", "gpu", "history"];
const FILTERS = Object.keys(FILTER_LABELS) as Filter[];

function stored<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const v = localStorage.getItem(key) as T | null;
    return v && allowed.includes(v) ? v : fallback;
  } catch {
    return fallback;
  }
}
function store(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    /* private mode */
  }
}

const initialSort = (): Record<TableTab, Sort> => {
  const out = {} as Record<TableTab, Sort>;
  for (const t of Object.keys(DEFAULT_SORT) as TableTab[]) out[t] = { id: DEFAULT_SORT[t], desc: true };
  return out;
};

export function App() {
  const live = useLive();
  const [tab, setTab] = useState<Tab>(() => stored("tab", TABS, "cpu"));
  const [filter, setFilter] = useState<Filter>(() => stored("filter", FILTERS, "all"));
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState(initialSort);
  const [selected, setSelected] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState<Set<number>>(() => new Set());
  const [alertsOpen, setAlertsOpen] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [noticeHidden, setNoticeHidden] = useState(() => stored("helper-notice", ["hidden", "shown"] as const, "shown") === "hidden");
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    store("tab", tab);
    store("filter", filter);
    api.setViewMenu(filter, tab).catch(() => {});
  }, [tab, filter]);

  const rows: TreeRow[] = useMemo(() => {
    if (!live || tab === "history") return [];
    const cols = COLUMNS[tab];
    const s = sort[tab];
    const col = cols.find((c) => c.id === s.id) ?? cols[0];
    const cmp = comparator(col, s.desc, live);
    const ctx = { myUid: live.myUid, windowed: new Set(live.windowed), recentApps: new Set(live.recentApps) };
    if (filter === "tree") {
      const keep = search.trim() ? new Set(live.rows.filter((r) => matchesSearch(r, search)).map((r) => r.pid)) : undefined;
      return flattenTree(live.rows, cmp, collapsed, keep);
    }
    return filterRows(live.rows, filter, ctx, search)
      .sort(cmp)
      .map((row) => ({ row, depth: 0, hasChildren: false, expanded: false }));
  }, [live, tab, sort, filter, search, collapsed]);

  const selectedRow: ProcessRow | undefined = useMemo(
    () => (selected == null ? undefined : live?.rows.find((r) => r.pid === selected)),
    [live, selected],
  );

  const quit = useCallback((r?: ProcessRow) => r && api.quitProcess(r.pid, r.name).catch(() => {}), []);
  const inspect = useCallback((r?: ProcessRow) => r && api.openInspector(r.pid, r.name).catch(() => {}), []);
  const more = useCallback(
    (r?: ProcessRow) => r && api.contextMenu(r.pid, r.name, canRelaunch(r.path), r.path).catch(() => {}),
    [],
  );

  useTauriEvent<{ action: string; value: string | null }>("menu", (m) => {
    const cur = selectedRowRef.current;
    switch (m.action) {
      case "filter":
        if (m.value && FILTERS.includes(m.value as Filter)) setFilter(m.value as Filter);
        break;
      case "tab":
        if (m.value && TABS.includes(m.value as Tab)) setTab(m.value as Tab);
        break;
      case "find":
        if (tabRef.current === "history") setTab("cpu");
        requestAnimationFrame(() => searchRef.current?.focus());
        break;
      case "alerts":
        setAlertsOpen(true);
        break;
      case "proc:quit":
        quit(cur);
        break;
      case "proc:inspect":
        inspect(cur);
        break;
      case "proc:sample":
        if (cur) api.openInspector(cur.pid, cur.name).catch(() => {});
        break;
      default:
        if (m.action.startsWith("proc:signal:") && cur) {
          api.sendSignal(cur.pid, Number(m.action.slice("proc:signal:".length))).catch(() => {});
        }
    }
  });
  const selectedRowRef = useRef(selectedRow);
  selectedRowRef.current = selectedRow;
  const tabRef = useRef(tab);
  tabRef.current = tab;

  const onSort = (id: string) => {
    if (tab === "history") return;
    const col = COLUMNS[tab].find((c) => c.id === id)!;
    setSort((s) => ({ ...s, [tab]: s[tab].id === id ? { id, desc: !s[tab].desc } : { id, desc: col.desc } }));
  };

  const onToggle = (pid: number) =>
    setCollapsed((c) => {
      const n = new Set(c);
      if (n.has(pid)) n.delete(pid);
      else n.add(pid);
      return n;
    });

  const installHelper = async () => {
    setInstalling(true);
    try {
      await api.helperInstall();
    } catch {
      /* the user cancelled the password prompt */
    } finally {
      setInstalling(false);
    }
  };

  const showNotice = !!live && live.hidden > 0 && !live.helperConnected && !noticeHidden && tab !== "history";
  const [updateHidden, setUpdateHidden] = useState(false);
  const showUpdate = !!live?.helperOutdated && !updateHidden && tab !== "history";
  const [appUpdate, setAppUpdate] = useState<UpdateStatus | null>(null);
  const [appUpdateHidden, setAppUpdateHidden] = useState<string | null>(null);
  const [appUpdateError, setAppUpdateError] = useState<string | null>(null);
  useEffect(() => {
    api.updateStatus().then(setAppUpdate).catch(() => {});
  }, []);
  useTauriEvent<UpdateStatus>("update", setAppUpdate);
  const newVersion = appUpdate?.available?.version;
  const showAppUpdate = !!newVersion && appUpdateHidden !== newVersion;
  const installAppUpdate = async () => {
    setAppUpdateError(null);
    try {
      await api.installUpdate();
    } catch (e) {
      setAppUpdateError(String(e));
    }
  };

  return (
    <div className="window">
      <Toolbar
        tab={tab}
        onTab={setTab}
        filter={filter}
        search={search}
        onSearch={setSearch}
        searchRef={searchRef}
        canAct={!!selectedRow}
        onStop={() => quit(selectedRow)}
        onInfo={() => inspect(selectedRow)}
        onMore={() => more(selectedRow)}
        alertsOpen={alertsOpen}
        onAlertsOpen={setAlertsOpen}
        unread={live?.unreadAlerts ?? 0}
      />

      {showNotice ? (
        <div className="notice" role="status">
          <span>
            Usage for <span className="num">{live!.hidden}</span> processes owned by the system or other users is hidden. Vigil needs its helper to read them.
          </span>
          <button type="button" className="push small primary" disabled={installing} onClick={installHelper}>
            {installing ? "Installing…" : "Install Helper…"}
          </button>
          <button
            type="button"
            className="push small"
            onClick={() => {
              setNoticeHidden(true);
              store("helper-notice", "hidden");
            }}
          >
            Not Now
          </button>
        </div>
      ) : null}

      {showAppUpdate ? (
        <div className="notice" role="status">
          <span>{appUpdateError ? `The update didn’t install: ${appUpdateError}` : `Vigil ${newVersion} is available. You have ${appUpdate!.current}.`}</span>
          <button type="button" className="push small primary" disabled={appUpdate!.installing} onClick={installAppUpdate}>
            {appUpdate!.installing ? "Installing…" : "Install and Relaunch"}
          </button>
          <button type="button" className="push small" onClick={() => setAppUpdateHidden(newVersion!)}>
            Not Now
          </button>
        </div>
      ) : null}

      {showUpdate ? (
        <div className="notice" role="status">
          <span>A newer helper comes with this version of Vigil. Update it to get its latest fixes.</span>
          <button type="button" className="push small primary" disabled={installing} onClick={installHelper}>
            {installing ? "Updating…" : "Update Helper…"}
          </button>
          <button type="button" className="push small" onClick={() => setUpdateHidden(true)}>
            Not Now
          </button>
        </div>
      ) : null}

      {!live ? (
        <main className="loading" aria-busy>
          <span className="spinner" aria-hidden />
          <span className="secondary">Reading processes…</span>
        </main>
      ) : tab === "history" ? (
        <main className="content">
          <HistoryView />
        </main>
      ) : (
        <main className="content">
          <ProcessTable
            live={live}
            rows={rows}
            columns={COLUMNS[tab]}
            sortId={sort[tab].id}
            sortDesc={sort[tab].desc}
            onSort={onSort}
            selected={selected}
            onSelect={setSelected}
            onOpen={(r) => inspect(r)}
            onToggle={onToggle}
            tree={filter === "tree"}
            emptyText={search ? `No processes match “${search}”.` : "No processes."}
          />
          <BottomPanel tab={tab} live={live} />
        </main>
      )}
    </div>
  );
}
