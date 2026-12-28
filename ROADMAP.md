# Roadmap

Ordered by intent, not by date.

## 0.1: a useful, trustworthy core

Done and tested on Linux: scanning, history, comparison, map, insights, reports, CLI.

Before the release:

- [ ] Run the full test suite on Windows and macOS (CI is configured, not yet run)
- [ ] Try the Windows build by hand: long paths, OneDrive placeholders, junctions
- [ ] Check playback speed in WebKitGTK and WebView2; 60 FPS is measured in Chrome only
- [ ] Test installers on clean machines
- [ ] Decide on code signing

## 0.2: always there

- Background captures without the window: tray icon, systemd timer, Task Scheduler
- Keep a small outline of every capture, so films of very large histories open instantly
- Detect files moved into newly created folders
- Colour the map by file type

## 0.3: GhostTrace

Observe an installation from start to finish: files, services, start-up entries,
environment variables and, on Windows, the registry; then check what an uninstall
leaves behind. A separate crate on top of `afterdisk-core`.

## Later

- Live activity (inotify, ReadDirectoryChangesW, FSEvents), clearly separating what was
  observed from what is merely correlated; process attribution where the system allows it
- Optional elevated accelerators: MFT and USN journal
- Interactive terminal interface
- Exporting a film as video or an interactive page

## Not planned

Deleting files, cloud sync, accounts, telemetry. If clean-up ever arrives, it will come
with preview, confirmation and a way back.
