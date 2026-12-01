import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Column } from "../lib/columns";
import { canRelaunch } from "../lib/filters";
import type { TreeRow } from "../lib/tree";
import type { Live, ProcessRow } from "../lib/types";
import { AppIcon } from "./AppIcon";
import { Symbol, Weight } from "./Symbol";

const ROW_H = 24;
const OVERSCAN = 8;

interface Props {
  live: Live;
  rows: TreeRow[];
  columns: Column[];
  sortId: string;
  sortDesc: boolean;
  onSort: (id: string) => void;
  selected: number | null;
  onSelect: (pid: number | null) => void;
  onOpen: (r: ProcessRow) => void;
  onToggle: (pid: number) => void;
  tree: boolean;
  emptyText: string;
}

function template(columns: Column[]) {
  return columns.map((c) => (c.width ? `${c.width}px` : "minmax(200px, 1fr)")).join(" ");
}

/**
 * The process list: an NSTableView look-alike with sortable headers,
 * alternating rows, keyboard selection and virtual scrolling.
 */
export function ProcessTable(p: Props) {
  const { rows, columns, selected, onSelect } = p;
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewH, setViewH] = useState(600);
  const [focused, setFocused] = useState(false);
  const cols = template(columns);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setViewH(el.clientHeight));
    ro.observe(el);
    setViewH(el.clientHeight);
    return () => ro.disconnect();
  }, []);

  const index = useMemo(() => rows.findIndex((r) => r.row.pid === selected), [rows, selected]);

  const reveal = useCallback(
    (i: number) => {
      const el = scroller.current;
      if (!el) return;
      const top = i * ROW_H;
      const headerH = ROW_H;
      if (top < el.scrollTop) el.scrollTop = top;
      else if (top + ROW_H > el.scrollTop + el.clientHeight - headerH) el.scrollTop = top + ROW_H - el.clientHeight + headerH;
    },
    [],
  );

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!rows.length) return;
    const page = Math.max(1, Math.floor(viewH / ROW_H) - 2);
    let next = index;
    switch (e.key) {
      case "ArrowDown":
        next = index < 0 ? 0 : Math.min(rows.length - 1, index + 1);
        break;
      case "ArrowUp":
        next = index < 0 ? 0 : Math.max(0, index - 1);
        break;
      case "PageDown":
        next = Math.min(rows.length - 1, Math.max(0, index) + page);
        break;
      case "PageUp":
        next = Math.max(0, index - page);
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = rows.length - 1;
        break;
      case "ArrowRight":
      case "ArrowLeft":
        if (p.tree && index >= 0 && rows[index].hasChildren && rows[index].expanded === (e.key === "ArrowLeft")) {
          p.onToggle(rows[index].row.pid);
        }
        e.preventDefault();
        return;
      case "Enter":
        if (index >= 0) p.onOpen(rows[index].row);
        e.preventDefault();
        return;
      case "Escape":
        onSelect(null);
        return;
      default:
        return;
    }
    e.preventDefault();
    onSelect(rows[next].row.pid);
    reveal(next);
  };

  const first = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
  const last = Math.min(rows.length, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN);
  const slice = rows.slice(first, last);

  return (
    <div
      ref={scroller}
      className={`table ${focused ? "focused" : ""}`}
      role="grid"
      aria-label="Processes"
      aria-rowcount={rows.length + 1}
      aria-multiselectable={false}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onFocus={() => setFocused(true)}
      onBlur={() => setFocused(false)}
      onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
    >
      <div className="thead" role="row" aria-rowindex={1} style={{ gridTemplateColumns: cols }}>
        {columns.map((c) => {
          const on = c.id === p.sortId;
          return (
            <div
              key={c.id}
              role="columnheader"
              aria-sort={on ? (p.sortDesc ? "descending" : "ascending") : "none"}
              className={`th ${c.align} ${on ? "sorted" : ""}`}
              title={c.help}
              onClick={() => p.onSort(c.id)}
            >
              <span className="th-label">{c.title}</span>
              {on ? <Symbol name={p.sortDesc ? "chevron.down" : "chevron.up"} size={9} weight={Weight.semibold} /> : null}
            </div>
          );
        })}
      </div>
      <div className="tbody" style={{ height: rows.length * ROW_H }}>
        {slice.map((tr, k) => {
          const i = first + k;
          return (
            <Row
              key={tr.row.pid}
              tr={tr}
              i={i}
              live={p.live}
              columns={columns}
              cols={cols}
              selected={tr.row.pid === selected}
              tree={p.tree}
              onSelect={onSelect}
              onOpen={p.onOpen}
              onToggle={p.onToggle}
            />
          );
        })}
        {rows.length === 0 ? <div className="empty">{p.emptyText}</div> : null}
      </div>
    </div>
  );
}

interface RowProps {
  tr: TreeRow;
  i: number;
  live: Live;
  columns: Column[];
  cols: string;
  selected: boolean;
  tree: boolean;
  onSelect: (pid: number) => void;
  onOpen: (r: ProcessRow) => void;
  onToggle: (pid: number) => void;
}

const Row = memo(function Row({ tr, i, live, columns, cols, selected, tree, onSelect, onOpen, onToggle }: RowProps) {
  const r = tr.row;
  const isApp = canRelaunch(r.path);
  return (
    <div
      role="row"
      aria-rowindex={i + 2}
      aria-selected={selected}
      className={`tr ${i % 2 ? "alt" : ""} ${selected ? "sel" : ""} ${r.full ? "" : "hidden-usage"}`}
      style={{ gridTemplateColumns: cols, transform: `translateY(${i * ROW_H}px)` }}
      onPointerDown={(e) => {
        if (e.button === 0 || e.button === 2) onSelect(r.pid);
      }}
      onDoubleClick={() => onOpen(r)}
      onContextMenu={(e) => {
        e.preventDefault();
        onSelect(r.pid);
        import("../lib/api").then(({ api }) => api.contextMenu(r.pid, r.name, isApp, r.path));
      }}
    >
      {columns.map((c) =>
        c.id === "name" ? (
          <div key="name" role="gridcell" className="td name" style={tree ? { paddingLeft: 6 + tr.depth * 16 } : undefined}>
            {tree ? (
              <button
                type="button"
                className={`disclosure ${tr.hasChildren ? "" : "none"} ${tr.expanded ? "open" : ""}`}
                aria-label={tr.expanded ? "Collapse" : "Expand"}
                tabIndex={-1}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={() => tr.hasChildren && onToggle(r.pid)}
              >
                {tr.hasChildren ? <Symbol name="chevron.right" size={9} weight={Weight.bold} /> : null}
              </button>
            ) : null}
            <AppIcon path={r.path} />
            <span className="name-text">{r.name}</span>
            {r.preventingSleep && c.id === "name" ? null : null}
          </div>
        ) : (
          <div key={c.id} role="gridcell" className={`td ${c.align} num`}>
            {c.text(r, live)}
          </div>
        ),
      )}
    </div>
  );
});
