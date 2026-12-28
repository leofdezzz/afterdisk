//! A *film* is one folder seen through many captures: the union of everything
//! that was ever large enough to draw, with one size per capture. It feeds the
//! time-travelling treemap, folder history and the anomaly detector.

use crate::store::{Snapshot, Store};
use crate::{Error, Result};
use afterdisk_scan::{NodeId, Tree, flags};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize)]
pub struct FilmNode {
    pub name: String,
    /// Index of the parent; the root points to itself.
    pub parent: u32,
    pub dir: bool,
    /// Allocated bytes per capture; -1 where it did not exist.
    pub sizes: Vec<i64>,
    /// Latest modification time seen.
    pub mtime: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Film {
    pub path: String,
    pub times: Vec<i64>,
    pub ids: Vec<i64>,
    /// Entries below this size are folded into their parent.
    pub threshold: u64,
    /// Parents come before children.
    pub nodes: Vec<FilmNode>,
}

#[derive(Default)]
struct Union {
    children: BTreeMap<Vec<u8>, Union>,
    dir: bool,
    mtime: i64,
    sizes: Vec<i64>,
}

/// First pass: which entries were ever large enough?
fn select(tree: &Tree, id: NodeId, keep: u64, into: &mut Union) {
    for c in tree.children(id) {
        let child = tree.node(c);
        if child.alloc >= keep && !child.has(flags::HARDLINK_DUP) {
            let u = into.children.entry(tree.name_bytes(c).to_vec()).or_default();
            select(tree, c, keep, u);
        }
    }
}

/// Second pass: their exact size in one capture, however small.
fn measure(tree: &Tree, id: Option<NodeId>, into: &mut Union) {
    let node = id.map(|i| tree.node(i));
    into.sizes
        .push(node.map_or(-1, |n| if n.has(flags::HARDLINK_DUP) { 0 } else { n.alloc as i64 }));
    if let Some(n) = node {
        into.dir |= n.is_dir();
        into.mtime = into.mtime.max(n.mtime);
    }
    for (name, u) in &mut into.children {
        measure(tree, id.and_then(|i| tree.child(i, name)), u);
    }
}

/// Entries decoded in memory at once; larger histories are read in batches.
const BATCH_ENTRIES: u64 = 4_000_000;

/// Decodes captures in parallel batches and hands them over in order.
struct Reel<'a> {
    store: &'a Store,
    batches: Vec<&'a [Snapshot]>,
    /// Kept when everything fits, so a second pass is free.
    kept: Option<Vec<Arc<Tree>>>,
}

impl<'a> Reel<'a> {
    fn new(store: &'a Store, snaps: &'a [Snapshot]) -> Self {
        let largest = snaps.iter().map(|s| s.entries).max().unwrap_or(1).max(1);
        let per_batch = (BATCH_ENTRIES / largest).clamp(1, 64) as usize;
        Self { store, batches: snaps.chunks(per_batch).collect(), kept: None }
    }

    fn each(&mut self, mut f: impl FnMut(&Tree)) -> Result<()> {
        if let Some(trees) = &self.kept {
            trees.iter().for_each(|t| f(t));
            return Ok(());
        }
        for batch in &self.batches {
            let trees: Vec<_> =
                batch.par_iter().map(|s| self.store.tree(s.id)).collect::<Result<_>>()?;
            trees.iter().for_each(|t| f(t));
            if self.batches.len() == 1 {
                self.kept = Some(trees);
                break;
            }
        }
        Ok(())
    }
}

fn prune(u: &mut Union, threshold: i64) {
    u.children.retain(|_, c| c.sizes.iter().any(|&s| s >= threshold));
    u.children.values_mut().for_each(|c| prune(c, threshold));
}

/// Builds a film of `rel` over the given captures (oldest first), keeping
/// whatever reached `1/detail` of the folder's largest size.
pub fn film(store: &Store, snaps: &[Snapshot], rel: &str, detail: u64) -> Result<Film> {
    let detail = detail.max(1);
    let mut reel = Reel::new(store, snaps);
    let mut root = Union::default();
    let mut peak = None;
    // The overall peak is unknown until the end, so select against the running
    // one (a superset) and prune afterwards.
    reel.each(|t| {
        if let Some(id) = t.find(rel) {
            peak = peak.max(Some(t.node(id).alloc));
            select(t, id, (peak.unwrap_or(0) / detail).max(1), &mut root);
        }
    })?;
    let Some(peak) = peak else {
        return Err(Error::NotFound(format!("{rel} is not in any capture")));
    };
    let threshold = (peak / detail).max(1);
    reel.each(|t| measure(t, t.find(rel), &mut root))?;
    prune(&mut root, threshold as i64);

    let mut out = Film {
        path: rel.trim_matches('/').to_owned(),
        times: snaps.iter().map(|s| s.taken_at).collect(),
        ids: snaps.iter().map(|s| s.id).collect(),
        threshold,
        nodes: Vec::new(),
    };
    flatten(root, String::new(), 0, &mut out.nodes);
    Ok(out)
}

fn flatten(u: Union, name: String, parent: u32, out: &mut Vec<FilmNode>) {
    let me = out.len() as u32;
    out.push(FilmNode { name, parent, dir: u.dir, sizes: u.sizes, mtime: u.mtime });
    for (name, c) in u.children {
        flatten(c, String::from_utf8_lossy(&name).into_owned(), me, out);
    }
}

impl Film {
    pub fn path_of(&self, mut i: u32) -> String {
        let mut parts = vec![];
        while i != 0 {
            parts.push(self.nodes[i as usize].name.as_str());
            i = self.nodes[i as usize].parent;
        }
        if !self.path.is_empty() {
            parts.push(&self.path);
        }
        parts.reverse();
        parts.join("/")
    }
}

/// Exact size of one folder in every capture; `None` where it did not exist.
pub fn history(store: &Store, snaps: &[Snapshot], rel: &str) -> Result<Vec<Option<u64>>> {
    snaps
        .iter()
        .map(|s| {
            let t = store.tree(s.id)?;
            Ok(t.find(rel).map(|id| t.node(id).alloc))
        })
        .collect()
}
