import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, useSyncExternalStore } from "react";
import { api } from "./api";
import type { Live, Tick } from "./types";

const MAX_TICKS = 300;

/**
 * One shared subscription to the backend.
 *
 * Every window gets the small `tick` event. The full `Live` update (every
 * process row, a few hundred KB of JSON) is pushed only while this page has a
 * component reading it and is visible: the store tells the backend with
 * `watchLive`. A hidden or covered window, the inspector (which needs only the
 * clock) and the settings window never receive it. One pull fills the page when
 * it starts watching, so it doesn't wait for the next tick.
 */
export function createLiveStore(deps: {
  live: () => Promise<Live | null>;
  recentTicks: () => Promise<Tick[]>;
  watch: (on: boolean) => Promise<void>;
  onTick: (f: (t: Tick) => void) => void;
  onLive: (f: (l: Live) => void) => void;
  onVisible: (f: () => void) => void;
  visible: () => boolean;
}) {
  let live: Live | null = null;
  let ticks: Tick[] = [];
  const tickSubs = new Set<() => void>();
  const liveSubs = new Set<() => void>();
  let started = false;
  let watching = false;

  const setLive = (l: Live) => {
    if (live && l.at < live.at) return; // a late pull must not undo a newer push
    live = l;
    liveSubs.forEach((f) => f());
  };

  const sync = () => {
    const want = liveSubs.size > 0 && deps.visible();
    if (want === watching) return;
    watching = want;
    deps.watch(want).catch(() => {});
    if (want) {
      deps
        .live()
        .then((l) => l && setLive(l))
        .catch(() => {});
    }
  };

  const start = () => {
    if (started) return;
    started = true;
    deps.recentTicks().then((t) => {
      if (ticks.length === 0) {
        ticks = t.slice(-MAX_TICKS);
        tickSubs.forEach((f) => f());
      }
    });
    deps.onTick((t) => {
      // A new array (the snapshot must change), with one copy per tick.
      const next = ticks.slice(ticks.length >= MAX_TICKS ? 1 : 0);
      next.push(t);
      ticks = next;
      tickSubs.forEach((f) => f());
    });
    deps.onLive((l) => watching && setLive(l));
    deps.onVisible(sync);
  };

  return {
    subscribeLive(f: () => void) {
      start();
      liveSubs.add(f);
      sync();
      return () => {
        liveSubs.delete(f);
        sync();
      };
    },
    subscribeTicks(f: () => void) {
      start();
      tickSubs.add(f);
      return () => {
        tickSubs.delete(f);
      };
    },
    live: () => live,
    ticks: () => ticks,
  };
}

const store = createLiveStore({
  live: api.live,
  recentTicks: api.recentTicks,
  watch: api.watchLive,
  onTick: (f) => {
    listen<Tick>("tick", (e) => f(e.payload));
  },
  onLive: (f) => {
    listen<Live>("live", (e) => f(e.payload));
  },
  onVisible: (f) => document.addEventListener("visibilitychange", f),
  visible: () => document.visibilityState === "visible",
});

/** The latest full update. Pushed each tick while the page is visible. */
export function useLive(): Live | null {
  return useSyncExternalStore(store.subscribeLive, store.live);
}

/** The last few minutes of system totals, one per tick. */
export function useTicks(): Tick[] {
  return useSyncExternalStore(store.subscribeTicks, store.ticks);
}

/** Time of the latest tick (Unix seconds), or 0 before the first. */
export function useTickAt(): number {
  return useSyncExternalStore(store.subscribeTicks, () => store.ticks().at(-1)?.at ?? 0);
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
