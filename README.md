# WaveKeys

<p>
  <img src="crates/wavekeys/assets/waveinput.svg" alt="WaveKeys logo" width="96">
</p>

WaveKeys is a lightweight Windows tray app that routes the media volume keys to
Elgato Wave Link. The keys can change the channel of the app in the foreground,
whole mixes, or individual Wave Link output devices.

## Features

- Volume up, volume down and mute keys work globally, without focusing a window
- **Focused app:** changes the channel the foreground app is routed into, in a mix you choose
- **Mixes & devices:** changes the Personal, Stream or Chat mix, or any combination of
  mixes and Wave Link output devices together
- Mute follows one rule for several targets: if any is audible, all are muted; only
  when all are muted, all are unmuted
- Keys go back to Windows whenever WaveKeys has nothing to change, for example when
  Wave Link is closed or the foreground app has no channel
- Native volume overlay on the monitor under the mouse, with size, icon, text, font
  and display time settings and a live preview
- Pause from the tray, start with Windows, automatic Wave Link discovery and reconnect

## Requirements

- Windows 10 or 11
- Elgato Wave Link 3
- For the focused-app mode: apps assigned to Wave Link channels

## Installation

1. Download the archive from the latest GitHub release and extract it to a permanent location.
2. Start `WaveKeys.exe`. On the first start the settings open; afterwards WaveKeys
   stays in the notification area.
3. Optionally enable **Start with Windows**.

Starting WaveKeys again while it runs opens its settings.

## Settings

Open the settings with a click on the tray icon. Changes apply immediately and are
saved automatically to `%APPDATA%\WaveKeys\config.toml`. Settings files from 1.x are
converted on the first start. Logs are written to `%APPDATA%\WaveKeys\logs` and kept
for a week.

## Diagnostics

```text
wavekeys inspect                           Print the mixes, channels and output devices
wavekeys listen                            Print Wave Link notifications until Ctrl+C
wavekeys autostart enable|disable|status   Start with Windows
```

## Building

Install the stable Rust toolchain, then run:

```text
cargo build --release --locked -p wavekeys
```

`scripts\Verify.bat Full` checks formatting, runs Clippy with warnings as errors, runs
all tests and builds the release executable.

The workspace has three crates:

| Crate | Purpose |
|---|---|
| `crates/wavelink` | Typed client for the local Wave Link JSON-RPC interface |
| `crates/wavekeys-core` | Settings, target resolution and volume logic, without Windows dependencies |
| `crates/wavekeys` | The Windows app: keyboard hook, overlay, settings window, tray |

## Acknowledgements

- [Agash/WaveLink.Client](https://github.com/Agash/WaveLink.Client) documents the Wave
  Link protocol this client is based on.
- [hugoalves-dev](https://github.com/hugoalves-dev) contributed control of several mixes.
- The settings window is made with [Slint](https://slint.dev).

## License

Licensed under the [MIT License](LICENSE).
