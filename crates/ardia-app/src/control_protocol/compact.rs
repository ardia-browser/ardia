use serde_json::{Map, Value, json};

use super::{chars, fits_on_line};

pub(super) const FAILURE_MESSAGE_CHARS: usize = 1024;
const WROTE: &str = "The change was made; the full result was over 1 MiB, so read it back with the matching read method.";
const WROTE_PART: &str = "Part of the change was made (applied says how much, error what stopped it); the full result was over 1 MiB, so read it back with the matching read method.";

fn summary(value: &Value) -> Map<String, Value> {
    let mut kept = Map::new();
    if let Some(fields) = value.as_object() {
        for (key, field) in fields {
            match field {
                Value::Array(list) => {
                    kept.insert(key.clone(), json!({ "count": list.len() }));
                }
                Value::String(text) => {
                    kept.insert(key.clone(), Value::String(chars(text, 256)));
                }
                Value::Number(_) | Value::Bool(_) | Value::Null => {
                    kept.insert(key.clone(), field.clone());
                }
                Value::Object(_) => {}
            }
        }
    }
    kept
}

fn failure_of(result: &Map<String, Value>, counted: bool) -> Option<Map<String, Value>> {
    let error = result.get("error")?.as_object()?;
    let mut kept = summary(&Value::Object(error.clone()));
    let message = error.get("message").map_or_else(String::new, |m| match m {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    kept.insert(
        "message".into(),
        Value::String(chars(&message, FAILURE_MESSAGE_CHARS)),
    );
    kept.remove("changed");
    if let Some(changed) = error.get("changed").filter(|c| c.is_object()) {
        let changed = if counted {
            Value::Object(summary(changed))
        } else {
            changed.clone()
        };
        kept.insert("changed".into(), changed);
    }
    Some(kept)
}

pub(super) fn compact_write(id: &Value, result: &Value) -> String {
    let empty = Map::new();
    let fields = result.as_object().unwrap_or(&empty);
    let ok = fields.get("ok") != Some(&Value::Bool(false));
    let hint = if ok { WROTE } else { WROTE_PART };
    for counted in [false, true] {
        let mut receipt = summary(result);
        receipt.insert("ok".into(), Value::Bool(ok));
        receipt.insert("oversized".into(), Value::Bool(true));
        if let Some(failure) = failure_of(fields, counted) {
            receipt.insert("error".into(), Value::Object(failure));
        }
        receipt.insert("hint".into(), Value::String(hint.into()));
        let line = json!({ "id": id, "result": receipt }).to_string();
        if fits_on_line(&line) {
            return line;
        }
    }
    let mut receipt = Map::new();
    receipt.insert("ok".into(), Value::Bool(ok));
    receipt.insert("oversized".into(), Value::Bool(true));
    if let Some(applied) = fields.get("applied").filter(|a| a.is_number()) {
        receipt.insert("applied".into(), applied.clone());
    }
    if let Some(failure) = failure_of(fields, true) {
        let message = failure
            .get("message")
            .and_then(Value::as_str)
            .map(|m| chars(m, 256))
            .unwrap_or_default();
        receipt.insert(
            "error".into(),
            json!({
                "index": failure.get("index").cloned().unwrap_or(Value::Null),
                "code": failure.get("code").cloned().unwrap_or(Value::Null),
                "message": message,
            }),
        );
    }
    receipt.insert("hint".into(), Value::String(hint.into()));
    json!({ "id": id, "result": receipt }).to_string()
}
