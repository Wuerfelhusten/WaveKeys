# Changelog

## 2.0.3

### Fixed

- WaveKeys closes right away when an update or the installer replaces it. Before, an update took
  about 3 seconds longer, and running the installer yourself about 30 seconds.

## 2.0.2

### Fixed

- WaveKeys starts on PCs without the Microsoft Visual C++ runtime. The installer now includes
  the file it needs, `VCRUNTIME140.dll`.
- Uninstalling ends a running WaveKeys first. Before, it kept running and its files stayed.

## 2.0.1

### Fixed

- **Focused app** mode works with Wave Link 3 again (#1). Wave Link 3 lists apps by their
  display name, such as "Grand Theft Auto V", instead of the program file, so many games
  were not recognized and the volume keys went to Windows. WaveKeys now also matches the
  program's description and product name, and otherwise follows the app Wave Link itself
  reports as focused.

## 2.0.0

WaveKeys 2.0 is a rewrite. Behavior stays the same unless listed here; the release
candidates below list the steps in between.

### New

- Four modes for the volume keys: **Focused app** (as before), **Mix** (any Wave Link mix,
  including custom ones), **Channel** (a fixed channel, overall or within a mix) and
  **Device** (a fixed Wave Link output device, or whichever output Wave Link currently uses).
- The volume overlay looks and behaves like the Windows 11 volume flyout: same size and
  position, the same Acrylic background over whatever is behind it, slider and level, fly
  in and out. Drag the bar to set the level, click the icon to mute. The name line is
  optional (off by default).
- New settings window in the style of the Windows 11 Settings app, with Mica on every
  graphics card and the Windows accent color, also when it changes. Changes apply
  immediately and are saved automatically; the overlay shows a live preview.
- Installer: WaveKeys installs per user, without administrator rights, with a Start menu
  entry and an uninstaller. It replaces the ZIP archive.
- Updates: shortly after the start, WaveKeys looks for a newer release on GitHub and offers
  it. **Download** fetches the installer, checks its SHA-256, installs it and restarts
  WaveKeys; **Ignore** skips that version until a newer one appears. "Check for updates"
  under About checks on request.
- After an update, the first start shows what changed since the previous version.
- Tray menu: pause media keys.
- Starting WaveKeys again opens the settings of the running instance; the first start
  opens them automatically. The settings open on the monitor under the mouse.
- A detailed log in `%APPDATA%\WaveKeys\logs`; `log_level = "debug"` adds key presses,
  targets and volume changes.

### Changed

- Much lighter: while it waits in the tray, WaveKeys needs about a tenth of the memory of
  1.x and practically no CPU.
- Media keys go back to Windows whenever WaveKeys cannot change anything, in every mode
  (1.x swallowed them in the global mode even without Wave Link).
- Holding a volume key sends one combined change per batch instead of one per repeat.
- Volume changes need one request instead of two when Wave Link sends change
  notifications.
- The foreground app is tracked through Windows events instead of polling.
- Settings are read once and shared in memory instead of on every key press; invalid
  values are clamped instead of preventing the start.
- Settings file format version 2: overlay settings moved into an `[overlay]` table.
  1.x files are converted automatically; `control_scope = "global"` becomes the Mix mode.
- Selecting several mixes at once (#3, thanks to hugoalves-dev) became a single mix
  selection by ID; an existing selection keeps its first mix.

### Removed

- The control commands `status`, `adjust`, `mute`, `pause`, `resume` and `init`, and
  the named-pipe interface behind them. `inspect`, `listen` and `autostart` remain.
- The settings `fallback`, `reconnect_initial_ms` and `reconnect_max_ms`.

## 2.0.0-rc.5

### Fixed

- The volume overlay now looks like the Windows flyout over any background. The flyout is
  not Mica but Acrylic of what is behind it; the overlay now blurs what is behind it the
  same way, with the flyout's Acrylic, measured side by side with it. Before, it showed
  the wallpaper with a dark tint and was too dark or too light depending on the wallpaper.
  Without the content behind it, the overlay falls back to Mica from the wallpaper, then
  to an opaque background.
- An update took about 30 seconds when WaveKeys did not stop by itself before the
  installer replaced it. WaveKeys now ends itself a few seconds after starting the
  installer.

## 2.0.0-rc.4

### Fixed

- Windows opened from the tray, by starting WaveKeys again or by the update check did not
  get their title bar theme and backdrop, were not centered on the monitor under the mouse
  and did not come to the front: WaveKeys handled them before Windows had created them.

### Changed

- More detailed log: start (path, settings, autostart), Windows build, transparency and
  graphics adapter, the Wave Link connection, the overlay's graphics device and
  background (blurred wallpaper or opaque, and why), each window's backdrop, color changes
  and update checks. The 1.x settings migration is logged now, too.
- `log_level = "debug"` in `config.toml` adds key presses, targets, volume changes, the
  foreground app and overlay placement, without the noise of other libraries.

## 2.0.0-rc.3

### Fixed

- Mica in the settings and the update windows on every graphics card: they are now drawn
  with Direct3D 12 and handed to Windows through DirectComposition, like WinUI apps.
  OpenGL, used before, drew them black on AMD cards; rc.2 fell back to a solid background
  there, which is no longer needed.

## 2.0.0-rc.2

### Fixed

- The settings and the update windows were black on AMD graphics cards and wherever Windows
  draws no Mica (transparency effects or energy saver off). They now use the solid Windows
  11 background there, and switch when transparency effects are turned on or off.
- Without transparency effects the volume overlay is opaque, like the Windows flyout.

### Changed

- The log names the Windows build, the graphics adapter and whether transparency effects
  are on, to help with display problems.
- Release builds reuse the compiled dependencies from the main branch and run tests and
  build in parallel.

## 2.0.0-rc.1

WaveKeys 2.0 is a rewrite. Behavior stays the same unless listed here.

### New

- Four modes for the volume keys: **Focused app** (as before), **Mix** (any Wave Link mix,
  including custom ones), **Channel** (a fixed channel, overall or within a mix) and
  **Device** (a fixed Wave Link output device, or whichever output Wave Link currently uses).
- The volume overlay now looks like the Windows 11 volume flyout: same size and position,
  Mica background, slider and level. The name line is optional (off by default).
- New settings window in the style of the Windows 11 Settings app. Changes apply
  immediately and are saved automatically; the overlay shows a live preview.
- Installer: WaveKeys installs per user, without administrator rights, with a Start menu
  entry and an uninstaller. It replaces the ZIP archive.
- Updates: shortly after the start, WaveKeys looks for a newer release on GitHub and offers
  it. **Download** fetches the installer, checks its SHA-256, installs it and restarts
  WaveKeys; **Ignore** skips that version until a newer one appears. "Check for updates"
  under About checks on request. Testers on a pre-release also get newer pre-releases.
- After an update, the first start shows what changed since the previous version.
- The overlay: drag the bar to set the level, click the icon to mute, as in the Windows
  flyout. It flies in and out like the flyout.
- The accent color follows the Windows setting, also when it changes while WaveKeys runs.
- Tray menu: pause media keys.
- Starting WaveKeys again opens the settings of the running instance; the first start
  opens them automatically. The settings open on the monitor under the mouse.

### Changed

- Media keys go back to Windows whenever WaveKeys cannot change anything, in every mode
  (1.x swallowed them in the global mode even without Wave Link).
- Holding a volume key sends one combined change per batch instead of one per repeat.
- Volume changes need one request instead of two when Wave Link sends change
  notifications.
- The foreground app is tracked through Windows events instead of polling.
- Settings are read once and shared in memory instead of on every key press; invalid
  values are clamped instead of preventing the start.
- Settings file format version 2: overlay settings moved into an `[overlay]` table.
  1.x files are converted automatically; `control_scope = "global"` becomes the Mix mode.
- Selecting several mixes at once (#3) became a single mix selection by ID; an existing
  selection keeps its first mix.

### Removed

- The control commands `status`, `adjust`, `mute`, `pause`, `resume` and `init`, and
  the named-pipe interface behind them. `inspect`, `listen` and `autostart` remain.
- The settings `fallback`, `reconnect_initial_ms` and `reconnect_max_ms`.
