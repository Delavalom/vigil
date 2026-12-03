<div align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" alt="Vigil app icon" width="96" />
  <h1>Vigil</h1>
  <p><strong>Is your Mac OK? Now you know.</strong></p>
  <p>A free, open-source Activity Monitor for macOS that answers in plain words,<br />remembers the last week, and tells you when an app runs away.</p>

<a href="https://github.com/Delavalom/vigil/releases"><img src="https://img.shields.io/github/v/release/Delavalom/vigil?include_prereleases&style=flat-square&label=download" alt="Latest release" /></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT license" /></a>
<img src="https://img.shields.io/badge/macOS-14%2B%20·%20Apple%20silicon-black?style=flat-square&logo=apple" alt="macOS 14 or later on Apple silicon" />
<img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-orange?style=flat-square&logo=rust" alt="Built with Rust and Tauri" />
<a href="https://github.com/Delavalom/vigil/stargazers"><img src="https://img.shields.io/github/stars/Delavalom/vigil?style=flat-square" alt="GitHub stars" /></a>

  <p><a href="https://github.com/Delavalom/vigil/releases"><strong>Download Vigil</strong></a> · <a href="CHANGELOG.md">What’s new</a> · <a href="#install">Install</a> · <a href="#build-from-source">Build from source</a></p>
</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/overview-dark.png" />
  <img src="docs/screenshots/overview-light.png" alt="Vigil's Overview: a one-line answer, open alerts with fixes, cards for CPU, memory, energy, disk, network and heat with their top apps, and the last 24 hours" width="1280" />
</picture>

<p align="center"><sub>The Overview, captured from a real Mac. It follows your light or dark appearance, like every native app.</sub></p>

## Meet Vigil

Activity Monitor shows you numbers. Vigil tells you what they mean, and what to do about them.

- **Get the answer first.** The window opens on one line: *“Your Mac is fine”*, or *“Your Mac needs attention: the disk is almost full.”* The reasons sit right under it.
- **See every resource at a glance.** One card each for CPU, memory, energy, disk, network, and heat and graphics. Each card has a big number, the last few minutes and the apps using the most.
- **Count apps, not helpers.** Chrome’s dozens of helper processes count as Chrome. Click an app and Vigil opens its list, already searched.
- **Look back at your day.** Vigil keeps 7 days of history and explains it: *“Your Mac ran hot from 2:05 to 3:40 PM. Xcode used 61% of the energy.”* Click any moment to see which apps were busy.
- **Fix it from the alert.** When an app runs away with the processor, leaks memory, fills the disk or heats the Mac, Vigil tells you, with **Quit**, **Restart** and **Force Quit** right in the alert.
- **Keep everything Activity Monitor has.** The full process lists, every column (Energy Impact, Compressed Mem, Ports, App Nap and more), the process tree, Inspect, Sample and signals.
- **Feel at home.** A native macOS look with SF Symbols, system colors, a sidebar and a glass toolbar. Your data never leaves your Mac.

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/history-light.png" alt="History: plain-language insights, CPU, memory, energy and temperature charts over 24 hours, and the apps that used the most energy" /><br /><strong>What did my Mac do today?</strong><br /><sub>Charts on a real time axis, with what stood out marked on them and explained in plain words.</sub></td>
    <td width="50%"><img src="docs/screenshots/cpu-dark.png" alt="The CPU process list in dark mode, with the per-core panel underneath" /><br /><strong>Every list is one click away.</strong><br /><sub>CPU, Memory, Energy, Disk, Network and GPU, each with its live number in the sidebar.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/alerts-light.png" alt="The Alerts page: open alerts with Quit, Force Quit and Dismiss, then the last 7 days" /><br /><strong>Fix it from the alert.</strong><br /><sub>Every alert says what happened, for how long, and what will help, with the fix one click away.</sub></td>
    <td width="50%"><img src="docs/screenshots/alert-settings-dark.png" alt="Alert settings in dark mode: runaway CPU, memory leaks, battery drain, memory pressure, heat, fans and disk" /><br /><strong>Alerts you can tune.</strong><br /><sub>Choose what counts as a runaway app, a leak or a hot Mac, and for how long.</sub></td>
  </tr>
