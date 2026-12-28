use crate::os::{self, Listing};
use crate::tree::{Node, NodeId, Tree, flags};
use crate::volumes::MountPolicy;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

const MAX_REPORTED_ISSUES: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanOptions {
    /// Worker threads; 0 picks a default.
    pub threads: usize,
    /// Descend into other filesystems mounted below the root.
    pub cross_filesystems: bool,
    /// Names (`*.iso`, `node_modules`) or absolute paths (`/var/lib/foo`).
    /// `*` matches any run of characters.
    pub excludes: Vec<String>,
}

/// Lets another thread pause, resume or cancel a running scan.
#[derive(Default)]
pub struct Control {
    cancelled: AtomicBool,
    paused: AtomicBool,
    lock: Mutex<()>,
    wake: Condvar,
}

impl Control {
    pub fn cancel(&self) {
        let _g = self.lock.lock().unwrap();
        self.cancelled.store(true, Relaxed);
        self.wake.notify_all();
    }
    pub fn set_paused(&self, paused: bool) {
        let _g = self.lock.lock().unwrap();
        self.paused.store(paused, Relaxed);
        self.wake.notify_all();
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(Relaxed)
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }
    /// Blocks while paused. Returns false once cancelled.
    fn checkpoint(&self) -> bool {
        if self.paused.load(Relaxed) {
            let mut g = self.lock.lock().unwrap();
            while self.paused.load(Relaxed) && !self.cancelled.load(Relaxed) {
                g = self.wake.wait(g).unwrap();
            }
        }
        !self.cancelled.load(Relaxed)
    }
}

#[derive(Default)]
pub struct Progress {
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    current: Mutex<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ProgressSnapshot {
    pub files: u64,
    pub dirs: u64,
    /// Allocated bytes seen so far (hard links not yet de-duplicated).
    pub bytes: u64,
    pub errors: u64,
    pub current: String,
}

impl Progress {
    pub fn snapshot(&self) -> ProgressSnapshot {
        ProgressSnapshot {
            files: self.files.load(Relaxed),
            dirs: self.dirs.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            errors: self.errors.load(Relaxed),
            current: self.current.lock().unwrap().clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanIssue {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("scan cancelled")]
    Cancelled,
    #[error("cannot read {path}: {source}")]
    Root { path: PathBuf, source: io::Error },
    #[error("{0} is not a directory")]
    NotADirectory(PathBuf),
    #[error("could not start worker threads: {0}")]
    Threads(String),
}

pub struct ScanOutcome {
    pub root: PathBuf,
    pub tree: Tree,
    /// The first few problems; `issue_count` is the real total.
    pub issues: Vec<ScanIssue>,
    pub issue_count: u64,
}

struct Block {
    listing: Listing,
    /// `(entry index, directory id)` for each directory that was visited.
    subdirs: Vec<(u32, u32)>,
}

struct Shared<'a> {
    control: &'a Control,
    progress: &'a Progress,
    policy: MountPolicy,
    excludes: Excludes,
    next_dir: AtomicU32,
    blocks: Mutex<Vec<(u32, Option<Block>)>>,
    issues: Mutex<Vec<ScanIssue>>,
}

impl Shared<'_> {
    fn issue(&self, path: &Path, reason: &io::Error) {
        self.progress.errors.fetch_add(1, Relaxed);
        let mut issues = self.issues.lock().unwrap();
        if issues.len() < MAX_REPORTED_ISSUES {
            issues.push(ScanIssue {
                path: path.to_string_lossy().into_owned(),
                reason: reason.to_string(),
            });
        }
    }

    fn visit<'s>(&'s self, scope: &rayon::Scope<'s>, path: PathBuf, dir_id: u32, dev: u64) {
        if !self.control.checkpoint() {
            return;
        }
        let mut listing = match os::list(&path) {
            Ok(l) => l,
            Err(e) => {
                self.issue(&path, &e);
                self.blocks.lock().unwrap().push((dir_id, None));
                return;
            }
        };
        for (name, e) in std::mem::take(&mut listing.errors) {
            self.issue(&path.join(name), &e);
        }

