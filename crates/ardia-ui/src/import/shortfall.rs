use super::kind_look;
use crate::host_data::{ImportProgress, StageState};

pub const CANCELLED: &str = "Cancelled";

#[derive(Debug, Default, PartialEq)]
pub struct Shortfall {
    pub failed: Vec<String>,
    pub note: Option<String>,
}

pub fn shortfall(progress: &ImportProgress) -> Option<Shortfall> {
    let mut failed: Vec<String> = progress
        .stages
        .iter()
        .filter(|stage| matches!(stage.state, StageState::Failed(_)))
        .map(|stage| format!("{} import failed", kind_look(&stage.key).0))
        .collect();
    if failed.is_empty() {
        failed.extend(progress.error.clone());
    }
    let note = (!progress.notes.is_empty()).then(|| progress.notes.join(" "));
    (!failed.is_empty() || note.is_some()).then_some(Shortfall { failed, note })
}
