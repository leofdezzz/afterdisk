use afterdisk_core::diff::ChangeKind;
use afterdisk_core::report::Format;
use afterdisk_core::scan::Control;
use afterdisk_trace::{Group, Options, Reason, Totals, TraceReport, Traces, render};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    traces: Traces,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(dir.path()).unwrap();
    let (root, home) = (base.join("disk"), base.join("disk/home/ana"));
    fs::create_dir_all(home.join("app-data")).unwrap();
    fs::create_dir_all(root.join("opt")).unwrap();
    fs::write(root.join("opt/tool.conf"), "a").unwrap();
    // Untouched for a day, or macOS, with its temporary folders below /private/var,
    // would take everything here for background activity.
    #[cfg(unix)]
    for p in ["opt/tool.conf", "opt", ""] {
        let day = std::time::Duration::from_secs(86_400);
        let f = fs::File::open(root.join(p)).unwrap();
        f.set_modified(std::time::SystemTime::now() - day).unwrap();
    }
    // The tool's own data is inside the traced folder, as in real life.
    let traces = Traces::open(&home.join("afterdisk"), Some(home.clone()));
    Lab { _dir: dir, root, home, traces }
}

fn options(l: &Lab) -> Options {
    Options {
        name: "Agent".into(),
        roots: vec![l.root.clone()],
        excludes: vec!["*.skip".into()],
        ..Default::default()
    }
}

fn find<'a>(r: &'a TraceReport, end: &str) -> &'a afterdisk_trace::TraceChange {
    r.changes.iter().find(|c| c.path.ends_with(end)).unwrap_or_else(|| panic!("{end}: {r:#?}"))
}

/// Both groups together. Temporary folders are inside the home folder on Windows and
/// under /private/var on macOS, where fresh activity counts as background.
fn all(r: &TraceReport) -> Totals {
    let (a, b) = (r.totals, r.background);
    Totals {
        created: a.created + b.created,
        modified: a.modified + b.modified,
        removed: a.removed + b.removed,
        moved: a.moved + b.moved,
        bytes: a.bytes + b.bytes,
    }
}

fn install(root: &Path) {
    fs::create_dir_all(root.join("opt/agent/lib")).unwrap();
    fs::write(root.join("opt/agent/lib/core.so"), vec![1; 400_000]).unwrap();
    fs::write(root.join("opt/ignored.skip"), "x").unwrap();
    fs::write(root.join("opt/agent/run"), vec![1; 9000]).unwrap();
    fs::write(root.join("opt/tool.conf"), "changed").unwrap();
}

