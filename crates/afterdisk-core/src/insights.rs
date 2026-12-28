//! Observations derived from history.
//!
//! No model, no network: medians, robust slopes and thresholds. Every insight
//! carries the numbers it was derived from so a user interface can show its work.

use crate::diff::{Diff, Hotspot, hotspots};
use crate::film::Film;
use crate::rules::{Category, Matcher};
use crate::store::Snapshot;
use crate::text;
use afterdisk_scan::{NodeId, Tree};
use serde::Serialize;

const GIB: u64 = 1 << 30;
const DAY: f64 = 86_400.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub hint: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Insight {
    /// At the pace of recent captures the volume fills up in `days`.
    Forecast {
        days: f64,
        soonest: f64,
        latest: Option<f64>,
        per_day: f64,
        free: u64,
        captures: usize,
    },
    /// A recognised or dominant folder moved a lot between the compared captures.
    Growth { path: String, rule: Option<String>, delta: i64, after: u64, days: f64 },
    /// Growing much faster than its own past.
    Accelerating { path: String, per_day: f64, usual_per_day: f64, factor: f64, delta: i64 },
    /// Data its owner can recreate, by category.
    Reclaimable { category: Category, bytes: u64, items: Vec<Item> },
    /// Build output of projects nobody has touched for a while.
    Dormant { bytes: u64, idle_days: u32, items: Vec<Item> },
    /// Some folders could not be read, so totals are lower bounds.
    Unreadable { count: u64 },
}

pub struct Input<'a> {
    pub snaps: &'a [Snapshot],
    pub film: &'a Film,
    pub before: Option<(&'a Snapshot, &'a Tree)>,
    pub after: (&'a Snapshot, &'a Tree),
    pub rules: &'a Matcher,
}