        let mut subdirs = Vec::new();
        let (mut files, mut bytes) = (0, 0);
        let names = std::mem::take(&mut listing.names);
        for (i, e) in listing.entries.iter_mut().enumerate() {
            let start = e.name_start as usize;
            let bytes_name = &names[start..start + e.name_len as usize];
            // SAFETY: the bytes came from `OsStr::as_encoded_bytes` in this process.
            let name = unsafe { std::ffi::OsStr::from_encoded_bytes_unchecked(bytes_name) };
            if self.excludes.matches(&path, name) {
                e.flags |= flags::SKIPPED;
                (e.size, e.alloc) = (0, 0);
                continue;
            }
            if e.flags & flags::DIR == 0 {
                files += 1;
                bytes += e.alloc;
                continue;
            }
            let child = path.join(name);
            if !self.policy.may_enter(&child, dev, e.dev) {
                e.flags |= flags::SKIPPED;
                continue;
            }
            let id = self.next_dir.fetch_add(1, Relaxed);
            subdirs.push((i as u32, id));
            let child_dev = e.dev;
            scope.spawn(move |s| self.visit(s, child, id, child_dev));
        }
        listing.names = names;
        self.progress.files.fetch_add(files, Relaxed);
        self.progress.bytes.fetch_add(bytes, Relaxed);
        if self.progress.dirs.fetch_add(1, Relaxed) % 64 == 0
            && let Ok(mut cur) = self.progress.current.try_lock()
        {
            *cur = path.to_string_lossy().into_owned();
        }
        self.blocks.lock().unwrap().push((dir_id, Some(Block { listing, subdirs })));
    }
}

/// Scans `root`. Unreadable directories are recorded, never fatal.
pub fn scan(
    root: &Path,
    options: &ScanOptions,
    control: &Control,
    progress: &Arc<Progress>,
) -> Result<ScanOutcome, ScanError> {
    let root_err = |source| ScanError::Root { path: root.to_path_buf(), source };
    let root = std::path::absolute(root).map_err(root_err)?;
    let root = plain_canonical(&root).map_err(root_err)?;
    let md = std::fs::metadata(&root).map_err(root_err)?;
    if !md.is_dir() {
        return Err(ScanError::NotADirectory(root));
    }
    // Fail loudly here: an unreadable root must not become an "empty" capture.
    std::fs::read_dir(&root).map_err(root_err)?;
    let dev = os::device_of(&root).map_err(root_err)?;

    let threads = if options.threads > 0 {
        options.threads
    } else {
        std::thread::available_parallelism().map_or(4, |n| n.get()).min(16)
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("scan-{i}"))
        .build()
        .map_err(|e| ScanError::Threads(e.to_string()))?;

    let shared = Shared {
        control,
        progress,
        policy: MountPolicy::new(&root, options.cross_filesystems),
        excludes: Excludes::new(&options.excludes),
        next_dir: AtomicU32::new(1),
        blocks: Mutex::default(),
        issues: Mutex::default(),
    };
    pool.scope(|s| shared.visit(s, root.clone(), 0, dev));
    if control.is_cancelled() {
        return Err(ScanError::Cancelled);
    }

    let dir_count = shared.next_dir.load(Relaxed) as usize;
    let mut blocks: Vec<Option<Block>> = Vec::with_capacity(dir_count);
    blocks.resize_with(dir_count, || None);
    for (id, b) in shared.blocks.into_inner().unwrap() {
        blocks[id as usize] = b;
    }
    let root_node = Node {
        flags: flags::DIR,
        mtime: md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64),
        ..Default::default()
    };
    let mut issues = shared.issues.into_inner().unwrap();
    issues.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ScanOutcome {
        root,
        tree: assemble(root_node, blocks),
        issues,
        issue_count: progress.errors.load(Relaxed),
    })
}

/// Canonicalizes without the `\\?\` prefix Windows adds.
fn plain_canonical(p: &Path) -> io::Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    #[cfg(windows)]
    if let Some(s) = c.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && !s.starts_with("UNC")
    {
        return Ok(PathBuf::from(s));
    }
    Ok(c)
}

