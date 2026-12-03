# Memory

Where Vigil's memory went in 0.4.0, what changed, and how to measure it again.
Measured 2026-12-03 on an M1 Pro (16 GB, macOS 26.6), default 2 s updates.

## How to measure

- **Footprint per process.** Vigil's memory is split across its own process and three WebKit
  helpers (WebContent, GPU, Networking). The helpers belong to launchd, so find them with
  `responsibility_get_pid_responsible_for_pid` (libsystem) and read each one with
  `footprint --noCategories -p <pid>`. Sample every 30 s.
- **What grows in Vigil's process.** Run `heap <pid>` twice a few minutes apart and diff the
  class table. `footprint -p <pid>` (with categories) separates malloc from
  "Owned physical footprint (unmapped)", which is memory Vigil handed to WebKit.
- **The page.** WebContent can't be attached to. Its `footprint` categories show graphics
  versus WebKit malloc. Its CPU time shows whether it is rendering (a covered window idles).
- **The guard.** `VIGIL_SELF_TEST=<dir> VIGIL_SELF_TEST_SOAK=<minutes>` runs the self-test,
  then soaks on the Overview and fails if the total grows more than 25 MB (see the README).
- Two builds only compare fairly when they run **at the same time**: the same build measured an
  hour apart differed by 80 MB in WebContent because of the Mac's memory pressure.

## What was wrong

| Suspect | Finding |
| --- | --- |
| Objects never released in the collector thread | **Leak.** `NSWorkspace.runningApplications` autoreleases a new `NSRunningApplication` per app on every call. The collector thread never returns to a run loop, so nothing drained them: +61,377 `NSRunningApplication`, +61,377 `NSLock`, +46k `CFString`, +18k `LSASN` in 29.5 minutes (16.5 MB of malloc). This was the steady growth of Vigil's process (+0.6 MB/min). |
| Full `live` update to every window, every tick | **Waste.** About 400 KB of JSON, evaluated as script in every window that listened: also while hidden, covered or closed to the menu bar. A hidden window kept its WebContent (80–110 MB) and GPU process busy. |
| Window kept alive when closed to the menu bar | **Waste.** Closing hid the window, so its page (80–140 MB) and GPU process (15–40 MB) stayed. |
| Per-pid state for exited processes | Ruled out: the sampler, the alert engine and NetworkStatistics all prune dead pids. |
| IOReport, SMC, HID, NetworkStatistics, nettop, helper | Ruled out: each sampler alone, 900 iterations in a loop (≈30 minutes of ticks), grew under 0.7 MB. |
| SQLite cache, 12 h power and recent apps | Ruled out: Vigil's whole live heap after the fix is 13 MB. |
| 300-tick array copied per tick | Negligible (2.4 KB per tick). Now one copy instead of two. |

## What changed

1. The collector runs each tick inside an autorelease pool.
2. Every window gets only the small `tick` event. A page asks for the full update with
   `watch_live` while it is visible and shows it, and pulls it once when it starts watching.
   The Inspector uses the tick clock and never receives it.
3. With the menu bar icon on, closing the main window closes it for real. The tray, the Dock
   icon, the menus and notifications build it again, passing their action in the URL.

Tried and dropped, with numbers:

- **Pulling `live` over IPC instead of pushing it.** Each response is shared memory that Vigil
  owns until the page's JavaScript collects it, and an idle page never collects:
  +1 region (~0.4 MB) per tick, 201 regions (76 MB) after 7 minutes.
- **Leaving null fields out of the JSON.** It cut a tick from 408 KB to 287 KB. Run side by side
  with nulls kept, it did not lower WebContent (85 MB against 58 MB), so it isn't worth the
  type churn.

## Before and after

Footprint in MB, the mean of the samples within a minute of each time.

| Build, state | Time | Vigil | WebContent | GPU | Networking | Total |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0.4.0, window open | launch | 40 | 104 | 29 | 7 | 180 |
| 0.4.0, window open | 10 min | 55 | 124 | 26 | 7 | 213 |
| 0.4.0, window open | 60 min | 92 | 91 | 36 | 8 | 227 |
| 0.4.0, window closed to menu bar | 72 min | 102 | 83 | 24 | 8 | 215 |
| 0.4.0, window closed to menu bar | 92 min | 118 | 79 | 18 | 8 | 222 |
| fixed, window open but covered | launch | 38 | 46 | 16 | 6 | 106 |
| fixed, window open but covered | 10 min | 43 | 62 | 28 | 7 | 140 |
| fixed, window open but covered | 60 min | 40 | 61 | 22 | 7 | 131 |
| fixed, menu bar only | launch | 34 | 0 | 14 | 6 | 54 |
| fixed, menu bar only | 10 min | 42 | 0 | 0 | 7 | 49 |
| fixed, menu bar only | 60 min | 42 | 0 | 0 | 7 | 49 |

Growth of Vigil's own process after the first 10 minutes: 0.4.0 +0.62 MB/min with the window
open and +0.72 MB/min closed to the menu bar; fixed +0.04 and +0.06 MB/min.

Receiving every tick like 0.4.0 (visibility check forced on), run side by side with 0.4.0 for
30 minutes, 5-minute means:

| Build | 0–5 min Vigil / WebContent / total | 25–30 min Vigil / WebContent / total |
| --- | --- | --- |
| 0.4.0 | 48 / 88 / 173 | 66 / 86 / 181 |
| fixed | 40 / 82 / 158 | 42 / 85 / 169 |

So with a visible window the page costs about the same as before (it shows every process, every
tick), and Vigil's own process no longer grows.

## Not done yet

- The Inspector still asks for `inspect` every tick (the row, open files and an hour of memory
  history). Not measured; if it is large it holds shared memory like the pulled `live` did.
- WebContent is 50–90 MB while a window shows the Overview. In 0.4.0 about half of it was
  graphics (68 of 118 MB: compositing layers). Fewer layers or effects would lower it.
