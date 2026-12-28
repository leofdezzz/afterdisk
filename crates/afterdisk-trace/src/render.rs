//! Shareable session reports.

use crate::analyse::{Group, Reason, Totals, TraceChange, TraceReport};
use afterdisk_core::anonymize::Anonymizer;
use afterdisk_core::diff::ChangeKind;
use afterdisk_core::report::{CSS, Format, esc};
use afterdisk_core::rules::Matcher;
use afterdisk_core::text::{count, duration, signed_bytes, utc};
use afterdisk_probe::{Area, Kind};
use std::fmt::Write;

const ROWS: usize = 300;

pub fn area(a: Area) -> &'static str {
    match a {
        Area::Service => "service",
        Area::EnabledService => "service enabled",
        Area::Startup => "starts at login",
        Area::Package => "package",
        Area::Application => "application entry",
        Area::ScheduledTask => "scheduled task",
        Area::Environment => "environment variable",
        Area::PathEntry => "PATH folder",
        Area::ShellStartup => "shell start-up file",
        Area::RegistryKey => "registry key",
    }
}

pub fn system_kind(k: Kind) -> &'static str {
    match k {
        Kind::Added => "added",
        Kind::Removed => "removed",
        Kind::Changed => "changed",
    }
}

fn kind(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Created => "created",
        ChangeKind::Removed => "removed",
        ChangeKind::Modified => "modified",
        ChangeKind::Moved => "moved",
        ChangeKind::Unknown => "unreadable",
    }
}

pub fn evidence(c: &TraceChange) -> String {
    let who = c.writer.as_ref().map_or(String::new(), |w| format!(" ({} {})", w.name, w.pid));
    match c.reason {
        Reason::WrittenByCommand => format!("open for writing by the command{who}"),
        Reason::WriterStartedDuring => format!("open for writing by a new process{who}"),
        Reason::WriterRunningBefore => format!("open for writing by a running process{who}"),
        Reason::ActiveBefore => "already changing before the session".into(),
        Reason::Observed => "changed during the session".into(),
    }
}

/// Replaces personal names everywhere they can appear.
fn anonymize(r: &mut TraceReport, rules: &Matcher) {
    let mut an = Anonymizer::new(rules);
    let mut hide = |s: &mut String| *s = an.path(s);
    // Session names and commands are free text.
    r.session.name = String::new();
    r.session.program = None;
    r.session.roots.iter_mut().for_each(&mut hide);
    r.unread_system.iter_mut().for_each(&mut hide);
    for c in &mut r.changes {
        hide(&mut c.path);
        c.from.iter_mut().for_each(&mut hide);
        c.writer.iter_mut().for_each(|w| hide(&mut w.name));
    }
    let events = r.timeline.iter_mut().map(|t| &mut t.event).chain(&mut r.transient);
    for e in events {
        hide(&mut e.path);
        e.from.iter_mut().for_each(&mut hide);
        e.writer.iter_mut().for_each(|w| hide(&mut w.name));
    }
    for s in &mut r.system {
        // Package and service names are the point of the report; paths and commands
        // may contain the user's name.
        for t in [&mut s.name, &mut s.before, &mut s.after] {
            if t.contains(['/', '\\']) {
                *t = t.replace('\\', "/");
                hide(t);
            }
        }
        if matches!(s.area, Area::Environment) {
            hide(&mut s.name);
        }
    }
}

fn title(r: &TraceReport) -> String {
    match (r.session.name.as_str(), r.session.program.as_ref()) {
        ("", Some(c)) => format!("What {c} changed"),
        ("", None) => "What changed during the session".into(),
        (n, _) => format!("What {n} changed"),
    }
}

fn notes(r: &TraceReport) -> Vec<String> {
    let mut n = vec![
        "Changes are the difference between two scans. They happened during the session; \
         that alone does not prove who made them."
            .to_owned(),
        "Sizes are space allocated on disk. The listed files were not opened.".into(),
    ];
    if !r.live {
        n.push("Not followed live: no chronology, short-lived files or processes.".into());
    }
    if r.recoveries > 0 {
        n.push("Some notifications were lost; the chronology is approximate in places.".into());
    }
    if r.unread > 0 {
        n.push(format!("{} item(s) could not be read.", count(r.unread)));
    }
    if r.total_changes > ROWS {
        n.push(format!("Lists are limited to {ROWS} rows; the JSON format has more."));
    }
    n
}

fn totals(t: &Totals) -> String {
    format!(
        "{} created, {} modified, {} removed, {} moved",
        count(t.created),
        count(t.modified),
        count(t.removed),
        count(t.moved)
    )
}

pub fn render(format: Format, mut r: TraceReport, hide: bool) -> String {
    if hide {
        anonymize(&mut r, &Matcher::builtin());
    }
    match format {
        Format::Json => serde_json::to_string_pretty(&r).expect("report serializes"),
        Format::Markdown => markdown(&r),
        Format::Html => html(&r),
    }
}

