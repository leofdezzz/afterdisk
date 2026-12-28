<h1><img src="apps/desktop/public/mark.svg" width="34" alt=""> Afterdisk</h1>

**See what changed on your computer.**

[![CI](https://github.com/leofdezzz/afterdisk/actions/workflows/ci.yml/badge.svg)](https://github.com/leofdezzz/afterdisk/actions/workflows/ci.yml)
[![Licence: MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-1a1e1c)](LICENSE)

**Your disk filled up. With what?** Disk analysers show what is big. Afterdisk shows what
*became* big, when, and where.

![One click on Change: the grey map of a sample disk lights up in orange where it grew](docs/media/launch.webp)

Orange is space added since the moment you compare with. Hatching is space freed. The
coloured area *is* the bytes, so there is nothing to decode.

Then press play, or drag the timeline, and watch your disk change shape:

![Two months of a sample disk played back on the map](docs/media/demo.gif)

> **Status: 0.1, not released yet.** Built and used on Linux. On Windows the engine and the
> command line pass their automated tests, but the desktop app has not been opened there yet.
> macOS is not verified. See the [roadmap](ROADMAP.md).

## What it answers

- *Where did my last 50 GB go?* The few folders that explain it, not a list of 10,000 files.
- *What did that installer leave behind?* Record it with GhostTrace, then check again after uninstalling.
- *What is writing to my disk right now?* Follow a folder live and see which program has the file open.
- *What is quietly growing?* Folders far above their own usual pace.
- *When will I run out?* An estimate with its range and the data behind it.
- *What was here in October?* Move the timeline back and look.

## You can trust it with your disk

- It only reads names, sizes and dates. It never changes or deletes your files, and never opens
  them. GhostTrace alone also reads the system's lists of environment variables, and keeps only names.
- It makes no network connections. No account, no telemetry.
- It does not ask for administrator rights.
- Captures describe files; they do not contain them. **Afterdisk is not a backup.**

## It is cheap to keep running

Measured on a Ryzen 5 5600 with btrfs on SSD and a warm cache
([method and full results](docs/BENCHMARKS.md)):

| | |
|---|---|
| Capture a whole system, 400,140 entries | 0.14 s |
| History used by the first capture | 3.2 MiB |
| History used by the next one, moments later | 2.1 KB |
| Compare two captures of 1.1 million entries | 26 ms |
| Desktop app, idle | 0.05 % of one core |
| Follow a whole system live, desktop in use | 0.3 % of one core, 161 MB |

## Install

There are no published packages yet. [Build it](docs/BUILDING.md) in a few minutes:

```sh
git clone https://github.com/leofdezzz/afterdisk && cd afterdisk
cargo build --release -p afterdisk-cli             # command line
cd apps/desktop && pnpm install && pnpm tauri build  # desktop app and installers
```

No history of your own yet? Choose **Explore a sample disk** on the first screen.

## Command line

```console
$ afterdisk capture ~ --note "before the update"
$ afterdisk diff 7d                 # a week ago against now
$ afterdisk diff 2026-12-01 latest --path Videos
$ afterdisk history ~/.cache        # one folder through time
$ afterdisk insights
$ afterdisk report --anonymize -o changes.html
$ afterdisk watch ~/Downloads       # changes as they happen
$ afterdisk trace run -- ./install.sh   # what does it change?
$ afterdisk trace residue           # what is left after uninstalling?
```

Every command accepts `--json`. The command line and the app share the same history.

## GhostTrace

Records the system before and after something is installed or run: files, services,
start-up entries, packages, `PATH`, environment variables and, on Windows, the registry.
For programs with their own installer window, use the app or `afterdisk trace start`.
A session survives a restart in the middle.

It reports what changed *while* you were recording. That is not proof of who did it, so
each change says what is known: which process had the file open, or that the file was
already changing before. Likely background noise is listed apart, never hidden.

## Teach it about your tools

Afterdisk recognises 73 well-known folders: Docker, `node_modules`, Steam, package
caches and so on. Each is five lines of TOML, and adding one takes no Rust:
see [Writing rules](docs/RULES.md).

## Documentation

[Architecture](docs/ARCHITECTURE.md) · [Building](docs/BUILDING.md) ·
[Benchmarks](docs/BENCHMARKS.md) · [Research](docs/RESEARCH.md) ·
[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## Licence

[MPL-2.0](LICENSE). The typeface is Schibsted Grotesk, under the SIL Open Font License.
