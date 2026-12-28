use crate::analyse::{self, Evidence, Residue, TraceReport};
use afterdisk_core::scan::{Control, Progress, ScanOptions, Tree, scan};
use afterdisk_core::store::{data_dir, home_dir, now};
use afterdisk_core::{Error, Result, codec};
use afterdisk_probe::{State, probe};
use afterdisk_watch::{LiveEvent, LiveState, Monitor, WatchError};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_EVENTS: usize = 200_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: i64,
    pub name: String,
    /// Only the name: arguments may hold passwords.
    #[serde(default)]
    pub program: Option<String>,
    pub roots: Vec<String>,
    #[serde(default)]
    pub excludes: Vec<String>,
    pub started: i64,
    pub ended: Option<i64>,
    /// Mixed into fingerprints of environment values; dropped when finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salt: Option<u64>,
}

impl Session {
    /// Waiting to be finished: still recording, or interrupted.
    pub fn is_open(&self) -> bool {
        self.ended.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub name: String,
    pub program: Option<String>,
    /// Folders to compare; empty for the system and the home folder.
    pub roots: Vec<PathBuf>,
    pub excludes: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Recorded {
    root: usize,
    #[serde(flatten)]
    event: LiveEvent,
}

/// All sessions, one folder each, under the data folder.
#[derive(Clone)]
pub struct Traces {
    dir: PathBuf,
    /// Our own files, which are not part of any report.
    own: PathBuf,
    home: Option<PathBuf>,
}

/// A session that is being followed live. Dropping it leaves the session open.
pub struct Recorder {
    traces: Traces,
    session: Session,
    monitors: Vec<Monitor>,
    command: Option<u32>,
    _lock: Lock,
}

/// Held while a session is being recorded or finished.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing is not enough: a process being spawned at this moment has a copy of
        // the descriptor, and the lock would live as long as that.
        let _ = self.0.unlock();
    }
}

fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(p)?).map_err(|_| Error::Corrupt("trace session"))
}

/// Replaces the file in one step, so that a crash cannot leave half of it.
fn write(p: &Path, v: &impl Serialize) -> Result<()> {
    let text = serde_json::to_vec(v).map_err(|e| Error::Invalid(e.to_string()))?;
    let tmp = p.with_extension("new");
    fs::write(&tmp, text)?;
    Ok(fs::rename(tmp, p)?)
}

fn save_tree(p: &Path, t: &Tree) -> Result<()> {
    let raw = codec::serialize(t);
    let mut out = (raw.len() as u64).to_le_bytes().to_vec();
    out.extend(codec::compress(&raw, None)?);
    Ok(fs::write(p, out)?)
}

fn load_tree(p: &Path) -> Result<Tree> {
    let data = fs::read(p)?;
    let (len, blob) = data.split_first_chunk().ok_or(Error::Corrupt("trace scan"))?;
    codec::deserialize(&codec::decompress(blob, None, u64::from_le_bytes(*len) as usize)?)
}

fn watch_error(e: WatchError) -> Error {
    match e {
        WatchError::Scan(e) => Error::Scan(e),
        WatchError::Source(s) => Error::Invalid(s),
    }
}

impl Traces {
    pub fn open_default() -> Self {
        Self::open(&data_dir(), home_dir())
    }

    pub fn open(data: &Path, home: Option<PathBuf>) -> Self {
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        Self { dir: data.join("traces"), own: real(data), home: home.map(|h| real(&h)) }
    }

    fn path(&self, id: i64, file: &str) -> PathBuf {
        self.dir.join(id.to_string()).join(file)
    }

