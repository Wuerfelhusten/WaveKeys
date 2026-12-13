# Changelog

## 2.0.0-rc.1

WaveKeys 2.0 is a rewrite. Behavior stays the same unless listed here.

### New

- Wave Link output devices can be selected as targets, alone or together with mixes.
- Several mixes can be changed together (contributed by hugoalves-dev in #3).
- Selected mixes or devices that disappear are skipped instead of blocking all keys.
- New settings window: Windows-style layout, changes apply immediately and are saved
  automatically, live overlay preview.
- The overlay uses the acrylic backdrop of the Windows flyouts and follows the
  Windows accent color.
- Tray menu: pause media keys.
- Starting WaveKeys again opens the settings of the running instance; the first start
  opens them automatically.

### Changed

- Media keys go back to Windows whenever WaveKeys cannot change anything, also in
  the "Mixes & devices" mode (1.x swallowed them even without Wave Link).
- Holding a volume key sends one combined change per batch instead of one per repeat.
- Volume changes need one request instead of two when Wave Link sends change
  notifications.
- The foreground app is tracked through Windows events instead of polling.
- Settings are read once and shared in memory instead of on every key press; invalid
  values are clamped instead of preventing the start.
- Settings file format version 2: overlay settings moved into an `[overlay]` table.
  1.x files are converted automatically.

### Removed

- The control commands `status`, `adjust`, `mute`, `pause`, `resume` and `init`, and
  the named-pipe interface behind them. `inspect`, `listen` and `autostart` remain.
- The settings `fallback`, `reconnect_initial_ms` and `reconnect_max_ms`.
