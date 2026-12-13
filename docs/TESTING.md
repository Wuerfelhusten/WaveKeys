# WaveKeys 2.0 release candidate: test checklist

Thank you for testing. Please note for each point: ✅ works, ❌ does not work (with what
happened), or – could not test. Logs are in `%APPDATA%\WaveKeys\logs`; please attach the
newest file to any problem report.

Before you start: quit WaveKeys 1.x from its tray menu. If 1.x started with Windows,
2.0 takes over that entry.

## Start and settings

1. Start `WaveKeys.exe`. The settings open on the first start (only if there is no 1.x
   settings file).
2. Your 1.x settings were taken over (step size, mix, overlay sizes, font, hide time).
3. Start `WaveKeys.exe` a second time: the running instance opens its settings, no second
   tray icon appears.
4. Close the settings and reopen them by clicking the tray icon.
5. Change a few settings, quit WaveKeys from the tray, start it again: the changes are kept.
6. Switch **Start with Windows** on, sign out and in again: WaveKeys runs. Switch it off.

## Focused app mode

7. "Volume keys change: Focused app", mix "Personal Mix". Focus an app that is routed into a
   Wave Link channel (e.g. Spotify) and press volume up/down: the channel changes in Wave
   Link, the overlay shows the channel name, icon and level.
8. Mute toggles that channel; the overlay shows the red cross.
9. Repeat 7 with "Stream Mix".
10. Focus an app without a channel (e.g. Notepad): the keys change the Windows volume as usual.
11. Hold volume up for a few seconds: the level rises smoothly and stops at 100.

## Mixes & devices mode

12. "Mixes & devices", no targets checked, mix "Personal Mix": the keys change the whole
    Personal Mix.
13. Check two mixes: both change together; the overlay shows the first one.
14. Check one output device (e.g. headphones) only: its level in Wave Link changes.
15. Check a mix and an output device together: both change.
16. Mute rule: mute one of the checked targets in Wave Link by hand, then press mute: all
    are muted. Press mute again: all are unmuted.
17. Unplug a checked output device: the remaining targets keep working, the settings show
    it as "Unavailable device" with a Remove button.

## Wave Link connection

18. Quit Wave Link: the media keys control Windows again; the tray tooltip says Wave Link is
    not running.
19. Start Wave Link again: within about 10 seconds the keys work with Wave Link again.
20. Change a level in Wave Link itself, then press volume up: the change starts from the new
    level, not from an old one.

## Overlay

21. "Show overlay" off: no overlay appears.
22. Size, icon size, text size, font and hide time change the overlay as expected (the
    preview at the bottom of the screen updates while the settings are open).
23. With several monitors: the overlay appears on the monitor under the mouse cursor.
24. With display scaling other than 100 %, the overlay is sharp and correctly sized.
25. In a borderless fullscreen game, the overlay is visible. (In exclusive fullscreen it may
    be hidden; that is a Windows limitation.)

## Tray and diagnostics

26. Tray menu "Pause media keys": the keys control Windows. Uncheck it: WaveKeys takes over
    again.
27. In a terminal: `WaveKeys.exe inspect` prints mixes, channels and output devices.
