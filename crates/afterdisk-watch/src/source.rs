//! Hints from the operating system.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct Hints {
    /// `(folder, name)`, relative to the root.
    pub paths: HashSet<(PathBuf, OsString)>,
    /// Notifications were lost.
    pub lost: bool,
    pub stop: bool,
}

/// Where the source leaves hints and the monitor picks them up.
#[derive(Default)]
pub struct Inbox {
    hints: Mutex<Hints>,
    wake: Condvar,
}

impl Inbox {
    pub fn add(&self, paths: impl IntoIterator<Item = (PathBuf, OsString)>, lost: bool) {
        let mut h = self.hints.lock().unwrap();
        h.paths.extend(paths);
        h.lost |= lost;
        self.wake.notify_all();
    }
    pub fn stop(&self) {
        self.hints.lock().unwrap().stop = true;
        self.wake.notify_all();
    }
    /// Sleeps until there is something to do, or until `limit` passes.
    pub fn wait(&self, limit: Option<Duration>) -> bool {
        let idle = |h: &mut Hints| h.paths.is_empty() && !h.lost && !h.stop;
        let g = self.hints.lock().unwrap();
        let g = match limit {
            Some(d) => self.wake.wait_timeout_while(g, d, idle).unwrap().0,
            None => self.wake.wait_while(g, idle).unwrap(),
        };
        !g.stop
    }
    /// Lets a burst gather, unless asked to stop.
    pub fn settle(&self, d: Duration) {
        let g = self.hints.lock().unwrap();
        drop(self.wake.wait_timeout_while(g, d, |h| !h.stop).unwrap());
    }
    pub fn take(&self) -> Hints {
        let mut h = self.hints.lock().unwrap();
        let stop = h.stop;
        std::mem::replace(&mut *h, Hints { stop, ..Default::default() })
    }
}

/// Why event-based watching is not possible; the monitor polls instead.
pub struct Unavailable(pub String);

#[cfg(target_os = "linux")]
pub use linux::Source;
#[cfg(not(target_os = "linux"))]
pub use other::Source;

