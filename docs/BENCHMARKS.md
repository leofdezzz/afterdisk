# Benchmarks

December 2026. AMD Ryzen 5 5600 (6 cores, 12 threads), 16 GB RAM, btrfs with zstd:1 on
an encrypted SSD, Linux 7.3. Warm cache unless noted: these numbers measure Afterdisk,
not the disk. **A first scan after boot is slower**, and we have not measured it yet.

## Scanning

`/usr`, 242,034 entries, best of five:

| | |
|---|---:|
| dua 3.2.0 (`dua aggregate`) | 53 ms |
| **Afterdisk**, 12 threads | 77 ms |
| Afterdisk, 1 thread | 420 ms |
| `du -s` | 405 ms |

dua is faster. Afterdisk also records modification times and file ids and builds a
sorted tree, which history needs.

Correctness: for `/usr` (11,397,976,064 bytes) and a home folder of 141,627 entries
(7,228,645,376 bytes) the totals equal `du -s --block-size=1` exactly.

## History, on a real system

`/` including `/home`, 400,140 entries:

| | |
|---|---:|
| Scan | 119–139 ms |
| First capture on disk | 3.2 MiB |
| Second capture, moments later | 2.1 KB |
| `afterdisk diff`, whole process | 115 ms |

## Engine, synthetic

1,129,335 entries, about 1 % of files changed per capture:

| | |
|---|---:|
| Compress a whole capture | 128 ms → 16.2 MiB |
| Compress as a patch | 42 ms → 237 KiB |
| Read a patch back (decompress and rebuild) | 80 ms |
| Compare | 26 ms |
| Find the folders responsible | 0.3 ms |
| Film of 8 captures, nothing cached | 1.2 s |

The last line is the weak spot: opening a folder with a long history of more than a
million files takes seconds the first time. See the roadmap for 0.2.

```sh
cargo run --release -p afterdisk-core --example bench -- 1000000 8
```

## Live activity

`afterdisk watch /`, about 400,000 entries, with a browser and other programs running:

| | |
|---|---:|
| Start following (two scans and one watch per folder) | 0.6 s |
| CPU over 30 s | 0.3 % of one core |
| Resident memory | 161 MB |
| 100,000 files created in 1.5 s | all counted, 5 events, no rescan needed |

`afterdisk trace run` over the whole system, around a command that created 900 files,
took 2.5 s in total including the command. The session occupies 3.3 MB.

## Desktop

| | |
|---|---:|
| Window visible after launch | 229 ms |
| Idle CPU over 20 s | 0.05 % of one core |
| Memory (app and WebKit processes, PSS) | about 400 MB |
| Map playback, 264 and 694 items, headless Chrome | 60 FPS, 95th percentile 16.7 ms |
| `.deb` package | 5.5 MB |

Not measured: playback speed inside WebKitGTK and WebView2, and time until the first
map is drawn. Memory is mostly the system web view.
