//! Persistent history in a single SQLite file.
//!
//! Each location has a sequence of captures. A capture is stored either whole (a
//! *keyframe*) or as a patch against one keyframe. Patches never depend on other
//! patches, so reading any capture takes at most two decompressions and damage
//! cannot cascade through a long chain.

use crate::codec;
use crate::{Error, Result};
use afterdisk_scan::{ScanIssue, ScanOptions, ScanOutcome, Tree};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SCHEMA_VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE location (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL,
  label TEXT NOT NULL,
  options TEXT NOT NULL DEFAULT '{}',
  demo INTEGER NOT NULL DEFAULT 0,
  UNIQUE (path, demo)
);
CREATE TABLE snapshot (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  location_id INTEGER NOT NULL REFERENCES location(id) ON DELETE CASCADE,
  taken_at INTEGER NOT NULL,
  automatic INTEGER NOT NULL,
  pinned INTEGER NOT NULL DEFAULT 0,
  note TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL,
  alloc INTEGER NOT NULL,
  files INTEGER NOT NULL,
  entries INTEGER NOT NULL,
  issue_count INTEGER NOT NULL,
  issues TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  volume_total INTEGER,
  volume_free INTEGER,
  base_id INTEGER REFERENCES snapshot(id) DEFERRABLE INITIALLY DEFERRED,
  raw_len INTEGER NOT NULL
);
CREATE INDEX snapshot_time ON snapshot(location_id, taken_at);
CREATE INDEX snapshot_base ON snapshot(base_id);
CREATE TABLE payload (
  snapshot_id INTEGER PRIMARY KEY REFERENCES snapshot(id) ON DELETE CASCADE,
  data BLOB NOT NULL
);
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

#[derive(Clone, Debug, Serialize)]
pub struct Location {
    pub id: i64,
    pub path: String,
    pub label: String,
    pub options: ScanOptions,
    /// Synthetic sample data; never scanned.
    pub demo: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub id: i64,
    pub location_id: i64,
    pub taken_at: i64,
    pub automatic: bool,
    pub pinned: bool,
    pub note: String,
    pub size: u64,
    pub alloc: u64,
    pub files: u64,
    pub entries: u64,
    pub issue_count: u64,
    pub duration_ms: u64,
    pub volume_total: Option<u64>,
    pub volume_free: Option<u64>,
    /// Bytes this capture occupies in the history database.
    pub stored: u64,
}

pub struct NewSnapshot<'a> {
    pub taken_at: i64,
    pub automatic: bool,
    pub note: &'a str,
    pub duration_ms: u64,
    pub volume: Option<(u64, u64)>,
    pub tree: &'a Tree,
    pub issues: &'a [ScanIssue],
    pub issue_count: u64,
}

impl<'a> NewSnapshot<'a> {
    pub fn from_scan(out: &'a ScanOutcome, duration_ms: u64) -> Self {
        Self {
            taken_at: now(),
            automatic: false,
            note: "",
            duration_ms,
            volume: afterdisk_scan::space_of(&out.root),
            tree: &out.tree,
            issues: &out.issues,
            issue_count: out.issue_count,
        }
    }
}

/// Thins out *automatic* captures as they age. Manual and pinned ones are kept.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    pub enabled: bool,
    /// Keep every capture for this many days,
    pub all_days: u32,
    /// then one per day up to this age,
    pub daily_days: u32,
    /// then one per week up to this age, then one per month.
    pub weekly_days: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self { enabled: true, all_days: 3, daily_days: 45, weekly_days: 365 }
    }
}

