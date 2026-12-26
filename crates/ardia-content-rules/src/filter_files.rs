use std::path::Path;

use crate::turns::replace_file;
use crate::user_filters::{RejectedUserFilters, UserFilters};

const FILE: &str = "user-filters.json";
const REJECTED_FILE: &str = "user-filters-rejected.json";

fn read_json<T: serde::de::DeserializeOwned>(base: &Path, name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(base.join(name)).ok()?).ok()
}

pub fn read(base: &Path) -> UserFilters {
    read_json(base, FILE).unwrap_or_default()
}

pub fn read_rejected(base: &Path) -> Option<RejectedUserFilters> {
    read_json(base, REJECTED_FILE)
}

pub fn write(base: &Path, filters: &UserFilters) {
    let kept = (*filters != UserFilters::default()).then(|| serde_json::to_vec(filters));
    if let Ok(data) = kept.transpose() {
        replace_file(base, FILE, data);
    }
}

pub fn write_rejected(base: &Path, rejected: &RejectedUserFilters) {
    if let Ok(data) = serde_json::to_vec(rejected) {
        replace_file(base, REJECTED_FILE, Some(data));
    }
}