    pub fn list(&self) -> Vec<Session> {
        let mut all: Vec<Session> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| read(&e.path().join("session.json")).ok())
            .collect();
        all.sort_by_key(|s| std::cmp::Reverse(s.id));
        all
    }

    pub fn session(&self, id: i64) -> Result<Session> {
        read(&self.path(id, "session.json"))
            .map_err(|_| Error::NotFound(format!("no trace session with id {id}")))
    }

    pub fn report(&self, id: i64) -> Result<TraceReport> {
        if self.session(id)?.is_open() {
            return Err(Error::Invalid(format!("trace session {id} is not finished")));
        }
        read(&self.path(id, "report.json"))
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.session(id)?;
        let _lock = self.lock(id)?;
        Ok(fs::remove_dir_all(self.dir.join(id.to_string()))?)
    }

    fn lock(&self, id: i64) -> Result<Lock> {
        let f = File::create(self.path(id, "lock"))?;
        f.try_lock()
            .map_err(|_| Error::Invalid(format!("trace session {id} is being recorded")))?;
        Ok(Lock(f))
    }

    fn create(&self, o: &Options) -> Result<(Session, Lock)> {
        fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        let used = fs::read_dir(&self.dir)?.flatten();
        let last = used.filter_map(|e| e.file_name().to_str()?.parse::<i64>().ok()).max();
        let mut id = last.unwrap_or(0) + 1;
        while let Err(e) = fs::create_dir(self.dir.join(id.to_string())) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.into());
            }
            id += 1;
        }
        // Randomly seeded by the standard library.
        let salt = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), id);
        let session = Session {
            id,
            name: o.name.clone(),
            program: o.program.clone(),
            roots: Vec::new(),
            excludes: o.excludes.clone(),
            started: now(),
            ended: None,
            salt: Some(salt),
        };
        Ok((session, self.lock(id)?))
    }

    /// Calls `each` for every root that earlier ones did not already include.
    fn cover(
        &self,
        o: &Options,
        mut each: impl FnMut(&Path) -> Result<(PathBuf, Arc<Tree>)>,
    ) -> Result<Vec<(PathBuf, Arc<Tree>)>> {
        let roots = if o.roots.is_empty() {
            let system = if cfg!(windows) {
                std::env::var("SystemDrive").unwrap_or("C:".into()) + "\\"
            } else {
                "/".into()
            };
            [Some(PathBuf::from(system)), self.home.clone()].into_iter().flatten().collect()
        } else {
            o.roots.clone()
        };
        let mut done: Vec<(PathBuf, Arc<Tree>)> = Vec::new();
        for r in roots {
            let r = fs::canonicalize(&r)?;
            let covered = done.iter().any(|(root, tree)| {
                r.strip_prefix(root).is_ok_and(|rel| {
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    tree.find(&rel).is_some_and(|id| !tree.node(id).is_opaque())
                })
            });
            if !covered {
                done.push(each(&r)?);
            }
        }
        Ok(done)
    }

    fn save_before(&self, s: &mut Session, done: &[(PathBuf, Arc<Tree>)]) -> Result<()> {
        for (i, (_, tree)) in done.iter().enumerate() {
            save_tree(&self.path(s.id, &format!("before-{i}.tree")), tree)?;
        }
        s.roots = done.iter().map(|d| d.0.to_string_lossy().into_owned()).collect();
        // Last: a session without this file does not exist.
        write(&self.path(s.id, "session.json"), s)
    }

    /// Records only the state before. Finish it with [`Traces::finish`], from any
    /// process and even after a restart.
    pub fn prepare(&self, o: &Options, control: &Control, p: &Arc<Progress>) -> Result<Session> {
        let (mut s, _lock) = self.create(o)?;
        let run = (|| {
            write(&self.path(s.id, "system.json"), &probe(self.home.as_deref(), s.salt.unwrap()))?;
            let options = ScanOptions { excludes: o.excludes.clone(), ..Default::default() };
            let done = self.cover(o, |r| {
                let out = scan(r, &options, control, p)?;
                Ok((out.root, Arc::new(out.tree)))
            })?;
            self.save_before(&mut s, &done)
        })();
        self.or_clean(s.id, run)?;
        Ok(s)
    }

    /// A session that failed to start leaves nothing behind.
    fn or_clean<T>(&self, id: i64, r: Result<T>) -> Result<T> {
        if r.is_err() {
            let _ = fs::remove_dir_all(self.dir.join(id.to_string()));
        }
        r
    }

    pub fn record(&self, o: &Options, control: &Control) -> Result<Recorder> {
        let (mut s, lock) = self.create(o)?;
        let run = (|| {
            write(&self.path(s.id, "system.json"), &probe(self.home.as_deref(), s.salt.unwrap()))?;
            let log = File::create(self.path(s.id, "events.jsonl"))?;
            let log = Arc::new(Mutex::new((log, 0usize)));
            let mut monitors = Vec::new();
            let done = self.cover(o, |r| {
                let (log, root) = (log.clone(), monitors.len());
                let options = afterdisk_watch::Options {
                    scan: ScanOptions { excludes: o.excludes.clone(), ..Default::default() },
                    ignore: vec![self.own.clone()],
                    on_event: Some(Box::new(move |e| {
                        let mut l = log.lock().unwrap();
                        if l.1 < MAX_EVENTS {
                            l.1 += 1;
                            let line = serde_json::to_string(&Recorded { root, event: e.clone() });
                            // Losing the chronology is better than disturbing the session.
                            let _ = writeln!(l.0, "{}", line.unwrap_or_default());
                        }
                    })),
                    ..Default::default()
                };
                let mut m = Monitor::start(r, options, control).map_err(watch_error)?;
                let tree = m.take_baseline().expect("taken once");
                monitors.push(m);
                Ok((r.to_owned(), tree))
            })?;
            self.save_before(&mut s, &done)?;
            Ok(monitors)
        })();
        let monitors = self.or_clean(s.id, run)?;
        Ok(Recorder { traces: self.clone(), session: s, monitors, command: None, _lock: lock })
    }

    /// Finishes a session that nobody is recording.
    pub fn finish(&self, id: i64, control: &Control, p: &Arc<Progress>) -> Result<TraceReport> {
        let s = self.session(id)?;
        if !s.is_open() {
            return Err(Error::Invalid(format!("trace session {id} is already finished")));
        }
        let _lock = self.lock(id)?;
        self.complete(s, Vec::new(), None, control, p)
    }

    fn complete(
        &self,
        mut s: Session,
        live: Vec<(LiveState, analyse::Writers)>,
        command: Option<u32>,
        control: &Control,
        progress: &Arc<Progress>,
    ) -> Result<TraceReport> {
        let ended = now();
        let before: State = read(&self.path(s.id, "system.json"))?;
        let after = probe(self.home.as_deref(), s.salt.unwrap_or_default());
        let options = ScanOptions { excludes: s.excludes.clone(), ..Default::default() };
        let mut trees = Vec::new();
        let mut unread = 0;
        for (i, r) in s.roots.iter().enumerate() {
            let a = load_tree(&self.path(s.id, &format!("before-{i}.tree")))?;
            let out = scan(Path::new(r), &options, control, progress)?;
            unread += out.issue_count;
            trees.push((a, out.tree));
        }
        let mut events: Vec<(usize, LiveEvent)> = Vec::new();
        if let Ok(f) = File::open(self.path(s.id, "events.jsonl")) {
            // The last line may be incomplete after a crash.
            events = BufReader::new(f)
                .lines()
                .map_while(|l| l.ok())
                .filter_map(|l| serde_json::from_str::<Recorded>(&l).ok())
                .map(|r| (r.root, r.event))
                .collect();
        }
        s.ended = Some(ended);
        s.salt = None;
        let report = analyse::analyse(Evidence {
            session: &s,
            trees: &trees,
            live,
            command,
            events,
            before: &before,
            after: &after,
            own: &self.own,
            home: self.home.as_deref(),
            unread,
        });
        for (i, (_, b)) in trees.iter().enumerate() {
            save_tree(&self.path(s.id, &format!("after-{i}.tree")), b)?;
        }
        write(&self.path(s.id, "report.json"), &report)?;
        write(&self.path(s.id, "session.json"), &s)?;
        for f in ["events.jsonl", "system.json"] {
            let _ = fs::remove_file(self.path(s.id, f));
        }
        for i in 0..trees.len() {
            let _ = fs::remove_file(self.path(s.id, &format!("before-{i}.tree")));
        }
        Ok(report)
    }

    /// What the session added and is still there, typically after uninstalling.
    pub fn residue(&self, id: i64) -> Result<Residue> {
        let report = self.report(id)?;
        let trees = (0..report.session.roots.len())
            .map(|i| load_tree(&self.path(id, &format!("after-{i}.tree"))))
            .collect::<Result<Vec<_>>>()?;
        let system = probe(self.home.as_deref(), 0);
        Ok(analyse::residue(&report, &trees, &system))
    }
}

impl Recorder {
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The process whose descendants belong to the session.
    pub fn set_command(&mut self, pid: u32) {
        self.command = Some(pid);
    }

    pub fn live(&self) -> Vec<LiveState> {
        self.monitors.iter().map(Monitor::state).collect()
    }

    pub fn finish(self, control: &Control, progress: &Arc<Progress>) -> Result<TraceReport> {
        let live = self.monitors.into_iter().map(Monitor::finish).collect();
        self.traces.complete(self.session, live, self.command, control, progress)
    }

    /// Ends the session and deletes what was recorded.
    pub fn discard(self) -> Result<()> {
        let Self { traces, session, monitors, _lock, .. } = self;
        drop((monitors, _lock));
        traces.delete(session.id)
    }
}
