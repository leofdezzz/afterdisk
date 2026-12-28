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

## 0.3: live activity and GhostTrace

Done and tested on Linux: following a folder live, recovery from lost notifications,
alerts, and trace sessions with report and leftovers check, in the CLI and the app.

- [ ] Run both on Windows and macOS. The registry reader has only been type-checked
- [ ] Verified attribution. Today a process is named when it is *seen* holding a file open,
      which misses quick writes and other users' processes. Proof needs fanotify or ETW,
      with elevation, as an explicit option
- [ ] Try real installers: distribution packages, Flatpak, AppImage, MSI
- [ ] List the files of packages installed during a session

## Later

- Optional elevated accelerators: MFT and USN journal
- Interactive terminal interface
- Exporting a film as video or an interactive page

## Not planned

Deleting files, cloud sync, accounts, telemetry. If clean-up ever arrives, it will come
with preview, confirmation and a way back.
