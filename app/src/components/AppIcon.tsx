import { memo, useEffect, useState } from "react";
import { api } from "../lib/api";

const cache = new Map<string, Promise<string | null>>();

export function bundleOf(path: string | null): string | null {
  if (!path) return null;
  const i = path.indexOf(".app/Contents/");
  return i >= 0 ? path.slice(0, i + 4) : null;
}

/** The app's Finder icon; apps only, like Activity Monitor. */
export const AppIcon = memo(function AppIcon({ path, size = 16 }: { path: string | null; size?: number }) {
  const bundle = bundleOf(path);
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!bundle) return;
    let p = cache.get(bundle);
    if (!p) {
      p = api.appIcon(bundle);
      cache.set(bundle, p);
    }
    let alive = true;
    p.then((u) => alive && setUrl(u));
    return () => {
      alive = false;
    };
  }, [bundle]);
  return (
    <span className="app-icon" style={{ width: size, height: size }} aria-hidden>
      {bundle && url ? <img src={url} width={size} height={size} alt="" draggable={false} /> : null}
    </span>
  );
});
