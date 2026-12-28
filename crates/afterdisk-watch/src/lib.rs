//! Live filesystem activity.
//!
//! Notifications from the operating system are treated as hints that *something*
//! happened at a path, never as facts. The monitor then looks at the path and
//! compares it with what it knew. Lost, duplicated or reordered notifications can
//! therefore delay a change but not falsify it, and when the system reports lost
//! events a rescan puts everything right.

mod known;
mod monitor;
mod source;
mod writers;

pub use monitor::{
    Activity, Alert, AlertKind, EventKind, LiveEvent, LiveState, Mode, Monitor, Options, Thresholds,
};
pub use writers::Writer;

#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    #[error(transparent)]
    Scan(#[from] afterdisk_scan::ScanError),
    #[error("cannot watch this folder: {0}")]
    Source(String),
}
