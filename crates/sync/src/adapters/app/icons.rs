use super::{defer_skipped_profiles, enabled_links, profile_extraction, with_shared_owners};
use crate::adapters::{CycleContext, PROFILE, PROFILE_ICON};
use serde_json::{Value, json};
use state::actions::{Action, ProfilePatch};
use state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use state::sync_engine::{IndexMap, IndexSet};

pub(super) fn legacy_value(cx: &ExtractContext, id: &str, icon: Option<&str>) -> Value {
    if cx.known(&format!("{PROFILE_ICON}{id}"))
        && let Some(base) = cx.base(&format!("{PROFILE}{id}"))
    {
        return base.get("i").cloned().unwrap_or(Value::Null);
    }
    json!(icon)
}

pub(crate) fn icon_value(value: &Value) -> Option<&Value> {
    value.get("i").filter(|i| i.is_string() || i.is_null())
}

pub struct ProfileIcons(pub CycleContext);

impl Adapter for ProfileIcons {
    fn prefix(&self) -> &str {
        PROFILE_ICON
    }

    fn adopt_remote_on_join(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.0.view.state();
        let mut values = IndexMap::new();
        for (id, link) in with_shared_owners(&self.0, enabled_links(&self.0)) {
            let key = format!("{}{}", self.prefix(), link.sync_id);
            let Some(profile) = state.profiles.get(&id) else {
                continue;
            };
            let edited_legacy =
                cx.base(&format!("{PROFILE}{}", link.sync_id))
                    .is_some_and(|base| {
                        base.get("i").and_then(Value::as_str) != profile.icon.as_deref()
                    });
            if cx.base_json(&key).is_some() || edited_legacy {
                values.insert(key, json!({"i":profile.icon}));
            }
        }
        Some(profile_extraction(values, &self.0, cx))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let applied = with_shared_owners(&self.0, enabled_links(&self.0));
        defer_skipped_profiles(
            &self.0,
            &applied,
            |id| vec![format!("{PROFILE_ICON}{id}")],
            changed,
            records,
        );
        let mut ok = true;
        for (profile, link) in applied {
            let key = format!("{}{}", self.prefix(), link.sync_id);
            if !changed.contains(&key) {
                continue;
            }
            let Some(icon) = visible.get(&key).and_then(icon_value) else {
                continue;
            };
            let patch = ProfilePatch {
                icon: Some(icon.as_str().map(str::to_owned)),
                ..ProfilePatch::default()
            };
            ok &= self
                .0
                .host
                .dispatch(Action::UpdateProfile { profile, patch })
                .is_ok();
        }
        ok
    }
}
