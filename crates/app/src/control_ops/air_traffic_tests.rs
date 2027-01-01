use super::condition_of;
use serde_json::json;

#[test]
fn regex_conditions_validate_the_pattern_and_keep_its_exact_text() {
    let value = json!({"kind": "regex", "pattern": r" (?i)docs\.example "});
    assert_eq!(condition_of(&value).unwrap(), value);
    for pattern in ["[", r"(?=docs)", r"(docs)\1", ""] {
        assert!(condition_of(&json!({"kind": "regex", "pattern": pattern})).is_err());
    }
    assert!(condition_of(&json!({"kind": "regex", "text": "docs"})).is_err());
    assert!(condition_of(&json!({"kind": "regex", "pattern": "docs", "text": "docs"})).is_err());
}
