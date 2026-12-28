//! What we believe is on disk: a scan plus everything learned since.

use afterdisk_scan::{Entry, NodeId, Tree, flags};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub alloc: u64,
    pub mtime: i64,
    pub ino: u64,
    pub dir: bool,
    /// False for further links to an inode that was already counted.
    pub counted: bool,
}

impl Item {
    pub fn bytes(&self) -> u64 {
        if self.counted { self.alloc } else { 0 }
    }
    pub fn found(e: &Entry) -> Self {
        Self { alloc: e.alloc, mtime: e.mtime, ino: e.ino, dir: e.dir, counted: !e.linked }
    }
}

/// Paths are relative to the watched root.
pub struct Known {
    tree: Arc<Tree>,
    /// Overrides by folder and name; `None` means gone.
    over: HashMap<PathBuf, HashMap<OsString, Option<Item>>>,
}

fn find(tree: &Tree, rel: &Path) -> Option<NodeId> {
    rel.iter().try_fold(Tree::ROOT, |id, c| tree.child(id, c.as_encoded_bytes()))
}

fn item(tree: &Tree, id: NodeId) -> Item {
    let n = tree.node(id);
    Item {
        alloc: if n.is_dir() { 0 } else { n.alloc },
        mtime: n.mtime,
        ino: n.ino,
        dir: n.is_dir(),
        counted: !n.has(flags::HARDLINK_DUP),
    }
}

pub fn os_name(tree: &Tree, id: NodeId) -> OsString {
    // SAFETY: trees built by the scanner hold `OsStr::as_encoded_bytes` output.
    unsafe { OsString::from_encoded_bytes_unchecked(tree.name_bytes(id).to_vec()) }
}

impl Known {
    pub fn new(tree: Arc<Tree>) -> Self {
        Self { tree, over: HashMap::new() }
    }

    pub fn tree(&self) -> Arc<Tree> {
        self.tree.clone()
    }

    pub fn get(&self, dir: &Path, name: &OsStr) -> Option<Item> {
        if let Some(o) = self.over.get(dir).and_then(|m| m.get(name)) {
            return *o;
        }
        let id = self.tree.child(find(&self.tree, dir)?, name.as_encoded_bytes())?;
        Some(item(&self.tree, id))
    }

    pub fn set(&mut self, dir: &Path, name: &OsStr, value: Option<Item>) {
        // Temporary files come and go by the thousand: once gone, forget them, unless
        // the scan still says they exist.
        if value.is_none()
            && find(&self.tree, dir)
                .and_then(|d| self.tree.child(d, name.as_encoded_bytes()))
                .is_none()
        {
            if let Some(m) = self.over.get_mut(dir) {
                m.remove(name);
                if m.is_empty() {
                    self.over.remove(dir);
                }
            }
            return;
        }
        match self.over.get_mut(dir) {
            Some(m) => m.insert(name.to_owned(), value),
            None => self.over.entry(dir.to_owned()).or_default().insert(name.to_owned(), value),
        };
    }

    /// The folder was not looked into: excluded, unreadable, or elsewhere.
    pub fn is_opaque(&self, rel: &Path) -> bool {
        let mut id = Tree::ROOT;
        for c in rel.iter() {
            match self.tree.child(id, c.as_encoded_bytes()) {
                Some(i) if self.tree.node(i).is_opaque() => return true,
                Some(i) => id = i,
                None => return false,
            }
        }
        false
    }

    pub fn children(&self, dir: &Path) -> HashMap<OsString, Item> {
        let mut out: HashMap<OsString, Item> = find(&self.tree, dir)
            .map(|id| {
                self.tree
                    .children(id)
                    .map(|c| (os_name(&self.tree, c), item(&self.tree, c)))
                    .collect()
            })
            .unwrap_or_default();
        for (name, o) in self.over.get(dir).into_iter().flatten() {
            match o {
                Some(i) => out.insert(name.clone(), *i),
                None => out.remove(name),
            };
        }
        out
    }

    /// Everything below `rel`, parents first.
    pub fn below(&self, rel: &Path) -> Vec<(PathBuf, Item)> {
        let mut out = Vec::new();
        let mut stack = vec![rel.to_owned()];
        while let Some(d) = stack.pop() {
            for (name, i) in self.children(&d) {
                let p = d.join(name);
                if i.dir {
                    stack.push(p.clone());
                }
                out.push((p, i));
            }
        }
        out
    }

    pub fn directories(&self) -> Vec<PathBuf> {
        let mut out = vec![PathBuf::new()];
        let dirs = self.below(Path::new("")).into_iter().filter(|(_, i)| i.dir).map(|(p, _)| p);
        out.extend(dirs.filter(|p| !self.is_opaque(p)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forgets_temporary_files() {
        let mut k = Known::new(Arc::new(afterdisk_scan::TreeBuilder::new().build()));
        let item = Item { alloc: 1, mtime: 0, ino: 1, dir: false, counted: true };
        for i in 0..100 {
            let name = OsString::from(format!("tmp{i}"));
            k.set(Path::new("a"), &name, Some(item));
            assert_eq!(k.get(Path::new("a"), &name), Some(item));
            k.set(Path::new("a"), &name, None);
            assert_eq!(k.get(Path::new("a"), &name), None);
        }
        assert!(k.over.is_empty());
    }
}
