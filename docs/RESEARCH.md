# Research notes

Collected in December 2026 to decide what Afterdisk should be. Star counts and
versions are as of that month and will age.

## What exists

| Tool | Strength | What it leaves open |
|---|---|---|
| WizTree | Reads the NTFS master file table, very fast | Closed source, Windows only, no comparison of two scans |
| WinDirStat (★4.9k, GPL-3.0) | Active again; multi-threaded, optional MFT scan | Present state only |
| TreeSize | Compares with saved scans and NTFS snapshots | Paid tiers, Windows, comparison is a table column |
| SpaceSniffer, Filelight, Baobab | Good live exploration | No history |
| ncdu, dua (★6.6k), gdu (★6.3k), dust (★12.9k) | Excellent terminal scanners | No history; `ncdu-compare` diffs two exports |
| btdu | Sampling profiler for btrfs, compares with a baseline | btrfs only, expert tool |
| Ximinez | Snapshots with recursive size differences, CLI | Dated interface, two states at a time |
| Delta (★73, MIT, Tauri) | Closest relative: local snapshots, baseline against current, per-entry graphs | Manual scans only, two states at a time |
| Regshot | Registry and file diff around an install | Windows, raw text output |
| WinLedger (MIT) | "Git-like" tracking of Windows system changes | Windows only, not about storage |
| Snapdiff (★66, MIT) | Fast directory diff from the command line | No persistence or interface |

We did not find a tool that lets you *move through* the history of a disk; that is
the gap Afterdisk is built around. "Compare two scans" alone would not have been
enough: Delta already does it.

Not verified: we did not benchmark the Windows tools, and speed claims about them
are their authors'.

## What we took from it

1. **History is the product, scanning is the entry fee.** Being within a factor of
   two of the fastest scanner is enough; making the hundredth capture as cheap as
   the second is not optional.
2. **A treemap for time needs a stable layout.** Squarified maps reshuffle when
   sizes change. See [ARCHITECTURE.md](ARCHITECTURE.md#the-map).
3. **Totals must be believable.** Hard links, sparse files, btrfs subvolumes and
   unreadable folders are where size tools lose people's trust.
4. **Say where, not only how much.** Every comparison starts with the few folders
   that explain it.

## Platform facts that shaped the design

- Linux: `statx` relative to an open directory is fast enough; `io_uring` was not
  pursued because warm-cache scans are not limited by submission cost.
- A directory's modification time says when entries were added or removed, not when
  a file inside it grew. Skipping "unchanged" directories would therefore report
  wrong sizes, so Afterdisk always does a full metadata pass.
- Windows: `FileIdBothDirectoryInfo` returns size, allocation, times and file id for
  whole directories without elevation. Reading the MFT or the USN journal needs
  administrator rights, so they can only ever be optional accelerators.
- Live monitoring: inotify gives no process id; fanotify does, but its full feature
  set needs `CAP_SYS_ADMIN`. Attribution will have to be opt-in.