/// Orders the per-directory blocks canonically and resolves hard links. The
/// result does not depend on thread scheduling.
fn assemble(root: Node, mut blocks: Vec<Option<Block>>) -> Tree {
    let total: usize = blocks.iter().flatten().map(|b| b.listing.entries.len()).sum();
    let bytes: usize = blocks.iter().flatten().map(|b| b.listing.names.len()).sum();
    let mut tree = Tree { nodes: Vec::with_capacity(total + 1), names: Vec::with_capacity(bytes) };
    tree.nodes.push(root);
    let mut seen: HashSet<(u64, u64)> = HashSet::new();
    let mut stack: Vec<(NodeId, u32)> = vec![(0, 0)];
    let mut order: Vec<u32> = Vec::new();
    while let Some((node_id, dir_id)) = stack.pop() {
        let first = tree.nodes.len() as u32;
        tree.nodes[node_id as usize].first_child = first;
        let Some(Block { listing, subdirs }) = blocks[dir_id as usize].take() else {
            tree.nodes[node_id as usize].flags |= flags::UNREADABLE;
            continue;
        };
        let name_of = |i: u32| {
            let e = &listing.entries[i as usize];
            &listing.names[e.name_start as usize..e.name_start as usize + e.name_len as usize]
        };
        order.clear();
        order.extend(0..listing.entries.len() as u32);
        order.sort_unstable_by(|&a, &b| name_of(a).cmp(name_of(b)));
        tree.nodes[node_id as usize].child_count = order.len() as u32;
        let pushed_from = stack.len();
        for &i in &order {
            let e = &listing.entries[i as usize];
            let mut f = e.flags;
            if e.maybe_linked && !seen.insert((e.dev, e.ino)) {
                f |= flags::HARDLINK_DUP;
            }
            let id = tree.nodes.len() as u32;
            let name_start = tree.names.len() as u32;
            tree.names.extend_from_slice(name_of(i));
            tree.nodes.push(Node {
                size: e.size,
                alloc: e.alloc,
                mtime: e.mtime,
                ino: e.ino,
                name_start,
                name_len: e.name_len,
                parent: node_id,
                first_child: 0,
                child_count: 0,
                files: 0,
                flags: f,
            });
            if f & flags::DIR != 0
                && let Ok(k) = subdirs.binary_search_by_key(&i, |s| s.0)
            {
                stack.push((id, subdirs[k].1));
            }
        }
        stack[pushed_from..].reverse();
    }
    tree.finish();
    tree
}

/// Names and paths the user asked to skip.
pub struct Excludes {
    names: Vec<Vec<u8>>,
    paths: Vec<String>,
}

impl Excludes {
    pub fn new(patterns: &[String]) -> Self {
        let (paths, names): (Vec<_>, Vec<_>) = patterns
            .iter()
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .partition(|p| p.contains(['/', '\\']));
        Self {
            names: names.into_iter().map(|n| n.as_bytes().to_vec()).collect(),
            paths: paths
                .into_iter()
                .map(|p| p.replace('\\', "/").trim_end_matches('/').to_owned())
                .collect(),
        }
    }

    pub fn matches(&self, parent: &Path, name: &std::ffi::OsStr) -> bool {
        if self.names.iter().any(|p| wildcard(p, name.as_encoded_bytes())) {
            return true;
        }
        if self.paths.is_empty() {
            return false;
        }
        let full = parent.join(name).to_string_lossy().replace('\\', "/");
        self.paths.iter().any(|p| wildcard(p.as_bytes(), full.as_bytes()))
    }
}

/// `*` matches any run of bytes; everything else is literal.
pub fn wildcard(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        assert!(wildcard(b"*.iso", b"arch.iso"));
        assert!(!wildcard(b"*.iso", b"arch.iso.part"));
        assert!(wildcard(b"/a/*/c", b"/a/b/c"));
        assert!(wildcard(b"a*b*c", b"axxbyyc"));
        assert!(!wildcard(b"abc", b"ab"));
    }

    #[test]
    fn cancelled_scan_reports_it() {
        let d = tempfile::tempdir().unwrap();
        let c = Control::default();
        c.cancel();
        assert!(matches!(
            scan(d.path(), &ScanOptions::default(), &c, &Arc::default()),
            Err(ScanError::Cancelled)
        ));
    }
}
