import { memo } from "react";

export interface Series {
  values: (number | null)[];
  color: string;
}

interface Props {
  /** Stacked bottom to top. */
  series: Series[];
  /** Fixed top of the scale, or "auto" for the largest stacked value. */
  max: number | "auto";
  /** Number of slots on the x axis; newer values are on the right. */
  slots?: number;
  label: string;
  /** Mirror the second series below the middle line (Activity Monitor's disk and network graphs). */
  mirrored?: boolean;
  /** Per-point colors (used by the memory pressure graph). */
  pointColors?: string[];
  height?: number;
}

const W = 300;

/** A small live graph in the style of Activity Monitor's bottom panel. */
export const Graph = memo(function Graph({ series, max, slots = 120, label, mirrored, pointColors, height = 92 }: Props) {
  const H = height;
  const n = Math.max(...series.map((s) => s.values.length), 0);
  const step = W / (slots - 1);
  const x0 = W - (n - 1) * step;
  const stacked: number[][] = [];
  for (let i = 0; i < series.length; i++) {
    stacked.push(series[i].values.map((v, j) => (v ?? 0) + (mirrored || i === 0 ? 0 : stacked[i - 1][j] ?? 0)));
  }
  let top = typeof max === "number" ? max : 0;
  if (max === "auto") {
    for (const s of stacked) for (const v of s) top = Math.max(top, v);
    top = niceCeil(top);
  }
  top = top || 1;

  const yFor = (v: number, half: "up" | "down" | "full") => {
    if (half === "full") return H - (Math.min(v, top) / top) * H;
    const mid = H / 2;
    const h = (Math.min(v, top) / top) * mid;
    return half === "up" ? mid - h : mid + h;
  };

  const paths = series.map((s, i) => {
    const half = mirrored ? (i === 0 ? "up" : "down") : "full";
    const base = mirrored ? H / 2 : H;
    const upper = stacked[i];
    const lower = mirrored || i === 0 ? null : stacked[i - 1];
    if (upper.length === 0) return null;
    let d = "";
    upper.forEach((v, j) => {
      d += `${j === 0 ? "M" : "L"}${(x0 + j * step).toFixed(1)},${yFor(v, half).toFixed(1)}`;
    });
    if (lower) {
      for (let j = lower.length - 1; j >= 0; j--) d += `L${(x0 + j * step).toFixed(1)},${yFor(lower[j], half).toFixed(1)}`;
    } else {
      d += `L${(x0 + (upper.length - 1) * step).toFixed(1)},${base}L${x0.toFixed(1)},${base}`;
    }
    d += "Z";
    return <path key={i} d={d} fill={s.color} fillOpacity={0.85} stroke={s.color} strokeWidth={1} vectorEffect="non-scaling-stroke" />;
  });

  return (
    <svg className="graph" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={label} style={{ height: H }}>
      {[0.25, 0.5, 0.75].map((g) => (
        <line key={g} x1={0} x2={W} y1={H * g} y2={H * g} stroke="var(--graph-grid)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
      ))}
      {pointColors
        ? series[0]?.values.map((v, j) => {
            const y = yFor(v ?? 0, "full");
            return <rect key={j} x={x0 + j * step - step / 2} y={y} width={step + 0.5} height={H - y} fill={pointColors[j] ?? series[0].color} />;
          })
        : paths}
    </svg>
  );
});

/** Rounds up to 1, 2 or 5 times a power of ten. */
export function niceCeil(v: number): number {
  if (v <= 0) return 0;
  const p = Math.pow(10, Math.floor(Math.log10(v)));
  for (const m of [1, 2, 5, 10]) if (v <= m * p) return m * p;
  return 10 * p;
}