</table>

## Less hunting. More answers.

| What you want to know                 | Where to look                                                                    |
| ------------------------------------- | -------------------------------------------------------------------------------- |
| Is my Mac OK right now?               | The **Overview**. The first line answers, and the cards show why.               |
| Which app is slowing everything down? | The **CPU** card’s top apps, or **CPU** in the sidebar, sorted by % CPU.        |
| Why is the fan loud / the Mac hot?    | **Heat and GPU**, then **History** to see when it started and which app did it. |
| What drained my battery?              | **History** → *Used the most energy*.                                            |
| Is an app leaking memory?             | Vigil alerts you. The Inspect window shows its memory over time.                |
| How much does Chrome really use?      | The Overview counts all of its helpers as one app.                              |
| What happened while I was away?       | **History** (⌘7) or **Alerts** (⌘8).                                            |

## Install

1. Download `Vigil-<version>.dmg` from the newest release on the [Releases page](https://github.com/Delavalom/vigil/releases).
2. Open it and drag **Vigil** onto **Applications**.
3. Open Vigil from Applications. To see system processes too, click **Install Helper…** and enter your password once.

Vigil updates itself from this repository’s releases (Settings → General → Updates). Each update is signed, and Vigil checks the signature before it installs anything.

> [!NOTE]
> Releases marked *pre-release* aren’t notarized by Apple yet, so macOS says it can’t check the app. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.

## A few details worth knowing

<details>
<summary><strong>The helper, and why it asks for your password</strong></summary>

macOS only lets an app read its own user’s processes. Without the helper, about a third of the rows (WindowServer, launchd, other users) show names but no usage. Install it from the banner, the Vigil menu or Settings → Helper. It asks for an administrator password once, and it answers only the user who installed it.

When a newer helper ships inside the app, Vigil shows **Update Helper…**. The helper has its own version in `crates/vigil-helper/Cargo.toml`. Bump it only when the helper changes, since each new helper version asks for the password.

Ports need a task port for the process. The helper asks for the inspect port first, then the full task port. Even as root, macOS refuses both for Apple’s own processes and for apps built with the hardened runtime, so most rows show “–”. Activity Monitor gets them through a private Apple entitlement.

</details>

<details>
<summary><strong>Your data stays on your Mac</strong></summary>

History lives in `~/Library/Application Support/com.delavalom.vigil/history.sqlite` and is kept for 7 days by default (Settings → General). Vigil sends nothing anywhere. The only network request is the update check against this repository’s releases, and you can turn it off.

</details>

<details>
<summary><strong>Keyboard shortcuts</strong></summary>

| Shortcut  | Does                                     |
| --------- | ---------------------------------------- |
| ⌘0        | Overview                                 |
| ⌘1 – ⌘6   | CPU, Memory, Energy, Disk, Network, GPU  |
| ⌘7 / ⌘8   | History / Alerts                         |
| ⌘F        | Search processes                         |
| ⌘I        | Inspect the selected process             |
| ⌥⌘Q       | Quit the selected process                |
| ⌥⌘S       | Sample the selected process              |

</details>

<details>
<summary><strong>What’s not done yet</strong></summary>

- A Developer ID certificate, then the first notarized release.
- Intel Macs: the sensors use Apple silicon interfaces.

</details>

## Build from source

```sh
cargo test --workspace                     # Rust tests
cd app && pnpm install && pnpm test        # UI tests
cargo build --release -p vigil-helper && \
  cp ../target/release/vigil-helper src-tauri/binaries/vigil-helper-aarch64-apple-darwin
pnpm tauri build --bundles app             # target/release/bundle/macos/Vigil.app
```

`pnpm tauri dev` runs it unbundled. Notifications need the bundled app; unbundled runs fall back to a plain banner.

To work on the UI in a browser, dump one real sample and start Vite with the mock bridge:

```sh
cargo run --release -p vigil --example dump_live > app/dev/live.json
cd app && VIGIL_MOCK=1 pnpm dev            # http://localhost:1430
```

`app/dev/live.json` holds your process list, so it is git-ignored.

<details>
<summary><strong>How the code is laid out</strong></summary>

| Path                   | What it is                                                                                                                                                       |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/vigil-core`    | Process and system sampling: `proc_pid_rusage`, `proc_pidinfo`, sysctl, host statistics, IOKit disks, battery and sleep assertions, Energy Impact.               |
| `crates/vigil-netstat` | Per-app network bytes and packets, from the NetworkStatistics framework, merged with `nettop` for sockets it can’t see.                                           |
| `crates/vigil-sensors` | Power (CPU, GPU, ANE, DRAM), GPU use and frequency through IOReport; temperatures and fans through the SMC and HID sensors; GPU time per process.                 |
| `crates/vigil-history` | The SQLite history (WAL, thinned to one row a minute after a day), plain-language insights, and the alert rules.                                                 |
| `crates/vigil-helper`  | The privileged helper: a LaunchDaemon on a Unix socket that reads root and other users’ processes and sends signals for Vigil’s user only.                       |
| `app/src-tauri`        | The Tauri app: background collector, commands, native menus, menu bar item, quit dialog, notifications with actions.                                             |
| `app/src`              | The React UI, styled after macOS 26: sidebar, Overview, NSTableView-style lists, History, Alerts, and the Inspect and Settings windows.                           |

</details>

<details>
<summary><strong>Self-test</strong></summary>

The bundled app can check itself and quit:

```sh
VIGIL_SELF_TEST=/tmp/vigil-check target/release/bundle/macos/Vigil.app/Contents/MacOS/vigil
```

It saves a PNG of every sidebar page (Overview, each list, History, Alerts), each Settings pane and the Inspector in light and dark (WebKit’s own snapshot, so no Screen Recording permission is needed). It turns the menu bar icon, Open at login and the update interval on and off and checks the real effect, then runs Restart, Quit (through the same call the alert buttons make) and Force Quit on Calculator. If Calculator is already open, it skips that part. `report.json` lists every result and which data sources answered.

It also closes the main window with the menu bar icon on and checks that the window and its web page went away while Vigil kept recording, then opens it again from the menu bar.

Set `VIGIL_SELF_TEST_SOAK=<minutes>` to finish with a memory soak: Vigil stays on the Overview and records its own footprint and that of its WebKit processes every 30 seconds. The soak fails, and the app exits with status 1, if the total grew more than 25 MB from the first to the last third of the run, after a two-minute warm-up (`VIGIL_SELF_TEST_SOAK_MB` changes the bound). The samples are in `report.json` under `soak`.

Set `VIGIL_SELF_TEST_STAY=1` to keep the app open afterwards, and `VIGIL_SELF_TEST_SIZE=1280x860` to snapshot at another window size (it waits a minute first, so the live graphs fill in). The README screenshots come from that.

</details>

<details>
<summary><strong>Releasing</strong></summary>

```sh
scripts/release.sh --publish           # Developer ID, notarized, published to GitHub Releases
scripts/release.sh --adhoc --publish   # no Apple certificate yet: ad-hoc signed pre-release
scripts/release.sh                     # build and check only, nothing published
scripts/release.sh --dev               # Apple Development signing, to test the hardened runtime
```

Bump `version` in `app/src-tauri/tauri.conf.json` (and `Cargo.toml`, `app/package.json`) and add a section to `CHANGELOG.md` first; that section becomes the release notes. The script uploads the DMG, `Vigil.app.tar.gz` and `latest.json`. Installed copies read `releases/latest/download/latest.json`, so publishing the release is the whole rollout. There is no server.

- **Notarizing** uses the App Store Connect API key from `~/.asc/config.json`. It needs a **Developer ID Application** certificate, which only the Account Holder can make: Xcode → Settings → Accounts → Manage Certificates → + → Developer ID Application.
- **Update signing** uses `~/.config/vigil/updater.key` (its public half is in `tauri.conf.json`). Keep a backup of that file. Without it, installed copies can’t take updates.

</details>

## License

[MIT](LICENSE). Free to use, change and share.
