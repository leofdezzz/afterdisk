//! Synthetic history for demonstrations, screenshots and first contact.
//!
//! Nothing here comes from a real computer, and the location is flagged so every
//! interface can say so.

use crate::Result;
use crate::store::{Location, NewSnapshot, Store, now};
use afterdisk_scan::{Tree, TreeBuilder};
use std::path::Path;

pub const DAYS: i64 = 60;
const MB: u64 = 1 << 20;
const GB: u64 = 1 << 30;

/// Deterministic noise in `0..1`.
fn noise(a: u64, b: u64) -> f64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 32)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

struct Demo {
    b: TreeBuilder,
    start: i64,
    ino: u64,
}

impl Demo {
    /// `n` files sharing `total` bytes unevenly, stable across days.
    fn spread(&mut self, dir: &str, ext: &str, n: u64, total: u64, age_days: i64) {
        let key = dir.bytes().fold(7u64, |h, c| h.wrapping_mul(31).wrapping_add(c as u64));
        let weight = |i: u64| 0.15 + noise(key, i).powi(3) * 3.0;
        let sum: f64 = (0..n).map(weight).sum();
        for i in 0..n {
            let size = (total as f64 * weight(i) / sum) as u64;
            let when = self.start - age_days * 86_400 - (noise(key, i + 999) * 4e6) as i64;
            self.ino += 1;
            self.b.file_ino(
                &format!("{dir}/{:03}.{ext}", i + 1),
                size,
                when,
                key % 9973 * 1000 + i,
            );
        }
    }
    fn file(&mut self, path: &str, size: u64, day: i64) {
        let key = path.bytes().fold(3u64, |h, c| h.wrapping_mul(33).wrapping_add(c as u64));
        self.b.file_ino(path, size, self.start + day * 86_400, 1_000_000_000 + key % 1_000_000_000);
    }
}

/// The invented computer on a given day.
fn day(d: i64, start: i64) -> Tree {
    let mut x = Demo { b: TreeBuilder::new(), start, ino: 0 };
    let t = d as f64;
    let g = |v: f64| (v.max(0.0) * GB as f64) as u64;

    // A stable base system.
    for (p, ext, n, size) in [
        ("usr/lib", "so", 90, 6.8),
        ("usr/share/fonts", "ttf", 40, 1.1),
        ("usr/share/icons", "svg", 30, 0.7),
        ("usr/bin", "bin", 60, 1.9),
        ("opt/studio/resources", "pak", 14, 2.6),
        ("var/lib/flatpak/runtime", "bin", 24, 5.2),
    ] {
        x.spread(p, ext, n, g(size), 200);
    }
    // Docker: slow growth, a runaway week, then a prune.
    let docker = match d {
        0..=30 => 11.0 + t * 0.18,
        31..=44 => 16.4 + (t - 30.0) * 2.4,
        45..=47 => 50.0 + (t - 44.0) * 0.4,
        _ => 21.0 + (t - 48.0) * 0.25,
    };
    x.spread("var/lib/docker/overlay2", "layer", 60, g(docker * 0.82), 0);
    x.spread("var/lib/docker/volumes", "db", 8, g(docker * 0.18), 0);
    // Logs that start misbehaving near the end.
    let logs = 0.8 + t * 0.012 + if d > 57 { (t - 57.0) * 3.1 } else { 0.0 };
    x.spread("var/log/journal", "journal", 12, g(logs), 0);
    // pacman cache: grows with weekly updates, trimmed once.
    let weeks = (d / 7) as f64;
    let pkg = if d < 35 { 3.0 + weeks * 1.3 } else { 1.6 + (weeks - 5.0) * 1.3 };
    x.spread("var/cache/pacman/pkg", "zst", 36, g(pkg), 10);

    let h = "home/sam";
    x.spread(&format!("{h}/Pictures/2024"), "jpg", 120, g(17.5), 600);
    x.spread(&format!("{h}/Pictures/2025"), "jpg", 120, g(22.0), 300);
    x.spread(&format!("{h}/Pictures/2026"), "heic", 40 + d as u64, g(9.0 + t * 0.09), 10);
    x.spread(&format!("{h}/Music"), "flac", 90, g(14.2), 500);
    x.spread(&format!("{h}/Documents"), "pdf", 60, g(3.4), 100);
    // A film project that arrives, grows, and moves to an external drive.
    if (12..52).contains(&d) {
        let n = (4 + (d - 12) / 2).min(16);
        for i in 0..n {
            let size = (1.1 + noise(77, i as u64) * 2.6) * GB as f64;
            x.file(
                &format!("{h}/Videos/lighthouse/raw/A{:03}.mov", i + 1),
                size as u64,
                12 + i * 2,
            );
        }
        if d >= 30 {
            x.file(&format!("{h}/Videos/lighthouse/export/final.mp4"), g(5.5), 30);
        }
    }
    x.spread(&format!("{h}/Videos/family"), "mp4", 14, g(19.0), 400);
    // Games: one install, one patch.
    x.spread(&format!("{h}/.local/share/Steam/steamapps/common/Orbital"), "pak", 16, g(31.0), 90);
    if d >= 22 {
        let size = if d >= 40 { 58.0 } else { 46.0 };
        x.spread(
            &format!("{h}/.local/share/Steam/steamapps/common/Saltmarsh"),
            "pak",
            22,
            g(size),
            0,
        );
    }
    // Virtual machine that only ever grows.
    x.file(&format!("{h}/VMs/windows-11.qcow2"), g(28.0 + t * 0.22), d);
    // Active and abandoned projects.
    let p = format!("{h}/projects");
    x.file(&format!("{p}/atlas/Cargo.toml"), 2000, d);
    x.spread(&format!("{p}/atlas/src"), "rs", 50, 3 * MB, 5);
    let target = 2.0 + (d % 20) as f64 * 0.75;
    x.spread(&format!("{p}/atlas/target/debug/deps"), "rlib", 60, g(target * 0.7), 0);
    x.spread(&format!("{p}/atlas/target/debug/incremental"), "o", 40, g(target * 0.3), 0);
    for (name, size) in [("portfolio", 0.9), ("old-shop", 1.7), ("weather-app", 0.8)] {
        x.file(&format!("{p}/{name}/package.json"), 900, -200);
        x.spread(&format!("{p}/{name}/src"), "ts", 20, MB, 220);
        x.spread(&format!("{p}/{name}/node_modules"), "js", 50, g(size), 220);
    }
    x.spread(&format!("{h}/.rustup/toolchains"), "so", 20, g(if d >= 26 { 4.4 } else { 2.9 }), 30);
    x.spread(&format!("{h}/.cargo/registry"), "crate", 40, g(1.4 + t * 0.03), 5);
    // Models downloaded in one evening.
    if d >= 34 {
        x.file(&format!("{h}/.ollama/models/blobs/sha256-a1"), g(9.1), 34);
        x.file(&format!("{h}/.ollama/models/blobs/sha256-b7"), g(18.6), 34);
    }
    x.spread(&format!("{h}/.cache/google-chrome"), "bin", 40, g(1.2 + noise(5, d as u64) * 1.1), 0);
    x.spread(&format!("{h}/.cache/spotify"), "file", 30, g((2.0 + t * 0.15).min(8.0)), 0);
    // Downloads pile up and get cleaned now and then.
    let since = d % 25;
    for i in 0..=since {
        if noise(91, (d - since + i) as u64) > 0.45 {
            let size = (0.2 + noise(92, (d - since + i) as u64) * 2.8) * GB as f64;
            let ext = ["iso", "zip", "deb", "mp4"][(d - since + i) as usize % 4];
            let name = format!("{h}/Downloads/download-{:02}.{ext}", d - since + i);
            x.file(&name, size as u64, d - since + i);
        }
    }
    x.b.build()
}

