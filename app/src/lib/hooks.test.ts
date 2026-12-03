import { describe, expect, it, vi } from "vitest";
import { createLiveStore } from "./hooks";
import type { Live, Tick } from "./types";

const tick = (at: number) => ({ at }) as Tick;
const live = (at: number) => ({ at }) as Live;

function setup(opts: { visible?: boolean; pulled?: number } = {}) {
  let visible = opts.visible ?? true;
  let emitTick: (t: Tick) => void = () => {};
  let push: (l: Live) => void = () => {};
  let show: () => void = () => {};
  const watch = vi.fn((_on: boolean) => Promise.resolve());
  const pull = vi.fn(() => Promise.resolve(opts.pulled != null ? live(opts.pulled) : null));
  const store = createLiveStore({
    live: pull,
    recentTicks: () => Promise.resolve([]),
    watch,
    onTick: (f) => (emitTick = f),
    onLive: (f) => (push = f),
    onVisible: (f) => (show = f),
    visible: () => visible,
  });
  return {
    store,
    watch,
    pull,
    tick: (at: number) => emitTick(tick(at)),
    push: (at: number) => push(live(at)),
    setVisible: (v: boolean) => {
      visible = v;
      show();
    },
    flush: () => new Promise((r) => setTimeout(r, 0)),
  };
}

describe("live store", () => {
  it("never asks for the full update when only ticks are read", () => {
    const t = setup();
    t.store.subscribeTicks(() => {});
    t.tick(1);
    t.tick(2);
    expect(t.watch).not.toHaveBeenCalled();
    expect(t.pull).not.toHaveBeenCalled();
    expect(t.store.ticks().map((x) => x.at)).toEqual([1, 2]);
  });

  it("watches while a reader is visible, and pulls once to fill the page", async () => {
    const t = setup({ pulled: 5 });
    const off = t.store.subscribeLive(() => {});
    t.store.subscribeLive(() => {});
    expect(t.watch.mock.calls).toEqual([[true]]);
    expect(t.pull).toHaveBeenCalledTimes(1);
    await t.flush();
    expect(t.store.live()?.at).toBe(5);
    t.push(7);
    expect(t.store.live()?.at).toBe(7);
    off();
    expect(t.watch.mock.calls).toEqual([[true]]);
  });

  it("stops watching while hidden and catches up when shown", async () => {
    const t = setup({ pulled: 3 });
    t.store.subscribeLive(() => {});
    t.setVisible(false);
    expect(t.watch.mock.calls).toEqual([[true], [false]]);
    t.push(9); // already on its way when the page was hidden
    expect(t.store.live()).toBeNull();
    t.setVisible(true);
    expect(t.watch.mock.calls).toEqual([[true], [false], [true]]);
    expect(t.pull).toHaveBeenCalledTimes(2);
  });

  it("stops watching when the last reader leaves", () => {
    const t = setup();
    const off = t.store.subscribeLive(() => {});
    off();
    expect(t.watch.mock.calls).toEqual([[true], [false]]);
  });

  it("doesn't start watching from a hidden page", () => {
    const t = setup({ visible: false });
    t.store.subscribeLive(() => {});
    expect(t.watch).not.toHaveBeenCalled();
    expect(t.pull).not.toHaveBeenCalled();
  });

  it("ignores a pull that answers after a newer push", async () => {
    const t = setup({ pulled: 1 });
    t.store.subscribeLive(() => {});
    t.push(2);
    await t.flush();
    expect(t.store.live()?.at).toBe(2);
  });

  it("keeps the last 300 ticks", () => {
    const t = setup();
    t.store.subscribeTicks(() => {});
    for (let i = 0; i < 310; i++) t.tick(i);
    const ticks = t.store.ticks();
    expect(ticks.length).toBe(300);
    expect(ticks[0].at).toBe(10);
    expect(ticks.at(-1)?.at).toBe(309);
  });
});
