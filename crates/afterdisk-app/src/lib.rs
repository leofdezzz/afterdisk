//! The application service: every operation the desktop interface can perform,
//! as `call(name, json) -> json`. It has no dependency on a window system, so the
//! same code runs under Tauri, in tests, and behind the development bridge.

mod live;

use afterdisk_core::capture::{capture, rules_for};
use afterdisk_core::diff::{Change, ChangeKind, Diff, Hotspot, diff, hotspots};
use afterdisk_core::film::{self, Film};
use afterdisk_core::rules::Matcher;
use afterdisk_core::scan::{Control, Progress, Tree, flags, volumes};
use afterdisk_core::store::{Location, Retention, Snapshot, Store, home_dir, now};
use afterdisk_core::text::{bytes, count};
use afterdisk_core::{Error, Result, demo, insights, report};
use afterdisk_trace::Traces;
use afterdisk_watch::{Alert, AlertKind, Thresholds};
use live::{Ghost, Want, Watch};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `system`, `en` or `es`.
    pub language: String,
    /// Hours between automatic captures while the app is open; 0 turns them off.
    pub capture_every_hours: u32,
    pub retention: Retention,
    /// The location to follow live, if any. Off unless asked for.
    pub watch: Option<i64>,
    /// Show system notifications for unusual activity.
    pub notify: bool,
    pub alerts: Thresholds,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "system".into(),
            capture_every_hours: 24,
            retention: Retention::default(),
            watch: None,
            notify: true,
            alerts: Thresholds::default(),
        }
    }
}

#[derive(Default)]
struct Job {
    location: i64,
    control: Arc<Control>,
    progress: Arc<Progress>,
    done: Option<std::result::Result<Snapshot, String>>,
}

type DiffKey = (i64, i64, String);
type FilmKey = (Vec<i64>, String, u64);

pub struct Service {
    store: Arc<Store>,
    job: Arc<Mutex<Option<Job>>>,
    diff: Mutex<Option<(DiffKey, Arc<Diff>)>>,
    films: Mutex<Vec<(FilmKey, Arc<Film>)>>,
    watch: Watch,
    ghost: Ghost,
    notifier: Arc<OnceLock<Notifier>>,
}

/// Shows a title and a text to the user, outside the window.
type Notifier = Box<dyn Fn(String, String) + Send + Sync>;

#[derive(Deserialize)]
struct ById {
    id: i64,
}
#[derive(Deserialize)]
struct ByPath {
    path: String,
}
#[derive(Deserialize)]
struct FilmArgs {
    location: i64,
    #[serde(default)]
    path: String,
    detail: u64,
}
#[derive(Deserialize)]
struct CompareArgs {
    location: i64,
    from: i64,
    to: i64,
    #[serde(default)]
    path: String,
    #[serde(default)]
    query: String,
    #[serde(default)]
    kinds: Vec<ChangeKind>,
    #[serde(default)]
    limit: usize,
}
#[derive(Deserialize)]
struct ReportArgs {
    location: i64,
    from: i64,
    to: i64,
    format: report::Format,
    anonymize: bool,
    output: String,
}
#[derive(Deserialize)]
struct NoteArgs {
    id: i64,
    note: String,
    pinned: bool,
}
#[derive(Deserialize)]
struct CaptureArgs {
    location: i64,
    #[serde(default)]
    note: String,
}
#[derive(Deserialize)]
struct ExcludeArgs {
    location: i64,
    excludes: Vec<String>,
}

fn args<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| Error::Invalid(format!("bad request: {e}")))
}

fn out(v: impl Serialize) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::Invalid(e.to_string()))
}

/// Case-insensitive filter: words must all appear in the path; `*.log` matches a
/// file extension; `>100mb` / `<1gb` bound the size of the change.
struct Query {
    words: Vec<String>,
    suffixes: Vec<String>,
    min: u64,
    max: u64,
}

