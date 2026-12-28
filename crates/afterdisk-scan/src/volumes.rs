//! Mounted volumes, free space, and the rules for crossing mount points.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Volume {
    pub path: PathBuf,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
}

/// `(total, available)` bytes of the filesystem holding `path`.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // field widths differ between Linux and macOS
pub fn space_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c` is NUL-terminated and `st` is a valid out-pointer.
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) != 0 {
            return None;
        }
        let unit = st.f_frsize as u64;
        Some((st.f_blocks as u64 * unit, st.f_bavail as u64 * unit))
    }
}

#[cfg(windows)]
pub fn space_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is NUL-terminated; the out-pointers are valid.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some((total, free))
}

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug, PartialEq)]
struct Mount {
    /// Path of the mounted subtree inside its filesystem (btrfs subvolume, bind source).
    root: String,
    point: String,
    fs: String,
    source: String,
}

#[cfg(any(target_os = "linux", test))]
fn parse_mountinfo(text: &str) -> Vec<Mount> {
    fn unescape(s: &str) -> String {
        s.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\")
    }
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let l: Vec<&str> = left.split(' ').collect();
            let mut r = right.split(' ');
            Some(Mount {
                root: unescape(l.get(3)?),
                point: unescape(l.get(4)?),
                fs: r.next()?.to_owned(),
                source: unescape(r.next()?),
            })
        })
        .collect()
}

#[cfg(any(target_os = "linux", test))]
fn is_below(path: &str, base: &str) -> bool {
    base == "/" || path == base || path.strip_prefix(base).is_some_and(|r| r.starts_with('/'))
}

/// Mount points below `root` that belong to the same filesystem and expose
/// data not already visible (e.g. `/home` as a sibling btrfs subvolume of `/`).
#[cfg(any(target_os = "linux", test))]
fn same_fs_mounts(root: &str, mounts: &[Mount]) -> Vec<String> {
    let Some(home) = mounts
        .iter()
        .filter(|m| is_below(root, &m.point))
        // Later entries shadow earlier ones mounted at the same place.
        .max_by_key(|m| m.point.len())
    else {
        return Vec::new();
    };
    let mut visible = vec![home.root.clone()];
    let mut below: Vec<&Mount> = mounts
        .iter()
        .filter(|m| m.point != home.point && is_below(&m.point, root))
        .filter(|m| m.source == home.source && m.fs == home.fs)
        .collect();
    below.sort_by_key(|m| m.point.len());
    let mut out = Vec::new();
    for m in below {
        if !visible.iter().any(|v| is_below(&m.root, v)) {
            visible.push(m.root.clone());
            out.push(m.point.clone());
        }
    }
    out
}

pub(crate) struct MountPolicy {
    cross: bool,
    #[cfg(target_os = "linux")]
    points: std::collections::HashSet<PathBuf>,
    #[cfg(target_os = "linux")]
    allowed: std::collections::HashSet<PathBuf>,
}

impl MountPolicy {
    #[cfg(target_os = "linux")]
    pub fn new(root: &Path, cross: bool) -> Self {
        let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let mounts = parse_mountinfo(&text);
        let allowed = same_fs_mounts(&root.to_string_lossy(), &mounts);
        // Even when crossing, kernel interfaces are not storage.
        let mut allowed: std::collections::HashSet<PathBuf> =
            allowed.into_iter().map(Into::into).collect();
        if cross {
            allowed.extend(mounts.iter().filter(|m| is_storage(m)).map(|m| (&m.point).into()));
        }
        Self { cross, points: mounts.into_iter().map(|m| m.point.into()).collect(), allowed }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new(_: &Path, cross: bool) -> Self {
        Self { cross }
    }

    pub fn may_enter(&self, path: &Path, parent_dev: u64, dev: u64) -> bool {
        #[cfg(target_os = "linux")]
        {
            // Snapper and friends: full copies of the system sharing the same extents.
            if dev != parent_dev && path.file_name().is_some_and(|n| n == ".snapshots") {
                return false;
            }
            // A different device that is not a mount is a nested btrfs subvolume.
            let _ = self.cross;
            !self.points.contains(path) || self.allowed.contains(path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = path;
            self.cross || dev == parent_dev
        }
    }
}

/// Whether another filesystem (or a bind mount) starts at this path.
pub fn is_mount_point(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        parse_mountinfo(&text).iter().any(|m| Path::new(&m.point) == path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let parent = path.parent().and_then(|p| crate::os::device_of(p).ok());
        parent.is_some() && crate::os::device_of(path).ok() != parent
    }
}

#[cfg(target_os = "linux")]
fn is_storage(m: &Mount) -> bool {
    m.source.starts_with('/') && !m.source.starts_with("/dev/loop") && m.fs != "squashfs"
        || matches!(m.fs.as_str(), "zfs" | "nfs" | "nfs4" | "cifs" | "9p" | "virtiofs" | "bcachefs")
}

#[cfg(target_os = "linux")]
pub fn volumes() -> Vec<Volume> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut mounts: Vec<Mount> = parse_mountinfo(&text).into_iter().filter(is_storage).collect();
    mounts.sort_by_key(|m| m.point.len());
    mounts
        .into_iter()
        .filter(|m| seen.insert(m.source.clone()))
        // Boot partitions are storage, but not places anyone wants to explore.
        .filter(|m| !["/boot", "/efi"].iter().any(|p| is_below(&m.point, p)))
        .filter_map(|m| {
            let (total, free) = space_of(Path::new(&m.point))?;
            let label = match m.point.rsplit('/').next() {
                Some("") | None => "System".to_owned(),
                Some(n) => n.to_owned(),
            };
            (total > 0).then(|| Volume { path: m.point.into(), label, fs: m.fs, total, free })
        })
        .collect()
}

#[cfg(windows)]
pub fn volumes() -> Vec<Volume> {
    // SAFETY: no arguments, no preconditions.
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let path = PathBuf::from(format!("{letter}:\\"));
            let (total, free) = space_of(&path)?;
            Some(Volume { path, label: format!("{letter}:"), fs: String::new(), total, free })
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub fn volumes() -> Vec<Volume> {
    // The sealed system volume hides user data behind firmlinks; scan the data volume.
    let mut paths = vec![("Macintosh HD".to_owned(), PathBuf::from("/System/Volumes/Data"))];
    for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            paths.push((e.file_name().to_string_lossy().into_owned(), e.path()));
        }
    }
    paths
        .into_iter()
        .filter_map(|(label, path)| {
            let (total, free) = space_of(&path)?;
            Some(Volume { path, label, fs: String::new(), total, free })
        })
        .collect()
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
pub fn volumes() -> Vec<Volume> {
    let path = PathBuf::from("/");
    space_of(&path)
        .map(|(total, free)| Volume { path, label: "/".into(), fs: String::new(), total, free })
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "\
25 1 0:22 /@ / rw shared:1 - btrfs /dev/mapper/root rw
26 25 0:5 / /proc rw - proc proc rw
40 25 0:22 /@home /home rw shared:2 - btrfs /dev/mapper/root rw
41 25 0:22 /@/srv/data /mnt/bind rw - btrfs /dev/mapper/root rw
42 25 8:1 / /boot rw - vfat /dev/sda1 rw
43 25 8:2 / /mnt/My\\040Disk rw - ext4 /dev/sdb1 rw";

    #[test]
    fn sibling_subvolumes_are_entered_and_bind_mounts_are_not() {
        let m = parse_mountinfo(INFO);
        assert_eq!(m[5].point, "/mnt/My Disk");
        assert_eq!(same_fs_mounts("/", &m), vec!["/home"]);
        assert!(same_fs_mounts("/home", &m).is_empty());
    }

    #[test]
    fn path_containment() {
        assert!(is_below("/home/x", "/home"));
        assert!(!is_below("/homework", "/home"));
    }
}
