use crate::session::Session;
use afterdisk_core::diff::{ChangeKind, diff};
use afterdisk_core::rules::Matcher;
use afterdisk_core::scan::{NodeId, Tree, flags, stat};
use afterdisk_probe::{Kind, State, SystemChange, compare};
use afterdisk_watch::{EventKind, LiveEvent, LiveState, Writer};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const MAX_CHANGES: usize = 5000;
const MAX_TIMELINE: usize = 2000;
const MAX_TRANSIENT: usize = 200;
/// Something that changed this recently before the session was already in motion.
const ACTIVE: i64 = 600;

pub type Writers = HashMap<String, Writer>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// Changed during the session, with nothing pointing elsewhere.
    Session,
    /// Probably the normal activity of the computer.
    Background,
}

/// Why a change was placed in its group. None of these is proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// The traced command, or a process it started, had the file open for writing.
    WrittenByCommand,
    /// A process that started during the session had it open for writing.
    WriterStartedDuring,
    /// A process that was already running had it open for writing.
    WriterRunningBefore,
    /// It was already changing in the minutes before the session.
    ActiveBefore,
    /// It changed during the session; nothing else is known.
    Observed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceChange {
    pub path: String,
    pub kind: ChangeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub dir: bool,
    pub before: u64,
    pub after: u64,
    pub files: u32,
    pub group: Group,
    pub reason: Reason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<Writer>,
    /// What the folder is, if a rule recognises it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Which scanned root it belongs to.
    pub root: usize,
}

