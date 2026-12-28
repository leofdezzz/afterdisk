//! `watch` and `trace`: the commands that follow the system over time.

use crate::{Format, Style, clean, print_json, with_progress};
use afterdisk_core::scan::{Control, ScanOptions};
use afterdisk_core::store::data_dir;
use afterdisk_core::text::{bytes, count, duration, utc};
use afterdisk_core::{Error, Result};
use afterdisk_trace::{Group, Options, Residue, TraceReport, Traces, area, evidence, system_kind};
use afterdisk_watch::{EventKind, LiveEvent, Mode, Monitor};
use clap::Subcommand;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Subcommand)]
pub enum TraceCommand {
    /// Run a command and report what changed while it ran
    Run {
        /// How to call the session [default: the program's name]
        #[arg(long)]
        name: Option<String>,
        /// Folder to compare; repeatable [default: the system and the home folder]
        #[arg(long)]
        root: Vec<PathBuf>,
        #[arg(long)]
        exclude: Vec<String>,
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Record until Enter is pressed, for graphical installers
    Start {
        #[arg(default_value = "")]
        name: String,
        #[arg(long)]
        root: Vec<PathBuf>,
        #[arg(long)]
        exclude: Vec<String>,
        /// Only save the state before and return; finish with `trace stop`
        #[arg(long)]
        no_wait: bool,
    },
    /// Finish a session that was started with --no-wait or was interrupted
    Stop {
        /// [default: the most recent unfinished session]
        id: Option<i64>,
    },
    /// List sessions
    List,
    /// Show a finished session
    Show {
        /// [default: the most recent finished session]
        id: Option<i64>,
        /// Rows per section
        #[arg(short, default_value_t = 20)]
        n: usize,
    },
    /// Show what a session added and is still there, for example after uninstalling
    Residue { id: Option<i64> },
    /// Write a shareable report
    Report {
        id: Option<i64>,
        #[arg(short, long, value_enum, default_value = "html")]
        format: Format,
        /// Output file [default: standard output]
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Replace personal file and folder names
        #[arg(long)]
        anonymize: bool,
    },
    /// Delete a session's records (never the files it lists)
    Delete { id: i64 },
}

fn mark(k: EventKind) -> &'static str {
    match k {
        EventKind::Created => "+",
        EventKind::Modified => "~",
        EventKind::Removed => "−",
        EventKind::Renamed => "→",
    }
}

fn event_line(st: &Style, e: &LiveEvent) -> String {
    let time = utc(e.time);
    let time = time.split(' ').nth(1).unwrap_or(&time);
    let mut extra = Vec::new();
    if let Some(f) = &e.from {
        extra.push(format!("from {}", clean(f)));
    }
    if e.files > 1 || e.folded {
        extra.push(format!("{} files", count(e.files)));
    }
    if let Some(w) = &e.writer {
        extra.push(format!("open in {} ({})", clean(&w.name), w.pid));
    }
    if e.recovered {
        extra.push("found by rescan".into());
    }
    format!(
        "{}  {}  {} {}{}  {}",
        st.dim(time),
        st.delta(e.delta, 10),
        mark(e.kind),
        clean(&e.path),
        if e.dir { "/" } else { "" },
        st.dim(extra.join(", "))
    )
}

pub fn watch(
    st: &Style,
    path: &Path,
    exclude: &[String],
    seconds: Option<u64>,
    json: bool,
) -> Result<()> {
    let color = Style { color: st.color };
    let options = afterdisk_watch::Options {
        scan: ScanOptions { excludes: exclude.to_vec(), ..Default::default() },
        ignore: vec![data_dir()],
        on_event: Some(Box::new(move |e| {
            let line = if json {
                serde_json::to_string(e).unwrap_or_default()
            } else {
                event_line(&color, e)
            };
            if writeln!(std::io::stdout(), "{line}").is_err() {
                // The reader went away, as in `watch | head`.
                std::process::exit(0);
            }
        })),
        ..Default::default()
    };
    let m = Monitor::start(path, options, &Control::default())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let s = m.state();
    if !json {
        eprintln!("Watching {} (Ctrl-C to stop). Times are UTC.", clean(&s.root));
    }
    if s.mode == Mode::Polling {
        eprintln!(
            "Live notifications are not available, scanning every few seconds instead: {}",
            s.reason.unwrap_or_default()
        );
    }
    match seconds {
        Some(n) => std::thread::sleep(Duration::from_secs(n)),
        None => loop {
            std::thread::park();
        },
    }
    let (s, _) = m.finish();
    if !json {
        eprintln!(
            "{} created, {} modified, {} removed, {} renamed",
            count(s.created),
            count(s.modified),
            count(s.removed),
            count(s.renamed)
        );
    }
    Ok(())
}

