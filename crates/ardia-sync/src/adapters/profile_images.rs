use ardia_state::actions::{Action, ProfilePatch};
use ardia_state::sync_engine::canonical;
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use serde_json::{Value, json};

use super::app::{defer_skipped_profiles, enabled_links, profile_extraction};
use super::{CycleContext, PROFILE_IMAGE};

pub struct ProfileImagesAdapter {
    cx: CycleContext,
}

impl ProfileImagesAdapter {
    pub fn new(cx: &CycleContext) -> Self {
        ProfileImagesAdapter { cx: cx.clone() }
    }
}

fn image_record(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(Value::Object(map)) => match map.get("p") {
            None | Some(Value::Null) => Some(None),
            Some(Value::String(payload))
                if ardia_state::profiles::icon_image_payload_ok(payload) =>
            {
                Some(Some(payload.clone()))
            }
            Some(_) => None,
        },
        Some(_) => None,
    }
}

impl Adapter for ProfileImagesAdapter {
    fn prefix(&self) -> &str {
        PROFILE_IMAGE
    }

    fn adopt_remote_on_join(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.state();
        let mut values = IndexMap::new();
        for (id, link) in enabled_links(&self.cx) {
            let Some(profile) = state.profiles.get(&id) else {
                continue;
            };
            let key = format!("{PROFILE_IMAGE}{}", link.sync_id);
            let unapplied = cx.known(&key)
                && cx.remote(&key).is_some_and(|v| {
                    !v.is_null()
                        && canonical(v)
                            != cx
                                .base_json(&key)
                                .map_or_else(|| "null".to_owned(), str::to_owned)
                });
            if unapplied {
                continue;
            }
            match &profile.icon_image {
                Some(payload) => {
                    values.insert(key, json!({ "p": payload }));
                }
                None if cx.known(&key) => {
                    values.insert(key, Value::Null);
                }
                None => {}
            }
        }
        Some(profile_extraction(values, &self.cx, cx))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let mut ok = true;
        let applied = enabled_links(&self.cx);
        defer_skipped_profiles(
            &self.cx,
            &applied,
            |sync_id| vec![format!("{PROFILE_IMAGE}{sync_id}")],
            changed,
            records,
        );
        for (id, link) in applied {
            let key = format!("{PROFILE_IMAGE}{}", link.sync_id);
            if !changed.contains(&key) {
                continue;
            }
            let Some(image) = image_record(visible.get(&key)) else {
                continue;
            };
            ok &= self
                .cx
                .host
                .dispatch(Action::UpdateProfile {
                    profile: id,
                    patch: ProfilePatch {
                        icon_image: Some(image),
                        ..ProfilePatch::default()
                    },
                })
                .is_ok();
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_records_keep_valid_payloads_and_ignore_unknown_shapes() {
        assert_eq!(image_record(None), Some(None));
        assert_eq!(image_record(Some(&Value::Null)), Some(None));
        assert_eq!(
            image_record(Some(&json!({ "p": "abcd" }))),
            Some(Some("abcd".into()))
        );
        assert_eq!(image_record(Some(&json!({ "p": null }))), Some(None));
        assert_eq!(image_record(Some(&json!({}))), Some(None));
        assert_eq!(image_record(Some(&json!({ "p": "bad!!" }))), None);
        assert_eq!(image_record(Some(&json!("abcd"))), None);
        assert_eq!(image_record(Some(&json!({ "p": 1 }))), None);
    }

    #[test]
    fn profiles_without_an_image_leave_the_sync_record_absent() {
        assert!(ardia_state::profiles::icon_image_payload_ok("abcd"));
        assert!(!ardia_state::profiles::icon_image_payload_ok("bad!!"));
        let plain: ardia_state::profiles::Profile = serde_json::from_value(json!({
            "id": "p",
            "name": "x",
            "color": "blue"
        }))
        .unwrap();
        assert_eq!(plain.icon_image, None);
        assert!(
            serde_json::to_value(&plain)
                .unwrap()
                .get("iconImage")
                .is_none()
        );
    }
}
