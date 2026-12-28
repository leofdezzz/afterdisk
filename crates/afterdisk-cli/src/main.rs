mod live;

use afterdisk_core::capture::{capture, rules_for};
use afterdisk_core::diff::{ChangeKind, diff, hotspots};
use afterdisk_core::insights::{self, explain};
use afterdisk_core::rules::Matcher;
use afterdisk_core::scan::{Control, Progress, ScanOptions, Tree, flags, scan};
use afterdisk_core::store::{Location, Retention, Snapshot, Store, home_dir, now};
use afterdisk_core::text::{bytes, count, duration, parse_day, signed_bytes, utc};
use afterdisk_core::{Error, Result, demo, film, report};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// See what changed on your computer.
#[derive(Parser)]
#[command(name = "afterdisk", version, about)]
struct Cli {
    /// Machine-readable output
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct At {
    /// Location id or path [default: the one containing the current directory]
    #[arg(short, long)]
    location: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Look at a folder now, without recording anything
    Scan {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Entries to show
        #[arg(short, default_value_t = 15)]
        n: usize,
        #[arg(long)]
        exclude: Vec<String>,
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Enter other mounted filesystems
        #[arg(long)]
        cross: bool,
    },
    /// Record the state of a folder in history
    Capture {
        /// Folder; may be omitted once it has been captured before
        path: Option<PathBuf>,
        #[arg(short, long, default_value = "")]
        note: String,
        /// Mark as automatic, so that retention may thin it out later
        #[arg(long)]
        auto: bool,
        /// Remembered for this location (replaces earlier exclusions)
        #[arg(long)]
        exclude: Option<Vec<String>>,
    },
    /// List captures
    Log(At),
    /// Compare two captures
    ///
    /// A capture is an id, `latest`, `previous`, an age (`7d`, `12h`) or a date
    /// (`2026-12-01`).
    Diff {
        #[arg(default_value = "previous")]
        from: String,
        #[arg(default_value = "latest")]
        to: String,
        /// Only this folder
        #[arg(short, long, default_value = "")]
        path: String,
        #[arg(short, default_value_t = 20)]
        n: usize,
        #[command(flatten)]
        at: At,
    },
    /// Size of one folder through time
    History {
        path: String,
        #[command(flatten)]
        at: At,
    },
    /// Observations about the latest capture and its past
    Insights {
        #[arg(long, default_value = "7d")]
        since: String,
        #[command(flatten)]
        at: At,
    },
    /// Write a comparison report
    Report {
        #[arg(default_value = "previous")]
        from: String,
        #[arg(default_value = "latest")]
        to: String,
        #[arg(short, long, value_enum, default_value = "html")]
        format: Format,
        /// Output file [default: standard output]
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Replace personal file and folder names
        #[arg(long)]
        anonymize: bool,
        #[command(flatten)]
        at: At,
    },
    /// Follow changes to a folder as they happen
    Watch {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        exclude: Vec<String>,
        /// Stop after this many seconds [default: until interrupted]
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Record what an installation changes (GhostTrace)
    Trace {
        #[command(subcommand)]
        command: live::TraceCommand,
    },
    /// List locations with history
    Locations,
    /// Delete captures from history (never files)
    Forget {
        #[arg(required = true)]
        ids: Vec<i64>,
    },
    /// Apply the retention policy to automatic captures
    Prune(At),
    /// Check community rule files, or list the active rules
    Rules { files: Vec<PathBuf> },
    /// Create a synthetic location to explore Afterdisk safely
    Demo,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Html,
    Markdown,
    Json,
}

impl From<Format> for report::Format {
    fn from(f: Format) -> Self {
        match f {
            Format::Html => Self::Html,
            Format::Markdown => Self::Markdown,
            Format::Json => Self::Json,
        }
    }
}

struct Style {
    color: bool,
}

impl Style {
    fn wrap(&self, code: &str, s: impl std::fmt::Display) -> String {
        if self.color { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
    fn dim(&self, s: impl std::fmt::Display) -> String {
        self.wrap("2", s)
    }
    fn bold(&self, s: impl std::fmt::Display) -> String {
        self.wrap("1", s)
    }
    /// Growth is warm, shrinkage is cool, matching the desktop app.
    fn delta(&self, d: i64, width: usize) -> String {
        let s = format!("{:>width$}", signed_bytes(d));
        match d.signum() {
            1 => self.wrap("38;5;208", s),
            -1 => self.wrap("38;5;38", s),
            _ => self.dim(s),
        }
    }
}

/// Names come from the filesystem and may contain terminal escape sequences.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }).collect()
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("afterdisk: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_json(v: &impl serde::Serialize) -> Result<()> {
    let s = serde_json::to_string_pretty(v).map_err(|e| Error::Invalid(e.to_string()))?;
    writeln!(std::io::stdout(), "{s}")?;
    Ok(())
}

/// Runs `work` while drawing a progress line on a terminal.
fn with_progress<T>(work: impl FnOnce(&Arc<Progress>) -> T) -> T {
    let progress = Arc::new(Progress::default());
    if !std::io::stderr().is_terminal() {
        return work(&progress);
    }
    let done = AtomicBool::new(false);
    let start = Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                std::thread::park_timeout(Duration::from_millis(120));
                let p = progress.snapshot();
                if start.elapsed() > Duration::from_millis(250) {
                    eprint!("\r\x1b[2K  {} files  {}", count(p.files), bytes(p.bytes));
                }
            }
            eprint!("\r\x1b[2K");
        });
        let out = work(&progress);
        done.store(true, Ordering::Relaxed);
        out
    })
}