pub fn derive(i: &Input) -> Vec<Insight> {
    let mut out = Vec::new();
    out.extend(forecast(i.snaps));
    let accelerating = accelerating(i.film);
    if let Some((snap, tree)) = i.before {
        let days = (i.after.0.taken_at - snap.taken_at) as f64 / DAY;
        let floor = (i.after.0.alloc / 200).clamp(256 << 20, 5 * GIB) as i64;
        out.extend(
            hotspots(tree, i.after.1, "", i.rules)
                .into_iter()
                .filter(|h| h.delta().abs() >= floor)
                .take(4)
                .map(|h: Hotspot| Insight::Growth {
                    delta: h.delta(),
                    after: h.after,
                    path: h.path,
                    rule: h.rule,
                    days,
                }),
        );
    }
    out.extend(accelerating);
    out.extend(dormant(i.after.1, i.rules, i.after.0.taken_at));
    out.extend(reclaimable(i.after.1, i.rules));
    if i.after.0.issue_count > 0 {
        out.push(Insight::Unreadable { count: i.after.0.issue_count });
    }
    out
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// Theil–Sen: the median of all pairwise slopes, so one odd capture (a
/// download, a clean-up) does not bend the line. The quartiles give the range.
fn slopes(points: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let mut s = Vec::new();
    for (i, a) in points.iter().enumerate() {
        for b in &points[i + 1..] {
            if b.0 - a.0 >= 0.5 {
                s.push((b.1 - a.1) / (b.0 - a.0));
            }
        }
    }
    if s.len() < 3 {
        return None;
    }
    let mid = median(&mut s);
    Some((s[s.len() / 4], mid, s[s.len() * 3 / 4]))
}

fn forecast(snaps: &[Snapshot]) -> Option<Insight> {
    let last = snaps.last()?;
    let free = last.volume_free?;
    let points: Vec<_> = snaps
        .iter()
        .filter(|s| last.taken_at - s.taken_at <= 45 * 86_400)
        .filter_map(|s| {
            let used = s.volume_total?.checked_sub(s.volume_free?)?;
            Some((s.taken_at as f64 / DAY, used as f64))
        })
        .collect();
    // Too little history says nothing about a trend.
    if points.len() < 4 || points.last()?.0 - points[0].0 < 3.0 {
        return None;
    }
    let (low, mid, high) = slopes(&points)?;
    let days = free as f64 / mid;
    (mid > 0.0 && days <= 365.0).then(|| Insight::Forecast {
        days,
        soonest: free as f64 / high,
        latest: (low > 0.0).then_some(free as f64 / low),
        per_day: mid,
        free,
        captures: points.len(),
    })
}

fn accelerating(film: &Film) -> Vec<Insight> {
    const FACTOR: f64 = 5.0;
    let n = film.times.len();
    if n < 6 {
        return Vec::new();
    }
    // "Recent" is the last capture that is at least a day newer than its reference.
    let Some(start) = (0..n - 1).rev().find(|&i| film.times[n - 1] - film.times[i] >= 86_400)
    else {
        return Vec::new();
    };
    if start < 4 {
        return Vec::new();
    }
    let mut hits: Vec<(u32, f64, f64, i64)> = Vec::new();
    for (k, node) in film.nodes.iter().enumerate().skip(1).filter(|(_, n)| n.dir) {
        let size = |i: usize| node.sizes[i].max(0) as f64;
        let span = |a: usize, b: usize| (film.times[b] - film.times[a]) as f64 / DAY;
        let delta = size(n - 1) - size(start);
        if delta < (512u64 << 20) as f64 || node.sizes[start] < 0 {
            continue;
        }
        let recent = delta / span(start, n - 1);
        let mut past: Vec<f64> = (0..start)
            .filter(|&i| node.sizes[i] >= 0 && span(i, i + 1) > 0.04)
            .map(|i| ((size(i + 1) - size(i)) / span(i, i + 1)).max(0.0))
            .collect();
        if past.len() < 4 {
            continue;
        }
        let usual = median(&mut past);
        if recent >= FACTOR * usual.max((8u64 << 20) as f64) {
            hits.push((k as u32, recent, usual, delta as i64));
        }
    }
    // Report the deepest folder that carries the growth, not all its ancestors.
    let is_ancestor = |a: u32, mut b: u32| {
        while b != 0 {
            b = film.nodes[b as usize].parent;
            if a == b {
                return true;
            }
        }
        false
    };
    let keep: Vec<_> = hits
        .iter()
        .filter(|h| !hits.iter().any(|d| is_ancestor(h.0, d.0) && d.3 * 10 >= h.3 * 6))
        .collect();
    let mut out: Vec<_> = keep
        .into_iter()
        .map(|&(k, per_day, usual_per_day, delta)| Insight::Accelerating {
            path: film.path_of(k),
            per_day,
            usual_per_day,
            factor: per_day / usual_per_day.max(1.0),
            delta,
        })
        .collect();
    out.sort_by_key(|i| match i {
        Insight::Accelerating { delta, .. } => std::cmp::Reverse(*delta),
        _ => unreachable!(),
    });
    out.truncate(3);
    out
}

/// Newest modification inside a project, ignoring its generated folders.
fn last_touched(tree: &Tree, project: NodeId, rules: &Matcher) -> i64 {
    let mut newest = 0;
    let mut stack = vec![project];
    while let Some(id) = stack.pop() {
        for c in tree.children(id) {
            let n = tree.node(c);
            if !n.is_dir() {
                newest = newest.max(n.mtime);
            } else if rules.identify(tree, c).is_none() {
                stack.push(c);
            }
        }
    }
    newest
}

fn dormant(tree: &Tree, rules: &Matcher, now: i64) -> Option<Insight> {
    const IDLE_DAYS: u32 = 90;
    let mut projects: std::collections::BTreeMap<NodeId, u64> = Default::default();
    for (id, rule) in rules.find_all(tree) {
        let generated = matches!(rule.category, Category::Build | Category::Dependencies);
        let parent = tree.node(id).parent;
        if generated && rule.regenerable && parent != Tree::ROOT {
            *projects.entry(parent).or_default() += tree.node(id).alloc;
        }
    }
    let mut items: Vec<Item> = projects
        .into_iter()
        .filter(|&(p, bytes)| {
            let touched = last_touched(tree, p, rules);
            bytes >= 50 << 20 && touched > 0 && now - touched >= IDLE_DAYS as i64 * 86_400
        })
        .map(|(p, bytes)| Item {
            path: tree.rel_path(p),
            name: tree.name(p).into_owned(),
            bytes,
            hint: String::new(),
        })
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    let bytes = items.iter().map(|i| i.bytes).sum();
    (bytes >= GIB / 2).then_some(Insight::Dormant { bytes, idle_days: IDLE_DAYS, items })
}

fn reclaimable(tree: &Tree, rules: &Matcher) -> Vec<Insight> {
    let mut by: std::collections::BTreeMap<Category, Vec<Item>> = Default::default();
    for (id, rule) in rules.find_all(tree) {
        if (rule.regenerable || rule.category == Category::Trash) && tree.node(id).alloc > 0 {
            by.entry(rule.category).or_default().push(Item {
                path: tree.rel_path(id),
                name: rule.name.clone(),
                bytes: tree.node(id).alloc,
                hint: rule.hint.clone(),
            });
        }
    }
    let mut out: Vec<(u64, Insight)> = by
        .into_iter()
        .filter_map(|(category, mut items)| {
            items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
            let bytes: u64 = items.iter().map(|i| i.bytes).sum();
            (bytes >= GIB / 2).then_some((bytes, Insight::Reclaimable { category, bytes, items }))
        })
        .collect();
    out.sort_by_key(|o| std::cmp::Reverse(o.0));
    out.into_iter().map(|o| o.1).collect()
}

/// One-line English rendering for the CLI and reports.
impl std::fmt::Display for Insight {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let b = |n: f64| text::bytes(n.max(0.0) as u64);
        match self {
            Self::Forecast { days, per_day, free, captures, .. } => write!(
                f,
                "Storage could run out in about {days:.0} days ({} free, growing {} per day, from {captures} captures)",
                text::bytes(*free),
                b(*per_day)
            ),
            Self::Growth { path, rule, delta, days, .. } => {
                let who = rule.as_deref().unwrap_or(path);
                let verb = if *delta > 0 { "grew by" } else { "shrank by" };
                write!(f, "{who} {verb} {}", text::bytes(delta.unsigned_abs()))?;
                write!(f, " in {}", text::duration((days * DAY) as i64))?;
                if rule.is_some() { write!(f, " ({path})") } else { Ok(()) }
            }
            Self::Accelerating { path, per_day, usual_per_day, .. } => write!(
                f,
                "{path} is growing {} per day; its usual pace is {} per day",
                b(*per_day),
                b(*usual_per_day)
            ),
            Self::Reclaimable { category, bytes, items } => {
                let label = serde_json::to_value(category).unwrap();
                let names: Vec<_> = items.iter().take(3).map(|i| i.name.as_str()).collect();
                write!(
                    f,
                    "{} of {} data can be recreated by its owner ({})",
                    text::bytes(*bytes),
                    label.as_str().unwrap_or_default(),
                    names.join(", ")
                )
            }
            Self::Dormant { bytes, idle_days, items } => write!(
                f,
                "{} project(s) untouched for {idle_days}+ days hold {} of build output",
                items.len(),
                text::bytes(*bytes)
            ),
            Self::Unreadable { count } => {
                write!(f, "{count} item(s) could not be read, so totals are lower bounds")
            }
        }
    }
}