/// Writes the sample history unless it already exists.
pub fn install(store: &Store) -> Result<Location> {
    let loc = store.add_location(Path::new("/demo"), true)?;
    if !store.snapshots(loc.id)?.is_empty() {
        return Ok(loc);
    }
    let start = now() - DAYS * 86_400;
    let capacity = 420 * GB;
    for d in (0..=DAYS).step_by(2) {
        let tree = day(d, start);
        let note = match d {
            0 => "First capture",
            22 => "Installed Saltmarsh",
            48 => "After docker prune",
            _ => "",
        };
        store.add(
            loc.id,
            &NewSnapshot {
                taken_at: start + d * 86_400,
                automatic: note.is_empty(),
                note,
                duration_ms: 1800,
                volume: Some((capacity, capacity.saturating_sub(tree.root().alloc + 9 * GB))),
                tree: &tree,
                issues: &[],
                issue_count: 0,
            },
        )?;
    }
    Ok(loc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{film, insights, rules::Matcher};

    #[test]
    fn sample_history_tells_its_story() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("h.db")).unwrap();
        let loc = install(&s).unwrap();
        assert_eq!(install(&s).unwrap().id, loc.id);
        let snaps = s.snapshots(loc.id).unwrap();
        assert_eq!(snaps.len(), 31);
        let film = film::film(&s, &snaps, "", 2000).unwrap();
        // The film project is gone at the end, not "tiny".
        let movie = film.nodes.iter().position(|n| n.name == "lighthouse").unwrap();
        assert_eq!(*film.nodes[movie].sizes.last().unwrap(), -1);
        assert_eq!(film.path_of(movie as u32), "home/sam/Videos/lighthouse");
        for n in film.nodes.iter().skip(1) {
            for (f, &v) in n.sizes.iter().enumerate() {
                assert!(v <= film.nodes[n.parent as usize].sizes[f].max(0));
            }
        }
        let (a, b) = (&snaps[20], snaps.last().unwrap());
        let (ta, tb) = (s.tree(a.id).unwrap(), s.tree(b.id).unwrap());
        let (rules, _) = Matcher::load(None, "/", Some("/home/sam"));
        let found = insights::derive(&insights::Input {
            snaps: &snaps,
            film: &film,
            before: Some((a, &ta)),
            after: (b, &tb),
            rules: &rules,
        });
        let text: Vec<_> = found.iter().map(|i| i.to_string()).collect();
        let all = text.join("\n");
        for expected in ["run out", "Docker shrank", "var/log/journal is growing", "untouched"] {
            assert!(all.contains(expected), "missing {expected:?} in:\n{all}");
        }
    }
}