fn pick_location(store: &Store, at: &At) -> Result<Location> {
    let all = store.locations()?;
    if let Some(want) = &at.location {
        let absolute = std::fs::canonicalize(want).ok();
        return all
            .into_iter()
            .find(|l| {
                l.id.to_string() == *want
                    || l.path == *want
                    || absolute.as_deref() == Some(Path::new(&l.path))
            })
            .ok_or_else(|| Error::NotFound(format!("no history for {want}")));
    }
    let real: Vec<_> = all.iter().filter(|l| !l.demo).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let here = real.iter().filter(|l| cwd.starts_with(&l.path)).max_by_key(|l| l.path.len());
    match (here, real.as_slice(), all.as_slice()) {
        (Some(l), _, _) => Ok((*l).clone()),
        (None, [one], _) => Ok((*one).clone()),
        (None, [], [one]) => Ok(one.clone()),
        (None, _, []) => Err(Error::NotFound(
            "no history yet; start with `afterdisk capture <folder>` or `afterdisk demo`".into(),
        )),
        _ => Err(Error::Invalid(
            "several locations have history; choose one with --location (see `afterdisk locations`)"
                .into(),
        )),
    }
}

fn pick(snaps: &[Snapshot], sel: &str) -> Result<Snapshot> {
    let none = |why: &str| Error::NotFound(format!("{sel}: {why}"));
    let last = snaps.last().ok_or_else(|| Error::NotFound("no captures yet".into()))?;
    let before = |t: i64| {
        snaps
            .iter()
            .rev()
            .find(|s| s.taken_at <= t)
            .ok_or_else(|| none(&format!("history starts on {}", utc(snaps[0].taken_at))))
    };
    let age = |unit: char, secs: i64| {
        sel.strip_suffix(unit).and_then(|n| n.parse::<i64>().ok()).map(|n| n.saturating_mul(secs))
    };
    match sel {
        "latest" => Ok(last),
        "previous" => snaps.iter().rev().nth(1).ok_or_else(|| none("only one capture so far")),
        _ => {
            if let Some(a) = age('d', 86_400).or_else(|| age('h', 3600)) {
                before(now().saturating_sub(a))
            } else if let Some(day) = parse_day(sel) {
                before(day)
            } else {
                let id = sel.trim_start_matches('#').parse::<i64>().ok();
                snaps
                    .iter()
                    .find(|s| Some(s.id) == id)
                    .ok_or_else(|| none("not a capture id, age (7d), or date (YYYY-MM-DD)"))
            }
        }
    }
    .cloned()
}

/// Accepts absolute paths, or paths relative to the location.
fn relative(loc: &Location, path: &str) -> String {
    let p = path.replace('\\', "/");
    let base = loc.path.replace('\\', "/");
    let base = base.trim_end_matches('/');
    match p.strip_prefix(base) {
        Some(r) if r.is_empty() || r.starts_with('/') => r.trim_matches('/').to_owned(),
        _ => p.trim_matches('/').to_owned(),
    }
}

