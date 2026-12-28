//! Metadata-only filesystem scanning.
//!
//! This crate knows nothing about history, databases or user interfaces. It
//! turns a directory into a [`Tree`]: a compact, canonically ordered arena.
//! File *contents* are never opened.

mod entry;
mod os;
mod scanner;
mod tree;
mod volumes;

pub use entry::{Entry, list, stat};
pub use scanner::{
    Control, Excludes, Progress, ProgressSnapshot, ScanError, ScanIssue, ScanOptions, ScanOutcome,
    real_path, scan, wildcard,
};
pub use tree::{Node, NodeId, Tree, TreeBuilder, flags};
pub use volumes::{Volume, is_mount_point, space_of, volumes};
