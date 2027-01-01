use serde_json::Value;

use crate::coordinator::AppCoordinator;

pub fn ask(_c: &AppCoordinator, _request: Value) -> Result<Value, String> {
    Err("no local challenge helper is installed".to_owned())
}