impl Retention {
    /// Ids to drop, given `(id, taken_at)` of the automatic captures.
    pub fn expired(&self, mut snaps: Vec<(i64, i64)>, now: i64) -> Vec<i64> {
        if !self.enabled {
            return Vec::new();
        }
        snaps.sort_by_key(|s| s.1);
        let mut last = None;
        let mut out = Vec::new();
        for (id, t) in snaps {
            let age = (now - t) / 86_400;
            let day = t.div_euclid(86_400);
            let bucket = if age < self.all_days as i64 {
                continue;
            } else if age < self.daily_days as i64 {
                (0, day)
            } else if age < self.weekly_days as i64 {
                (1, day / 7)
            } else {
                (2, day / 30)
            };
            // The first capture of each period stays, so a period's baseline is stable.
            if last == Some(bucket) {
                out.push(id);
            }
            last = Some(bucket);
        }
        out
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `$AFTERDISK_DATA`, or the platform's per-user data directory.
pub fn data_dir() -> PathBuf {
    let env = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(p) = env("AFTERDISK_DATA") {
        return p;
    }
    let home = home_dir().unwrap_or_default();
    if cfg!(windows) {
        env("LOCALAPPDATA").unwrap_or(home).join("Afterdisk")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Afterdisk")
    } else {
        env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join("afterdisk")
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

pub struct Store {
    db: Mutex<Connection>,
    path: PathBuf,
    /// The last keyframe read, decompressed: consecutive captures share it.
    keyframe: Mutex<Option<(i64, Arc<Vec<u8>>)>>,
    trees: Mutex<Vec<(i64, Arc<Tree>)>>,
}

const TREE_CACHE: usize = 3;

fn row_to_snapshot(r: &Row) -> rusqlite::Result<Snapshot> {
    let int = |i| r.get::<_, i64>(i).map(|v| v as u64);
    let opt = |i| r.get::<_, Option<i64>>(i).map(|v| v.map(|v| v as u64));
    Ok(Snapshot {
        id: r.get(0)?,
        location_id: r.get(1)?,
        taken_at: r.get(2)?,
        automatic: r.get(3)?,
        pinned: r.get(4)?,
        note: r.get(5)?,
        size: int(6)?,
        alloc: int(7)?,
        files: int(8)?,
        entries: int(9)?,
        issue_count: int(10)?,
        duration_ms: int(11)?,
        volume_total: opt(12)?,
        volume_free: opt(13)?,
        stored: int(14)?,
    })
}

const SNAPSHOT_COLUMNS: &str = "s.id, s.location_id, s.taken_at, s.automatic, s.pinned, s.note, \
    s.size, s.alloc, s.files, s.entries, s.issue_count, s.duration_ms, s.volume_total, \
    s.volume_free, (SELECT length(data) FROM payload WHERE snapshot_id = s.id)";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            // File names are personal data: keep the history private to the user.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let mut db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(20))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(SCHEMA)?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {}
            v => {
                return Err(Error::Invalid(format!(
                    "this history was written by a newer Afterdisk (schema {v})"
                )));
            }
        }
        tx.commit()?;
        Ok(Self {
            db: Mutex::new(db),
            path: path.to_path_buf(),
            keyframe: Mutex::default(),
            trees: Mutex::default(),
        })
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&data_dir().join("history.db"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn database_size(&self) -> u64 {
        ["", "-wal"]
            .iter()
            .filter_map(|s| std::fs::metadata(format!("{}{s}", self.path.display())).ok())
            .map(|m| m.len())
            .sum()
    }

    // --- locations ---

    pub fn locations(&self) -> Result<Vec<Location>> {
        let db = self.db.lock().unwrap();
        let mut q =
            db.prepare("SELECT id, path, label, options, demo FROM location ORDER BY id")?;
        let rows = q.query_map([], |r| {
            Ok(Location {
                id: r.get(0)?,
                path: r.get(1)?,
                label: r.get(2)?,
                options: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                demo: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn location(&self, id: i64) -> Result<Location> {
        self.locations()?
            .into_iter()
            .find(|l| l.id == id)
            .ok_or_else(|| Error::NotFound(format!("no location with id {id}")))
    }

    /// Returns the existing location if the path is already known.
    pub fn add_location(&self, path: &Path, demo: bool) -> Result<Location> {
        let path = path.to_str().ok_or_else(|| {
            Error::Invalid("the location's own path must be valid Unicode".into())
        })?;
        let label = Path::new(path)
            .file_name()
            .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
        self.db.lock().unwrap().execute(
            "INSERT INTO location (path, label, demo) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![path, label, demo],
        )?;
        self.locations()?
            .into_iter()
            .find(|l| l.path == path && l.demo == demo)
            .ok_or_else(|| Error::NotFound(path.to_owned()))
    }

    pub fn set_location_options(&self, id: i64, options: &ScanOptions) -> Result<()> {
        let json = serde_json::to_string(options).expect("options serialize");
        self.db
            .lock()
            .unwrap()
            .execute("UPDATE location SET options = ?2 WHERE id = ?1", params![id, json])?;
        Ok(())
    }

    /// Forgets a location and its history. Never touches the files themselves.
    pub fn remove_location(&self, id: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM location WHERE id = ?1", [id])?;
        db.execute_batch("VACUUM")?;
        drop(db);
        self.forget_cached(None);
        Ok(())
    }

    // --- captures ---

    pub fn add(&self, location: i64, new: &NewSnapshot) -> Result<Snapshot> {
        let raw = codec::serialize(new.tree);
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let base: Option<i64> = tx
            .query_row(
                "SELECT id FROM snapshot WHERE location_id = ?1 AND base_id IS NULL \
                 ORDER BY id DESC LIMIT 1",
                [location],
                |r| r.get(0),
            )
            .optional()?;
        let (mut base_id, mut data) = (None, None);
        if let Some(id) = base {
            // A damaged keyframe must not prevent new captures.
            if let Ok(prefix) = self.keyframe_bytes(&tx, id) {
                let patch = codec::compress(&raw, Some(&prefix))?;
                let full_len: i64 = tx.query_row(
                    "SELECT length(data) FROM payload WHERE snapshot_id = ?1",
                    [id],
                    |r| r.get(0),
                )?;
                // Once patches stop being small, start again from a new keyframe.
                if patch.len() as i64 <= full_len / 3 {
                    (base_id, data) = (Some(id), Some(patch));
                }
            }
        }
        let data = match data {
            Some(d) => d,
            None => codec::compress(&raw, None)?,
        };
        let root = new.tree.root();
        tx.execute(
            "INSERT INTO snapshot (location_id, taken_at, automatic, note, size, alloc, files, \
             entries, issue_count, issues, duration_ms, volume_total, volume_free, base_id, raw_len) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                location,
                new.taken_at,
                new.automatic,
                new.note,
                root.size as i64,
                root.alloc as i64,
                root.files,
                new.tree.len() as i64,
                new.issue_count as i64,
                serde_json::to_string(new.issues).expect("issues serialize"),
                new.duration_ms as i64,
                new.volume.map(|v| v.0 as i64),
                new.volume.map(|v| v.1 as i64),
                base_id,
                raw.len() as i64
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO payload VALUES (?1, ?2)", params![id, data])?;
        tx.commit()?;
        // Keep the write-ahead log from holding a second copy of the capture.
        let _ = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        drop(db);
        self.snapshot(id)
    }

    pub fn snapshot(&self, id: i64) -> Result<Snapshot> {
        self.db
            .lock()
            .unwrap()
            .query_row(
                &format!("SELECT {SNAPSHOT_COLUMNS} FROM snapshot s WHERE s.id = ?1"),
                [id],
                row_to_snapshot,
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("no capture with id {id}")))
    }

    /// Oldest first.
    pub fn snapshots(&self, location: i64) -> Result<Vec<Snapshot>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare(&format!(
            "SELECT {SNAPSHOT_COLUMNS} FROM snapshot s WHERE s.location_id = ?1 \
             ORDER BY s.taken_at, s.id"
        ))?;
        let rows = q.query_map([location], row_to_snapshot)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn issues(&self, id: i64) -> Result<Vec<ScanIssue>> {
        let json: String = self.db.lock().unwrap().query_row(
            "SELECT issues FROM snapshot WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&json).unwrap_or_default())
    }

    fn payload(db: &Connection, id: i64) -> Result<(Vec<u8>, usize, Option<i64>)> {
        db.query_row(
            "SELECT p.data, s.raw_len, s.base_id FROM snapshot s JOIN payload p \
             ON p.snapshot_id = s.id WHERE s.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("no capture with id {id}")))
    }

    fn keyframe_bytes(&self, db: &Connection, id: i64) -> Result<Arc<Vec<u8>>> {
        if let Some((k, raw)) = &*self.keyframe.lock().unwrap()
            && *k == id
        {
            return Ok(raw.clone());
        }
        let (data, len, _) = Self::payload(db, id)?;
        let raw = Arc::new(codec::decompress(&data, None, len)?);
        *self.keyframe.lock().unwrap() = Some((id, raw.clone()));
        Ok(raw)
    }

    pub fn tree(&self, id: i64) -> Result<Arc<Tree>> {
        if let Some((_, t)) = self.trees.lock().unwrap().iter().find(|(k, _)| *k == id) {
            return Ok(t.clone());
        }
        let (data, len, base) = {
            let db = self.db.lock().unwrap();
            let (data, len, base_id) = Self::payload(&db, id)?;
            let base = base_id.map(|b| self.keyframe_bytes(&db, b)).transpose()?;
            (data, len, base)
        };
        let raw = codec::decompress(&data, base.as_ref().map(|b| b.as_slice()), len)?;
        let tree = Arc::new(codec::deserialize(&raw)?);
        let mut cache = self.trees.lock().unwrap();
        cache.truncate(TREE_CACHE - 1);
        cache.insert(0, (id, tree.clone()));
        Ok(tree)
    }

    fn forget_cached(&self, id: Option<i64>) {
        self.trees.lock().unwrap().retain(|(k, _)| id.is_some_and(|id| *k != id));
        let mut k = self.keyframe.lock().unwrap();
        if id.is_none() || k.as_ref().map(|k| k.0) == id {
            *k = None;
        }
    }

    /// Deletes captures, re-basing the ones that depended on them.
    pub fn delete_snapshots(&self, ids: &[i64]) -> Result<()> {
        for &id in ids {
            let mut db = self.db.lock().unwrap();
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let dependents: Vec<i64> = tx
                .prepare("SELECT id FROM snapshot WHERE base_id = ?1 ORDER BY id")?
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if !dependents.is_empty() {
                let old = self.keyframe_bytes(&tx, id)?;
                let mut new_base: Option<(i64, Vec<u8>)> = None;
                for d in dependents {
                    let (data, len, _) = Self::payload(&tx, d)?;
                    let raw = codec::decompress(&data, Some(&old), len)?;
                    let packed = codec::compress(&raw, new_base.as_ref().map(|b| b.1.as_slice()))?;
                    tx.execute(
                        "UPDATE payload SET data = ?2 WHERE snapshot_id = ?1",
                        params![d, packed],
                    )?;
                    tx.execute(
                        "UPDATE snapshot SET base_id = ?2 WHERE id = ?1",
                        params![d, new_base.as_ref().map(|b| b.0)],
                    )?;
                    if new_base.is_none() {
                        new_base = Some((d, raw));
                    }
                }
            }
            tx.execute("DELETE FROM snapshot WHERE id = ?1", [id])?;
            tx.commit()?;
            drop(db);
            self.forget_cached(Some(id));
        }
        Ok(())
    }

    pub fn apply_retention(&self, location: i64, policy: &Retention) -> Result<usize> {
        let all = self.snapshots(location)?;
        let newest = all.last().map(|s| s.id);
        let candidates = all
            .iter()
            .filter(|s| s.automatic && !s.pinned && Some(s.id) != newest)
            .map(|s| (s.id, s.taken_at))
            .collect();
        let expired = policy.expired(candidates, now());
        self.delete_snapshots(&expired)?;
        Ok(expired.len())
    }

    pub fn annotate(&self, id: i64, note: &str, pinned: bool) -> Result<()> {
        self.db.lock().unwrap().execute(
            "UPDATE snapshot SET note = ?2, pinned = ?3 WHERE id = ?1",
            params![id, note, pinned],
        )?;
        Ok(())
    }

    // --- settings ---

    pub fn setting<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> T {
        self.db
            .lock()
            .unwrap()
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get::<_, String>(0))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let json = serde_json::to_string(value).map_err(|e| Error::Invalid(e.to_string()))?;
        self.db.lock().unwrap().execute(
            "INSERT INTO setting VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            params![key, json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterdisk_scan::TreeBuilder;

    fn tree(step: u64) -> Tree {
        let mut b = TreeBuilder::new();
        for i in 0..3000u64 {
            let ino = i.wrapping_mul(2654435761) % 1_000_000;
            b.file_ino(&format!("d{}/f{i}", i % 9), i * 100, i as i64 * 7919, ino);
        }
        b.file("grow.log", step * 1_000_000, step as i64);
        b.build()
    }

    fn add(s: &Store, loc: i64, t: &Tree, at: i64, automatic: bool) -> Snapshot {
        s.add(
            loc,
            &NewSnapshot {
                taken_at: at,
                automatic,
                note: "",
                duration_ms: 1,
                volume: Some((100, 50)),
                tree: t,
                issues: &[],
                issue_count: 0,
            },
        )
        .unwrap()
    }

    #[test]
    fn history_survives_reopening_and_keyframe_deletion() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("x/history.db");
        let s = Store::open(&path).unwrap();
        let loc = s.add_location(Path::new("/data"), false).unwrap().id;
        assert_eq!(s.add_location(Path::new("/data"), false).unwrap().id, loc);
        let snaps: Vec<_> = (0..5).map(|i| add(&s, loc, &tree(i), i as i64, false)).collect();
        assert!(snaps[1].stored * 10 < snaps[0].stored);
        drop(s);

        let s = Store::open(&path).unwrap();
        s.delete_snapshots(&[snaps[0].id, snaps[2].id]).unwrap();
        let left = s.snapshots(loc).unwrap();
        assert_eq!(left.iter().map(|s| s.id).collect::<Vec<_>>(), [2, 4, 5]);
        drop(s);
        let s = Store::open(&path).unwrap();
        for (id, step) in [(2, 1), (4, 3), (5, 4)] {
            assert_eq!(*s.tree(id).unwrap(), tree(step));
        }
        s.remove_location(loc).unwrap();
        assert!(s.tree(5).is_err());
    }

    #[test]
    fn corruption_is_detected_and_does_not_block_new_captures() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("h.db")).unwrap();
        let loc = s.add_location(Path::new("/data"), false).unwrap().id;
        let a = add(&s, loc, &tree(1), 1, false);
        s.db.lock()
            .unwrap()
            .execute("UPDATE payload SET data = zeroblob(500) WHERE snapshot_id = ?1", [a.id])
            .unwrap();
        s.forget_cached(None);
        assert!(matches!(s.tree(a.id), Err(Error::Corrupt(_))));
        let b = add(&s, loc, &tree(2), 2, false);
        assert_eq!(*s.tree(b.id).unwrap(), tree(2));
    }

    #[test]
    fn retention_thins_only_automatic_captures() {
        let day = 86_400;
        let now = 1000 * day;
        // Four a day for 100 days.
        let snaps: Vec<_> = (0..400).map(|i| (i, now - i * day / 4)).collect();
        let r = Retention { enabled: true, all_days: 3, daily_days: 30, weekly_days: 365 };
        let gone = r.expired(snaps.clone(), now).len();
        let kept = 400 - gone;
        assert!((12 + 27 + 10..=12 + 27 + 13).contains(&kept), "{kept}");
        assert!(Retention { enabled: false, ..r }.expired(snaps, now).is_empty());

        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("h.db")).unwrap();
        let loc = s.add_location(Path::new("/data"), false).unwrap().id;
        for i in 0..4 {
            add(&s, loc, &tree(i), 1000 + i as i64, i != 1);
        }
        s.apply_retention(loc, &Retention::default()).unwrap();
        let left: Vec<_> = s.snapshots(loc).unwrap().iter().map(|s| s.id).collect();
        assert_eq!(left, [1, 2, 4]); // period baseline, manual, newest
    }
}
