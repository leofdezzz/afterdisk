//! Looking at single entries, for callers that follow changes after a scan.

use crate::os::{self, Listing, RawEntry};
use crate::tree::flags;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub alloc: u64,
    pub mtime: i64,
    /// Inode or file id; 0 when unknown.
    pub ino: u64,
    pub dev: u64,
    pub dir: bool,
    /// Known to be reachable through several paths.
    pub linked: bool,
}

fn convert(l: &Listing, e: &RawEntry) -> (OsString, Entry) {
    let at = e.name_start as usize;
    let bytes = l.names[at..at + e.name_len as usize].to_vec();
    // SAFETY: the bytes came from `OsStr::as_encoded_bytes` in this process.
    let name = unsafe { OsString::from_encoded_bytes_unchecked(bytes) };
    let entry = Entry {
        alloc: if e.flags & flags::DIR != 0 { 0 } else { e.alloc },
        mtime: e.mtime,
        ino: e.ino,
        dev: e.dev,
        dir: e.flags & flags::DIR != 0,
        // Windows does not tell, so every file is only a candidate there.
        linked: cfg!(unix) && e.maybe_linked,
    };
    (name, entry)
}

/// The entries of one directory. Does not descend.
pub fn list(dir: &Path) -> io::Result<Vec<(OsString, Entry)>> {
    let l = os::list(dir)?;
    Ok(l.entries.iter().map(|e| convert(&l, e)).collect())
}

/// Metadata of `dir/name`, or `None` if it does not exist.
pub fn stat(dir: &Path, name: &OsStr) -> io::Result<Option<Entry>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match std::fs::symlink_metadata(dir.join(name)) {
            Ok(m) => Ok(Some(Entry {
                alloc: if m.is_dir() { 0 } else { m.blocks() * 512 },
                mtime: m.mtime(),
                ino: m.ino(),
                dev: m.dev(),
                dir: m.is_dir(),
                linked: !m.is_dir() && m.nlink() > 1,
            })),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(unix))]
    {
        // Listing is the only unprivileged call that reports allocation and file id.
        match list(dir) {
            Ok(l) => Ok(l.into_iter().find(|(n, _)| n == name).map(|(_, e)| e)),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn missing(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}
