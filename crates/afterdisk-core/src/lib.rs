//! Afterdisk's engine: history, comparison, rules and insights.
//!
//! Everything here is local, offline and independent of any user interface.

pub mod anonymize;
pub mod capture;
pub mod codec;
pub mod demo;
pub mod diff;
pub mod film;
pub mod insights;
pub mod report;
pub mod rules;
pub mod store;
pub mod text;

pub use afterdisk_scan as scan;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error(transparent)]
    Scan(#[from] afterdisk_scan::ScanError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("capture data is damaged: {0}")]
    Corrupt(&'static str),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;
