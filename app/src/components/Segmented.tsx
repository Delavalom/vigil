import { useRef } from "react";

export interface Segment<T extends string> {
  id: T;
  label: string;
}

/**
 * A macOS 26 segmented control: a glass capsule with the selected segment
 * drawn as a raised pill. Arrow keys move between segments (radio-group
 * semantics).
 */
export function Segmented<T extends string>({
  items,
  value,
  onChange,
  label,
  size = "large",
}: {
  items: Segment<T>[];
  value: T;
  onChange: (v: T) => void;
  label: string;
  size?: "large" | "small";
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const onKey = (e: React.KeyboardEvent, i: number) => {
    const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const next = (i + d + items.length) % items.length;
    onChange(items[next].id);
    refs.current[next]?.focus();
  };
  return (
    <div className={`segmented ${size} glass`} role="radiogroup" aria-label={label}>
      {items.map((it, i) => {
        const on = it.id === value;
        return (
          <button
            key={it.id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={on}
            tabIndex={on ? 0 : -1}
            className={on ? "seg on" : "seg"}
            onPointerDown={() => onChange(it.id)}
            onKeyDown={(e) => onKey(e, i)}
          >
            {it.label}
          </button>
        );
      })}
    </div>
  );
}
