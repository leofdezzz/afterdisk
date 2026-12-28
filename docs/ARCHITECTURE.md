# Architecture

```
crates/afterdisk-scan   filesystem -> Tree          no C dependencies, no database
crates/afterdisk-core   history, diff, film, rules, insights, reports, demo data
crates/afterdisk-cli    `afterdisk`
crates/afterdisk-app    the operations a graphical interface needs, as call(name, json)
apps/desktop            Tauri shell (src-tauri) and React interface (src)
rules/                  descriptions of well-known folders
```

Dependencies point one way: app and cli -> core -> scan. The engine never knows
which interface is running.

## The tree

`Tree` is a flat vector of nodes plus one buffer of names. The children of a folder
are contiguous and sorted by name, and a child's id is always larger than its
parent's. Totals are one reverse pass; comparing two trees is a linear merge.

The scanner lists directories in parallel and assembles the result afterwards in
this canonical order, so the output does not depend on thread timing.

Decisions about what counts:

- Sizes shown are **allocated** bytes. Logical size is stored as well.
- An inode with several hard links is counted once, at its first path in canonical order.
- Symbolic links and Windows junctions are never followed.
- Other filesystems are skipped by default. Sibling and nested btrfs subvolumes of
  the *same* filesystem are entered (so `/` includes `/home`); bind mounts of
  data already visible and `.snapshots` are not.
- Unreadable folders are marked. A comparison never reports their contents as
  deleted, because we do not know.
- Space used by directory entries themselves is ignored. On btrfs that is zero; on
  ext4 totals are slightly below `du`.

## History

One SQLite file. A capture is the tree serialized column by column *without* running
state, so an unchanged region of the disk produces an identical run of bytes. zstd
then stores a capture as a patch by using an earlier one as its prefix.

- Patches refer to a **keyframe**, never to other patches. Any capture is at most two
  decompressions away, and damage cannot spread along a chain.
- When a patch would exceed a third of its keyframe, a new keyframe begins.
- Deleting a keyframe re-bases its dependents in the same transaction.
- Every payload has a checksum. A damaged capture is an error, never wrong numbers.

The schema is versioned with `PRAGMA user_version`. A database from a newer version
is refused instead of being modified.

## Comparing

`diff` classifies entries as created, removed, modified, moved or unknown. A move
requires the same file id **and** the same size and modification time; for folders,
the same id and at least half of the entries in common, because some filesystems
reuse inode numbers. A file moved *into a newly created folder* is currently
reported as part of that folder.

`hotspots` answers "where": it descends while a few children account for at least 70 %
of the movement, and stops when the change spreads out or a rule recognises the folder.

## The film

A film is the union of everything in a folder that was ever large enough to draw,
with one size per capture. Two passes: select, then measure. The second pass exists
so that something that shrank to almost nothing is not confused with something deleted.

## The map

Ordinary treemaps reorder tiles when sizes change, so the eye cannot follow them.
Here, order, nesting and split direction are fixed once from each item's peak
size; only split positions depend on time. Layout is continuous and linear per frame.

A tile's area is `max(size now, size at the baseline)`. Unchanged bytes are neutral,
added bytes are solid warm, freed bytes are hatched cool. **Coloured area is bytes**,
so there is no colour scale to interpret. For the same reason, colour is not used for
anything else in the interface.

## Insights

All insights are arithmetic over the history (`insights.rs`) and keep the numbers
they came from:

| Insight | Method |
|---|---|
| Forecast | Theil–Sen slope over 45 days; needs 4 captures over 3 days; quartile slopes give the range |
| Accelerating | latest daily growth ≥ 5× the folder's own median, and ≥ 512 MiB; deepest folder wins |
| Growth | hotspots above 0.5 % of the location (256 MiB to 5 GiB) |
| Recreatable | folders matched by rules marked `regenerable` |
| Dormant | build output whose project has no other change in 90 days |

## Desktop

The Tauri process exposes two commands: `rpc`, which forwards to `afterdisk-app`, and
`reveal`. The web view has no filesystem access; dialogs are its only plugin
permission. In development the same service can run behind a local HTTP bridge
(`examples/bridge.rs`), which is how the end-to-end tests drive the real engine.
The bridge is an example target and is never part of a release.

## Decisions

| Decision | Why |
|---|---|
| Rust, Tauri 2, React, SQLite, as proposed | No reason found to deviate. Tauri 3 was still in alpha |
| Canvas 2D instead of WebGL | About 1,000 tiles hold 60 FPS in Chrome; far less code |
| No chart library | Two bespoke graphics; a library would be larger than both |
| MPL-2.0 | Changes to our files stay open, while extensions and stores remain possible. Compatible with all dependencies' permissive licences |
| Full scans, no partial updates | Directory times cannot reveal files that grew in place |
