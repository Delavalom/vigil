import { useEffect, useState } from "react";
import { api } from "../lib/api";

interface Glyph {
  w: number;
  h: number;
  url: string;
}

const cache = new Map<string, Promise<Glyph | null>>();

function load(name: string, size: number, weight: number): Promise<Glyph | null> {
  const key = `${name}|${size}|${weight}`;
  let p = cache.get(key);
  if (!p) {
    p = api.symbol(name, size, weight).then((s) => {
      if (!s) return null;
      const [w, h, b64] = s.split("|");
      return { w: Number(w), h: Number(h), url: `url(data:image/png;base64,${b64})` };
    });
    cache.set(key, p);
  }
  return p;
}

/** NSFontWeight values. */
export const Weight = { regular: 0, medium: 0.23, semibold: 0.3, bold: 0.4 } as const;

/**
 * A real SF Symbol, rendered by AppKit and drawn as a mask so it takes
 * `currentColor` like text.
 */
export function Symbol({ name, size = 15, weight = Weight.regular, label }: { name: string; size?: number; weight?: number; label?: string }) {
  const [g, setG] = useState<Glyph | null>(null);
  useEffect(() => {
    let alive = true;
    load(name, size, weight).then((x) => alive && setG(x));
    return () => {
      alive = false;
    };
  }, [name, size, weight]);
  const style = g
    ? { width: g.w, height: g.h, WebkitMaskImage: g.url, maskImage: g.url }
    : { width: size, height: size, opacity: 0 };
  return <span className="sym" style={style} role={label ? "img" : undefined} aria-label={label} aria-hidden={label ? undefined : true} />;
}
