# WaveKeys 2.0 release candidate: test checklist

Thank you for testing. Please note for each point: ✅ works, ❌ does not work (with what
happened), or – could not test. Logs are in `%APPDATA%\WaveKeys\logs`; please attach the
newest file to any problem report.

Before you start: quit WaveKeys 1.x from its tray menu. If 1.x started with Windows,
2.0 takes over that entry.

## Start and settings

1. Run `WaveKeys-2.0.0-rc.3-setup.exe`: no administrator prompt, WaveKeys appears in the
   Start menu. Start it there. The settings open on the first start (only if there is no 1.x
   settings file), centered on the monitor under the mouse.
2. Your 1.x settings were taken over (step size, mix, overlay sizes, font, display time).
3. Start WaveKeys from the Start menu a second time: the running instance opens its settings, no second
   tray icon appears.
4. Close the settings and reopen them by clicking the tray icon.
5. Change a few settings, quit WaveKeys from the tray, start it again: the changes are kept.
6. Switch **Start with Windows** on, sign out and in again: WaveKeys runs. Switch it off.

## Modes

7. **Focused app**, mix "Personal Mix": focus an app that is routed into a Wave Link channel
   (e.g. Spotify) and press volume up/down/mute: that channel changes in the Personal Mix.
8. Same with another mix selected.
9. Focus an app without a channel (e.g. Notepad): the keys change the Windows volume as usual.
10. **Mix**: pick a mix, including a custom one if you have it: the whole mix changes.
11. **Channel**, slider "Channel volume (all mixes)": the channel's own level changes.
12. **Channel**, slider "In <mix>": only the channel's level in that mix changes.
13. **Device**, "Active output in Wave Link": the output Wave Link currently uses changes.
    Switch the output in Wave Link and press again: the new output changes.
14. **Device**, a fixed device: that device changes, whatever Wave Link uses.
15. Hold volume up for a few seconds: the level rises smoothly and stops at 100.
16. Unplug or remove the selected device/channel: the keys control Windows again; the
    settings show it as "Saved … (unavailable)".

## Wave Link connection

17. Quit Wave Link: the media keys control Windows again; the settings show a warning, the
    tray tooltip says Wave Link is not running.
18. Start Wave Link again: within about 10 seconds the keys work with Wave Link again.
19. Change a level in Wave Link itself, then press volume up: the change starts from the new
    level, not from an old one.

## Overlay

20. With default overlay settings, the overlay looks like the Windows volume flyout (compare
    by pausing WaveKeys in the tray and pressing a volume key): same size, position, Mica
    background, slider color, icon and number.
21. Mute shows the crossed-out speaker.
22. "Show volume overlay" off: no overlay appears.
23. Under Appearance: name line, size, icon size, text size, font and display time change
    the overlay as expected; the preview at the bottom updates while the settings are open.
24. With several monitors: the overlay appears on the monitor under the mouse cursor.
25. With display scaling other than 100 % (e.g. 125 %), the overlay is sharp and has the
    same proportions as the Windows flyout.
26. In a borderless fullscreen game, the overlay is visible. (In exclusive fullscreen it may
    be hidden; that is a Windows limitation.)

## Tray and diagnostics

27. Tray menu "Pause media keys": the keys control Windows. Uncheck it: WaveKeys takes over
    again.
28. In a terminal: `WaveKeys.exe inspect` prints mixes, channels and output devices.

## Updates

29. Under About, "Check for updates": the line under the version says "WaveKeys is up to
    date" (as long as no newer release exists).
30. When the next release candidate is out: within a few seconds after the start a window
    "WaveKeys … is available" appears. **Download**: a progress bar runs, WaveKeys closes
    and starts again by itself as the new version, and "What's new" lists the changes.
31. Same with **Ignore** instead (on another release): after a restart the ignored
    version is not offered again; "Check for updates" still finds it.
32. Uninstall WaveKeys under Settings > Apps: it disappears from the Start menu and no
    longer starts with Windows. Your settings in `%APPDATA%\WaveKeys` stay.
