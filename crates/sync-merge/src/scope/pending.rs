use super::{ExtractContext, IndexSet, Moment, Value};

impl<'a> Moment<'a> {
    pub(super) fn applying(self, keys: &'a IndexSet<String>) -> Self {
        Moment {
            pending_apply: Some(keys),
            ..self
        }
    }
}

impl<'a> ExtractContext<'a> {
    pub(super) fn applying(self, keys: Option<&'a IndexSet<String>>) -> Self {
        ExtractContext {
            pending_apply: keys,
            ..self
        }
    }

    pub fn pending_value(&self, key: &str) -> Option<&Value> {
        let pending = match self.pending_apply {
            Some(keys) => keys.contains(key),
            None => self.state.unapplied.iter().any(|k| k == key),
        };
        self.remote(key).filter(|_| pending)
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use serde_json::json;

    #[test]
    fn pending_values_follow_the_current_apply_set_after_pull() {
        let mut state = ScopeState::default();
        for key in ["t:retry", "t:fresh", "t:stored"] {
            state.put_record(
                key,
                SyncRecord {
                    h: "000000000000100:0000:dev-a".into(),
                    v: json!(key),
                    o: ("dev-a".into(), 1),
                },
            );
        }
        state.unapplied.push("t:retry".into());
        let before = ExtractContext::new(&state, 0);
        assert_eq!(before.pending_value("t:retry"), Some(&json!("t:retry")));
        assert_eq!(before.pending_value("t:stored"), None);
        let keys = IndexSet::from(["t:fresh".to_owned(), "t:gone".to_owned()]);
        let after = before.applying(Some(&keys));
        assert_eq!(after.pending_value("t:fresh"), Some(&json!("t:fresh")));
        assert_eq!(after.pending_value("t:gone"), None);
        assert_eq!(after.pending_value("t:retry"), None);
        assert_eq!(after.pending_value("t:stored"), None);
    }
}
