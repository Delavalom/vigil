import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, useSyncExternalStore } from "react";
import { api } from "./api";
import type { Live, Tick } from "./types";

const MAX_TICKS = 300;

/** One shared subscription to the backend's `live` event. */
const store = (() => {
  let live: Live | null = null;
  let ticks: Tick[] = [];
  const subs = new Set<() => void>();
  let started = false;
  const notify = () => subs.forEach((f) => f());
  const start = () => {
    if (started) return;
    started = true;
    api.live().then((l) => {
      if (l && !live) {
        live = l;
        notify();
      }
    });
    api.recentTicks().then((t) => {
      if (ticks.length === 0) {
        ticks = t;
        notify();
      }
    });
    listen<[Live, Tick]>("live", (e) => {
      const [l, t] = e.payload;
      live = l;
      ticks = ticks.length >= MAX_TICKS ? [...ticks.slice(1), t] : [...ticks, t];
      notify();
    });
  };
  return {
    subscribe(f: () => void) {
      start();
      subs.add(f);
      return () => subs.delete(f);
    },
    live: () => live,
    ticks: () => ticks,
  };
})();

export function useLive(): Live | null {
  return useSyncExternalStore(store.subscribe, store.live);
}

export function useTicks(): Tick[] {
  return useSyncExternalStore(store.subscribe, store.ticks);
}

/** Calls an async loader whenever `deps` change; keeps the last good value. */
export function useAsync<T>(load: () => Promise<T>, deps: unknown[]): { value: T | undefined; error: string | null; reload: () => void } {
  const [value, setValue] = useState<T>();
  const [error, setError] = useState<string | null>(null);
  const [n, setN] = useState(0);
  useEffect(() => {
    let alive = true;
    load()
      .then((v) => {
        if (alive) {
          setValue(v);
          setError(null);
        }
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, n]);
  return { value, error, reload: () => setN((x) => x + 1) };
}

/** Listens to a Tauri event for the life of the component. */
export function useTauriEvent<T>(name: string, handler: (payload: T) => void) {
  useEffect(() => {
    let off: (() => void) | undefined;
    let alive = true;
    listen<T>(name, (e) => handler(e.payload)).then((f) => {
      if (alive) off = f;
      else f();
    });
    return () => {
      alive = false;
      off?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [name]);
}