fn run(cli: Cli) -> Result<()> {
    let st =
        Style { color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() };
    let mut o = std::io::stdout().lock();
    if let Command::Scan { path, n, exclude, threads, cross } = &cli.command {
        let opts =
            ScanOptions { threads: *threads, cross_filesystems: *cross, excludes: exclude.clone() };
        let start = Instant::now();
        let out = with_progress(|p| scan(path, &opts, &Control::default(), p))?;
        let secs = start.elapsed().as_secs_f64();
        drop(o);
        return show_scan(&st, &out, *n, secs, cli.json);
    }
    if let Command::Rules { files } = &cli.command {
        for f in files {
            let rules = afterdisk_core::rules::parse(
                &f.display().to_string(),
                &std::fs::read_to_string(f)?,
            )?;
            writeln!(o, "{}: {} rules, all valid", f.display(), rules.len())?;
        }
        if files.is_empty() {
            let home = home_dir().map(|h| h.to_string_lossy().into_owned());
            let dir = afterdisk_core::store::data_dir().join("rules");
            let (m, problems) = Matcher::load(Some(&dir), "/", home.as_deref());
            if cli.json {
                drop(o);
                return print_json(&m.rules());
            }
            for r in m.rules() {
                writeln!(o, "{:<20} {:<32} {}", r.id, r.name, st.dim(r.paths.join("  ")))?;
            }
            for p in problems {
                eprintln!("ignored: {p}");
            }
        }
        return Ok(());
    }

    if let Command::Watch { path, exclude, seconds } = &cli.command {
        drop(o);
        return live::watch(&st, path, exclude, *seconds, cli.json);
    }
    if let Command::Trace { command } = cli.command {
        drop(o);
        return live::trace(&st, command, cli.json);
    }

    let store = Store::open_default()?;
    match cli.command {
        Command::Scan { .. }
        | Command::Rules { .. }
        | Command::Watch { .. }
        | Command::Trace { .. } => unreachable!(),
        Command::Demo => {
            let loc = demo::install(&store)?;
            writeln!(o, "Sample history ready (synthetic data). Try:")?;
            for c in ["log", "diff 14d", "insights", "history home/sam/VMs"] {
                writeln!(o, "  afterdisk {c} --location {}", loc.id)?;
            }
        }
        Command::Capture { path, note, auto, exclude } => {
            let mut loc = match path {
                Some(p) => {
                    let full = std::fs::canonicalize(&p)?;
                    let text = full.to_string_lossy().into_owned();
                    let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
                    if !full.is_dir() {
                        return Err(Error::Invalid(format!("{plain} is not a folder")));
                    }
                    store.add_location(Path::new(plain), false)?
                }
                None => pick_location(&store, &At { location: None })?,
            };
            if let Some(ex) = exclude {
                loc.options.excludes = ex;
                store.set_location_options(loc.id, &loc.options)?;
            }
            let snap =
                with_progress(|p| capture(&store, &loc, &note, auto, &Control::default(), p))?;
            if auto {
                store.apply_retention(loc.id, &store.setting::<Retention>("retention"))?;
            }
            if cli.json {
                drop(o);
                return print_json(&snap);
            }
            writeln!(
                o,
                "Captured {} as #{}: {} in {} files ({:.1} s, {} of history)",
                clean(&loc.path),
                snap.id,
                st.bold(bytes(snap.alloc)),
                count(snap.files),
                snap.duration_ms as f64 / 1000.0,
                bytes(snap.stored)
            )?;
            if snap.issue_count > 0 {
                writeln!(
                    o,
                    "{} item(s) could not be read; totals are lower bounds",
                    snap.issue_count
                )?;
            }
            let snaps = store.snapshots(loc.id)?;
            if let Some(prev) = snaps.iter().rev().find(|s| s.id != snap.id) {
                let d = snap.alloc as i64 - prev.alloc as i64;
                let ago = duration(snap.taken_at - prev.taken_at);
                writeln!(o, "{} since #{} ({ago} earlier)", st.delta(d, 0), prev.id)?;
            }
        }
        Command::Log(at) => {
            let loc = pick_location(&store, &at)?;
            let snaps = store.snapshots(loc.id)?;
            if cli.json {
                drop(o);
                return print_json(&snaps);
            }
            writeln!(
                o,
                "{}{}",
                st.bold(clean(&loc.path)),
                if loc.demo { "  (sample data)" } else { "" }
            )?;
            let mut prev: Option<&Snapshot> = None;
            for s in &snaps {
                let d = prev.map_or(0, |p| s.alloc as i64 - p.alloc as i64);
                writeln!(
                    o,
                    "{:>5}  {}  {:>9}  {}  {}{}",
                    format!("#{}", s.id),
                    utc(s.taken_at),
                    bytes(s.alloc),
                    st.delta(d, 10),
                    st.dim(if s.automatic { "auto  " } else { "manual" }),
                    if s.note.is_empty() { String::new() } else { format!("  {}", clean(&s.note)) },
                )?;
                prev = Some(s);
            }
        }
        Command::Diff { from, to, path, n, at } => {
            let loc = pick_location(&store, &at)?;
            let snaps = store.snapshots(loc.id)?;
            let (a, b) = (pick(&snaps, &from)?, pick(&snaps, &to)?);
            let rel = relative(&loc, &path);
            let (ta, tb) = (store.tree(a.id)?, store.tree(b.id)?);
            if ta.find(&rel).is_none() && tb.find(&rel).is_none() {
                return Err(Error::NotFound(format!("{path} is in neither capture")));
            }
            let d = diff(&ta, &tb, &rel);
            let hot = hotspots(&ta, &tb, &rel, &rules_for(&loc).0);
            if cli.json {
                drop(o);
                let changes: Vec<_> = d.changes.iter().take(n).collect();
                return print_json(&serde_json::json!({
                    "from": a, "to": b, "summary": d.summary, "hotspots": hot, "changes": changes,
                }));
            }
            let net = d.summary.after as i64 - d.summary.before as i64;
            writeln!(o, "{} → {}", utc(a.taken_at), utc(b.taken_at))?;
            writeln!(
                o,
                "{}  {}\n",
                st.delta(net, 0),
                st.dim(format!("{} → {}", bytes(d.summary.before), bytes(d.summary.after)))
            )?;
            if d.changes.is_empty() {
                writeln!(o, "Nothing changed.")?;
                return Ok(());
            }
            if !hot.is_empty() {
                writeln!(o, "{}", st.bold("Where"))?;
                for h in hot.iter().take(8) {
                    let rule = h.rule.as_deref().map(|r| st.dim(format!("  {r}")));
                    writeln!(
                        o,
                        "{}  {}{}",
                        st.delta(h.delta(), 10),
                        clean(&h.path),
                        rule.unwrap_or_default()
                    )?;
                }
                writeln!(o)?;
            }
            writeln!(o, "{}", st.bold("Largest changes"))?;
            for c in d.changes.iter().take(n) {
                let mark = match c.kind {
                    ChangeKind::Created => "+",
                    ChangeKind::Removed => "−",
                    ChangeKind::Modified => "~",
                    ChangeKind::Moved => "→",
                    ChangeKind::Unknown => "?",
                };
                let extra = match &c.from {
                    Some(f) => st.dim(format!("  from {}", clean(f))),
                    None if c.dir => st.dim(format!("  {} files", count(c.files as u64))),
                    None => String::new(),
                };
                let slash = if c.dir { "/" } else { "" };
                writeln!(
                    o,
                    "{}  {mark} {}{slash}{extra}",
                    st.delta(c.delta(), 10),
                    clean(&c.path)
                )?;
            }
            if d.changes.len() > n {
                writeln!(
                    o,
                    "{}",
                    st.dim(format!(
                        "{:>10}  {} more (-n)",
                        "",
                        count((d.changes.len() - n) as u64)
                    ))
                )?;
            }
        }
        Command::History { path, at } => {
            let loc = pick_location(&store, &at)?;
            let snaps = store.snapshots(loc.id)?;
            let sizes = film::history(&store, &snaps, &relative(&loc, &path))?;
            if sizes.iter().all(Option::is_none) {
                return Err(Error::NotFound(format!("{path} is not in any capture")));
            }
            if cli.json {
                drop(o);
                let rows: Vec<_> = snaps
                    .iter()
                    .zip(&sizes)
                    .map(|(s, z)| serde_json::json!({"id": s.id, "taken_at": s.taken_at, "bytes": z}))
                    .collect();
                return print_json(&rows);
            }
            let max = sizes.iter().flatten().max().copied().unwrap_or(1).max(1);
            for (s, z) in snaps.iter().zip(&sizes) {
                let bar = z.map_or(String::new(), |z| {
                    "█".repeat((z as f64 / max as f64 * 40.0).round() as usize)
                });
                let size = z.map_or("—".into(), bytes);
                writeln!(o, "{}  {size:>9}  {bar}", utc(s.taken_at))?;
            }
        }
        Command::Insights { since, at } => {
            let loc = pick_location(&store, &at)?;
            let snaps = store.snapshots(loc.id)?;
            let b = pick(&snaps, "latest")?;
            // With less history than requested, compare with the oldest capture.
            let a = pick(&snaps, &since).ok().or_else(|| snaps.first().cloned());
            let a = a.filter(|a| a.id != b.id);
            let f = film::film(&store, &snaps, "", 1000)?;
            let ta = a.as_ref().map(|a| store.tree(a.id)).transpose()?;
            let tb = store.tree(b.id)?;
            let (rules, _) = rules_for(&loc);
            let found = insights::derive(&insights::Input {
                snaps: &snaps,
                film: &f,
                before: a.as_ref().zip(ta.as_deref()),
                after: (&b, &tb),
                rules: &rules,
            });
            if cli.json {
                drop(o);
                return print_json(&found);
            }
            if found.is_empty() {
                writeln!(o, "Nothing stands out.")?;
            }
            for i in &found {
                writeln!(o, "• {}", clean(&i.to_string()))?;
            }
        }
        Command::Report { from, to, format, output, anonymize, at } => {
            let loc = pick_location(&store, &at)?;
            let snaps = store.snapshots(loc.id)?;
            let (a, b) = (pick(&snaps, &from)?, pick(&snaps, &to)?);
            let (rules, _) = rules_for(&loc);
            let e = explain(&*store.tree(a.id)?, &*store.tree(b.id)?, "", &rules);
            let text = report::render(format.into(), &loc, &a, &b, e, anonymize.then_some(&rules));
            match output {
                Some(p) => {
                    std::fs::write(&p, text)?;
                    writeln!(o, "Wrote {}", p.display())?;
                }
                None => o.write_all(text.as_bytes())?,
            }
        }
        Command::Locations => {
            let all = store.locations()?;
            if cli.json {
                drop(o);
                return print_json(&all);
            }
            for l in &all {
                let n = store.snapshots(l.id)?.len();
                let tag = if l.demo { "  (sample data)" } else { "" };
                writeln!(o, "{:>3}  {}  {n} captures{tag}", l.id, clean(&l.path))?;
            }
            writeln!(
                o,
                "{}",
                st.dim(format!(
                    "History: {} in {}",
                    bytes(store.database_size()),
                    store.path().display()
                ))
            )?;
        }
        Command::Forget { ids } => {
            for id in &ids {
                store.snapshot(*id)?;
            }
            store.delete_snapshots(&ids)?;
            writeln!(o, "Forgot {} capture(s). No files were touched.", ids.len())?;
        }
        Command::Prune(at) => {
            let loc = pick_location(&store, &at)?;
            let n = store.apply_retention(loc.id, &store.setting::<Retention>("retention"))?;
            writeln!(o, "Removed {n} automatic capture(s) from history")?;
        }
    }
    Ok(())
}

