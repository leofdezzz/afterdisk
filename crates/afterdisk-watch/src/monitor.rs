use crate::WatchError;
use crate::known::{Item, Known, os_name};
use crate::source::{Filter, Inbox, Source};
use crate::writers::{self, Writer};
use afterdisk_scan::{
    Control, Excludes, ScanOptions, Tree, flags, is_mount_point, list, real_path, scan, stat,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RECENT: usize = 300;
const MAX_FOLDERS: usize = 4000;
const MAX_WRITERS: usize = 20_000;
/// Changes of one kind in one folder and batch beyond this become one event.
const FOLD: usize = 8;
const POLL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Created,
    Modified,
    Removed,
    Renamed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveEvent {
    pub time: i64,
    pub kind: EventKind,
    /// Relative to the watched root, `/`-separated.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub dir: bool,
    /// Files involved. When `folded`, `path` is the folder they are in.
    pub files: u64,
    pub folded: bool,
    pub delta: i64,
    /// Who had the file open for writing. Evidence, not proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<Writer>,
    /// Found by a rescan after notifications were lost; the time is approximate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Activity {
    pub path: String,
    pub delta: i64,
    /// Bytes added plus bytes removed.
    pub churn: u64,
    pub changes: u64,
    pub last: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertKind {
    Growth,
    Deletions,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Alert {
    pub time: i64,
    pub kind: AlertKind,
    /// The folder that contributed most.
    pub path: String,
    /// Bytes for growth, files for deletions.
    pub amount: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    /// Bytes gained within a minute; 0 disables.
    pub growth_per_minute: u64,
    /// Files removed within ten seconds; 0 disables.
    pub removed_in_ten_seconds: u64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self { growth_per_minute: 2 << 30, removed_in_ten_seconds: 2000 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The system tells us where to look.
    Events,
    /// It cannot, so the whole folder is scanned periodically.
    Polling,
}

#[derive(Clone, Debug, Serialize)]
pub struct LiveState {
    pub root: String,
    pub since: i64,
    pub mode: Mode,
    /// Why polling is in use.
    pub reason: Option<String>,
    pub watched: usize,
    pub delta: i64,
    pub created: u64,
    pub modified: u64,
    pub removed: u64,
    pub renamed: u64,
    /// Times that lost notifications forced a rescan.
    pub recoveries: u64,
    /// Newest first.
    pub recent: Vec<LiveEvent>,
    /// Busiest first.
    pub folders: Vec<Activity>,
    pub alerts: Vec<Alert>,
}

type OnEvent = Box<dyn Fn(&LiveEvent) + Send>;
type OnAlert = Box<dyn Fn(&Alert) + Send>;

pub struct Options {
    pub scan: ScanOptions,
    /// Absolute paths whose activity is our own.
    pub ignore: Vec<PathBuf>,
    pub thresholds: Thresholds,
    /// How long to let a burst gather before looking.
    pub settle: Duration,
    pub on_event: Option<OnEvent>,
    pub on_alert: Option<OnAlert>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scan: ScanOptions::default(),
            ignore: Vec::new(),
            thresholds: Thresholds::default(),
            settle: Duration::from_millis(250),
            on_event: None,
            on_alert: None,
        }
    }
}

struct Stats {
    state: LiveState,
    recent: VecDeque<LiveEvent>,
    folders: HashMap<String, Activity>,
    writers: HashMap<String, Writer>,
}

pub struct Monitor {
    baseline: Option<Arc<Tree>>,
    inbox: Arc<Inbox>,
    stats: Arc<Mutex<Stats>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn text(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) { s.replace('\\', "/") } else { s.into_owned() }
}

impl Monitor {
    /// Scans `root` and follows it until dropped. `control` cancels the initial scan.
    pub fn start(root: &Path, options: Options, control: &Control) -> Result<Self, WatchError> {
        let first = scan(root, &options.scan, control, &Arc::default())?;
        let root = first.root.clone();
        let excludes = Arc::new(Excludes::new(&options.scan.excludes));
        let ignore: Arc<Vec<PathBuf>> = Arc::new(
            options
                .ignore
                .iter()
                .map(|p| real_path(p).unwrap_or_else(|_| p.clone()))
                .filter_map(|p| p.strip_prefix(&root).ok().map(Into::into))
                .collect(),
        );
        let filter: Filter = {
            let (root, excludes, ignore) = (root.clone(), excludes.clone(), ignore.clone());
            Arc::new(move |rel: &Path| {
                let (Some(dir), Some(name)) = (rel.parent(), rel.file_name()) else { return true };
                !ignore.iter().any(|i| rel.starts_with(i))
                    && !excludes.matches(&root.join(dir), name)
            })
        };
        let inbox = Arc::new(Inbox::default());
        let mut known = Known::new(Arc::new(first.tree));
        // Watch first, then scan again: changes made while the watches were being set up
        // are in the second scan, later ones arrive as hints.
        let source = Source::start(&root, inbox.clone(), filter.clone()).and_then(|s| {
            let wanted = |k: &Known| -> Vec<PathBuf> {
                k.directories().into_iter().filter(|d| filter(d)).collect()
            };
            s.cover(&wanted(&known))?;
            if let Ok(second) = scan(&root, &options.scan, control, &Arc::default()) {
                known = Known::new(Arc::new(second.tree));
                s.cover(&wanted(&known))?;
            }
            Ok(s)
        });
        let (source, reason) = match source {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e.0)),
        };
        if control.is_cancelled() {
            return Err(afterdisk_scan::ScanError::Cancelled.into());
        }
        let stats = Arc::new(Mutex::new(Stats {
            state: LiveState {
                root: root.to_string_lossy().into_owned(),
                since: now(),
                mode: if source.is_some() { Mode::Events } else { Mode::Polling },
                reason,
                watched: source.as_ref().map_or(0, Source::watched),
                delta: 0,
                created: 0,
                modified: 0,
                removed: 0,
                renamed: 0,
                recoveries: 0,
                recent: Vec::new(),
                folders: Vec::new(),
                alerts: Vec::new(),
            },
            recent: VecDeque::new(),
            folders: HashMap::new(),
            writers: HashMap::new(),
        }));
        let baseline = Some(known.tree());
        let mut worker = Worker {
            root,
            known,
            source,
            filter,
            inbox: inbox.clone(),
            stats: stats.clone(),
            window: VecDeque::new(),
            quiet_until: [0; 2],
            next_lookup: Instant::now(),
            writers: HashMap::new(),
            options,
        };
        let thread = std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || worker.run())
            .map_err(|e| WatchError::Source(e.to_string()))?;
        Ok(Self { baseline, inbox, stats, thread: Some(thread) })
    }

    pub fn state(&self) -> LiveState {
        let s = self.stats.lock().unwrap();
        let mut out = s.state.clone();
        out.recent = s.recent.iter().rev().cloned().collect();
        let mut folders: Vec<_> = s.folders.values().cloned().collect();
        folders.sort_by_key(|a| std::cmp::Reverse((a.churn, a.changes)));
        folders.truncate(40);
        out.folders = folders;
        out
    }

    /// The scan that events are relative to. Can be taken once.
    pub fn take_baseline(&mut self) -> Option<Arc<Tree>> {
        self.baseline.take()
    }

    /// Accounts for everything up to now, then stops following.
    pub fn finish(mut self) -> (LiveState, HashMap<String, Writer>) {
        self.inbox.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        (self.state(), self.writers())
    }

    /// Files that some process was seen writing.
    pub fn writers(&self) -> HashMap<String, Writer> {
        self.stats.lock().unwrap().writers.clone()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.inbox.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Found {
    kind: EventKind,
    path: PathBuf,
    from: Option<PathBuf>,
    dir: bool,
    ino: u64,
    mtime: i64,
    files: u64,
    before: u64,
    after: u64,
}

/// `(time, bytes gained, files removed, folder)`
type Burst = (i64, i64, u64, String);

struct Worker {
    root: PathBuf,
    known: Known,
    source: Option<Source>,
    filter: Filter,
    inbox: Arc<Inbox>,
    stats: Arc<Mutex<Stats>>,
    /// The last minute, for alerts.
    window: VecDeque<Burst>,
    quiet_until: [i64; 2],
    next_lookup: Instant,
    /// Absolute path -> writer, for the batch being gathered.
    writers: HashMap<PathBuf, Writer>,
    options: Options,
}

impl Worker {
    fn run(&mut self) {
        while self.inbox.wait(self.source.is_none().then_some(POLL)) {
            if self.source.is_none() {
                self.rescan(false);
                continue;
            }
            self.inbox.settle(self.options.settle);
            let hints = self.inbox.take();
            // Everything noticed before stopping is still accounted for.
            if hints.lost {
                self.stats.lock().unwrap().state.recoveries += 1;
                self.rescan(true);
            } else if !hints.paths.is_empty() {
                let found = self.reconcile(hints.paths.into_iter().collect());
                self.publish(found, false);
            }
            if hints.stop {
                return;
            }
        }
        // Stopped while idle or mid-burst: one last look.
        let hints = self.inbox.take();
        if self.source.is_some() && !hints.paths.is_empty() {
            let found = self.reconcile(hints.paths.into_iter().collect());
            self.publish(found, false);
        }
    }

    /// Looks at each hinted path and records how it differs from what was known.
    fn reconcile(&mut self, mut hints: Vec<(PathBuf, OsString)>) -> Vec<Found> {
        // Parents first, so that a whole new or deleted folder is one change.
        hints.sort_by_cached_key(|(d, n)| (d.components().count(), d.clone(), n.clone()));
        let mut found = Vec::new();
        for (dir, name) in hints {
            let rel = dir.join(&name);
            if !(self.filter)(&rel) || self.known.is_opaque(&rel) {
                continue;
            }
            let old = self.known.get(&dir, &name);
            // Unreadable is not the same as gone.
            let Ok(new) = stat(&self.root.join(&dir), &name) else { continue };
            match (old, new) {
                (None, None) => {}
                (Some(o), None) => found.push(self.remove(&dir, &name, o)),
                (None, Some(e)) => {
                    // A child may be hinted although its parent is already gone again.
                    if dir.as_os_str().is_empty() || self.exists(&dir) {
                        found.push(self.create(&dir, &name, Item::found(&e)));
                    }
                }
                (Some(o), Some(e)) if o.dir != e.dir => {
                    found.push(self.remove(&dir, &name, o));
                    found.push(self.create(&dir, &name, Item::found(&e)));
                }
                (Some(o), Some(e)) if o.dir => {
                    if o.ino != e.ino && !is_mount_point(&self.root.join(&rel)) {
                        found.push(self.remove(&dir, &name, o));
                        found.push(self.create(&dir, &name, Item::found(&e)));
                    }
                }
                (Some(o), Some(e)) => {
                    // Saving through a temporary file replaces the inode: still an edit.
                    if (o.alloc, o.mtime, o.ino) != (e.alloc, e.mtime, e.ino) {
                        let counted = if o.ino == e.ino { o.counted } else { !e.linked };
                        let item = Item { counted, ..Item::found(&e) };
                        self.known.set(&dir, &name, Some(item));
                        found.push(Found {
                            kind: EventKind::Modified,
                            path: rel,
                            from: None,
                            dir: false,
                            ino: e.ino,
                            mtime: e.mtime,
                            files: 1,
                            before: o.bytes(),
                            after: item.bytes(),
                        });
                    }
                }
            }
        }
        pair_renames(found)
    }

    fn exists(&self, dir: &Path) -> bool {
        match (dir.parent(), dir.file_name()) {
            (Some(p), Some(n)) => self.known.get(p, n).is_some_and(|i| i.dir),
            _ => true,
        }
    }

    fn remove(&mut self, dir: &Path, name: &std::ffi::OsStr, old: Item) -> Found {
        let rel = dir.join(name);
        let (mut files, mut before) = (u64::from(!old.dir), old.bytes());
        if old.dir {
            for (p, i) in self.known.below(&rel) {
                files += u64::from(!i.dir);
                before += i.bytes();
                self.known.set(p.parent().unwrap(), p.file_name().unwrap(), None);
            }
        }
        self.known.set(dir, name, None);
        Found {
            kind: EventKind::Removed,
            path: rel,
            from: None,
            dir: old.dir,
            ino: old.ino,
            mtime: old.mtime,
            files,
            before,
            after: 0,
        }
    }

    fn create(&mut self, dir: &Path, name: &std::ffi::OsStr, new: Item) -> Found {
        let rel = dir.join(name);
        self.known.set(dir, name, Some(new));
        let (mut files, mut after) = (u64::from(!new.dir), new.bytes());
        if new.dir && !is_mount_point(&self.root.join(&rel)) {
            let mut stack = vec![rel.clone()];
            while let Some(d) = stack.pop() {
                for (n, e) in list(&self.root.join(&d)).unwrap_or_default() {
                    let p = d.join(&n);
                    if !(self.filter)(&p) {
                        continue;
                    }
                    let item = Item::found(&e);
                    files += u64::from(!item.dir);
                    after += item.bytes();
                    self.known.set(&d, &n, Some(item));
                    if item.dir {
                        stack.push(p);
                    }
                }
            }
        }
        Found {
            kind: EventKind::Created,
            path: rel,
            from: None,
            dir: new.dir,
            ino: new.ino,
            mtime: new.mtime,
            files,
            before: 0,
            after,
        }
    }

    /// Compares everything with a fresh scan and continues from there.
    fn rescan(&mut self, recovering: bool) {
        // Hints that arrive from here on are looked at after the scan.
        let Ok(out) = scan(&self.root, &self.options.scan, &Control::default(), &Arc::default())
        else {
            return;
        };
        let tree = out.tree;
        let mut found = Vec::new();
        let mut stack = vec![(PathBuf::new(), Tree::ROOT)];
        while let Some((dir, id)) = stack.pop() {
            let mut old = self.known.children(&dir);
            for c in tree.children(id) {
                let name = os_name(&tree, c);
                let rel = dir.join(&name);
                let n = tree.node(c);
                let before = old.remove(&name);
                if !(self.filter)(&rel) || n.is_opaque() {
                    continue;
                }
                let bytes = if n.has(flags::HARDLINK_DUP) { 0 } else { n.alloc };
                let make = |kind, before| Found {
                    kind,
                    path: rel.clone(),
                    from: None,
                    dir: n.is_dir(),
                    ino: n.ino,
                    mtime: n.mtime,
                    files: n.files as u64,
                    before,
                    after: bytes,
                };
                match before {
                    None => found.push(make(EventKind::Created, 0)),
                    Some(o) if o.dir && n.is_dir() => stack.push((rel, c)),
                    Some(o) if o.dir != n.is_dir() => {
                        found.push(self.remove(&dir, &name, o));
                        found.push(make(EventKind::Created, 0));
                    }
                    Some(o) if (o.alloc, o.mtime, o.ino) != (n.alloc, n.mtime, n.ino) => {
                        found.push(make(EventKind::Modified, o.bytes()));
                    }
                    Some(_) => {}
                }
            }
            for (name, o) in old {
                if (self.filter)(&dir.join(&name)) {
                    found.push(self.remove(&dir, &name, o));
                }
            }
        }
        self.known = Known::new(Arc::new(tree));
        if let Some(s) = &self.source {
            let dirs: Vec<_> =
                self.known.directories().into_iter().filter(|d| (self.filter)(d)).collect();
            if let Err(e) = s.cover(&dirs) {
                self.source = None;
                let mut st = self.stats.lock().unwrap();
                (st.state.mode, st.state.reason) = (Mode::Polling, Some(e.0));
            }
        }
        self.publish(pair_renames(found), recovering);
    }

    /// Finds writers for changed files, spending at most about 5 % of the time on it.
    fn look_for_writers(&mut self, found: &[Found]) {
        self.writers.clear();
        if Instant::now() < self.next_lookup {
            return;
        }
        let paths: HashSet<PathBuf> = found
            .iter()
            .filter(|f| !f.dir && f.kind != EventKind::Removed)
            .map(|f| self.root.join(&f.path))
            .collect();
        if paths.is_empty() {
            return;
        }
        let start = Instant::now();
        self.writers = writers::find(&paths);
        self.next_lookup = Instant::now() + start.elapsed() * 20;
    }

    fn publish(&mut self, found: Vec<Found>, recovered: bool) {
        if found.is_empty() {
            return;
        }
        self.look_for_writers(&found);
        let time = now();
        let mut groups: HashMap<(PathBuf, EventKind), Vec<Found>> = HashMap::new();
        for f in found {
            let parent = f.path.parent().unwrap_or(Path::new("")).to_owned();
            groups.entry((parent, f.kind)).or_default().push(f);
        }
        let mut events = Vec::new();
        let mut seen = Vec::new();
        for ((parent, kind), list) in groups {
            let mut writer = None;
            let delta: i64 = list.iter().map(|f| f.after as i64 - f.before as i64).sum();
            let fold = list.len() > FOLD;
            let files = list.iter().map(|f| f.files).sum();
            for f in list {
                let w = self.writers.get(&self.root.join(&f.path)).cloned();
                if let Some(w) = &w {
                    seen.push((text(&f.path), w.clone()));
                }
                if fold {
                    writer = w.or(writer);
                    continue;
                }
                events.push(LiveEvent {
                    time,
                    kind,
                    path: text(&f.path),
                    from: f.from.as_deref().map(text),
                    dir: f.dir,
                    files: f.files,
                    folded: false,
                    delta: f.after as i64 - f.before as i64,
                    writer: w,
                    recovered,
                });
            }
            if fold {
                events.push(LiveEvent {
                    time,
                    kind,
                    path: text(&parent),
                    from: None,
                    dir: true,
                    files,
                    folded: true,
                    delta,
                    writer,
                    recovered,
                });
            }
        }
        events.sort_by(|a, b| a.path.cmp(&b.path));
        let alerts = self.alerts(&events, time);

        let mut s = self.stats.lock().unwrap();
        if s.writers.len() < MAX_WRITERS {
            s.writers.extend(seen);
        }
        for e in &events {
            s.state.delta += e.delta;
            let n = e.files.max(1);
            match e.kind {
                EventKind::Created => s.state.created += n,
                EventKind::Modified => s.state.modified += n,
                EventKind::Removed => s.state.removed += n,
                EventKind::Renamed => s.state.renamed += 1,
            }
            let folder = folder_of(e);
            let a = s
                .folders
                .entry(folder.to_owned())
                .or_insert_with(|| Activity { path: folder.to_owned(), ..Default::default() });
            a.delta += e.delta;
            a.churn += e.delta.unsigned_abs();
            a.changes += n;
            a.last = time;
            // A file that keeps growing is one line, not one per batch.
            let again = s.recent.iter_mut().rev().take(60).find(|r| {
                r.kind == EventKind::Modified
                    && e.kind == EventKind::Modified
                    && r.path == e.path
                    && r.folded == e.folded
                    && time - r.time <= 30
            });
            if let Some(r) = again {
                r.delta += e.delta;
                r.time = time;
                r.writer = e.writer.clone().or(r.writer.take());
            } else {
                s.recent.push_back(e.clone());
                if s.recent.len() > RECENT {
                    s.recent.pop_front();
                }
            }
        }
        if s.folders.len() > MAX_FOLDERS {
            let mut churn: Vec<u64> = s.folders.values().map(|a| a.churn).collect();
            churn.sort_unstable();
            let cut = churn[churn.len() / 2];
            s.folders.retain(|_, a| a.churn > cut || time - a.last < 60);
        }
        s.state.alerts.extend(alerts.iter().cloned());
        if let Some(src) = &self.source {
            s.state.watched = src.watched();
        }
        drop(s);
        if let Some(f) = &self.options.on_event {
            events.iter().for_each(f);
        }
        if let Some(f) = &self.options.on_alert {
            alerts.iter().for_each(f);
        }
    }

    fn alerts(&mut self, events: &[LiveEvent], time: i64) -> Vec<Alert> {
        for e in events {
            let removed = if e.kind == EventKind::Removed { e.files } else { 0 };
            if e.delta != 0 || removed > 0 {
                self.window.push_back((time, e.delta, removed, folder_of(e).to_owned()));
            }
        }
        while self.window.front().is_some_and(|w| time - w.0 > 60) {
            self.window.pop_front();
        }
        let t = self.options.thresholds;
        let gained: i64 = self.window.iter().map(|w| w.1).sum();
        let recent = || self.window.iter().filter(|w| time - w.0 <= 10);
        let removed: u64 = recent().map(|w| w.2).sum();
        let top = |weight: &dyn Fn(&Burst) -> i64| {
            let mut by: HashMap<&str, i64> = HashMap::new();
            for w in &self.window {
                *by.entry(&w.3).or_default() += weight(w);
            }
            by.into_iter().max_by_key(|b| b.1).map(|b| b.0.to_owned()).unwrap_or_default()
        };
        let mut out = Vec::new();
        if t.growth_per_minute > 0
            && gained >= t.growth_per_minute as i64
            && time >= self.quiet_until[0]
        {
            let path = top(&|w| w.1);
            out.push(Alert { time, kind: AlertKind::Growth, path, amount: gained as u64 });
            self.quiet_until[0] = time + 300;
        }
        if t.removed_in_ten_seconds > 0
            && removed >= t.removed_in_ten_seconds
            && time >= self.quiet_until[1]
        {
            let path = top(&|w| w.2 as i64);
            out.push(Alert { time, kind: AlertKind::Deletions, path, amount: removed });
            self.quiet_until[1] = time + 300;
        }
        out
    }
}

fn folder_of(e: &LiveEvent) -> &str {
    if e.folded { &e.path } else { e.path.rsplit_once('/').map_or("", |p| p.0) }
}

fn same_item(old: &Found, new: &Found) -> bool {
    let same_time = old.mtime == new.mtime;
    old.files == new.files
        && old.before == new.after
        // The time known for a folder may be out of date; its contents tell instead.
        && (same_time || (new.dir && new.files > 0))
}

/// The same file id gone from one place and present in another is a rename, if the
/// contents agree too: ext4 gives the id of a deleted file to the next one created.
fn pair_renames(found: Vec<Found>) -> Vec<Found> {
    let mut gone: HashMap<(u64, bool), usize> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        if f.kind == EventKind::Removed && f.ino != 0 {
            gone.insert((f.ino, f.dir), i);
        }
    }
    let mut drop = HashSet::new();
    let mut from: HashMap<usize, usize> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        if f.kind != EventKind::Created {
            continue;
        }
        if let Some(&g) = gone.get(&(f.ino, f.dir))
            && found[g].path != f.path
            && same_item(&found[g], f)
            && !drop.contains(&g)
        {
            drop.insert(g);
            from.insert(i, g);
        }
    }
    let origins: HashMap<usize, (PathBuf, u64)> =
        from.iter().map(|(&i, &g)| (i, (found[g].path.clone(), found[g].before))).collect();
    found
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(i, mut f)| {
            if let Some((p, before)) = origins.get(&i) {
                f.kind = EventKind::Renamed;
                f.from = Some(p.clone());
                f.before = *before;
            }
            f
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: EventKind, path: &str, mtime: i64, bytes: u64) -> Found {
        let gone = kind == EventKind::Removed;
        let (before, after) = if gone { (bytes, 0) } else { (0, bytes) };
        Found {
            kind,
            path: path.into(),
            from: None,
            dir: false,
            ino: 7,
            mtime,
            files: 1,
            before,
            after,
        }
    }

    #[test]
    fn a_reused_file_id_is_not_a_rename() {
        use EventKind::{Created, Removed, Renamed};
        let kinds = |a, b| pair_renames(vec![a, b]).iter().map(|f| f.kind).collect::<Vec<_>>();
        let old = || found(Removed, "setup.part", 10, 4096);
        assert_eq!(kinds(old(), found(Created, "audio.so", 11, 4096)), [Removed, Created]);
        assert_eq!(kinds(old(), found(Created, "audio.so", 10, 8192)), [Removed, Created]);
        assert_eq!(kinds(old(), found(Created, "setup.bin", 10, 4096)), [Renamed]);
    }

    #[test]
    fn lost_notifications_are_recovered_by_a_rescan() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir(r.join("keep")).unwrap();
        std::fs::write(r.join("keep/old"), vec![1; 40_000]).unwrap();
        let m = Monitor::start(r, Options::default(), &Control::default()).unwrap();
        std::fs::write(r.join("keep/new"), vec![1; 90_000]).unwrap();
        std::fs::remove_file(r.join("keep/old")).unwrap();
        // As if the queue had overflowed: the hints of this batch are not used.
        m.inbox.add([], true);
        let start = Instant::now();
        while m.state().recoveries == 0 || m.state().recent.len() < 2 {
            assert!(start.elapsed() < Duration::from_secs(10), "{:#?}", m.state());
            std::thread::sleep(Duration::from_millis(20));
        }
        let s = m.state();
        assert!(s.recent.iter().all(|e| e.recovered));
        assert_eq!((s.created, s.removed), (1, 1));
        // Following continues afterwards.
        std::fs::write(r.join("keep/later"), "x").unwrap();
        while m.state().created < 2 {
            assert!(start.elapsed() < Duration::from_secs(10), "{:#?}", m.state());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