/// Decides whether a folder is worth descending into.
pub type Filter = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::{CString, OsStr};
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    const MASK: u32 = libc::IN_CREATE
        | libc::IN_MODIFY
        | libc::IN_CLOSE_WRITE
        | libc::IN_DELETE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_ONLYDIR
        | libc::IN_DONT_FOLLOW
        | libc::IN_EXCL_UNLINK;

    struct Shared {
        fd: OwnedFd,
        root: PathBuf,
        /// Watch descriptor -> folder. One inode has one descriptor, so adding a
        /// moved folder again under its new name corrects the entry.
        dirs: Mutex<HashMap<i32, PathBuf>>,
        filter: Filter,
    }

    pub struct Source {
        shared: Arc<Shared>,
        stop: OwnedFd,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    fn check(r: i32) -> io::Result<i32> {
        if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
    }

    impl Shared {
        /// Returns false if the system's watch limit is exhausted.
        fn add(&self, rel: &Path) -> bool {
            let full = self.root.join(rel);
            let Ok(c) = CString::new(full.as_os_str().as_bytes()) else { return true };
            // The lock spans the call so that an event cannot arrive before its entry.
            let mut dirs = self.dirs.lock().unwrap();
            // SAFETY: valid descriptor and NUL-terminated path.
            match check(unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c.as_ptr(), MASK) }) {
                Ok(wd) => {
                    dirs.insert(wd, rel.to_owned());
                    true
                }
                Err(e) => e.raw_os_error() != Some(libc::ENOSPC),
            }
        }

        /// Watches a new folder and everything that is already inside it, adding a
        /// hint for each entry: some may predate the watch.
        fn add_tree(&self, rel: &Path, hints: &mut Vec<(PathBuf, OsString)>) -> bool {
            let mut stack = vec![rel.to_owned()];
            while let Some(d) = stack.pop() {
                if !(self.filter)(&d) {
                    continue;
                }
                if !self.add(&d) {
                    return false;
                }
                for e in std::fs::read_dir(self.root.join(&d)).into_iter().flatten().flatten() {
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        stack.push(d.join(e.file_name()));
                    }
                    hints.push((d.clone(), e.file_name()));
                }
            }
            true
        }

        /// Folders that left the watched area are still watched by inode: let go.
        fn forget(&self, rel: &Path) {
            let mut dirs = self.dirs.lock().unwrap();
            let gone: Vec<i32> =
                dirs.iter().filter(|(_, p)| p.starts_with(rel)).map(|(w, _)| *w).collect();
            for wd in gone {
                dirs.remove(&wd);
                // SAFETY: at worst the kernel already dropped the watch (EINVAL).
                unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), wd) };
            }
        }
    }

    impl Source {
        pub fn start(root: &Path, inbox: Arc<Inbox>, filter: Filter) -> Result<Self, Unavailable> {
            let fail = |e: io::Error| Unavailable(e.to_string());
            // SAFETY: plain system calls; the results are checked before use.
            let (fd, stop) = unsafe {
                let fd = check(libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK))
                    .map_err(fail)?;
                let fd = OwnedFd::from_raw_fd(fd);
                let stop = check(libc::eventfd(0, libc::EFD_CLOEXEC)).map_err(fail)?;
                (fd, OwnedFd::from_raw_fd(stop))
            };
            let shared =
                Arc::new(Shared { fd, root: root.to_owned(), dirs: Mutex::default(), filter });
            let (s, stop_fd) = (shared.clone(), stop.as_raw_fd());
            let thread = std::thread::Builder::new()
                .name("watch-read".into())
                .spawn(move || read_loop(&s, stop_fd, &inbox))
                .map_err(fail)?;
            Ok(Self { shared, stop, thread: Some(thread) })
        }

        /// Starts watching folders that are not watched yet.
        pub fn cover(&self, dirs: &[PathBuf]) -> Result<(), Unavailable> {
            let have: HashSet<PathBuf> =
                self.shared.dirs.lock().unwrap().values().cloned().collect();
            for d in dirs.iter().filter(|d| !have.contains(*d)) {
                if !self.shared.add(d) {
                    return Err(Unavailable(
                        "the system's limit of watched folders is exhausted \
                         (fs.inotify.max_user_watches)"
                            .into(),
                    ));
                }
            }
            Ok(())
        }

        pub fn watched(&self) -> usize {
            self.shared.dirs.lock().unwrap().len()
        }
    }

    impl Drop for Source {
        fn drop(&mut self) {
            let one = 1u64.to_ne_bytes();
            // SAFETY: writes eight bytes to our own eventfd.
            unsafe { libc::write(self.stop.as_raw_fd(), one.as_ptr().cast(), 8) };
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn read_loop(s: &Shared, stop: i32, inbox: &Inbox) {
        const HEADER: usize = std::mem::size_of::<libc::inotify_event>();
        let mut buf = vec![0u8; 256 * 1024];
        // A folder that was moved away. Unless the next event says where to, it left
        // the watched area. Only this thread may decide that, because only it sees
        // events in order.
        let mut leaving: Option<(u32, PathBuf)> = None;
        loop {
            let mut fds = [
                libc::pollfd { fd: s.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: two valid pollfd structures.
            let patience = if leaving.is_some() { 20 } else { -1 };
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, patience) };
            if ready == 0 {
                if let Some((_, dir)) = leaving.take() {
                    s.forget(&dir);
                }
                continue;
            }
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            if fds[1].revents != 0 {
                return;
            }
            // SAFETY: the buffer is writable for its whole length.
            let n = unsafe { libc::read(s.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                continue;
            }
            let mut out = Vec::new();
            let mut lost = false;
            let mut at = 0;
            while at + HEADER <= n as usize {
                // SAFETY: the kernel wrote a complete header here; it may be unaligned.
                let ev: libc::inotify_event =
                    unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
                let raw = &buf[at + HEADER..at + HEADER + ev.len as usize];
                at += HEADER + ev.len as usize;
                if ev.mask & libc::IN_Q_OVERFLOW != 0 {
                    lost = true;
                    continue;
                }
                if ev.mask & libc::IN_IGNORED != 0 {
                    s.dirs.lock().unwrap().remove(&ev.wd);
                    continue;
                }
                let name = raw.split(|&b| b == 0).next().unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let Some(dir) = s.dirs.lock().unwrap().get(&ev.wd).cloned() else { continue };
                let name = OsStr::from_bytes(name).to_owned();
                let arrived = ev.mask & libc::IN_MOVED_TO != 0;
                if let Some((cookie, gone)) = leaving.take()
                    && !(arrived && cookie == ev.cookie)
                {
                    s.forget(&gone);
                }
                if ev.mask & libc::IN_ISDIR != 0 && ev.mask & libc::IN_MOVED_FROM != 0 {
                    leaving = Some((ev.cookie, dir.join(&name)));
                }
                if ev.mask & libc::IN_ISDIR != 0
                    && ev.mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0
                {
                    // Watch first, then hint: whatever appears in between is seen twice,
                    // never missed.
                    lost |= !s.add_tree(&dir.join(&name), &mut out);
                }
                out.push((dir, name));
            }
            inbox.add(out, lost);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod other {
    use super::*;
    use notify::{RecursiveMode, Watcher};

    /// ReadDirectoryChangesW and FSEvents watch a whole tree with one request.
    pub struct Source {
        _watcher: notify::RecommendedWatcher,
    }

    impl Source {
        pub fn start(root: &Path, inbox: Arc<Inbox>, _: Filter) -> Result<Self, Unavailable> {
            let base = root.to_owned();
            let handler = move |r: notify::Result<notify::Event>| match r {
                Ok(ev) => {
                    let lost = ev.need_rescan();
                    let hints: Vec<_> = ev
                        .paths
                        .iter()
                        .filter_map(|p| {
                            let rel = p.strip_prefix(&base).ok()?;
                            Some((rel.parent()?.to_owned(), rel.file_name()?.to_owned()))
                        })
                        .collect();
                    inbox.add(hints, lost);
                }
                Err(_) => inbox.add([], true),
            };
            let fail = |e: notify::Error| Unavailable(e.to_string());
            let mut watcher = notify::recommended_watcher(handler).map_err(fail)?;
            watcher.watch(root, RecursiveMode::Recursive).map_err(fail)?;
            Ok(Self { _watcher: watcher })
        }
        pub fn cover(&self, _: &[PathBuf]) -> Result<(), Unavailable> {
            Ok(())
        }
        pub fn watched(&self) -> usize {
            1
        }
    }
}
