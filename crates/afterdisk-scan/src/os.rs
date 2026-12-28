//! Per-platform directory listing. Everything above this file is portable.

use std::io;
use std::path::Path;

pub struct RawEntry {
    pub name_start: u32,
    pub name_len: u16,
    pub flags: u8,
    pub size: u64,
    pub alloc: u64,
    pub mtime: i64,
    pub ino: u64,
    pub dev: u64,
    /// The inode may be reachable through several paths.
    pub maybe_linked: bool,
}

#[derive(Default)]
pub struct Listing {
    pub entries: Vec<RawEntry>,
    pub names: Vec<u8>,
    /// Entries whose metadata could not be read.
    pub errors: Vec<(String, io::Error)>,
}

impl Listing {
    fn push_name(&mut self, name: &[u8]) -> (u32, u16) {
        let start = self.names.len() as u32;
        self.names.extend_from_slice(name);
        (start, name.len() as u16)
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use crate::tree::flags;
    use std::os::unix::fs::MetadataExt;

    /// `DirEntry::metadata` resolves names relative to the open directory
    /// (`statx`/`fstatat`), so the kernel never re-walks the full path.
    pub fn list(path: &Path) -> io::Result<Listing> {
        let mut out = Listing::default();
        for entry in std::fs::read_dir(path)? {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    out.errors.push((String::new(), e));
                    break;
                }
            };
            let name = entry.file_name();
            let md = match entry.metadata() {
                Ok(m) => m,
                // Deleted between readdir and stat: not an error, just life.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    out.errors.push((name.to_string_lossy().into_owned(), e));
                    continue;
                }
            };
            let ft = md.file_type();
            let mut f = 0;
            if ft.is_dir() {
                f |= flags::DIR;
            } else if ft.is_symlink() {
                f |= flags::SYMLINK;
            } else if !ft.is_file() {
                f |= flags::SPECIAL;
            }
            let (name_start, name_len) = out.push_name(name.as_encoded_bytes());
            let special = f & flags::SPECIAL != 0;
            out.entries.push(RawEntry {
                name_start,
                name_len,
                flags: f,
                size: if special { 0 } else { md.size() },
                alloc: md.blocks() * 512,
                mtime: md.mtime(),
                ino: md.ino(),
                dev: md.dev(),
                maybe_linked: !ft.is_dir() && md.nlink() > 1,
            });
        }
        Ok(out)
    }

    pub fn device_of(path: &Path) -> io::Result<u64> {
        Ok(std::fs::metadata(path)?.dev())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::tree::flags;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::*;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle was returned by CreateFileW and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn verbatim(path: &Path) -> Vec<u16> {
        let raw: Vec<u16> = path.as_os_str().encode_wide().collect();
        let s = String::from_utf16_lossy(&raw);
        let mut out: Vec<u16> = Vec::new();
        // Long-path support without requiring the system-wide opt-in.
        if s.starts_with(r"\\?\") {
            out.extend(raw);
        } else if s.starts_with(r"\\") {
            out.extend(r"\\?\UNC\".encode_utf16());
            out.extend(&raw[2..]);
        } else {
            out.extend(r"\\?\".encode_utf16());
            out.extend(raw.iter().map(|&c| if c == b'/' as u16 { b'\\' as u16 } else { c }));
        }
        out.push(0);
        out
    }

    fn open_dir(path: &Path) -> io::Result<Handle> {
        let wide = verbatim(path);
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Handle(h)) }
    }

    /// `FileIdBothDirectoryInfo` returns names, sizes, allocation, times and file
    /// ids in bulk, so no file is ever opened. It needs no elevation.
    pub fn list(path: &Path) -> io::Result<Listing> {
        let dir = open_dir(path)?;
        let mut out = Listing::default();
        let mut buf = vec![0u64; 8 * 1024]; // 64 KiB, 8-byte aligned
        loop {
            // SAFETY: the buffer is writable for the length passed.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    dir.0,
                    FileIdBothDirectoryInfo,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 8) as u32,
                )
            };
            if ok == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                    break;
                }
                if out.entries.is_empty() {
                    return Err(e);
                }
                out.errors.push((String::new(), e));
                break;
            }
            let mut offset = 0usize;
            loop {
                // SAFETY: the kernel wrote a chain of aligned records in `buf`;
                // `offset` follows NextEntryOffset, which stays inside it.
                let (info, name) = unsafe {
                    let p = buf.as_ptr().cast::<u8>().add(offset).cast::<FILE_ID_BOTH_DIR_INFO>();
                    let name = std::slice::from_raw_parts(
                        std::ptr::addr_of!((*p).FileName).cast::<u16>(),
                        (*p).FileNameLength as usize / 2,
                    );
                    (&*p, std::ffi::OsString::from_wide(name))
                };
                if name != "." && name != ".." {
                    let attr = info.FileAttributes;
                    let reparse = attr & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                    // For reparse points EaSize holds the tag. Only name surrogates
                    // (symlinks, junctions) point elsewhere; OneDrive placeholders
                    // and deduplicated files are ordinary entries.
                    let link = reparse && info.EaSize & 0x2000_0000 != 0;
                    let mut f = 0;
                    if link {
                        f |= flags::SYMLINK;
                    } else if attr & FILE_ATTRIBUTE_DIRECTORY != 0 {
                        f |= flags::DIR;
                    }
                    let (name_start, name_len) = out.push_name(name.as_encoded_bytes());
                    let is_dir = f & flags::DIR != 0;
                    out.entries.push(RawEntry {
                        name_start,
                        name_len,
                        flags: f,
                        size: if is_dir { 0 } else { info.EndOfFile as u64 },
                        alloc: if is_dir { 0 } else { info.AllocationSize as u64 },
                        // FILETIME: 100 ns ticks since 1601.
                        mtime: info.LastWriteTime / 10_000_000 - 11_644_473_600,
                        ino: info.FileId as u64,
                        dev: 0,
                        // The link count is not in this record; duplicates are
                        // found by comparing file ids after the scan.
                        maybe_linked: !is_dir && !link && info.FileId != 0,
                    });
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                offset += info.NextEntryOffset as usize;
            }
        }
        Ok(out)
    }

    pub fn device_of(_: &Path) -> io::Result<u64> {
        Ok(0) // Mount points are name-surrogate reparse points, never followed.
    }
}

pub use imp::{device_of, list};
