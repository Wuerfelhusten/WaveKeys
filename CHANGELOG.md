# Changelog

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
