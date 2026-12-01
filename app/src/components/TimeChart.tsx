import { memo, useRef, useState } from "react";
import { clock } from "../lib/format";
import { niceCeil } from "./Graph";

export interface TimeSeries {
  label: string;
  color: string;
  points: { at: number; v: number | null }[];
}

interface Props {
  title: string;
  unit: (v: number) => string;
  series: TimeSeries[];
  from: number;
  to: number;
  max?: number;
  cursor: number | null;
  onCursor: (at: number | null) => void;
  onPick: (at: number) => void;
  /** Shaded stretches (insights), drawn behind the lines. */
  marks?: { from: number; to: number; color: string }[];
}

const W = 600;
const H = 96;

/** A history chart on a real time axis, with a shared hover cursor. */
export const TimeChart = memo(function TimeChart(p: Props) {
  const ref = useRef<SVGSVGElement>(null);
  const [hover, setHover] = useState(false);
  const span = Math.max(1, p.to - p.from);
  const x = (at: number) => ((at - p.from) / span) * W;
  let top = p.max ?? 0;
  if (p.max == null) for (const s of p.series) for (const pt of s.points) if (pt.v != null) top = Math.max(top, pt.v);
  top = p.max ?? (niceCeil(top) || 1);
  const y = (v: number) => H - (Math.min(v, top) / top) * (H - 4);

  const path = (s: TimeSeries) => {
    let d = "";
    let pen = false;
    let prevAt = 0;
    const gap = span / 60;
    for (const pt of s.points) {
      if (pt.v == null || (pen && pt.at - prevAt > gap * 3)) {
        pen = false;
        if (pt.v == null) continue;
      }
      d += `${pen ? "L" : "M"}${x(pt.at).toFixed(1)},${y(pt.v).toFixed(1)}`;
      pen = true;
      prevAt = pt.at;
    }
    return d;
  };

  const atFromEvent = (e: React.PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    return p.from + ((e.clientX - r.left) / r.width) * span;
  };

  const valueAt = (s: TimeSeries, at: number) => {
    let best: { at: number; v: number | null } | null = null;
    for (const pt of s.points) if (!best || Math.abs(pt.at - at) < Math.abs(best.at - at)) best = pt;
    return best && Math.abs(best.at - at) < span / 40 ? best.v : null;
  };

  return (
    <figure className="tchart">
      <figcaption>
        <span className="tchart-title">{p.title}</span>
        {p.series.map((s) => {
          const v = p.cursor != null ? valueAt(s, p.cursor) : (s.points.at(-1)?.v ?? null);
          return (
            <span key={s.label} className="tchart-legend num" style={{ color: s.color }}>
              {s.label} {v == null ? "–" : p.unit(v)}
            </span>
          );
        })}
      </figcaption>
      <svg
        ref={ref}
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        role="img"
        aria-label={`${p.title} from ${clock(p.from)} to ${clock(p.to)}`}
        onPointerMove={(e) => p.onCursor(atFromEvent(e))}
        onPointerEnter={() => setHover(true)}
        onPointerLeave={() => {
          setHover(false);
          p.onCursor(null);
        }}
        onPointerDown={(e) => p.onPick(atFromEvent(e))}
      >
        {[0.25, 0.5, 0.75].map((g) => (
          <line key={g} x1={0} x2={W} y1={H * g} y2={H * g} stroke="var(--graph-grid)" vectorEffect="non-scaling-stroke" />
        ))}
        {p.marks?.map((m, i) => (
          <rect key={i} x={x(m.from)} width={Math.max(2, x(m.to) - x(m.from))} y={0} height={H} fill={m.color} opacity={0.14} />
        ))}
        {p.series.map((s) => (
          <path key={s.label} d={path(s)} fill="none" stroke={s.color} strokeWidth={1.5} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />
        ))}
        {p.cursor != null ? (
          <line x1={x(p.cursor)} x2={x(p.cursor)} y1={0} y2={H} stroke="var(--label-2)" strokeWidth={1} vectorEffect="non-scaling-stroke" opacity={hover ? 1 : 0.6} />
        ) : null}
      </svg>
      <span className="tchart-top num">{p.unit(top)}</span>
    </figure>
  );
});
