<h1><img src="apps/desktop/public/mark.svg" width="34" alt=""> Afterdisk</h1>

**See what changed on your computer.**

Disk analysers show what is big. Afterdisk shows what *became* big, when, and where:
drag the timeline and watch your disk change shape.

![Two months of a sample disk played back on the map](docs/media/demo.gif)

Solid colour is space added since the moment you compare with. Hatching is space
freed. The coloured area *is* the bytes, so there is nothing to decode.

> **Status: 0.1, not released yet.** Built and tested on Linux. The scanner type-checks for
> Windows and macOS, but nothing has been run there yet. See the [roadmap](ROADMAP.md).

## What it answers

- *Where did my last 50 GB go?* The few folders that explain it, not a list of 10,000 files.
- *What did that installer leave behind?* Capture, install, capture, compare.
- *What is quietly growing?* Folders far above their own usual pace.
- *When will I run out?* An estimate with its range and the data behind it.
- *What was here in October?* Move the timeline back and look.

## You can trust it with your disk

- It only reads names, sizes and dates. It never opens, changes or deletes your files.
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

## Install

There are no published packages yet. [Build it](docs/BUILDING.md) in a few minutes:

```sh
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
```

Every command accepts `--json`. The command line and the app share the same history.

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