impl Query {
    fn parse(q: &str) -> Self {
        let mut out = Self { words: vec![], suffixes: vec![], min: 0, max: u64::MAX };
        for w in q.to_lowercase().split_whitespace() {
            if let Some(n) = w.strip_prefix('>').and_then(Self::size) {
                out.min = n;
            } else if let Some(n) = w.strip_prefix('<').and_then(Self::size) {
                out.max = n;
            } else if let Some(s) = w.strip_prefix("*.") {
                out.suffixes.push(format!(".{s}"));
            } else {
                out.words.push(w.to_owned());
            }
        }
        out
    }
    fn size(s: &str) -> Option<u64> {
        let digits = s.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let shift = match s[digits.len()..].chars().next() {
            None | Some('b') => 0,
            Some('k') => 10,
            Some('m') => 20,
            Some('g') => 30,
            Some('t') => 40,
            _ => return None,
        };
        Some((digits.parse::<f64>().ok()? * (1u64 << shift) as f64) as u64)
    }
    fn matches(&self, c: &Change) -> bool {
        let size = c.delta().unsigned_abs();
        if size < self.min || size > self.max {
            return false;
        }
        if self.words.is_empty() && self.suffixes.is_empty() {
            return true;
        }
        let path = c.path.to_lowercase();
        self.words.iter().all(|w| path.contains(w))
            && (self.suffixes.is_empty() || self.suffixes.iter().any(|s| path.ends_with(s)))
    }
}

fn describe(w: &Want, a: &Alert, language: &str) -> (String, String) {
    let spanish = match language {
        "system" => ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
            .is_some_and(|l| l.starts_with("es")),
        l => l == "es",
    };
    let place = match a.path.as_str() {
        "" => w.path.clone(),
        p => Path::new(&w.path).join(p).display().to_string(),
    };
    let (title, text) = match (a.kind, spanish) {
        (AlertKind::Growth, false) => {
            ("Storage is filling up fast", format!("{} in the last minute", bytes(a.amount)))
        }
        (AlertKind::Growth, true) => (
            "El almacenamiento crece muy rápido",
            format!("{} en el último minuto", bytes(a.amount)),
        ),
        (AlertKind::Deletions, false) => {
            ("Many files were deleted", format!("{} in a few seconds", count(a.amount)))
        }
        (AlertKind::Deletions, true) => {
            ("Se han borrado muchos archivos", format!("{} en unos segundos", count(a.amount)))
        }
    };
    (
        title.into(),
        format!("{text}, {} {place}", if spanish { "sobre todo en" } else { "mostly in" }),
    )
}

