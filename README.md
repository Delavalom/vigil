# Vigil

An Activity Monitor for macOS, written in Rust, that also remembers. It shows
what Activity Monitor shows (processes, CPU, memory, energy, disk, network,
GPU), keeps a 7-day history on disk, explains it in plain words ("Your Mac ran
hot from 2:05 to 3:40 PM; Xcode used 61% of the energy"), and warns you when an
app runs away, leaks memory, or heats the Mac, with Quit, Restart and Force Quit
right in the alert.

macOS 14 or later, Apple Silicon. Free and open source (MIT).

## Install

1. Download `Vigil-<version>.dmg` from the newest release on the
   [Releases page](https://github.com/Delavalom/vigil/releases).
2. Open it and drag **Vigil** onto **Applications**.
3. Open Vigil from Applications. To see system processes too, click
   **Install Helper…** and enter your password once.

Vigil updates itself from this repository's releases (Settings → General →
Updates). Each update is signed, and Vigil checks the signature before it
installs anything.

If a release is marked *pre-release*, it isn't notarized by Apple yet. macOS
will say it can't check the app. Open **System Settings → Privacy & Security**,
scroll down and click **Open Anyway**.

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

It saves a PNG of every sidebar page (Overview, each list, History, Alerts), each Settings pane and the
Inspector in light and dark (WebKit's own snapshot, so no Screen Recording
permission is needed). It turns the menu bar icon, Open at login and the update
interval on and off and checks the real effect, then runs Restart, Quit (through
the same call the alert buttons make) and Force Quit on Calculator. If
Calculator is already open, it skips that part. `report.json` lists every result
and which data sources answered. Set `VIGIL_SELF_TEST_STAY=1` to keep the app
open afterwards.

## Release

```sh
scripts/release.sh --publish           # Developer ID, notarized, published to GitHub Releases
scripts/release.sh --adhoc --publish   # no Apple certificate yet: ad-hoc signed pre-release
scripts/release.sh                     # build and check only, nothing published
scripts/release.sh --dev               # Apple Development signing, to test the hardened runtime
```

Bump `version` in `app/src-tauri/tauri.conf.json` (and `Cargo.toml`,
`app/package.json`) and add a section to `CHANGELOG.md` first; that section
becomes the release notes. The script uploads the DMG, `Vigil.app.tar.gz` and
`latest.json`. Installed copies read
`releases/latest/download/latest.json`, so publishing the release is the
whole rollout. There is no server.

- **Notarizing** uses the App Store Connect API key from `~/.asc/config.json`.
  It needs a **Developer ID Application** certificate, which only the Account
  Holder can make: Xcode → Settings → Accounts → Manage Certificates → + →
  Developer ID Application.
- **Update signing** uses `~/.config/vigil/updater.key` (its public half is
  in `tauri.conf.json`). Keep a backup of that file. Without it, installed
  copies can't take updates.

## The helper

macOS only lets an app read its own user's processes. Without the helper, about
a third of the rows (WindowServer, launchd, other users) show names but no
usage. Install it from the banner, the Vigil menu or Settings → Helper; it asks
for an administrator password once. It answers only the user who installed it.
When a newer helper ships inside the app, Vigil shows **Update Helper…**. The
helper has its own version in `crates/vigil-helper/Cargo.toml`; bump it only
when the helper changes, since each new helper version asks for the password.

Ports need a task port for the process. The helper asks for the inspect port
first, then the full task port. Even as root, macOS refuses both for Apple's
own processes and for apps built with the hardened runtime, so most rows show
"–". Activity Monitor gets them through a private Apple entitlement.

## Data

History lives in `~/Library/Application Support/com.delavalom.vigil/history.sqlite`
and is kept for 7 days by default (Settings → General).

## Not done yet

- Developer ID certificate (Account Holder step above), then the first notarized release.
- Intel Macs: the sensors use Apple Silicon interfaces.
