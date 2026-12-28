//! The parts of the service that keep running: live monitoring and GhostTrace.

use afterdisk_core::report::Format;
use afterdisk_core::scan::{Control, ScanOptions};
use afterdisk_core::store::{Location, data_dir};
use afterdisk_core::{Error, Result};
use afterdisk_trace::{Options, Recorder, Session, TraceReport, Traces, render};
use afterdisk_watch::{Alert, Monitor, Thresholds};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// What should be followed. Any difference means starting over.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub location: i64,
    pub path: String,
    pub excludes: Vec<String>,
    pub thresholds: Thresholds,
}

impl Want {
    pub fn new(l: Location, thresholds: Thresholds) -> Self {
        Self { location: l.id, path: l.path, excludes: l.options.excludes, thresholds }
    }
}

type OnAlert = Arc<dyn Fn(&Want, &Alert) + Send + Sync>;

#[derive(Default)]
struct WatchSlot {
    want: Option<Want>,
    current: Option<(Want, Monitor)>,
    starting: bool,
    /// What could not be followed, so that it is not retried every minute.
    failed: Option<(Want, String)>,
}

#[derive(Clone, Default)]
pub struct Watch(Arc<Mutex<WatchSlot>>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Watch {
    /// Makes reality match `want`, in the background. `retry` forgets past failures.
    pub fn follow(&self, want: Option<Want>, retry: bool, on_alert: OnAlert) {
        let mut s = lock(&self.0);
        if retry {
            s.failed = None;
        }
        s.want = want;
        let settled = s.current.as_ref().map(|c| &c.0) == s.want.as_ref();
        let hopeless = s.failed.as_ref().is_some_and(|f| Some(&f.0) == s.want.as_ref());
        if s.starting || settled || hopeless {
            return;
        }
        s.starting = true;
        drop(s);
        let slot = self.0.clone();
        std::thread::spawn(move || {
            loop {
                let mut s = lock(&slot);
                let old = s.current.take();
                let want = s.want.clone();
                drop(s);
                drop(old); // joins its thread, so not under the lock
                let Some(want) = want else {
                    let mut s = lock(&slot);
                    if s.want.is_none() {
                        s.starting = false;
                        return;
                    }
                    continue;
                };
                let (w, alert) = (want.clone(), on_alert.clone());
                let options = afterdisk_watch::Options {
                    scan: ScanOptions { excludes: want.excludes.clone(), ..Default::default() },
                    ignore: vec![data_dir()],
                    thresholds: want.thresholds,
                    on_alert: Some(Box::new(move |a| alert(&w, a))),
                    ..Default::default()
                };
                let m = Monitor::start(want.path.as_ref(), options, &Control::default());
                let mut s = lock(&slot);
                if s.want.as_ref() != Some(&want) {
                    continue; // changed meanwhile
                }
                match m {
                    Ok(m) => s.current = Some((want, m)),
                    Err(e) => s.failed = Some((want, e.to_string())),
                }
                s.starting = false;
                return;
            }
        });
    }

    pub fn state(&self) -> Value {
        let s = lock(&self.0);
        json!({
            "location": s.want.as_ref().map(|w| w.location),
            "starting": s.starting,
            "error": s.failed.as_ref().map(|f| &f.1),
            "state": s.current.as_ref().map(|c| c.1.state()),
        })
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Starting(Arc<Control>),
    Recording(Box<Recorder>),
    Finishing,
}

#[derive(Default)]
struct TraceSlot {
    stage: Stage,
    /// The outcome of the last start or finish, until the next one.
    finished: Option<i64>,
    error: Option<String>,
}

pub struct Ghost {
    traces: Traces,
    slot: Arc<Mutex<TraceSlot>>,
}

#[derive(Deserialize)]
pub struct StartArgs {
    #[serde(default)]
    name: String,
    #[serde(default)]
    roots: Vec<PathBuf>,
}

#[derive(Deserialize)]
pub struct ReportArgs {
    id: i64,
    format: Format,
    anonymize: bool,
    output: String,
}

impl Ghost {
    pub fn new(traces: Traces) -> Self {
        Self { traces, slot: Arc::default() }
    }

    fn begin(&self, stage: Stage) -> Result<Stage> {
        let mut s = lock(&self.slot);
        if matches!(s.stage, Stage::Starting(_) | Stage::Finishing) {
            return Err(Error::Invalid("a trace session is busy".into()));
        }
        (s.finished, s.error) = (None, None);
        Ok(std::mem::replace(&mut s.stage, stage))
    }

    pub fn start(&self, a: StartArgs) -> Result<()> {
        if matches!(lock(&self.slot).stage, Stage::Recording(_)) {
            return Err(Error::Invalid("a trace session is already being recorded".into()));
        }
        let control = Arc::new(Control::default());
        self.begin(Stage::Starting(control.clone()))?;
        let (slot, traces) = (self.slot.clone(), self.traces.clone());
        std::thread::spawn(move || {
            let o = Options { name: a.name.trim().into(), roots: a.roots, ..Default::default() };
            let r = traces.record(&o, &control);
            let mut s = lock(&slot);
            s.stage = Stage::Idle;
            match r {
                Ok(r) => s.stage = Stage::Recording(Box::new(r)),
                Err(_) if control.is_cancelled() => {}
                Err(e) => s.error = Some(e.to_string()),
            }
        });
        Ok(())
    }

    fn finishing(&self, work: impl FnOnce() -> Result<TraceReport> + Send + 'static) {
        let slot = self.slot.clone();
        std::thread::spawn(move || {
            let r = work();
            let mut s = lock(&slot);
            s.stage = Stage::Idle;
            match r {
                Ok(r) => s.finished = Some(r.session.id),
                Err(e) => s.error = Some(e.to_string()),
            }
        });
    }

    pub fn finish(&self) -> Result<()> {
        if !matches!(lock(&self.slot).stage, Stage::Recording(_)) {
            return Err(Error::Invalid("no trace session is being recorded".into()));
        }
        if let Stage::Recording(r) = self.begin(Stage::Finishing)? {
            self.finishing(move || r.finish(&Control::default(), &Arc::default()));
        }
        Ok(())
    }

    /// Finishes a session left open by a crash or a restart.
    pub fn resume(&self, id: i64) -> Result<()> {
        if matches!(lock(&self.slot).stage, Stage::Recording(_)) {
            return Err(Error::Invalid("finish the current session first".into()));
        }
        self.begin(Stage::Finishing)?;
        let traces = self.traces.clone();
        self.finishing(move || traces.finish(id, &Control::default(), &Arc::default()));
        Ok(())
    }

    /// Stops recording and forgets the session.
    pub fn cancel(&self) -> Result<()> {
        let mut s = lock(&self.slot);
        match std::mem::take(&mut s.stage) {
            Stage::Recording(r) => {
                drop(s);
                r.discard()
            }
            other => {
                if let Stage::Starting(c) = &other {
                    c.cancel();
                }
                s.stage = other;
                Ok(())
            }
        }
    }

    pub fn status(&self) -> Value {
        let s = lock(&self.slot);
        let (stage, session, live) = match &s.stage {
            Stage::Idle => ("idle", None, Vec::new()),
            Stage::Starting(_) => ("starting", None, Vec::new()),
            Stage::Recording(r) => ("recording", Some(r.session()), r.live()),
            Stage::Finishing => ("finishing", None, Vec::new()),
        };
        json!({
            "stage": stage, "session": session, "live": live,
            "finished": s.finished, "error": s.error,
        })
    }

    pub fn list(&self) -> Vec<Session> {
        let recording = match &lock(&self.slot).stage {
            Stage::Recording(r) => Some(r.session().id),
            _ => None,
        };
        self.traces.list().into_iter().filter(|s| Some(s.id) != recording).collect()
    }

    pub fn traces(&self) -> &Traces {
        &self.traces
    }

    pub fn write(&self, a: ReportArgs) -> Result<()> {
        let text = render(a.format, self.traces.report(a.id)?, a.anonymize);
        Ok(std::fs::write(&a.output, text)?)
    }
}
