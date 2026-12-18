use std::collections::{BTreeMap, BTreeSet};

use ardia_state::settings::Settings;
use serde_json::Value;

use super::grants::{AppliedSetting, Declared};
use super::manifest::{SETTING_KEYS, SettingDecl};
use crate::plugins::defaults::same_value;

pub type Patch = Vec<(String, Value)>;

fn put(patch: &mut Patch, key: &str, value: Value) {
    match patch.iter_mut().find(|(known, _)| known == key) {
        Some(slot) => slot.1 = value,
        None => patch.push((key.to_owned(), value)),
    }
}

pub fn settled(settings: &Settings, patch: &Patch) -> Settings {
    let mut next = settings.clone();
    for (key, value) in patch {
        let _ = next.set(key, value);
    }
    next
}

pub fn plan_apply(
    settings: &Settings,
    wanted: &[SettingDecl],
    file_keys: &BTreeSet<String>,
) -> (Patch, BTreeMap<String, AppliedSetting>) {
    let mut probe = settings.clone();
    let mut patch = Patch::new();
    let mut applied = BTreeMap::new();
    for setting in wanted {
        let key = setting.key.as_str();
        if !SETTING_KEYS.contains(&key) || file_keys.contains(key) {
            continue;
        }
        let Some(previous) = settings.get(key) else {
            continue;
        };
        if same_value(&previous, &setting.value) || probe.set(key, &setting.value).is_err() {
            continue;
        }
        put(&mut patch, key, setting.value.clone());
        applied.insert(
            key.to_owned(),
            AppliedSetting {
                value: setting.value.clone(),
                previous,
            },
        );
    }
    (patch, applied)
}

pub fn plan_restore(
    leaving: &str,
    declared: &mut BTreeMap<String, Declared>,
    settings: &Settings,
    file_keys: &BTreeSet<String>,
) -> Patch {
    let Some(record) = declared.get_mut(leaving) else {
        return Patch::new();
    };
    let steps = std::mem::take(&mut record.settings);
    record.applied_for.clear();
    record.options.clear();
    unwind(leaving, steps, declared, settings, file_keys)
}

pub fn plan_restore_keys(
    leaving: &str,
    keys: &BTreeSet<String>,
    declared: &mut BTreeMap<String, Declared>,
    settings: &Settings,
    file_keys: &BTreeSet<String>,
) -> Patch {
    let Some(record) = declared.get_mut(leaving) else {
        return Patch::new();
    };
    let (steps, kept) = std::mem::take(&mut record.settings)
        .into_iter()
        .partition(|(key, _)| keys.contains(key));
    record.settings = kept;
    unwind(leaving, steps, declared, settings, file_keys)
}

fn unwind(
    leaving: &str,
    steps: BTreeMap<String, AppliedSetting>,
    declared: &mut BTreeMap<String, Declared>,
    settings: &Settings,
    file_keys: &BTreeSet<String>,
) -> Patch {
    let mut probe = settings.clone();
    let mut patch = Patch::new();
    for (key, step) in steps {
        if !SETTING_KEYS.contains(&key.as_str()) || file_keys.contains(&key) {
            continue;
        }
        let Some(now) = settings.get(&key) else {
            continue;
        };
        if same_value(&now, &step.value) {
            if probe.set(&key, &step.previous).is_ok() {
                put(&mut patch, &key, step.previous);
            }
            continue;
        }
        let stacked = declared.iter_mut().find_map(|(other, record)| {
            (other != leaving)
                .then(|| record.settings.get_mut(&key))
                .flatten()
                .filter(|above| same_value(&above.previous, &step.value))
        });
        if let Some(above) = stacked {
            above.previous = step.previous;
        }
    }
    patch
}