impl TraceChange {
    pub fn delta(&self) -> i64 {
        self.after as i64 - self.before as i64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    /// Files, not entries of the list: a new folder counts all its files.
    pub created: u64,
    pub modified: u64,
    pub removed: u64,
    pub moved: u64,
    pub bytes: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimelineEvent {
    #[serde(flatten)]
    pub event: LiveEvent,
    pub group: Group,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceReport {
    pub session: Session,
    pub platform: String,
    pub totals: Totals,
    pub background: Totals,
    /// Session first, largest effect first.
    pub changes: Vec<TraceChange>,
    pub total_changes: usize,
    pub system: Vec<SystemChange>,
    /// Whether the session was followed live from beginning to end.
    pub live: bool,
    pub timeline: Vec<TimelineEvent>,
    pub total_events: usize,
    /// Appeared and vanished during the session.
    pub transient: Vec<LiveEvent>,
    pub total_transient: usize,
    /// Times that lost notifications made the chronology approximate.
    pub recoveries: u64,
    pub unread: u64,
    /// System lists that could not be read.
    pub unread_system: Vec<String>,
}

pub struct Evidence<'a> {
    pub session: &'a Session,
    pub trees: &'a [(Tree, Tree)],
    pub live: Vec<(LiveState, Writers)>,
    pub command: Option<u32>,
    pub events: Vec<(usize, LiveEvent)>,
    pub before: &'a State,
    pub after: &'a State,
    pub own: &'a Path,
    pub home: Option<&'a Path>,
    pub unread: u64,
}

fn absolute(root: &str, rel: &str) -> String {
    let root = root.replace('\\', "/");
    let root = root.strip_prefix("//?/").unwrap_or(&root).trim_end_matches('/');
    if rel.is_empty() && !root.is_empty() { root.to_owned() } else { format!("{root}/{rel}") }
}

fn below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder.trim_end_matches('/'))
        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Places where programs write all the time. Elsewhere, a change during the session
/// always counts as part of it.
fn is_volatile(path: &str, home: Option<&str>) -> bool {
    let system: &[&str] =
        if cfg!(windows) { &["C:/ProgramData", "C:/Windows"] } else { &["/var", "/private/var"] };
    home.is_some_and(|h| below(path, h)) || system.iter().any(|s| below(path, s))
}

fn judge(writer: Option<&Writer>, active: bool, volatile: bool, e: &Evidence) -> (Group, Reason) {
    if let Some(w) = writer {
        if e.command.is_some_and(|c| w.pid == c || w.ancestors.contains(&c)) {
            return (Group::Session, Reason::WrittenByCommand);
        }
        // One second of slack: the kernel's clock and ours round differently.
        if w.started + 1 >= e.session.started {
            return (Group::Session, Reason::WriterStartedDuring);
        }
        // An installer may ask a running service to do the work, so this alone only
        // means background where background activity is expected.
        let group = if volatile { Group::Background } else { Group::Session };
        return (group, Reason::WriterRunningBefore);
    }
    if active && volatile {
        return (Group::Background, Reason::ActiveBefore);
    }
    (Group::Session, Reason::Observed)
}

pub fn analyse(e: Evidence) -> TraceReport {
    let home = e.home.map(|h| absolute(&h.to_string_lossy(), ""));
    let own = absolute(&e.own.to_string_lossy(), "");
    let mut changes = Vec::new();
    for (root, (a, b)) in e.trees.iter().enumerate() {
        let base = &e.session.roots[root];
        let (rules, _) = Matcher::load(None, &absolute(base, ""), home.as_deref());
        let writers: BTreeMap<String, &Writer> = e
            .live
            .get(root)
            .map(|l| l.1.iter().map(|(p, w)| (p.clone(), w)).collect())
            .unwrap_or_default();
        for c in diff(a, b, "").changes {
            let path = absolute(base, &c.path);
            // Excluded items and mount points appear in scans by name only.
            let skipped = |t: &Tree| t.find(&c.path).is_some_and(|i| t.node(i).has(flags::SKIPPED));
            if below(&path, &own) || skipped(a) || skipped(b) {
                continue;
            }
            let prefix = format!("{}/", c.path);
            let writer: Option<Writer> = if c.dir {
                let first = writers.range(prefix.clone()..).next();
                first.filter(|(p, _)| p.starts_with(&prefix)).map(|(_, w)| (*w).clone())
            } else {
                writers.get(&c.path).map(|w| (*w).clone())
            };
            let recent = |t: i64| t >= e.session.started - ACTIVE;
            let old = c.from.as_deref().unwrap_or(&c.path);
            let parent = old.rsplit_once('/').map_or("", |p| p.0);
            let active = match c.kind {
                // A new folder is news, however busy its surroundings.
                ChangeKind::Created if c.dir => false,
                ChangeKind::Modified => a.find(old).is_some_and(|i| recent(a.node(i).mtime)),
                _ => a.find(parent).is_some_and(|i| recent(a.node(i).mtime)),
            };
            let (group, reason) =
                judge(writer.as_ref(), active, is_volatile(&path, home.as_deref()), &e);
            let rule = b.find(&c.path).and_then(|i| rules.identify(b, i)).map(|r| r.name.clone());
            changes.push(TraceChange {
                path,
                kind: c.kind,
                from: c.from.as_deref().map(|f| absolute(base, f)),
                dir: c.dir,
                before: c.before,
                after: c.after,
                files: c.files,
                group,
                reason,
                writer,
                rule,
                root,
            });
        }
    }
    changes.sort_by_cached_key(|c| {
        (c.group == Group::Background, std::cmp::Reverse(c.delta().unsigned_abs()), c.path.clone())
    });
    let (mut totals, mut background) = (Totals::default(), Totals::default());
    for c in &changes {
        let t = if c.group == Group::Session { &mut totals } else { &mut background };
        let n = c.files as u64;
        match c.kind {
            ChangeKind::Created => t.created += n,
            ChangeKind::Modified => t.modified += n,
            ChangeKind::Removed => t.removed += n,
            ChangeKind::Moved => t.moved += n.max(1),
            ChangeKind::Unknown => continue,
        }
        t.bytes += c.delta();
    }

    let noise: HashSet<&str> =
        changes.iter().filter(|c| c.group == Group::Background).map(|c| c.path.as_str()).collect();
    let news: HashSet<&str> =
        changes.iter().filter(|c| c.group == Group::Session).map(|c| c.path.as_str()).collect();
    let mut transient = Vec::new();
    let mut timeline = Vec::new();
    for (root, mut ev) in e.events.iter().cloned() {
        let Some((a, b)) = e.trees.get(root) else { continue };
        let known = |t: &Tree| t.find(&ev.path).is_some();
        // Inside a new folder only the removal is seen, so either event counts.
        let passing = matches!(ev.kind, EventKind::Created | EventKind::Removed)
            && !ev.folded
            && !known(a)
            && !known(b);
        // Where the file was before the session decides whether its folder was busy.
        let parent = ev.path.rsplit_once('/').map_or("", |p| p.0);
        let busy = a.find(if ev.folded { &ev.path } else { parent });
        let busy = busy.is_some_and(|i| a.node(i).mtime >= e.session.started - ACTIVE);
        let base = &e.session.roots[root];
        ev.path = absolute(base, &ev.path);
        ev.from = ev.from.as_deref().map(|f| absolute(base, f));
        let mut up = Some(ev.path.as_str());
        let mut group = None;
        while let Some(p) = up.filter(|_| group.is_none()) {
            group = if noise.contains(p) {
                Some(Group::Background)
            } else if news.contains(p) {
                Some(Group::Session)
            } else {
                None
            };
            up = p.rsplit_once('/').map(|p| p.0);
        }
        let group = group.unwrap_or_else(|| {
            judge(ev.writer.as_ref(), busy, is_volatile(&ev.path, home.as_deref()), &e).0
        });
        if passing && group == Group::Session {
            transient.push(ev.clone());
        }
        timeline.push(TimelineEvent { event: ev, group });
    }
    let total_events = timeline.len();
    if timeline.len() > MAX_TIMELINE {
        timeline.sort_by_key(|t| {
            (
                t.group == Group::Background,
                std::cmp::Reverse((t.event.delta.unsigned_abs(), t.event.files)),
            )
        });
        timeline.truncate(MAX_TIMELINE);
        timeline.sort_by_key(|t| t.event.time);
    }
    let mut seen = HashSet::new();
    transient.retain(|t| seen.insert(t.path.clone()));
    let total_transient = transient.len();
    transient.truncate(MAX_TRANSIENT);
    let total_changes = changes.len();
    changes.truncate(MAX_CHANGES);
    TraceReport {
        session: e.session.clone(),
        platform: std::env::consts::OS.into(),
        totals,
        background,
        changes,
        total_changes,
        system: compare(e.before, e.after),
        live: !e.live.is_empty(),
        timeline,
        total_events,
        transient,
        total_transient,
        recoveries: e.live.iter().map(|l| l.0.recoveries).sum(),
        unread: e.unread,
        unread_system: e.after.unreadable.clone(),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ResidueItem {
    pub path: String,
    pub dir: bool,
    /// Files that the session created and that still exist.
    pub files: u64,
    pub bytes: u64,
    pub group: Group,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Residue {
    /// Items the session created.
    pub checked: usize,
    pub gone: usize,
    pub left: Vec<ResidueItem>,
    pub files: u64,
    pub bytes: u64,
    /// Services, start-up entries and so on that are still registered.
    pub system: Vec<SystemChange>,
}

fn name(t: &Tree, id: NodeId) -> OsString {
    // SAFETY: scanned and decoded names are `OsStr::as_encoded_bytes` output, and
    // stored sessions never leave the computer that wrote them.
    unsafe { OsString::from_encoded_bytes_unchecked(t.name_bytes(id).to_vec()) }
}

/// Counts what is left of a subtree. Files that did not exist at the end of the
/// session are not counted: the user or another program may have added them.
fn remains(t: &Tree, id: NodeId, dir: &Path, sum: &mut (u64, u64)) -> bool {
    let n = name(t, id);
    let Ok(Some(e)) = stat(dir, &n) else { return false };
    if e.dir != t.node(id).is_dir() {
        return false;
    }
    if e.dir {
        let here: PathBuf = dir.join(n);
        for c in t.children(id) {
            remains(t, c, &here, sum);
        }
    } else {
        sum.0 += 1;
        sum.1 += e.alloc;
    }
    true
}

pub fn residue(r: &TraceReport, after: &[Tree], system: &State) -> Residue {
    let mut out = Residue::default();
    for c in r.changes.iter().filter(|c| c.kind == ChangeKind::Created) {
        let root = &r.session.roots[c.root];
        let tree = &after[c.root];
        let base = absolute(root, "");
        let rel = c.path.strip_prefix(&base).unwrap_or(&c.path).trim_start_matches('/');
        let Some(id) = tree.find(rel) else { continue };
        out.checked += 1;
        let dir = Path::new(root).join(rel);
        let mut sum = (0, 0);
        if remains(tree, id, dir.parent().unwrap_or(Path::new(root)), &mut sum) {
            out.files += sum.0;
            out.bytes += sum.1;
            out.left.push(ResidueItem {
                path: c.path.clone(),
                dir: c.dir,
                files: sum.0,
                bytes: sum.1,
                group: c.group,
            });
        } else {
            out.gone += 1;
        }
    }
    out.left.sort_by_key(|i| (i.group == Group::Background, std::cmp::Reverse(i.bytes)));
    out.system = r
        .system
        .iter()
        .filter(|s| s.kind == Kind::Added && system.contains(s.area, &s.name))
        .cloned()
        .collect();
    out
}
