//! AUE Core Engine — state machine, SQLite persistence, metrics, and Mode A extraction.

pub mod db;
pub mod engine;
pub mod metrics;
pub mod state;

pub use db::{Db, DbError, JobRecord, OwnerLock, StoredEntry};
pub use engine::{
    extract_remote_zip, inspect_remote_zip, safe_source_label, EngineError, ExtractOptions,
    InspectResult,
};
pub use metrics::{MetricsTracker, TelemetrySnapshot};
pub use state::{JobState, TypedErrorCode};