/// Convenience for reports: the comparison and its explanation together.
pub struct Explained {
    pub diff: Diff,
    pub hotspots: Vec<Hotspot>,
}

pub fn explain(a: &Tree, b: &Tree, rel: &str, rules: &Matcher) -> Explained {
    Explained { diff: crate::diff::diff(a, b, rel), hotspots: hotspots(a, b, rel, rules) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::film::FilmNode;

    fn snap(day: i64, used: u64) -> Snapshot {
        Snapshot {
            id: day,
            location_id: 1,
            taken_at: day * 86_400,
            automatic: true,
            pinned: false,
            note: String::new(),
            size: used,
            alloc: used,
            files: 1,
            entries: 1,
            issue_count: 0,
            duration_ms: 1,
            volume_total: Some(1000 * GIB),
            volume_free: Some(1000 * GIB - used),
            stored: 1,
        }
    }

    #[test]
    fn forecast_ignores_a_single_spike() {
        let mut s: Vec<_> = (0..20).map(|d| snap(d, (800 + 5 * d as u64) * GIB)).collect();
        s[10] = snap(10, 990 * GIB);
        let Some(Insight::Forecast { days, .. }) = forecast(&s) else { panic!() };
        assert!((days - 21.0).abs() < 1.5, "{days}");
        assert_eq!(forecast(&s[..3]), None);
        let shrinking: Vec<_> = (0..20).map(|d| snap(d, (800 - 5 * d as u64) * GIB)).collect();
        assert_eq!(forecast(&shrinking), None);
    }

    #[test]
    fn acceleration_names_the_deepest_folder() {
        let n = 10;
        let sizes = |last: i64| -> Vec<i64> {
            (0..n)
                .map(|i| (10i64 << 30) + i * (20 << 20) + if i == n - 1 { last } else { 0 })
                .collect()
        };
        let node = |name: &str, parent, last| FilmNode {
            name: name.into(),
            parent,
            dir: true,
            sizes: sizes(last),
            mtime: 0,
        };
        let film = Film {
            path: String::new(),
            times: (0..n).map(|d| d * 86_400).collect(),
            ids: (0..n).collect(),
            threshold: 1,
            nodes: vec![
                node("", 0, 4 << 30),
                node("var", 0, 4 << 30),
                node("db", 1, 4 << 30),
                node("calm", 0, 0),
            ],
        };
        let found = accelerating(&film);
        assert_eq!(found.len(), 1);
        assert!(matches!(&found[0], Insight::Accelerating { path, .. } if path == "var/db"));
    }
}