fn show_scan(
    st: &Style,
    out: &afterdisk_core::scan::ScanOutcome,
    n: usize,
    secs: f64,
    json: bool,
) -> Result<()> {
    let t = &out.tree;
    let mut kids: Vec<_> = t.children(Tree::ROOT).collect();
    kids.sort_by_key(|&k| std::cmp::Reverse(t.node(k).alloc));
    if json {
        let top: Vec<_> = kids
            .iter()
            .take(n)
            .map(|&k| {
                let c = t.node(k);
                serde_json::json!({"name": t.name(k), "dir": c.is_dir(), "bytes": c.alloc, "size": c.size, "files": c.files})
            })
            .collect();
        return print_json(&serde_json::json!({
            "path": out.root, "bytes": t.root().alloc, "size": t.root().size,
            "files": t.root().files, "entries": t.len(), "unreadable": out.issue_count,
            "seconds": secs, "top": top,
        }));
    }
    let mut o = std::io::stdout().lock();
    let total = t.root().alloc.max(1);
    writeln!(
        o,
        "{}  {} in {} files, {secs:.2} s",
        clean(&out.root.to_string_lossy()),
        st.bold(bytes(t.root().alloc)),
        count(t.root().files as u64)
    )?;
    for &k in kids.iter().take(n) {
        let c = t.node(k);
        let share = c.alloc as f64 / total as f64;
        let bar = "█".repeat((share * 24.0).round() as usize);
        let what = if c.has(flags::SKIPPED) {
            st.dim("  skipped")
        } else if c.has(flags::UNREADABLE) {
            st.dim("  unreadable")
        } else {
            String::new()
        };
        let slash = if c.is_dir() { "/" } else { "" };
        writeln!(o, "{:>9}  {bar:<24}  {}{slash}{what}", bytes(c.alloc), clean(&t.name(k)))?;
    }
    if out.issue_count > 0 {
        writeln!(o, "{}", st.dim(format!("{} item(s) could not be read", out.issue_count)))?;
    }
    Ok(())
}
