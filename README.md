# Vigil

An Activity Monitor for macOS, written in Rust, that also remembers. It shows
what Activity Monitor shows (processes, CPU, memory, energy, disk, network,
GPU), keeps a 7-day history on disk, explains it in plain words ("Your Mac ran
hot from 2:05 to 3:40 PM; Xcode used 61% of the energy"), and warns you when an
app runs away, leaks memory, or heats the Mac, with Quit, Restart and Force Quit
right in the alert.

macOS 14 or later, Apple Silicon.

## Layout

| Path | What it is |
| --- | --- |
| `crates/vigil-core` | Process and system sampling: `proc_pid_rusage`, `proc_pidinfo`, sysctl, host statistics, IOKit disks, battery and sleep assertions, Energy Impact. |
| `crates/vigil-netstat` | Per-app network bytes and packets, from the NetworkStatistics framework, merged with `nettop` for sockets it can't see. |
| `crates/vigil-sensors` | Power (CPU, GPU, ANE, DRAM), GPU use and frequency through IOReport; temperatures and fans through the SMC and HID sensors; GPU time per process. |
| `crates/vigil-history` | The SQLite history (WAL, thinned to one row a minute after a day), plain-language insights, and the alert rules. |
| `crates/vigil-helper` | The privileged helper: a LaunchDaemon on a Unix socket that reads root and other users' processes and sends signals for Vigil's user only. |
| `app/src-tauri` | The Tauri app: background collector, commands, native menus, menu bar item, quit dialog, notifications with actions. |
| `app/src` | The React UI, styled after macOS 26: glass toolbar, NSTableView-style list, per-tab panels, History, alerts, Inspect and Settings windows. |

## Build and run

```sh
cargo test --workspace                     # Rust tests
cd app && pnpm install && pnpm test        # UI tests
cargo build --release -p vigil-helper && \
  cp ../target/release/vigil-helper src-tauri/binaries/vigil-helper-aarch64-apple-darwin
pnpm tauri build --bundles app             # target/release/bundle/macos/Vigil.app
```

`pnpm tauri dev` runs it unbundled. Notifications need the bundled app; unbundled
runs fall back to a plain banner.

To work on the UI in a browser, dump one real sample and start Vite with the
mock bridge:

```sh
cargo run --release -p vigil --example dump_live > app/dev/live.json
cd app && VIGIL_MOCK=1 pnpm dev            # http://localhost:1430
```

`app/dev/live.json` holds your process list, so it is git-ignored.

## Self-test

The bundled app can check itself and quit:

```sh
VIGIL_SELF_TEST=/tmp/vigil-check target/release/bundle/macos/Vigil.app/Contents/MacOS/vigil
```

It saves a PNG of every tab, the alerts popover, each Settings pane and the
Inspector in light and dark (WebKit's own snapshot, so no Screen Recording
permission is needed). It turns the menu bar icon, Open at login and the update
interval on and off and checks the real effect, then runs Restart, Quit (through
the same call the alert buttons make) and Force Quit on Calculator. If
Calculator is already open, it skips that part. `report.json` lists every result
and which data sources answered. Set `VIGIL_SELF_TEST_STAY=1` to keep the app
open afterwards.

## Release

```sh
scripts/release.sh          # Developer ID signing, hardened runtime, notarized app + DMG
scripts/release.sh --dev    # Apple Development signing only, to test the hardened runtime
```

It notarizes with the App Store Connect API key from `~/.asc/config.json`. It
needs a **Developer ID Application** certificate, and only the Account Holder
can make one: Xcode → Settings → Accounts → Manage Certificates → + → Developer ID
Application.

## The helper

macOS only lets an app read its own user's processes. Without the helper, about
a third of the rows (WindowServer, launchd, other users) show names but no
usage. Install it from the banner, the Vigil menu or Settings → Helper; it asks
for an administrator password once. It answers only the user who installed it.
When a newer helper ships inside the app, Vigil shows **Update Helper…**.

Ports need a task port for the process. The helper asks for the inspect port
first, then the full task port. macOS refuses both for some processes, and
those rows show "–".

## Data

History lives in `~/Library/Application Support/com.delavalom.vigil/history.sqlite`
and is kept for 7 days by default (Settings → General).

## Not done yet

- Developer ID certificate (Account Holder step above), then the first notarized build.
- Auto-update: waits on where releases will be hosted.
