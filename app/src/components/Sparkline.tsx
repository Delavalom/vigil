import { memo } from "react";
import { niceCeil } from "./Graph";

interface Props {
  values: (number | null)[];
  color: string;
  /** Fixed top of the scale; by default the largest value, rounded up. */
  max?: number;
  height?: number;
  label: string;
}

const W = 300;

/** A small area chart of the last few minutes, for the Overview cards. */
export const Sparkline = memo(function Sparkline({ values, color, max, height = 36, label }: Props) {
  const H = height;
  const pts = values.map((v) => v ?? 0);
  let topV = max ?? 0;
  if (max == null) for (const v of pts) topV = Math.max(topV, v);
  topV = max ?? (niceCeil(topV) || 1);
  if (pts.length < 2) {
    return <svg className="spark" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" style={{ height: H }} role="img" aria-label={label} />;
  }
  const step = W / (pts.length - 1);
  const y = (v: number) => H - 1 - (Math.min(v, topV) / topV) * (H - 3);
  const line = pts.map((v, i) => `${i ? "L" : "M"}${(i * step).toFixed(1)},${y(v).toFixed(1)}`).join("");
  return (
    <svg className="spark" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" style={{ height: H }} role="img" aria-label={label}>
      <path d={`${line}L${W},${H}L0,${H}Z`} fill={color} fillOpacity={0.16} />
      <path d={line} fill="none" stroke={color} strokeWidth={1.5} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />
    </svg>
  );
});
