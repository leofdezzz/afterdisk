//! Reproducible engine benchmark on synthetic trees.
//!
//! cargo run --release -p afterdisk-core --example bench -- [entries] [captures]

use afterdisk_core::scan::{Tree, TreeBuilder};
use afterdisk_core::store::{NewSnapshot, Store};
use afterdisk_core::text::bytes;
use afterdisk_core::{codec, diff, film, rules::Matcher};
use std::time::Instant;

/// A home-like tree: ~12 files per folder, ~1% of files change per generation.
fn tree(entries: u64, generation: u64) -> Tree {
    let mut b = TreeBuilder::new();
    let mix = |x: u64| {
        let x = (x ^ (x >> 31)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        x ^ (x >> 29)
    };
    for i in 0..entries {
        let r = mix(i + 1);
        let dir = i / 12;
        let touched = (1..=generation).rev().find(|g| mix(i * 131 + g).is_multiple_of(100));
        let size = (r % 60_000) * if r.is_multiple_of(50) { 400 } else { 1 };
        let size = size + touched.unwrap_or(0) * 5000;
        let mtime = 1_600_000_000 + (r % 100_000_000) as i64 + touched.unwrap_or(0) as i64;
        let path = format!(
            "area{}/project-{}/src{}/file_{:x}.{}",
            dir % 23,
            dir % 1999,
            dir,
            r % 0xffff_ffff,
            ["rs", "js", "json", "png", "o"][(r % 5) as usize]
        );
        b.file_ino(&path, size, mtime, 300 + i * 3 + r % 3);
    }
    b.build()
}

fn timed<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("{label:<34} {:>9.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    out
}

fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<u64>().expect("a number"));
    let entries = args.next().unwrap_or(1_000_000);
    let captures = args.next().unwrap_or(10);

    let a = tree(entries, 0);
    let b = tree(entries, 1);
    println!("{} entries, ~1% changed per capture\n", a.len());
    let raw = timed("serialize", || codec::serialize(&a));
    let raw_b = codec::serialize(&b);
    let full = timed("compress whole", || codec::compress(&raw, None).unwrap());
    let patch = timed("compress as patch", || codec::compress(&raw_b, Some(&raw)).unwrap());
    println!(
        "  raw {}, whole {}, patch {}",
        bytes(raw.len() as u64),
        bytes(full.len() as u64),
        bytes(patch.len() as u64)
    );
    timed("decompress patch", || codec::decompress(&patch, Some(&raw), raw_b.len()).unwrap());
    timed("deserialize", || codec::deserialize(&raw).unwrap());
    let d = timed("diff", || diff::diff(&a, &b, ""));
    println!("  {} changes", d.changes.len());
    let rules = Matcher::builtin();
    timed("hotspots", || diff::hotspots(&a, &b, "", &rules));
    timed("find known folders", || rules.find_all(&a));
    drop((a, b, raw, raw_b, d));

    let dir = std::env::temp_dir().join(format!("afterdisk-bench-{}", std::process::id()));
    let store = Store::open(&dir.join("history.db")).unwrap();
    let loc = store.add_location(std::path::Path::new("/bench"), false).unwrap().id;
    for g in 0..captures {
        let t = tree(entries, g);
        store
            .add(
                loc,
                &NewSnapshot {
                    taken_at: g as i64 * 86_400,
                    automatic: false,
                    note: "",
                    duration_ms: 0,
                    volume: None,
                    tree: &t,
                    issues: &[],
                    issue_count: 0,
                },
            )
            .unwrap();
    }
    println!("\n{captures} captures: {} of history", bytes(store.database_size()));
    let snaps = store.snapshots(loc).unwrap();
    let f = timed("film of the root, cold", || film::film(&store, &snaps, "", 1500).unwrap());
    println!("  {} nodes", f.nodes.len());
    timed("film of one folder", || film::film(&store, &snaps, "area3", 1500).unwrap());
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}
