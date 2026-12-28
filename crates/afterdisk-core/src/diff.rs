//! Comparing two trees.

use crate::rules::Matcher;
use afterdisk_scan::{Node, NodeId, Tree, flags};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Created,
    Removed,
    Modified,
    /// Same file id, size and modification time under another path.
    Moved,
    /// Readable in only one of the captures, so nothing can be concluded.
    Unknown,
}

/// A created or removed directory is one change; its contents are not listed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
    /// Previous path, for moves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub dir: bool,
    pub before: u64,
    pub after: u64,
    /// Files involved (more than one for directories).
    pub files: u32,
    pub mtime: i64,
}

impl Change {
    pub fn delta(&self) -> i64 {
        match self.kind {
            ChangeKind::Unknown => 0,
            _ => self.after as i64 - self.before as i64,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Tally {
    pub items: u64,
    pub files: u64,
    pub bytes: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub before: u64,
    pub after: u64,
    pub created: Tally,
    pub removed: Tally,
    pub modified: Tally,
    pub moved: Tally,
    pub unknown: Tally,
}

/// A folder that explains a meaningful share of the difference.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hotspot {
    pub path: String,
    pub dir: bool,
    pub before: u64,
    pub after: u64,
    /// Name of the rule that recognised it.
    pub rule: Option<String>,
}

impl Hotspot {
    pub fn delta(&self) -> i64 {
        self.after as i64 - self.before as i64
    }
}

pub struct Diff {
    pub summary: Summary,
    /// Largest effect first.
    pub changes: Vec<Change>,
}

fn alloc(t: &Tree, id: Option<NodeId>) -> u64 {
    id.map_or(0, |i| {
        let n = t.node(i);
        if n.has(flags::HARDLINK_DUP) { 0 } else { n.alloc }
    })
}

/// Walks the children of two directories in name order, pairing equal names.
fn pairs(
    a: &Tree,
    ia: Option<NodeId>,
    b: &Tree,
    ib: Option<NodeId>,
    mut f: impl FnMut(Option<NodeId>, Option<NodeId>),
) {
    let range = |t: &Tree, i: Option<NodeId>| i.map_or(0..0, |i| t.children(i));
    let (mut ra, mut rb) = (range(a, ia).peekable(), range(b, ib).peekable());
    loop {
        let ord = match (ra.peek(), rb.peek()) {
            (None, None) => return,
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(&x), Some(&y)) => a.name_bytes(x).cmp(b.name_bytes(y)),
        };
        match ord {
            std::cmp::Ordering::Less => f(ra.next(), None),
            std::cmp::Ordering::Greater => f(None, rb.next()),
            std::cmp::Ordering::Equal => f(ra.next(), rb.next()),
        }
    }
}

/// Compares the folder `rel` (`""` for everything) in two captures.
pub fn diff(a: &Tree, b: &Tree, rel: &str) -> Diff {
    let (ra, rb) = (a.find(rel), b.find(rel));
    let mut raw: Vec<(ChangeKind, Option<NodeId>, Option<NodeId>)> = Vec::new();
    let mut stack = vec![(ra, rb)];
    while let Some((ia, ib)) = stack.pop() {
        pairs(a, ia, b, ib, |x, y| match (x, y) {
            (Some(x), Some(y)) => {
                let (nx, ny) = (a.node(x), b.node(y));
                match (nx.is_dir(), ny.is_dir()) {
                    (true, true) if nx.is_opaque() != ny.is_opaque() => {
                        raw.push((ChangeKind::Unknown, Some(x), Some(y)));
                    }
                    (true, true) => stack.push((Some(x), Some(y))),
                    (false, false) => {
                        if nx.has(flags::SKIPPED) != ny.has(flags::SKIPPED) {
                            raw.push((ChangeKind::Unknown, Some(x), Some(y)));
                        } else if nx.size != ny.size || nx.mtime != ny.mtime {
                            raw.push((ChangeKind::Modified, Some(x), Some(y)));
                        }
                    }
                    // A file replaced by a directory of the same name, or vice versa.
                    _ => {
                        raw.push((ChangeKind::Removed, Some(x), None));
                        raw.push((ChangeKind::Created, None, Some(y)));
                    }
                }
            }
            (Some(x), None) => raw.push((ChangeKind::Removed, Some(x), None)),
            (None, Some(y)) => raw.push((ChangeKind::Created, None, Some(y))),
            (None, None) => {}
        });
    }
    pair_moves(a, b, &mut raw);

    let mut summary = Summary { before: alloc(a, ra), after: alloc(b, rb), ..Default::default() };
    let mut changes: Vec<Change> = raw
        .into_iter()
        .map(|(kind, x, y)| {
            let node: &Node = y.map_or_else(|| a.node(x.unwrap()), |y| b.node(y));
            let c = Change {
                kind,
                path: y.map_or_else(|| a.rel_path(x.unwrap()), |y| b.rel_path(y)),
                from: (kind == ChangeKind::Moved).then(|| a.rel_path(x.unwrap())),
                dir: node.is_dir(),
                before: alloc(a, x),
                after: alloc(b, y),
                files: node.files,
                mtime: node.mtime,
            };
            let t = match kind {
                ChangeKind::Created => &mut summary.created,
                ChangeKind::Removed => &mut summary.removed,
                ChangeKind::Modified => &mut summary.modified,
                ChangeKind::Moved => &mut summary.moved,
                ChangeKind::Unknown => &mut summary.unknown,
            };
            t.items += 1;
            t.files += c.files as u64;
            t.bytes += c.delta();
            c
        })
        .collect();
    changes.sort_by(|x, y| {
        let weight = |c: &Change| c.delta().unsigned_abs();
        weight(y).cmp(&weight(x)).then_with(|| x.path.cmp(&y.path))
    });
    Diff { summary, changes }
}

fn pair_moves(a: &Tree, b: &Tree, raw: &mut Vec<(ChangeKind, Option<NodeId>, Option<NodeId>)>) {
    let mut gone: HashMap<(u64, bool), Vec<usize>> = HashMap::new();
    for (i, (kind, x, _)) in raw.iter().enumerate() {
        if let (ChangeKind::Removed, Some(x)) = (kind, x) {
            let n = a.node(*x);
            if n.ino != 0 {
                gone.entry((n.ino, n.is_dir())).or_default().push(i);
            }
        }
    }
    let mut used = Vec::new();
    for i in 0..raw.len() {
        let (ChangeKind::Created, None, Some(y)) = raw[i] else { continue };
        let ny = b.node(y);
        let Some(list) = gone.get_mut(&(ny.ino, ny.is_dir())) else { continue };
        let hit = list.iter().position(|&k| {
            let x = raw[k].1.unwrap();
            let nx = a.node(x);
            if ny.is_dir() {
                same_directory(a, x, b, y)
            } else {
                nx.size == ny.size && nx.mtime == ny.mtime
            }
        });
        if let Some(p) = hit {
            let k = list.swap_remove(p);
            raw[i] = (ChangeKind::Moved, raw[k].1, Some(y));
            used.push(k);
        }
    }
    used.sort_unstable();
    for k in used.into_iter().rev() {
        raw.swap_remove(k);
    }
}

/// Some filesystems recycle inode numbers, so a directory match also needs at
/// least half of its entries to agree.
fn same_directory(a: &Tree, x: NodeId, b: &Tree, y: NodeId) -> bool {
    let (mut common, mut all) = (0, 0);
    pairs(a, Some(x), b, Some(y), |p, q| {
        all += 1;
        common += u32::from(p.is_some() && q.is_some());
    });
    if all == 0 { a.node(x).mtime == b.node(y).mtime } else { common * 2 >= all }
}

/// Answers "where did the space go?" with a handful of folders.
///
/// Starting at the top, it keeps descending while a few children account for most
/// of the movement, and stops where the change spreads out or where a rule
/// recognises the folder.
pub fn hotspots(a: &Tree, b: &Tree, rel: &str, rules: &Matcher) -> Vec<Hotspot> {
    const FOCUS: f64 = 0.7;
    const MAX_BRANCHES: usize = 12;

    let (ra, rb) = (a.find(rel), b.find(rel));
    let mut total = 0u64;
    pairs(a, ra, b, rb, |x, y| total += alloc(a, x).abs_diff(alloc(b, y)));
    let floor = (total / 100).max(1 << 20);

    let mut out = Vec::new();
    let mut stack = vec![(ra, rb)];
    while let Some((ia, ib)) = stack.pop() {
        let top = (ia, ib) == (ra, rb);
        let mut significant = Vec::new();
        let (mut covered, mut moved) = (0u64, 0u64);
        pairs(a, ia, b, ib, |x, y| {
            let opaque = |t: &Tree, i: Option<NodeId>| i.is_some_and(|i| t.node(i).is_opaque());
            if opaque(a, x) != opaque(b, y) {
                return;
            }
            let d = alloc(a, x).abs_diff(alloc(b, y));
            moved += d;
            if d >= floor {
                covered += d;
                significant.push((d, x, y));
            }
        });
        let path = || ib.map_or_else(|| a.rel_path(ia.unwrap()), |i| b.rel_path(i));
        let is_dir = |t: &Tree, i: Option<NodeId>| i.is_some_and(|i| t.node(i).is_dir());
        let rule = if top {
            None
        } else if is_dir(b, ib) {
            rules.identify(b, ib.unwrap())
        } else if is_dir(a, ia) {
            rules.identify(a, ia.unwrap())
        } else {
            None
        };
        let focused = !significant.is_empty()
            && significant.len() <= MAX_BRANCHES
            && covered as f64 >= FOCUS * moved as f64;
        if (focused || top) && rule.is_none() {
            stack.extend(significant.into_iter().map(|(_, x, y)| (x, y)));
        } else {
            out.push(Hotspot {
                path: path(),
                dir: is_dir(b, ib) || is_dir(a, ia),
                before: alloc(a, ia),
                after: alloc(b, ib),
                rule: rule.map(|r| r.name.clone()),
            });
        }
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.delta().unsigned_abs()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterdisk_scan::TreeBuilder;

    const MB: u64 = 1 << 20;

    #[test]
    fn classifies_changes() {
        let mut a = TreeBuilder::new();
        a.file_ino("keep", 10, 1, 1)
            .file_ino("edit", 4096, 1, 2)
            .file_ino("gone", 4096, 1, 3)
            .file_ino("old/name.bin", 9 * MB, 5, 4)
            .file_ino("proj/a", 1, 1, 6)
            .file_ino("proj/b", 1, 1, 7)
            .dir("proj", 1, 5, 0);
        let mut b = TreeBuilder::new();
        b.file_ino("keep", 10, 1, 1)
            .file_ino("edit", 8192, 2, 2)
            .file_ino("old/renamed.bin", 9 * MB, 5, 4)
            .file_ino("fresh/x", 4096, 1, 9)
            .file_ino("fresh/y", 4096, 1, 10)
            .file_ino("renamed-proj/a", 1, 1, 6)
            .file_ino("renamed-proj/b", 1, 1, 7)
            .dir("renamed-proj", 1, 5, 0);
        let d = diff(&a.build(), &b.build(), "");
        let get = |p: &str| d.changes.iter().find(|c| c.path == p).unwrap();
        assert_eq!(d.changes.len(), 5);
        assert_eq!(get("edit").kind, ChangeKind::Modified);
        assert_eq!(get("gone").kind, ChangeKind::Removed);
        assert_eq!((get("fresh").kind, get("fresh").files), (ChangeKind::Created, 2));
        assert_eq!(get("old/renamed.bin").from.as_deref(), Some("old/name.bin"));
        assert_eq!(get("renamed-proj").kind, ChangeKind::Moved);
        let net = d.summary.after as i64 - d.summary.before as i64;
        assert_eq!(net, d.changes.iter().map(Change::delta).sum::<i64>());
    }

    #[test]
    fn a_reused_inode_is_not_a_move() {
        let mut a = TreeBuilder::new();
        a.file_ino("a", 100, 1, 42);
        let mut b = TreeBuilder::new();
        b.file_ino("b", 100, 2, 42);
        let d = diff(&a.build(), &b.build(), "");
        assert_eq!(d.summary.moved.items, 0);
        assert_eq!(d.changes.len(), 2);
    }

    #[test]
    fn losing_permission_is_not_a_deletion() {
        let mut a = TreeBuilder::new();
        a.file("secret/x", 500 * MB, 1);
        let mut b = TreeBuilder::new();
        b.dir("secret", 1, 0, flags::UNREADABLE);
        let (a, b) = (a.build(), b.build());
        let d = diff(&a, &b, "");
        assert_eq!(d.changes[0].kind, ChangeKind::Unknown);
        assert_eq!(d.changes[0].delta(), 0);
        assert!(hotspots(&a, &b, "", &Matcher::builtin()).is_empty());
    }

    #[test]
    fn hotspots_descend_to_the_cause() {
        let mut a = TreeBuilder::new();
        let mut b = TreeBuilder::new();
        for i in 0..40 {
            a.file(&format!("home/pics/{i}"), 10 * MB, 1);
            b.file(&format!("home/pics/{i}"), 12 * MB, 1);
        }
        a.file("home/vm/disk.img", 100 * MB, 1);
        b.file("home/vm/disk.img", 900 * MB, 1);
        b.file("home/web/package.json", 1, 1);
        b.file("home/web/node_modules/x/big", 300 * MB, 1);
        let h = hotspots(&a.build(), &b.build(), "", &Matcher::builtin());
        let paths: Vec<_> = h.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, ["home/vm/disk.img", "home/web/node_modules", "home/pics"]);
        assert!(h[1].rule.is_some());
    }
}
