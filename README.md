# WaveKeys

<p>
  <img src="crates/wavekeys/assets/wavekeys.svg" alt="WaveKeys logo" width="96">
</p>

WaveKeys is a lightweight Windows tray app that routes the media volume keys to
Elgato Wave Link.

## Features

Volume up, volume down and mute work globally and control one of:

| Mode | Changes |
|---|---|
| **Focused app** | The channel the app in the foreground is routed into, in a mix you choose |
| **Mix** | One whole mix |
| **Channel** | One fixed channel: its overall volume or its volume in one mix |
| **Device** | One Wave Link output device, or whichever output Wave Link currently uses |

- The keys go back to Windows whenever WaveKeys has nothing to change, for example when
  Wave Link is closed or the foreground app has no channel.
- The volume overlay looks like the Windows 11 volume flyout (Mica background, slider,
  level) and appears on the monitor under the mouse. Size, text, font, display time and an
  optional name line can be changed, with a live preview.
- Pause from the tray, start with Windows, automatic Wave Link discovery and reconnect.

## Requirements

- Windows 10 or 11
- Elgato Wave Link 3
- For the focused-app mode: apps assigned to Wave Link channels

## Installation

1. Download `WaveKeys-<version>-setup.exe` from the latest GitHub release and run it. It
   installs for the current user, no administrator rights needed.
2. Start WaveKeys from the Start menu. On the first start the settings open; afterwards
   WaveKeys stays in the notification area.
3. Optionally enable **Start with Windows**.

Starting WaveKeys again while it runs opens its settings. WaveKeys looks for updates
shortly after it starts and offers them; "Check for updates" under About checks on request.
Uninstall it under Settings > Apps.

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
wavekeys quit                              End the running WaveKeys
```

## Building

Install the stable Rust toolchain, then run:

```text
cargo build --release --locked -p wavekeys
```

`scripts\Verify.bat Full` checks formatting, runs Clippy with warnings as errors, runs
all tests and builds the release executable. `scripts\Installer.ps1` builds the installer
and needs [Inno Setup 6](https://jrsoftware.org/isinfo.php).

The program needs `VCRUNTIME140.dll`, which is not part of Windows. The installer ships it
next to the executable; without the installer, install the
[Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).

The workspace has three crates:

| Crate | Purpose |
|---|---|
| `crates/wavelink` | Typed client for the local Wave Link JSON-RPC interface |
| `crates/wavekeys-core` | Settings, target resolution and volume logic, without Windows dependencies |
| `crates/wavekeys` | The Windows app: keyboard hook, overlay, settings window, tray |

## Acknowledgements

- [Agash/WaveLink.Client](https://github.com/Agash/WaveLink.Client) documents the Wave
  Link protocol this client is based on.
- [hugoalves-dev](https://github.com/hugoalves-dev) contributed the selection of mixes by ID.
- The settings window is made with [Slint](https://slint.dev).

## License

Licensed under the [MIT License](LICENSE).
