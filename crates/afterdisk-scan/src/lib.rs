//! Metadata-only filesystem scanning.
//!
//! This crate knows nothing about history, databases or user interfaces. It
//! turns a directory into a [`Tree`]: a compact, canonically ordered arena.
//! File *contents* are never opened.

mod os;
mod scanner;
mod tree;
mod volumes;

pub use scanner::{
    Control, Progress, ProgressSnapshot, ScanError, ScanIssue, ScanOptions, ScanOutcome, scan,
    wildcard,
};
pub use tree::{Node, NodeId, Tree, TreeBuilder, flags};
pub use volumes::{Volume, space_of, volumes};
