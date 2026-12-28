use afterdisk_scan::{Control, ScanOptions, scan};
use afterdisk_watch::{AlertKind, EventKind, LiveEvent, LiveState, Monitor, Options, Thresholds};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

fn start(root: &Path, options: Options) -> Monitor {
    Monitor::start(root, options, &Control::default()).unwrap()
}

fn total(root: &Path) -> i64 {
    let o = scan(root, &ScanOptions::default(), &Control::default(), &Arc::default()).unwrap();
    o.tree.root().alloc as i64
}

fn until(m: &Monitor, what: &str, ok: impl Fn(&LiveState) -> bool) -> LiveState {
    let start = Instant::now();
    loop {
        let s = m.state();
        if ok(&s) {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timed out: {what}\n{s:#?}");
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn reports_what_happened_with_exact_sizes() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir(r.join("logs")).unwrap();
    fs::write(r.join("logs/app.log"), vec![1; 10_000]).unwrap();
    fs::write(r.join("old.bin"), vec![1; 300_000]).unwrap();
    let before = total(r);
    let m = start(r, Options::default());

    fs::write(r.join("logs/app.log"), vec![1; 900_000]).unwrap();
    fs::create_dir_all(r.join("app/lib/deep")).unwrap();
    fs::write(r.join("app/lib/deep/x.so"), vec![1; 50_000]).unwrap();
    let s = until(&m, "growth", |s| s.created >= 1 && s.modified >= 1);
    assert_eq!(s.delta, total(r) - before);

    fs::rename(r.join("app"), r.join("application")).unwrap();
    let s = until(&m, "rename", |s| s.renamed == 1);
    let e = s.recent.iter().find(|e| e.kind == EventKind::Renamed).unwrap();
    assert_eq!((e.from.as_deref(), e.path.as_str(), e.delta), (Some("app"), "application", 0));

    // The renamed folder is still followed, under its new name.
    fs::write(r.join("application/lib/deep/y.so"), vec![1; 70_000]).unwrap();
    until(&m, "write after rename", |s| {
        s.recent.iter().any(|e| e.path == "application/lib/deep/y.so")
    });
    fs::remove_dir_all(r.join("application")).unwrap();
    fs::remove_file(r.join("old.bin")).unwrap();
    until(&m, "removal", |s| s.delta == total(r) - before && s.removed >= 3);
}

/// Whatever happens, in whatever order, the running total must agree with a scan.
#[test]
fn random_activity_converges_to_the_truth() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let before = total(r);
    let m = start(r, Options { settle: Duration::from_millis(40), ..Default::default() });
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    for i in 0..4000 {
        let dir = r.join(format!("a{}/b{}", rnd(5), rnd(4)));
        let file = dir.join(format!("f{}", rnd(12)));
        match rnd(10) {
            0..=5 => {
                let _ = fs::create_dir_all(&dir);
                let _ = fs::write(&file, vec![1u8; rnd(60_000) as usize]);
            }
            6 => drop(fs::remove_file(&file)),
            7 => drop(fs::rename(&file, r.join(format!("a{}/moved{}", rnd(5), rnd(9))))),
            8 => drop(fs::rename(r.join(format!("a{}", rnd(5))), r.join(format!("a{}", rnd(5))))),
            _ if rnd(4) == 0 => drop(fs::remove_dir_all(&dir)),
            _ => {}
        }
        if i % 400 == 0 {
            thread::sleep(Duration::from_millis(60));
        }
    }
    let want = total(r) - before;
    until(&m, "convergence", |s| s.delta == want);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(m.state().delta, want);
}

#[test]
fn floods_are_folded_and_raise_alerts() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let seen: Arc<Mutex<Vec<LiveEvent>>> = Arc::default();
    let sink = seen.clone();
    let m = start(
        r,
        Options {
            thresholds: Thresholds { growth_per_minute: 1 << 20, removed_in_ten_seconds: 500 },
            on_event: Some(Box::new(move |e| sink.lock().unwrap().push(e.clone()))),
            ..Default::default()
        },
    );
    let make = |i: usize| fs::write(r.join(format!("{i}.dat")), vec![1; 5000]).unwrap();
    (0..3000).for_each(make);
    until(&m, "creation", |s| s.created == 3000);
    for e in fs::read_dir(r).unwrap() {
        fs::remove_file(e.unwrap().path()).unwrap();
    }
    let s = until(&m, "deletion", |s| s.removed == 3000);
    assert_eq!(s.delta, 0);
    let kinds: Vec<_> = s.alerts.iter().map(|a| a.kind).collect();
    assert!(kinds.contains(&AlertKind::Growth) && kinds.contains(&AlertKind::Deletions));
    drop(m);
    assert!(seen.lock().unwrap().len() < 200);
}

#[test]
fn ignores_excluded_and_own_paths() {
    let d = tempfile::tempdir().unwrap();
    let r = fs::canonicalize(d.path()).unwrap();
    fs::create_dir_all(r.join("own")).unwrap();
    let m = start(
        &r,
        Options {
            scan: ScanOptions { excludes: vec!["*.tmp".into()], ..Default::default() },
            ignore: vec![r.join("own")],
            ..Default::default()
        },
    );
    fs::write(r.join("own/history.db"), "x").unwrap();
    fs::write(r.join("a.tmp"), "x").unwrap();
    fs::write(r.join("real"), "x").unwrap();
    let s = until(&m, "event", |s| s.created == 1);
    assert_eq!(s.recent[0].path, "real");
}

#[test]
#[cfg(target_os = "linux")]
fn names_the_process_that_holds_the_file() {
    let d = tempfile::tempdir().unwrap();
    let r = fs::canonicalize(d.path()).unwrap();
    let m = start(&r, Options::default());
    let mut child = std::process::Command::new("sh")
        .args([
            "-c",
            "exec 3>held.log; for i in 1 2 3 4 5 6 7 8; do echo line >&3; sleep 0.2; done",
        ])
        .current_dir(&r)
        .spawn()
        .unwrap();
    let s = until(&m, "writer", |s| s.recent.iter().any(|e| e.writer.is_some()));
    let w = s.recent.iter().find_map(|e| e.writer.clone()).unwrap();
    assert_eq!((w.pid, w.name.as_str()), (child.id(), "sh"));
    assert!((w.started - s.since).abs() < 10);
    child.wait().unwrap();
}
