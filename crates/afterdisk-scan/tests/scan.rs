use afterdisk_scan::{Control, ScanOptions, flags, scan};
use std::{fs, path::Path, sync::Arc};

fn run(p: &Path, o: ScanOptions) -> afterdisk_scan::ScanOutcome {
    scan(p, &o, &Control::default(), &Arc::default()).unwrap()
}

fn populate(p: &Path) {
    for i in 0..20 {
        let d = p.join(format!("d{i}/sub"));
        fs::create_dir_all(&d).unwrap();
        for j in 0..10 {
            fs::write(d.join(format!("f{j}.txt")), vec![1u8; i * 100 + j]).unwrap();
        }
    }
}

#[test]
fn counts_match_and_order_is_deterministic() {
    let d = tempfile::tempdir().unwrap();
    populate(d.path());
    let a = run(d.path(), ScanOptions { threads: 8, ..Default::default() });
    let b = run(d.path(), ScanOptions { threads: 1, ..Default::default() });
    assert_eq!(a.tree, b.tree);
    assert_eq!(a.tree.root().files, 200);
    let expected: u64 = (0..20u64).flat_map(|i| (0..10).map(move |j| i * 100 + j)).sum();
    assert_eq!(a.tree.root().size, expected);
    assert!(a.issues.is_empty());
}

#[test]
fn excludes_by_name_and_path() {
    let d = tempfile::tempdir().unwrap();
    populate(d.path());
    let root = fs::canonicalize(d.path()).unwrap();
    let path = root.join("d2").to_string_lossy().replace(r"\\?\", "");
    let o = ScanOptions { excludes: vec!["f0.*".into(), path], ..Default::default() };
    let t = run(d.path(), o).tree;
    let d2 = t.find("d2").unwrap();
    assert!(t.node(d2).has(flags::SKIPPED));
    assert_eq!(t.node(d2).files, 0);
    let f0 = t.find("d3/sub/f0.txt").unwrap();
    assert!(t.node(f0).has(flags::SKIPPED));
}

#[test]
fn hard_links_are_counted_once() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("a"), vec![7u8; 100_000]).unwrap();
    fs::hard_link(d.path().join("a"), d.path().join("b")).unwrap();
    let t = run(d.path(), ScanOptions::default()).tree;
    assert_eq!(t.root().size, 100_000);
    assert!(!t.node(t.find("a").unwrap()).has(flags::HARDLINK_DUP));
    assert!(t.node(t.find("b").unwrap()).has(flags::HARDLINK_DUP));
}

#[test]
fn a_file_is_not_a_root() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("x");
    fs::write(&f, "x").unwrap();
    assert!(scan(&f, &ScanOptions::default(), &Control::default(), &Arc::default()).is_err());
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn symlinks_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        populate(d.path());
        symlink(d.path(), d.path().join("loop")).unwrap();
        let t = run(d.path(), ScanOptions::default()).tree;
        let l = t.find("loop").unwrap();
        assert!(t.node(l).has(flags::SYMLINK) && !t.node(l).is_dir());
        assert_eq!(t.root().files, 201);
    }

    #[test]
    fn sparse_files_report_allocation() {
        let d = tempfile::tempdir().unwrap();
        let f = fs::File::create(d.path().join("sparse")).unwrap();
        f.set_len(1 << 30).unwrap();
        let t = run(d.path(), ScanOptions::default()).tree;
        assert_eq!(t.root().size, 1 << 30);
        assert!(t.root().alloc < 1 << 20);
    }

    #[test]
    fn unreadable_directories_are_flagged() {
        let d = tempfile::tempdir().unwrap();
        populate(d.path());
        let locked = d.path().join("d1");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let readable_anyway = fs::read_dir(&locked).is_ok(); // running as root
        let out = run(d.path(), ScanOptions::default());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if !readable_anyway {
            assert_eq!(out.issue_count, 1);
            assert!(out.tree.node(out.tree.find("d1").unwrap()).has(flags::UNREADABLE));
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn invalid_utf8_names_survive() {
        use std::os::unix::ffi::OsStrExt;
        let d = tempfile::tempdir().unwrap();
        let raw = b"caf\xe9";
        fs::write(d.path().join(std::ffi::OsStr::from_bytes(raw)), "x").unwrap();
        let t = run(d.path(), ScanOptions::default()).tree;
        assert!(t.child(afterdisk_scan::Tree::ROOT, raw).is_some());
    }
}
