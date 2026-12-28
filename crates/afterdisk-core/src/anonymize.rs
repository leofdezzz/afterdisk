//! Path anonymization for shared reports.
//!
//! Names are replaced by counters, not hashes: a hash of a short name can be
//! reversed by guessing. Only well-known system and tool names survive, plus
//! common file extensions, so a report stays useful.

use crate::rules::Matcher;
use std::collections::{HashMap, HashSet};

pub struct Anonymizer {
    keep: HashSet<String>,
    seen: HashMap<String, usize>,
}

const WELL_KNOWN: &[&str] = &[
    "bin",
    "boot",
    "dev",
    "etc",
    "home",
    "lib",
    "lib64",
    "mnt",
    "opt",
    "root",
    "run",
    "sbin",
    "srv",
    "sys",
    "tmp",
    "usr",
    "var",
    "local",
    "share",
    "log",
    "cache",
    "Users",
    "Library",
    "Applications",
    "Windows",
    "System32",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "AppData",
    "Roaming",
    "Local",
    "Documents",
    "Downloads",
    "Desktop",
    "Pictures",
    "Videos",
    "Music",
    ".cache",
    ".config",
    ".local",
];

const EXTENSIONS: &[&str] = &[
    "7z", "avi", "bin", "bz2", "db", "deb", "dll", "dmg", "doc", "docx", "exe", "flac", "gz",
    "heic", "img", "iso", "jar", "jpeg", "jpg", "js", "json", "log", "mkv", "mov", "mp3", "mp4",
    "msi", "o", "parquet", "pdf", "png", "psd", "py", "qcow2", "rar", "raw", "rpm", "rs", "so",
    "sql", "sqlite", "tar", "tmp", "ts", "txt", "vdi", "vhdx", "vmdk", "wav", "xz", "zip", "zst",
];

impl Anonymizer {
    pub fn new(rules: &Matcher) -> Self {
        let mut keep: HashSet<String> = WELL_KNOWN.iter().map(|s| s.to_string()).collect();
        for p in rules.rules().iter().flat_map(|r| &r.paths) {
            keep.extend(p.split('/').filter(|c| !c.contains(['*', '~'])).map(str::to_owned));
        }
        Self { keep, seen: HashMap::new() }
    }

    pub fn path(&mut self, path: &str) -> String {
        let parts: Vec<_> = path.split('/').collect();
        let last = parts.len() - 1;
        let out: Vec<_> =
            parts.iter().enumerate().map(|(i, c)| self.component(c, i == last)).collect();
        out.join("/")
    }

    fn component(&mut self, name: &str, last: bool) -> String {
        if name.is_empty() || self.keep.contains(name) {
            return name.to_owned();
        }
        let next = self.seen.len() + 1;
        let n = *self.seen.entry(name.to_owned()).or_insert(next);
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        match ext.filter(|e| last && EXTENSIONS.contains(&e.as_str())) {
            Some(e) => format!("item-{n}.{e}"),
            None => format!("item-{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_personal_names_consistently() {
        let mut a = Anonymizer::new(&Matcher::builtin());
        let x = a.path("home/ana/Secret Project/node_modules/plan.PDF");
        assert_eq!(x, "home/item-1/item-2/node_modules/item-3.pdf");
        assert_eq!(a.path("home/ana"), "home/item-1");
        assert_eq!(a.path("home/ana/x.jane-doe"), "home/item-1/item-4");
    }
}