/// Rows of one group, and how many there are in total.
fn rows(r: &TraceReport, g: Group) -> (Vec<&TraceChange>, usize) {
    let all: Vec<_> = r.changes.iter().filter(|c| c.group == g).collect();
    let n = all.len();
    (all.into_iter().take(ROWS).collect(), n)
}

fn span(r: &TraceReport) -> String {
    let end = r.session.ended.unwrap_or(r.session.started);
    format!("{} · {}", utc(r.session.started), duration(end - r.session.started))
}

fn markdown(r: &TraceReport) -> String {
    let cell = |s: &str| s.replace('|', "\\|").replace(['\n', '\r'], " ").replace('`', "'");
    let mut o = String::new();
    let _ = writeln!(o, "# {}\n\n{}\n", cell(&title(r)), span(r));
    let _ = writeln!(o, "**{}** · {}\n", signed_bytes(r.totals.bytes), totals(&r.totals));
    if !r.system.is_empty() {
        o.push_str("## System\n\n| | What | Name | Detail |\n|---|---|---|---|\n");
        for s in r.system.iter().take(ROWS) {
            let detail = if s.after.is_empty() { &s.before } else { &s.after };
            let _ = writeln!(
                o,
                "| {} | {} | `{}` | {} |",
                system_kind(s.kind),
                area(s.area),
                cell(&s.name),
                cell(detail)
            );
        }
        o.push('\n');
    }
    for (g, head) in [(Group::Session, "Files"), (Group::Background, "Probably unrelated")] {
        let (list, n) = rows(r, g);
        if n == 0 {
            continue;
        }
        let _ =
            writeln!(o, "## {head} ({n})\n\n| | Path | Change | Evidence |\n|---|---|---:|---|");
        for c in list {
            let _ = writeln!(
                o,
                "| {} | `{}{}` | {} | {} |",
                kind(c.kind),
                cell(&c.path),
                if c.dir { "/" } else { "" },
                signed_bytes(c.delta()),
                cell(&evidence(c))
            );
        }
        o.push('\n');
    }
    if !r.transient.is_empty() {
        let _ = writeln!(o, "## Existed only during the session ({})\n", r.total_transient);
        for t in &r.transient {
            let _ = writeln!(o, "- `{}`", cell(&t.path));
        }
        o.push('\n');
    }
    for n in notes(r) {
        let _ = writeln!(o, "- {n}");
    }
    o
}

fn html(r: &TraceReport) -> String {
    let class = |d: i64| match d.signum() {
        1 => "up",
        -1 => "down",
        _ => "dim",
    };
    let mut o = String::new();
    let _ = write!(
        o,
        "<!doctype html><html lang=en><meta charset=utf-8>\
         <meta name=viewport content='width=device-width'><title>{t}</title><style>{CSS}</style>\
         <h1>{t}</h1><div class=dim>{}</div><div class='net {}'>{}</div><div class=dim>{}</div>",
        esc(&span(r)),
        class(r.totals.bytes),
        signed_bytes(r.totals.bytes),
        totals(&r.totals),
        t = esc(&title(r)),
    );
    if !r.system.is_empty() {
        o.push_str("<h2>System</h2><table><tr><th>What<th>Name<th>Detail</tr>");
        for s in r.system.iter().take(ROWS) {
            let detail = if s.after.is_empty() { &s.before } else { &s.after };
            let _ = write!(
                o,
                "<tr><td class=dim>{} {}<td class=p>{}<td class='p dim'>{}</tr>",
                area(s.area),
                system_kind(s.kind),
                esc(&s.name),
                esc(detail)
            );
        }
        o.push_str("</table>");
    }
    for (g, head) in [(Group::Session, "Files"), (Group::Background, "Probably unrelated")] {
        let (list, n) = rows(r, g);
        if n == 0 {
            continue;
        }
        let _ =
            write!(o, "<h2>{head} ({n})</h2><table><tr><th>Kind<th>Path<th class=n>Change</tr>");
        for c in list {
            let _ = write!(
                o,
                "<tr><td class=dim>{}<td class=p>{}{}<div class=dim>{}</div>\
                 <td class='n {}'>{}</tr>",
                kind(c.kind),
                esc(&c.path),
                if c.dir { "/" } else { "" },
                esc(&evidence(c)),
                class(c.delta()),
                signed_bytes(c.delta())
            );
        }
        o.push_str("</table>");
    }
    if !r.transient.is_empty() {
        let _ = write!(o, "<h2>Existed only during the session ({})</h2>", r.total_transient);
        for t in &r.transient {
            let _ = write!(o, "<div class=p>{}</div>", esc(&t.path));
        }
    }
    o.push_str("<footer>");
    for n in notes(r) {
        let _ = write!(o, "<div>{}</div>", esc(&n));
    }
    let _ = write!(o, "<div>Afterdisk {}</div></footer></html>", env!("CARGO_PKG_VERSION"));
    o
}
