use crate::closed::ParkedPins;
use crate::ids::ProfileId;
use crate::json::Fields;
use crate::profiles::ProfileDataToDelete;
use indexmap::IndexMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Persisted {
    pub unassigned_profiles: IndexMap<String, Vec<crate::profiles::Container>>,
    pub orphaned_profile_data: Vec<String>,
    pub data_to_delete: Vec<ProfileDataToDelete>,
    pub deletions_wait: bool,
    pub parked_pins: IndexMap<ProfileId, ParkedPins>,
    pub pin_choices: Fields,
    pub pin_sync: Fields,
    pub top_apps_merged: String,
    pub extra: Fields,
    pub row_tables: bool,
}

pub(super) fn unassigned(
    value: Option<serde_json::Value>,
    profiles: &super::ProfileMap,
    discarded: &mut usize,
) -> IndexMap<String, Vec<crate::profiles::Container>> {
    use serde_json::Value;
    let mut unused = IndexMap::new();
    let Some(Value::Object(entries)) = value else {
        *discarded += usize::from(value.is_some());
        return unused;
    };
    for (key, value) in entries {
        if key.is_empty()
            || ProfileId::new(&key).is_incognito()
            || crate::downloads::saved_profile_folder(&key).is_none()
            || profiles.values().any(|p| p.data_key() == key)
        {
            *discarded += 1;
            continue;
        }
        let Value::Array(rows) = value else {
            *discarded += 1;
            continue;
        };
        let count = rows.len();
        let kept: Vec<_> = rows
            .into_iter()
            .filter_map(|row| serde_json::from_value::<crate::profiles::Container>(row).ok())
            .filter(|c| c.id.is_usable())
            .collect();
        *discarded += count - kept.len();
        unused.insert(key, kept);
    }
    unused
}