impl Service {
    pub fn new(store: Store) -> Self {
        // Sessions live next to the history they belong with.
        let data = store.path().parent().unwrap_or(Path::new(".")).to_owned();
        Self {
            watch: Watch::default(),
            ghost: Ghost::new(Traces::open(&data, home_dir())),
            notifier: Arc::default(),
            store: Arc::new(store),
            job: Arc::default(),
            diff: Mutex::default(),
            films: Mutex::default(),
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn settings(&self) -> Settings {
        self.store.setting("app")
    }

    pub fn set_notifier(&self, f: impl Fn(String, String) + Send + Sync + 'static) {
        let _ = self.notifier.set(Box::new(f));
    }

    /// Follows the location chosen in the settings, or stops following.
    pub fn sync_watch(&self, retry: bool) {
        let s = self.settings();
        let want = s
            .watch
            .and_then(|id| self.store.location(id).ok())
            .filter(|l| !l.demo)
            .map(|l| Want::new(l, s.alerts));
        let (notifier, store) = (self.notifier.clone(), self.store.clone());
        self.watch.follow(
            want,
            retry,
            Arc::new(move |w, a| {
                let s: Settings = store.setting("app");
                if let Some(n) = notifier.get().filter(|_| s.notify) {
                    let (title, text) = describe(w, a, &s.language);
                    n(title, text);
                }
            }),
        );
    }

    pub fn call(&self, name: &str, v: Value) -> Result<Value> {
        match name {
            "overview" => self.overview(),
            "snapshots" => out(self.store.snapshots(args::<ById>(v)?.id)?),
            "issues" => out(self.store.issues(args::<ById>(v)?.id)?),
            "add_location" => {
                let path = args::<ByPath>(v)?.path;
                if !Path::new(&path).is_dir() {
                    return Err(Error::Invalid(format!("{path} is not a folder")));
                }
                out(self.store.add_location(Path::new(&path), false)?)
            }
            "remove_location" => {
                let id = args::<ById>(v)?.id;
                if self.busy() == Some(id) {
                    return Err(Error::Invalid("a capture is running for this location".into()));
                }
                self.store.remove_location(id)?;
                let mut s = self.settings();
                if s.watch == Some(id) {
                    s.watch = None;
                    self.store.set_setting("app", &s)?;
                    self.sync_watch(false);
                }
                Ok(Value::Null)
            }
            "set_excludes" => {
                let a: ExcludeArgs = args(v)?;
                let mut options = self.store.location(a.location)?.options;
                options.excludes = a.excludes;
                self.store.set_location_options(a.location, &options)?;
                self.sync_watch(true);
                Ok(Value::Null)
            }
            "install_demo" => out(demo::install(&self.store)?),
            "capture" => {
                let a: CaptureArgs = args(v)?;
                self.start_capture(a.location, a.note, false)?;
                Ok(Value::Null)
            }
            "job" => Ok(self.job_status()),
            "pause" => {
                #[derive(Deserialize)]
                struct A {
                    paused: bool,
                }
                let a: A = args(v)?;
                if let Some(j) = &*self.job.lock().unwrap() {
                    j.control.set_paused(a.paused);
                }
                Ok(Value::Null)
            }
            "cancel" => {
                if let Some(j) = &*self.job.lock().unwrap() {
                    j.control.cancel();
                }
                Ok(Value::Null)
            }
            "film" => {
                let a: FilmArgs = args(v)?;
                out(&*self.film(a.location, &a.path, a.detail.clamp(50, 5000))?)
            }
            "compare" => self.compare(args(v)?),
            "contents" => self.contents(args(v)?),
            "insights" => self.insights(args(v)?),
            "report" => self.report(args(v)?),
            "annotate" => {
                let a: NoteArgs = args(v)?;
                self.store.annotate(a.id, a.note.trim(), a.pinned)?;
                Ok(Value::Null)
            }
            "delete_snapshot" => {
                self.store.delete_snapshots(&[args::<ById>(v)?.id])?;
                Ok(Value::Null)
            }
            "save_settings" => {
                let s: Settings = args(v)?;
                self.store.set_setting("app", &s)?;
                // The CLI reads the same policy.
                self.store.set_setting("retention", &s.retention)?;
                self.sync_watch(true);
                Ok(Value::Null)
            }
            "watch_state" => Ok(self.watch.state()),
            "trace_status" => Ok(self.ghost.status()),
            "trace_start" => self.ghost.start(args(v)?).map(|()| Value::Null),
            "trace_finish" => self.ghost.finish().map(|()| Value::Null),
            "trace_cancel" => self.ghost.cancel().map(|()| Value::Null),
            "trace_resume" => self.ghost.resume(args::<ById>(v)?.id).map(|()| Value::Null),
            "traces" => out(self.ghost.list()),
            "trace" => out(self.ghost.traces().report(args::<ById>(v)?.id)?),
            "trace_residue" => out(self.ghost.traces().residue(args::<ById>(v)?.id)?),
            "trace_delete" => self.ghost.traces().delete(args::<ById>(v)?.id).map(|()| Value::Null),
            "trace_report" => self.ghost.write(args(v)?).map(|()| Value::Null),
            _ => Err(Error::Invalid(format!("unknown operation {name}"))),
        }
    }

    fn overview(&self) -> Result<Value> {
        let locations: Vec<Value> = self
            .store
            .locations()?
            .into_iter()
            .map(|l| {
                let snaps = self.store.snapshots(l.id)?;
                let mut v = out(&l)?;
                v["captures"] = snaps.len().into();
                v["history_bytes"] = snaps.iter().map(|s| s.stored).sum::<u64>().into();
                v["last"] = snaps.last().map(|s| s.taken_at).into();
                Ok(v)
            })
            .collect::<Result<_>>()?;
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "locations": locations,
            "volumes": volumes(),
            "home": home_dir(),
            "settings": self.settings(),
            "database": { "path": self.store.path(), "bytes": self.store.database_size() },
        }))
    }

    // --- captures ---

    fn busy(&self) -> Option<i64> {
        self.job.lock().unwrap().as_ref().filter(|j| j.done.is_none()).map(|j| j.location)
    }

    pub fn start_capture(&self, location: i64, note: String, automatic: bool) -> Result<()> {
        let loc = self.store.location(location)?;
        let mut slot = self.job.lock().unwrap();
        if slot.as_ref().is_some_and(|j| j.done.is_none()) {
            return Err(Error::Invalid("a capture is already running".into()));
        }
        let job = Job { location, ..Default::default() };
        let (control, progress) = (job.control.clone(), job.progress.clone());
        *slot = Some(job);
        drop(slot);
        let (store, slot) = (self.store.clone(), self.job.clone());
        let retention = self.settings().retention;
        std::thread::spawn(move || {
            let run = std::panic::AssertUnwindSafe(|| {
                let snap = capture(&store, &loc, &note, automatic, &control, &progress)?;
                store.apply_retention(loc.id, &retention)?;
                Ok::<_, Error>(snap)
            });
            let result = match std::panic::catch_unwind(run) {
                Ok(r) => r.map_err(|e| e.to_string()),
                Err(_) => Err("the capture stopped unexpectedly; history was not changed".into()),
            };
            if let Some(j) = &mut *slot.lock().unwrap() {
                j.done = Some(result);
            }
        });
        Ok(())
    }

    fn job_status(&self) -> Value {
        match &*self.job.lock().unwrap() {
            None => Value::Null,
            Some(j) => json!({
                "location": j.location,
                "paused": j.control.is_paused(),
                "cancelled": j.control.is_cancelled(),
                "progress": j.progress.snapshot(),
                "finished": j.done.is_some(),
                "snapshot": j.done.as_ref().and_then(|d| d.as_ref().ok()),
                "error": j.done.as_ref().and_then(|d| d.as_ref().err()),
            }),
        }
    }

    /// Starts an automatic capture if one is due. Called periodically.
    pub fn tick(&self) {
        self.sync_watch(false);
        let every = self.settings().capture_every_hours as i64 * 3600;
        if every == 0 || self.busy().is_some() {
            return;
        }
        let Ok(locations) = self.store.locations() else { return };
        for l in locations.iter().filter(|l| !l.demo && Path::new(&l.path).is_dir()) {
            // The first capture is always the user's decision.
            let last = self.store.snapshots(l.id).ok().and_then(|s| s.last().map(|s| s.taken_at));
            if last.is_some_and(|t| now() - t >= every)
                && self.start_capture(l.id, String::new(), true).is_ok()
            {
                return;
            }
        }
    }

    // --- exploration ---

    fn film(&self, location: i64, path: &str, detail: u64) -> Result<Arc<Film>> {
        let snaps = self.store.snapshots(location)?;
        let key = (snaps.iter().map(|s| s.id).collect(), path.to_owned(), detail);
        if let Some((_, f)) = self.films.lock().unwrap().iter().find(|(k, _)| *k == key) {
            return Ok(f.clone());
        }
        let f = Arc::new(film::film(&self.store, &snaps, path, detail)?);
        let mut cache = self.films.lock().unwrap();
        cache.truncate(7);
        cache.insert(0, (key, f.clone()));
        Ok(f)
    }

    fn trees(&self, from: i64, to: i64) -> Result<(Arc<Tree>, Arc<Tree>)> {
        Ok((self.store.tree(from)?, self.store.tree(to)?))
    }

    fn compare(&self, a: CompareArgs) -> Result<Value> {
        let key = (a.from, a.to, a.path.clone());
        let (ta, tb) = self.trees(a.from, a.to)?;
        let cached =
            self.diff.lock().unwrap().as_ref().filter(|(k, _)| *k == key).map(|c| c.1.clone());
        let d = cached.unwrap_or_else(|| {
            let d = Arc::new(diff(&ta, &tb, &a.path));
            *self.diff.lock().unwrap() = Some((key, d.clone()));
            d
        });
        let q = Query::parse(&a.query);
        let mut matching = 0usize;
        let mut rows: Vec<&Change> = Vec::new();
        for c in &d.changes {
            if (a.kinds.is_empty() || a.kinds.contains(&c.kind)) && q.matches(c) {
                matching += 1;
                if rows.len() < a.limit.clamp(1, 2000) {
                    rows.push(c);
                }
            }
        }
        let (rules, _) = rules_for(&self.store.location(a.location)?);
        let hot: Vec<Hotspot> = hotspots(&ta, &tb, &a.path, &rules);
        Ok(json!({
            "summary": d.summary, "hotspots": hot,
            "changes": rows, "matching": matching, "total": d.changes.len(),
        }))
    }

    /// The children of one folder, with their change since `from`.
    fn contents(&self, a: CompareArgs) -> Result<Value> {
        let (ta, tb) = self.trees(a.from, a.to)?;
        let (ia, ib) = (ta.find(&a.path), tb.find(&a.path));
        let (rules, _) = rules_for(&self.store.location(a.location)?);
        let row = |t: &Tree, id: u32, before: Option<u64>, after: Option<u64>| {
            let n = t.node(id);
            json!({
                "name": t.name(id), "dir": n.is_dir(), "files": n.files, "mtime": n.mtime,
                "before": before, "after": after, "size": n.size,
                "skipped": n.has(flags::SKIPPED), "unreadable": n.has(flags::UNREADABLE),
                "linked": n.has(flags::HARDLINK_DUP),
                "rule": rules.identify(t, id).map(|r| json!({
                    "name": r.name, "category": r.category,
                    "regenerable": r.regenerable, "hint": r.hint,
                })),
            })
        };
        let mut rows: Vec<(u64, Value)> = Vec::new();
        for c in ib.into_iter().flat_map(|i| tb.children(i)) {
            let old = ia.and_then(|i| ta.child(i, tb.name_bytes(c))).map(|o| ta.node(o).alloc);
            let new = tb.node(c).alloc;
            rows.push((new, row(&tb, c, old, Some(new))));
        }
        for c in ia.into_iter().flat_map(|i| ta.children(i)) {
            if ib.and_then(|i| tb.child(i, ta.name_bytes(c))).is_none() {
                rows.push((ta.node(c).alloc, row(&ta, c, Some(ta.node(c).alloc), None)));
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        let total = rows.len();
        let limit = a.limit.clamp(1, 2000);
        let rows: Vec<Value> = rows.into_iter().take(limit).map(|r| r.1).collect();
        Ok(json!({ "rows": rows, "total": total }))
    }

    fn insights(&self, a: CompareArgs) -> Result<Value> {
        let snaps = self.store.snapshots(a.location)?;
        let upto = snaps.iter().position(|s| s.id == a.to).map_or(snaps.len(), |i| i + 1);
        let snaps = &snaps[..upto];
        let find = |id| {
            snaps
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| Error::NotFound(format!("no capture with id {id}")))
        };
        let (sa, sb) = (find(a.from)?, find(a.to)?);
        let (ta, tb) = self.trees(a.from, a.to)?;
        let film = film::film(&self.store, snaps, "", 1000)?;
        let (rules, problems): (Matcher, _) = rules_for(&self.store.location(a.location)?);
        let found = insights::derive(&insights::Input {
            snaps,
            film: &film,
            before: (sa.id != sb.id).then_some((sa, &*ta)),
            after: (sb, &tb),
            rules: &rules,
        });
        Ok(json!({ "insights": found, "rule_problems": problems }))
    }

    fn report(&self, a: ReportArgs) -> Result<Value> {
        let loc: Location = self.store.location(a.location)?;
        let (sa, sb) = (self.store.snapshot(a.from)?, self.store.snapshot(a.to)?);
        let (ta, tb) = self.trees(a.from, a.to)?;
        let (rules, _) = rules_for(&loc);
        let e = insights::explain(&ta, &tb, "", &rules);
        let text = report::render(a.format, &loc, &sa, &sb, e, a.anonymize.then_some(&rules));
        std::fs::write(&a.output, text)?;
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(s: &Service) -> Value {
        for _ in 0..500 {
            let j = s.call("job", Value::Null).unwrap();
            if j["finished"] == true {
                return j;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("capture did not finish");
    }

    #[test]
    fn the_whole_loop() {
        let d = tempfile::tempdir().unwrap();
        let disk = d.path().join("disk");
        std::fs::create_dir_all(disk.join("logs")).unwrap();
        std::fs::write(disk.join("logs/a.log"), vec![0; 10_000]).unwrap();
        let db = d.path().join("data/history.db");
        let s = Service::new(Store::open(&db).unwrap());
        let loc = s.call("add_location", json!({"path": disk})).unwrap()["id"].as_i64().unwrap();
        s.call("capture", json!({"location": loc, "note": "one"})).unwrap();
        assert!(wait(&s)["error"].is_null());
        std::fs::write(disk.join("logs/a.log"), vec![0; 900_000]).unwrap();
        s.call("capture", json!({"location": loc})).unwrap();
        wait(&s);

        // Reopened, as after quitting the app.
        drop(s);
        let s = Service::new(Store::open(&db).unwrap());
        let snaps = s.call("snapshots", json!({"id": loc})).unwrap();
        let (a, b) = (&snaps[0]["id"], &snaps[1]["id"]);
        let q = |query: &str| {
            let v = json!({"location": loc, "from": a, "to": b, "query": query, "limit": 10});
            s.call("compare", v).unwrap()["matching"].as_u64().unwrap()
        };
        assert_eq!((q(""), q("*.log"), q("*.txt"), q(">1gb"), q("a.log >100k")), (1, 1, 0, 0, 1));
        let film = s.call("film", json!({"location": loc, "path": "logs", "detail": 100})).unwrap();
        assert_eq!(film["nodes"][0]["sizes"].as_array().unwrap().len(), 2);
        let c =
            s.call("contents", json!({"location": loc, "from": a, "to": b, "limit": 9})).unwrap();
        assert_eq!(c["rows"][0]["name"], "logs");
        let file = d.path().join("r.html");
        let r = json!({"location": loc, "from": a, "to": b, "format": "html", "anonymize": false, "output": file});
        s.call("report", r).unwrap();
        assert!(std::fs::read_to_string(file).unwrap().contains("logs/a.log"));
        assert!(s.call("nonsense", Value::Null).is_err());
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..1500 {
            if ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("timed out: {what}");
    }

    #[test]
    fn follows_the_chosen_location_and_notifies() {
        let d = tempfile::tempdir().unwrap();
        let disk = d.path().join("disk");
        std::fs::create_dir_all(&disk).unwrap();
        let s = Service::new(Store::open(&d.path().join("data/history.db")).unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        s.set_notifier(move |t, b| tx.send((t, b)).unwrap());
        let loc = s.call("add_location", json!({"path": disk})).unwrap()["id"].as_i64().unwrap();
        assert!(s.call("watch_state", Value::Null).unwrap()["location"].is_null());
        let mut settings = s.settings();
        settings.language = "en".into();
        settings.watch = Some(loc);
        settings.alerts.growth_per_minute = 1 << 20;
        s.call("save_settings", out(&settings).unwrap()).unwrap();
        let state = || s.call("watch_state", Value::Null).unwrap();
        until("start", || !state()["state"].is_null());
        std::fs::write(disk.join("big.iso"), vec![1; 3_000_000]).unwrap();
        until("event", || state()["state"]["created"] == 1);
        let (title, body) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(title.contains("filling up") && body.contains("disk"), "{title} {body}");
        // Forgetting the location also stops following it.
        s.call("remove_location", json!({"id": loc})).unwrap();
        until("stop", || state()["state"].is_null());
        assert_eq!(s.settings().watch, None);
    }

    #[test]
    fn records_a_trace_session() {
        let d = tempfile::tempdir().unwrap();
        let disk = d.path().join("disk");
        std::fs::create_dir_all(&disk).unwrap();
        let s = Service::new(Store::open(&d.path().join("data/history.db")).unwrap());
        let status = || s.call("trace_status", Value::Null).unwrap();
        assert!(s.call("trace_finish", Value::Null).is_err());
        s.call("trace_start", json!({"name": "Tool", "roots": [disk]})).unwrap();
        until("recording", || status()["stage"] == "recording");
        assert_eq!(s.call("traces", Value::Null).unwrap(), json!([]));
        assert!(s.call("trace_start", json!({})).is_err());
        std::fs::write(disk.join("tool.bin"), vec![1; 5000]).unwrap();
        s.call("trace_finish", Value::Null).unwrap();
        until("report", || status()["finished"] == 1);
        let r = s.call("trace", json!({"id": 1})).unwrap();
        // Where the system keeps temporary folders decides the group, so look at both.
        let created = |group: &str| r[group]["created"].as_u64().unwrap();
        assert_eq!(created("totals") + created("background"), 1);
        assert_eq!(s.call("trace_residue", json!({"id": 1})).unwrap()["files"], 1);

        s.call("trace_start", json!({"roots": [disk]})).unwrap();
        until("recording", || status()["stage"] == "recording");
        s.call("trace_cancel", Value::Null).unwrap();
        assert_eq!(s.call("traces", Value::Null).unwrap().as_array().unwrap().len(), 1);
        s.call("trace_delete", json!({"id": 1})).unwrap();
        assert!(s.call("trace", json!({"id": 1})).is_err());
    }

    #[test]
    fn automatic_captures_wait_for_the_first_manual_one() {
        let d = tempfile::tempdir().unwrap();
        let s = Service::new(Store::open(&d.path().join("h/history.db")).unwrap());
        s.call("add_location", json!({"path": d.path()})).unwrap();
        s.tick();
        assert!(s.call("job", Value::Null).unwrap().is_null());
    }
}
