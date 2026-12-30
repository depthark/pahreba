//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.
//!
//! 24 short tests that decide a model's grade (decision 0009).

use std::path::Path;

use vatra_contracts::{Grade, Model, ModelError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub grade: Grade,
    pub passed: u32,
    pub total: u32,
}

/// Runs the exam with scripted tool results; nothing real happens. `on_progress` gets the number of
/// finished tests. The report is saved in `folder`.
pub async fn run(_model: &dyn Model, _folder: &Path, _on_progress: &mut dyn FnMut(u32)) -> Result<Report, ModelError> {
    Err(ModelError::Protocol("the exam is not built yet".to_owned()))
}

/// The saved report, when it belongs to exactly this model, engine and version of the exam.
pub async fn saved(_model: &dyn Model, _folder: &Path) -> Option<Report> {
    None
}
