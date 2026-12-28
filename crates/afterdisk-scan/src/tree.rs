//! The in-memory tree.
//!
//! Nodes live in one flat vector. The children of a directory are contiguous
//! and sorted by name (byte order), and a child always has a larger id than its
//! parent. Two consequences the rest of Afterdisk relies on:
//!
//! * directory totals are computed with a single reverse pass, and
//! * two trees can be compared with a linear merge, without hash maps.

use std::borrow::Cow;

pub type NodeId = u32;

pub mod flags {
    pub const DIR: u8 = 1;
    pub const SYMLINK: u8 = 1 << 1;
    /// Another path to an inode that was already counted.
    pub const HARDLINK_DUP: u8 = 1 << 2;
    /// The directory could not be (fully) read, so its contents are unknown.
    pub const UNREADABLE: u8 = 1 << 3;
    /// Skipped on purpose: excluded by the user, or a different filesystem.
    pub const SKIPPED: u8 = 1 << 4;
    /// Sockets, devices, pipes.
    pub const SPECIAL: u8 = 1 << 5;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// Logical size. For directories: the sum of everything below.
    pub size: u64,
    /// Bytes allocated on disk. For directories: the sum of everything below.
    pub alloc: u64,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
    /// Inode or file id; 0 when unknown.
    pub ino: u64,
    pub name_start: u32,
    pub parent: NodeId,
    pub first_child: NodeId,
    pub child_count: u32,
    /// Files below (1 for a file).
    pub files: u32,
    pub name_len: u16,
    pub flags: u8,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.flags & flags::DIR != 0
    }
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
    /// True if we cannot claim to know what is inside this directory.
    pub fn is_opaque(&self) -> bool {
        self.flags & (flags::UNREADABLE | flags::SKIPPED) != 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub names: Vec<u8>,
}

impl Tree {
    pub const ROOT: NodeId = 0;

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }
    pub fn root(&self) -> &Node {
        &self.nodes[0]
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn name_bytes(&self, id: NodeId) -> &[u8] {
        let n = self.node(id);
        &self.names[n.name_start as usize..n.name_start as usize + n.name_len as usize]
    }
    pub fn name(&self, id: NodeId) -> Cow<'_, str> {
        String::from_utf8_lossy(self.name_bytes(id))
    }
    pub fn children(&self, id: NodeId) -> std::ops::Range<NodeId> {
        let n = self.node(id);
        n.first_child..n.first_child + n.child_count
    }

    pub fn child(&self, id: NodeId, name: &[u8]) -> Option<NodeId> {
        let r = self.children(id);
        let (mut lo, mut hi) = (r.start, r.end);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.name_bytes(mid).cmp(name) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    /// Resolves a `/`-separated path relative to the root. `""` is the root.
    pub fn find(&self, rel: &str) -> Option<NodeId> {
        rel.split('/')
            .filter(|c| !c.is_empty())
            .try_fold(Self::ROOT, |id, c| self.child(id, c.as_bytes()))
    }

    /// `/`-separated path relative to the root (empty for the root itself).
    pub fn rel_path(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != Self::ROOT {
            parts.push(self.name(cur));
            cur = self.node(cur).parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// Normalizes empty directories and recomputes totals from the leaves.
    pub fn finish(&mut self) {
        let end = self.nodes.len() as u32;
        for n in &mut self.nodes {
            if n.child_count == 0 {
                n.first_child = end;
            }
        }
        for n in &mut self.nodes {
            if n.is_dir() {
                (n.size, n.alloc, n.files) = (0, 0, 0);
            } else {
                n.files = 1;
            }
        }
        for i in (1..self.nodes.len()).rev() {
            let n = self.nodes[i];
            let p = &mut self.nodes[n.parent as usize];
            p.files += n.files;
            if !n.has(flags::HARDLINK_DUP) {
                p.size += n.size;
                p.alloc += n.alloc;
            }
        }
    }
}

/// Builds a canonical [`Tree`] from entries in any order. The scanner has its own
/// faster path; this is for tests, demo data and decoded formats.
#[derive(Default)]
pub struct TreeBuilder {
    root: Entry,
}

#[derive(Default)]
struct Entry {
    children: std::collections::BTreeMap<Vec<u8>, Entry>,
    node: Node,
}

impl TreeBuilder {
    pub fn new() -> Self {
        let mut b = Self::default();
        b.root.node.flags = flags::DIR;
        b
    }

    fn entry(&mut self, path: &str) -> &mut Entry {
        let mut cur = &mut self.root;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            cur.node.flags |= flags::DIR;
            cur = cur.children.entry(part.as_bytes().to_vec()).or_default();
        }
        cur
    }

    pub fn file(&mut self, path: &str, size: u64, mtime: i64) -> &mut Self {
        self.file_ino(path, size, mtime, 0)
    }

    pub fn file_ino(&mut self, path: &str, size: u64, mtime: i64, ino: u64) -> &mut Self {
        let alloc = size.div_ceil(4096) * 4096;
        self.entry(path).node = Node { size, alloc, mtime, ino, ..Default::default() };
        self
    }

    pub fn dir(&mut self, path: &str, mtime: i64, ino: u64, extra_flags: u8) -> &mut Self {
        let e = self.entry(path);
        e.node.flags |= flags::DIR | extra_flags;
        e.node.mtime = mtime;
        e.node.ino = ino;
        self
    }

    pub fn build(self) -> Tree {
        let mut tree = Tree::default();
        tree.nodes.push(self.root.node);
        fn place(tree: &mut Tree, id: NodeId, e: Entry) {
            let first = tree.nodes.len() as u32;
            tree.nodes[id as usize].first_child = first;
            tree.nodes[id as usize].child_count = e.children.len() as u32;
            let mut rest = Vec::with_capacity(e.children.len());
            for (name, child) in e.children {
                let mut n = child.node;
                n.parent = id;
                n.name_start = tree.names.len() as u32;
                n.name_len = name.len() as u16;
                tree.names.extend_from_slice(&name);
                tree.nodes.push(n);
                rest.push(child);
            }
            for (i, child) in rest.into_iter().enumerate() {
                if child.node.flags & flags::DIR != 0 {
                    place(tree, first + i as u32, child);
                }
            }
        }
        place(&mut tree, 0, Entry { children: self.root.children, node: self.root.node });
        tree.finish();
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_is_canonical_and_aggregates() {
        let mut b = TreeBuilder::new();
        b.file("b/z", 10, 1).file("a", 5000, 1).file("b/c/x", 1, 1);
        let t = b.build();
        assert_eq!(t.root().size, 5011);
        assert_eq!(t.root().alloc, 8192 + 4096 + 4096);
        assert_eq!(t.root().files, 3);
        let x = t.find("b/c/x").unwrap();
        assert_eq!(t.rel_path(x), "b/c/x");
        assert!(t.find("b/nope").is_none());
        for (i, n) in t.nodes.iter().enumerate().skip(1) {
            assert!((n.parent as usize) < i);
        }
    }
}