/// The requested session, or the latest one that is (not) finished.
fn pick(t: &Traces, id: Option<i64>, open: bool) -> Result<i64> {
    id.or_else(|| t.list().iter().find(|s| s.is_open() == open).map(|s| s.id)).ok_or_else(|| {
        let what = if open { "unfinished" } else { "finished" };
        Error::NotFound(format!("no {what} trace session"))
    })
}

pub fn trace(st: &Style, command: TraceCommand, json: bool) -> Result<()> {
    let traces = Traces::open_default();
    let quiet = Control::default();
    let mut o = std::io::stdout();
    match command {
        TraceCommand::Run { name, root, exclude, command } => {
            let program = Path::new(&command[0]).file_name().unwrap_or_default().to_string_lossy();
            let options = Options {
                name: name.unwrap_or_else(|| program.to_string()),
                program: Some(program.to_string()),
                roots: root,
                excludes: exclude,
            };
            eprintln!("Recording the state before…");
            let mut rec = traces.record(&options, &quiet)?;
            polling_note(&rec.live());
            let child = std::process::Command::new(&command[0]).args(&command[1..]).spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    rec.discard()?;
                    return Err(Error::Invalid(format!("cannot run {}: {e}", command[0])));
                }
            };
            rec.set_command(child.id());
            let status = child.wait()?;
            if !status.success() {
                eprintln!("The command ended with {status}; reporting what it changed anyway.");
            }
            let r = with_progress(|p| rec.finish(&quiet, p))?;
            show(st, &r, 20, json)
        }
        TraceCommand::Start { name, root, exclude, no_wait } => {
            let options = Options { name, roots: root, excludes: exclude, ..Default::default() };
            if no_wait {
                let s = with_progress(|p| traces.prepare(&options, &quiet, p))?;
                if json {
                    return print_json(&s);
                }
                writeln!(o, "Session #{} started. Finish it with `afterdisk trace stop`.", s.id)?;
                return Ok(());
            }
            if !std::io::stdin().is_terminal() {
                return Err(Error::Invalid(
                    "`trace start` waits for Enter on a terminal; use --no-wait in scripts".into(),
                ));
            }
            eprintln!("Recording the state before…");
            let rec = traces.record(&options, &quiet)?;
            polling_note(&rec.live());
            eprintln!(
                "Session #{} is recording. Install or run the program now, then press Enter.",
                rec.session().id
            );
            std::io::stdin().read_line(&mut String::new())?;
            let r = with_progress(|p| rec.finish(&quiet, p))?;
            show(st, &r, 20, json)
        }
        TraceCommand::Stop { id } => {
            let id = pick(&traces, id, true)?;
            let r = with_progress(|p| traces.finish(id, &quiet, p))?;
            show(st, &r, 20, json)
        }
        TraceCommand::List => {
            let all = traces.list();
            if json {
                return print_json(&all);
            }
            for s in &all {
                let state = match s.ended {
                    Some(e) => duration(e - s.started),
                    None => "not finished".into(),
                };
                let id = format!("#{}", s.id);
                let when = utc(s.started);
                writeln!(o, "{id:>5}  {when}  {}  {}", clean(&s.name), st.dim(state))?;
            }
            Ok(())
        }
        TraceCommand::Show { id, n } => {
            show(st, &traces.report(pick(&traces, id, false)?)?, n, json)
        }
        TraceCommand::Residue { id } => {
            let r = traces.residue(pick(&traces, id, false)?)?;
            if json { print_json(&r) } else { residue(st, &r) }
        }
        TraceCommand::Report { id, format, output, anonymize } => {
            let r = traces.report(pick(&traces, id, false)?)?;
            let text = afterdisk_trace::render(format.into(), r, anonymize);
            match output {
                Some(p) => {
                    std::fs::write(&p, text)?;
                    writeln!(o, "Wrote {}", p.display())?;
                }
                None => o.write_all(text.as_bytes())?,
            }
            Ok(())
        }
        TraceCommand::Delete { id } => {
            traces.delete(id)?;
            writeln!(o, "Deleted the records of session #{id}. No other files were touched.")?;
            Ok(())
        }
    }
}

