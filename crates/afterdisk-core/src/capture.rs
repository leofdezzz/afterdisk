//! Scanning a known location into history. Shared by every front end.

use crate::rules::Matcher;
use crate::store::{Location, NewSnapshot, Snapshot, Store, data_dir, home_dir};
use crate::{Error, Result};
use afterdisk_scan::{Control, Progress, scan};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

pub fn capture(
    store: &Store,
    location: &Location,
    note: &str,
    automatic: bool,
    control: &Control,
    progress: &Arc<Progress>,
) -> Result<Snapshot> {
    if location.demo {
        return Err(Error::Invalid("sample data cannot be scanned".into()));
    }
    let start = Instant::now();
    let out = scan(Path::new(&location.path), &location.options, control, progress)?;
    let mut new = NewSnapshot::from_scan(&out, start.elapsed().as_millis() as u64);
    (new.note, new.automatic) = (note, automatic);
    store.add(location.id, &new)
}

/// Rules for a location: built-in plus `<data dir>/rules/*.toml`.
pub fn rules_for(location: &Location) -> (Matcher, Vec<String>) {
    let home = if location.demo {
        Some("/home/sam".to_owned())
    } else {
        home_dir().map(|h| h.to_string_lossy().into_owned())
    };
    let base = if location.demo { "/" } else { &location.path };
    Matcher::load(Some(&data_dir().join("rules")), base, home.as_deref())
}
