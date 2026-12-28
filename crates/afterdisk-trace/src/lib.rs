//! GhostTrace: observe the system while something is installed or run, then report
//! what it left behind.
//!
//! A session compares two complete scans, so its list of changes does not depend on
//! live notifications. Those add what a comparison cannot know: the order of events,
//! files that existed only for a while, and which process had a file open.
//!
//! The state before is on disk from the first moment, so a session survives a
//! crash or a restart in the middle of an installation.

mod analyse;
mod render;
mod session;

pub use analyse::{
    Group, Reason, Residue, ResidueItem, TimelineEvent, Totals, TraceChange, TraceReport,
};
pub use render::{area, evidence, render, system_kind};
pub use session::{Options, Recorder, Session, Traces};

pub use afterdisk_probe as probe;