fn polling_note(live: &[afterdisk_watch::LiveState]) {
    if let Some(r) = live.iter().find_map(|l| l.reason.as_ref()) {
        eprintln!("Live notifications are not available ({r}); short-lived files may be missed.");
    }
}

fn show(st: &Style, r: &TraceReport, n: usize, json: bool) -> Result<()> {
    if json {
        return print_json(r);
    }
    let mut o = std::io::stdout().lock();
    let s = &r.session;
    let t = &r.totals;
    let took = duration(s.ended.unwrap_or(s.started) - s.started);
    writeln!(o, "\n{}  {}", st.bold(format!("#{} {}", s.id, clean(&s.name))), st.dim(took))?;
    writeln!(
        o,
        "{}  {} files created, {} modified, {} removed, {} moved\n",
        st.delta(t.bytes, 0),
        count(t.created),
        count(t.modified),
        count(t.removed),
        count(t.moved)
    )?;
    if !r.system.is_empty() {
        writeln!(o, "{}", st.bold("System"))?;
        for c in r.system.iter().take(n) {
            let what = format!("{} {}", area(c.area), system_kind(c.kind));
            writeln!(o, "  {what:<28} {}", clean(&c.name))?;
        }
        more(st, &mut o, r.system.len(), n)?;
    }
    for (g, title) in [(Group::Session, "Files"), (Group::Background, "Probably unrelated")] {
        let all: Vec<_> = r.changes.iter().filter(|c| c.group == g).collect();
        if all.is_empty() {
            continue;
        }
        let n = if g == Group::Session { n } else { n.min(5) };
        writeln!(o, "{}", st.bold(title))?;
        for c in all.iter().take(n) {
            let slash = if c.dir { "/" } else { "" };
            let files =
                if c.dir { format!("{} files, ", count(c.files as u64)) } else { "".into() };
            let detail = st.dim(format!("  {files}{}", clean(&evidence(c))));
            writeln!(o, "{}  {}{slash}{detail}", st.delta(c.delta(), 10), clean(&c.path))?;
        }
        more(st, &mut o, all.len(), n)?;
    }
    if r.total_transient > 0 {
        writeln!(o, "{}", st.bold("Existed only during the session"))?;
        for t in r.transient.iter().take(n) {
            writeln!(o, "  {}", clean(&t.path))?;
        }
        more(st, &mut o, r.total_transient, n)?;
    }
    writeln!(
        o,
        "{}",
        st.dim(format!(
            "These changes happened during the session; that alone does not prove their origin.\n\
             After uninstalling, `afterdisk trace residue {}` shows what was left.",
            s.id
        ))
    )?;
    Ok(())
}

fn more(st: &Style, o: &mut impl Write, total: usize, n: usize) -> Result<()> {
    if total > n {
        writeln!(o, "{}", st.dim(format!("  {} more", count((total - n) as u64))))?;
    }
    writeln!(o)?;
    Ok(())
}

fn residue(st: &Style, r: &Residue) -> Result<()> {
    let mut o = std::io::stdout().lock();
    if r.left.is_empty() && r.system.is_empty() {
        writeln!(o, "Nothing is left of the {} item(s) that the session created.", r.checked)?;
        return Ok(());
    }
    writeln!(
        o,
        "{} in {} files is still there; {} of {} created items are gone\n",
        st.bold(bytes(r.bytes)),
        count(r.files),
        r.gone,
        r.checked
    )?;
    for c in &r.system {
        writeln!(o, "  {:<28} {}", format!("{} remains", area(c.area)), clean(&c.name))?;
    }
    for i in r.left.iter().take(200) {
        let slash = if i.dir { "/" } else { "" };
        let tag =
            if i.group == Group::Background { st.dim("  probably unrelated") } else { "".into() };
        writeln!(o, "{:>10}  {}{slash}{tag}", bytes(i.bytes), clean(&i.path))?;
    }
    writeln!(o, "\n{}", st.dim("Nothing was deleted. Check each item before removing it."))?;
    Ok(())
}