#[test]
fn records_reports_and_finds_residue() {
    let l = lab();
    let rec = l.traces.record(&options(&l), &Control::default()).unwrap();
    let id = rec.session().id;
    assert!(l.traces.delete(id).is_err() && l.traces.report(id).is_err());
    fs::write(l.root.join("opt/setup.tmp"), vec![1; 50_000]).unwrap();
    fs::create_dir(l.root.join("opt/agent")).unwrap();
    fs::write(l.root.join("opt/agent/part.tmp"), vec![1; 50_000]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    install(&l.root);
    fs::remove_file(l.root.join("opt/setup.tmp")).unwrap();
    fs::remove_file(l.root.join("opt/agent/part.tmp")).unwrap();
    let r = rec.finish(&Control::default(), &Arc::default()).unwrap();

    let agent = find(&r, "/opt/agent");
    assert_eq!((agent.kind, agent.dir, agent.files), (ChangeKind::Created, true, 2));
    assert_eq!((agent.group, agent.reason), (Group::Session, Reason::Observed));
    assert_eq!(find(&r, "/opt/tool.conf").kind, ChangeKind::Modified);
    assert_eq!((all(&r).created, all(&r).modified), (2, 1));
    assert!(r.live && !r.timeline.is_empty());
    assert!(r.transient.iter().any(|t| t.path.ends_with("opt/setup.tmp")), "{r:#?}");
    assert_eq!(r.total_transient, 2, "{:#?}", r.transient);
    assert!(!r.changes.iter().any(|c| c.path.contains("afterdisk")), "own files: {r:#?}");

    // A stored report reads back the same, and hides names when asked to.
    let r = l.traces.report(id).unwrap();
    let html = render(Format::Html, r.clone(), false);
    assert!(html.contains("What Agent changed") && !html.contains(".skip"));
    for f in [Format::Html, Format::Markdown, Format::Json] {
        let text = render(f, r.clone(), true);
        assert!(!text.contains("ana/") && !text.contains("Agent") && !text.contains("agent"));
    }

    // An uninstaller that forgets something.
    fs::remove_file(l.root.join("opt/agent/run")).unwrap();
    fs::write(l.root.join("opt/agent/mine.txt"), "added later by the user").unwrap();
    let left = l.traces.residue(id).unwrap();
    assert_eq!((left.checked, left.gone, left.files), (1, 0, 1));
    assert!(left.bytes >= 400_000);
    fs::remove_dir_all(l.root.join("opt/agent")).unwrap();
    let left = l.traces.residue(id).unwrap();
    assert_eq!((left.gone, left.left.len()), (1, 0));
    l.traces.delete(id).unwrap();
    assert!(l.traces.list().is_empty());
}

#[test]
fn an_interrupted_session_can_be_finished_later() {
    let l = lab();
    let rec = l.traces.record(&options(&l), &Control::default()).unwrap();
    let id = rec.session().id;
    drop(rec); // as if the process had been killed or the computer restarted
    install(&l.root);
    let s = l.traces.session(id).unwrap();
    assert!(s.is_open());
    let r = l.traces.finish(id, &Control::default(), &Arc::default()).unwrap();
    assert!(!r.live);
    assert_eq!(all(&r).created, 2);
    assert!(l.traces.finish(id, &Control::default(), &Arc::default()).is_err());

    let s = l.traces.prepare(&options(&l), &Control::default(), &Arc::default()).unwrap();
    assert_eq!(s.id, id + 1);
    fs::remove_dir_all(l.root.join("opt/agent")).unwrap();
    let r = l.traces.finish(s.id, &Control::default(), &Arc::default()).unwrap();
    assert_eq!(all(&r).removed, 2);
}

#[test]
fn ordinary_activity_is_set_apart_but_not_hidden() {
    let l = lab();
    // Being written right before the session starts, like a log or a browser profile.
    fs::write(l.home.join("app-data/state.db"), vec![1; 5000]).unwrap();
    let rec = l.traces.record(&options(&l), &Control::default()).unwrap();
    fs::write(l.home.join("app-data/state.db"), vec![1; 90_000]).unwrap();
    fs::create_dir(l.home.join("app-data/new-app")).unwrap();
    fs::write(l.home.join("app-data/new-app/x"), vec![1; 5000]).unwrap();
    let r = rec.finish(&Control::default(), &Arc::default()).unwrap();
    let db = find(&r, "state.db");
    assert_eq!((db.group, db.reason), (Group::Background, Reason::ActiveBefore));
    assert_eq!(find(&r, "new-app").group, Group::Session);
    assert_eq!((r.background.modified, r.totals.modified), (1, 0));
}

#[test]
#[cfg(target_os = "linux")]
fn recognises_the_traced_command() {
    let l = lab();
    let mut rec = l.traces.record(&options(&l), &Control::default()).unwrap();
    // The write happens in a grandchild that keeps the file open for a moment.
    let script =
        "sh -c 'exec 3>opt/slow.bin; echo x >&3; sleep 1; echo y >&3; sleep 0.6; true'; true";
    let mut child =
        std::process::Command::new("sh").args(["-c", script]).current_dir(&l.root).spawn().unwrap();
    rec.set_command(child.id());
    child.wait().unwrap();
    let r = rec.finish(&Control::default(), &Arc::default()).unwrap();
    let c = find(&r, "slow.bin");
    assert_eq!((c.group, c.reason), (Group::Session, Reason::WrittenByCommand), "{c:#?}");
    assert_eq!(c.writer.as_ref().unwrap().name, "sh");
}
