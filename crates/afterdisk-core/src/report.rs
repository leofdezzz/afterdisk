//! Shareable comparison reports: self-contained HTML, Markdown or JSON.

use crate::anonymize::Anonymizer;
use crate::diff::{Change, ChangeKind, Hotspot, Summary};
use crate::insights::Explained;
use crate::rules::Matcher;
use crate::store::{Location, Snapshot};
use crate::text::{bytes, count, duration, signed_bytes, utc};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

const MAX_ROWS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Html,
    Markdown,
    Json,
}

#[derive(Serialize)]
struct Report {
    generator: String,
    location: String,
    anonymized: bool,
    demo: bool,
    from: i64,
    to: i64,
    /// Items that could not be read in the later capture.
    unread: u64,
    summary: Summary,
    hotspots: Vec<Hotspot>,
    total_changes: usize,
    changes: Vec<Change>,
}

pub fn render(
    format: Format,
    location: &Location,
    a: &Snapshot,
    b: &Snapshot,
    e: Explained,
    anonymize: Option<&Matcher>,
) -> String {
    let mut r = Report {
        generator: format!("Afterdisk {}", env!("CARGO_PKG_VERSION")),
        location: location.path.clone(),
        anonymized: anonymize.is_some(),
        demo: location.demo,
        from: a.taken_at,
        to: b.taken_at,
        unread: b.issue_count,
        summary: e.diff.summary,
        hotspots: e.hotspots,
        total_changes: e.diff.changes.len(),
        changes: e.diff.changes.into_iter().take(MAX_ROWS).collect(),
    };
    if let Some(rules) = anonymize {
        let mut an = Anonymizer::new(rules);
        r.location = an.path(&r.location.replace('\\', "/"));
        r.hotspots.iter_mut().for_each(|h| h.path = an.path(&h.path));
        for c in &mut r.changes {
            c.path = an.path(&c.path);
            c.from = c.from.as_ref().map(|f| an.path(f));
        }
    }
    match format {
        Format::Json => serde_json::to_string_pretty(&r).expect("report serializes"),
        Format::Markdown => markdown(&r),
        Format::Html => html(&r),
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

fn tallies(s: &Summary) -> [(&'static str, crate::diff::Tally); 4] {
    [("created", s.created), ("removed", s.removed), ("modified", s.modified), ("moved", s.moved)]
}

fn net(s: &Summary) -> i64 {
    s.after as i64 - s.before as i64
}

fn footnotes(r: &Report) -> Vec<String> {
    let mut n = vec![
        "Sizes are space allocated on disk. Built from metadata only; this is not a backup.".into(),
    ];
    if r.unread > 0 {
        n.push(format!("{} item(s) could not be read; totals are lower bounds.", r.unread));
    }
    if r.anonymized {
        n.push("File and folder names have been replaced.".into());
    }
    if r.demo {
        n.push("Synthetic sample data, not a real computer.".into());
    }
    if r.total_changes > r.changes.len() {
        n.push(format!(
            "Showing {} of {} changes.",
            r.changes.len(),
            count(r.total_changes as u64)
        ));
    }
    n
}

fn markdown(r: &Report) -> String {
    let cell = |s: &str| s.replace('|', "\\|").replace(['\n', '\r'], " ").replace('`', "'");
    let mut o = String::new();
    let _ = writeln!(o, "# What changed in `{}`\n", cell(&r.location));
    let _ = writeln!(o, "{} → {} ({})\n", utc(r.from), utc(r.to), duration(r.to - r.from));
    let _ = writeln!(
        o,
        "**{}** ({} → {})\n",
        signed_bytes(net(&r.summary)),
        bytes(r.summary.before),
        bytes(r.summary.after)
    );
    if !r.hotspots.is_empty() {
        o.push_str("## Where\n\n| Folder | Change | Now |\n|---|---:|---:|\n");
        for h in &r.hotspots {
            let label = h.rule.as_ref().map(|n| format!(" ({n})")).unwrap_or_default();
            let _ = writeln!(
                o,
                "| `{}`{label} | {} | {} |",
                cell(&h.path),
                signed_bytes(h.delta()),
                bytes(h.after)
            );
        }
        o.push('\n');
    }
    o.push_str("## Changes\n\n| | Path | Change |\n|---|---|---:|\n");
    for c in &r.changes {
        let _ =
            writeln!(o, "| {} | `{}` | {} |", kind(c.kind), cell(&c.path), signed_bytes(c.delta()));
    }
    o.push('\n');
    for n in footnotes(r) {
        let _ = writeln!(o, "- {n}");
    }
    o
}

/// Escapes text for HTML.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Shared look of all reports.
pub const CSS: &str = "\
:root{color-scheme:light dark;--bg:#f4f5f3;--ink:#1b1f1d;--dim:#626a66;--line:#d5d9d6;--up:#c2410c;--down:#0e7490}\
@media(prefers-color-scheme:dark){:root{--bg:#141716;--ink:#e6e9e7;--dim:#97a09b;--line:#2c312f;--up:#f0834a;--down:#4cb3cc}}\
body{background:var(--bg);color:var(--ink);font:15px/1.5 system-ui,sans-serif;max-width:920px;margin:0 auto;padding:48px 24px}\
h1{font-size:20px;font-weight:600;margin:0;overflow-wrap:anywhere}h2{font-size:15px;margin:40px 0 8px}\
.dim{color:var(--dim)}.net{font-size:52px;font-weight:600;letter-spacing:-.02em;margin:28px 0 0;line-height:1.1}\
.up{color:var(--up)}.down{color:var(--down)}table{border-collapse:collapse;width:100%}\
td,th{padding:6px 12px 6px 0;border-bottom:1px solid var(--line);text-align:left;vertical-align:top;font-weight:400}\
th{color:var(--dim);font-size:13px}.n{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}\
.p{overflow-wrap:anywhere}.bar{height:6px;border-radius:0 3px 3px 0;background:currentColor;min-width:2px;margin-top:5px}\
footer{margin-top:40px;color:var(--dim);font-size:13px}";

fn html(r: &Report) -> String {
    let class = |d: i64| match d.signum() {
        1 => "up",
        -1 => "down",
        _ => "dim",
    };
    let mut o = String::new();
    let _ = write!(
        o,
        "<!doctype html><html lang=en><meta charset=utf-8>\
         <meta name=viewport content='width=device-width'>\
         <title>What changed in {loc}</title><style>{CSS}</style>\
         <h1>What changed in {loc}</h1><div class=dim>{} → {} · {}</div>\
         <div class='net {}'>{}</div><div class=dim>{} → {}</div>",
        utc(r.from),
        utc(r.to),
        duration(r.to - r.from),
        class(net(&r.summary)),
        signed_bytes(net(&r.summary)),
        bytes(r.summary.before),
        bytes(r.summary.after),
        loc = esc(&r.location),
    );
    if !r.hotspots.is_empty() {
        let max = r.hotspots.iter().map(|h| h.delta().unsigned_abs()).max().unwrap_or(1).max(1);
        o.push_str("<h2>Where</h2><table><tr><th>Folder<th class=n>Change<th class=n>Now</tr>");
        for h in &r.hotspots {
            let d = h.delta();
            let label = h.rule.as_ref().map(|n| format!(" <span class=dim>{}</span>", esc(n)));
            let _ = write!(
                o,
                "<tr><td class=p>{}{}<div class='bar {c}' style='width:{:.1}%'></div>\
                 <td class='n {c}'>{}<td class=n>{}</tr>",
                esc(&h.path),
                label.unwrap_or_default(),
                d.unsigned_abs() as f64 / max as f64 * 100.0,
                signed_bytes(d),
                bytes(h.after),
                c = class(d),
            );
        }
        o.push_str("</table>");
    }
    o.push_str("<h2>Totals</h2><table><tr><th>Kind<th class=n>Items<th class=n>Files<th class=n>Space</tr>");
    for (name, t) in tallies(&r.summary) {
        let _ = write!(
            o,
            "<tr><td>{name}<td class=n>{}<td class=n>{}<td class='n {}'>{}</tr>",
            count(t.items),
            count(t.files),
            class(t.bytes),
            signed_bytes(t.bytes)
        );
    }
    o.push_str(
        "</table><h2>Largest changes</h2><table><tr><th>Kind<th>Path<th class=n>Change</tr>",
    );
    for c in &r.changes {
        let from = c.from.as_ref().map(|f| format!("<div class=dim>from {}</div>", esc(f)));
        let _ = write!(
            o,
            "<tr><td class=dim>{}<td class=p>{}{}<td class='n {}'>{}</tr>",
            kind(c.kind),
            esc(&c.path),
            from.unwrap_or_default(),
            class(c.delta()),
            signed_bytes(c.delta())
        );
    }
    o.push_str("</table><footer>");
    for n in footnotes(r) {
        let _ = write!(o, "<div>{}</div>", esc(&n));
    }
    let _ = write!(o, "<div>{}</div></footer></html>", esc(&r.generator));
    o
}
