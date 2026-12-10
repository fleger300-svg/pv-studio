//! PV Studio persistence. One SQLite file (`.pvproj`) per project.
//!
//! No dependency on Tauri: the desktop shell wraps [`ProjectStore`] in managed state.

pub mod buffer;
mod error;
pub mod report;
mod schema;
mod store;
#[cfg(test)]
mod test_support;
mod variants;

pub use error::StoreError;
pub use store::{Author, BomSnapshotRecord, ProjectStore};
pub use variants::VariantRecord;
