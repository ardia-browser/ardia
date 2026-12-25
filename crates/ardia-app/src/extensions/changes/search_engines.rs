use std::time::Duration;

use ardia_engine::Services;
use ardia_state::downloads::engine_profile_of_folder;
use ardia_state::omnibox::engines::ExtensionSearchEngine;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, ProfileId};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;
use crate::reconcile::canonical_profile_folder;

const AFTER_CHANGE: Duration = Duration::from_millis(400);
const AFTER_LAUNCH: Duration = Duration::from_secs(3);

impl AppCoordinator {
    pub(crate) fn extension_search_engines_changed(&self, profile_filter: Option<&str>) {
        let state = self.store().snapshot();
        let source = profile_filter.map(engine_profile_of_folder);

        for profile in state.profiles.keys() {
            let folder = canonical_profile_folder(&state, profile);

            if source.is_none_or(|source| source == engine_profile_of_folder(&folder)) {
                self.read_search_engines_after(profile, AFTER_CHANGE);
            }
        }
    }

    pub(crate) fn read_search_engines_at_launch(&self, profile: &ProfileId) {
        self.read_search_engines_after(profile, AFTER_LAUNCH);
    }

    fn read_search_engines_after(&self, profile: &ProfileId, delay: Duration) {
        if profile.is_incognito() || self.bridge.lock().profiles.engine_of(profile).is_none() {
            return;
        }
        let target = profile.clone();

        if !self.later_under(
            "ardia-extension-search-engines",
            crate::counted::token(),
            delay,
            move |me| me.read_search_engines(&target),
        ) {
            self.read_search_engines(profile);
        }
    }

    fn read_search_engines(&self, profile: &ProfileId) {
        if self.bridge.lock().profiles.engine_of(profile).is_none() {
            return;
        }
        let (Some(engine), Some(dir)) = (self.engine(), self.service_profile_dir(profile)) else {
            return;
        };
        let expected_folder = canonical_profile_folder(&self.store().snapshot(), profile);
        let (expected_generation, read) = {
            let mut bridge = self.bridge.lock();
            let latest = bridge
                .search_engine_reads
                .entry(profile.clone())
                .or_default();
            *latest += 1;
            let read = *latest;
            (bridge.profile_generation(profile), read)
        };
        let reply = Services::new(engine.as_ref(), &dir).search().engines();
        let me = self.weak();
        let profile = profile.clone();

        self.spawn(async move {
            let listed = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            let state = me.store().snapshot();
            let latest = me.bridge.lock().search_engine_reads.get(&profile).copied();

            if latest != Some(read)
                || !state.profiles.contains_key(&profile)
                || canonical_profile_folder(&state, &profile) != expected_folder
                || me.bridge.lock().profile_generation(&profile) != expected_generation
            {
                return;
            }

            match listed.map(|value| extension_engines(&profile, &value)) {
                Ok(Some(engines)) => me.save_search_engines(&profile, engines),
                Ok(None) => log::warn!("the search engines of {profile} came back unreadable"),
                Err(problem) => {
                    log::warn!("the search engines of {profile} didn't load: {problem}");
                }
            }
        });
    }

    fn save_search_engines(&self, profile: &ProfileId, engines: Vec<ExtensionSearchEngine>) {
        let state = self.store().snapshot();
        let saved = &state.settings.extension_search_engines;
        let replaced = |e: &&ExtensionSearchEngine| {
            e.profile == profile.as_str() || state.profile(&e.profile).is_none()
        };

        if saved.iter().filter(replaced).eq(&engines) {
            return;
        }
        let next: Vec<_> = saved
            .iter()
            .filter(|e| !replaced(e))
            .cloned()
            .chain(engines)
            .collect();

        let _ = self.dispatch_action(Action::UpdateSettings {
            patch: SettingsPatch::new().set("extensionSearchEngines", json!(next)),
            from_sync: false,
        });
    }
}

fn extension_engines(profile: &ProfileId, listed: &Value) -> Option<Vec<ExtensionSearchEngine>> {
    let mut engines: Vec<ExtensionSearchEngine> = Vec::new();

    for listed in listed.get("engines")?.as_array()? {
        let Some(engine) = extension_engine(profile, listed) else {
            continue;
        };

        if !engines
            .iter()
            .any(|e| e.extension_id == engine.extension_id)
        {
            engines.push(engine);
        }
    }

    Some(engines)
}

fn extension_engine(profile: &ProfileId, listed: &Value) -> Option<ExtensionSearchEngine> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let extension = listed.get("extension")?;
    let extension_id = text(extension, "id");
    let url = without_placeholders(&text(listed, "url"));

    if extension_id.is_empty()
        || listed["isOmniboxExtension"].as_bool() == Some(true)
        || !url.contains("%s")
    {
        return None;
    }
    let extension_name = text(extension, "name");
    let name = Some(text(listed, "name"))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| extension_name.clone());

    Some(ExtensionSearchEngine {
        profile: profile.to_string(),
        extension_id,
        extension_name,
        name,
        keyword: text(listed, "keyword"),
        url,
        suggest_url: Some(without_placeholders(&text(listed, "suggestionsUrl")))
            .filter(|url| url.contains("%s")),
        is_default: listed["default"].as_bool() == Some(true),
    })
}

fn without_placeholders(url: &str) -> String {
    let mut kept = String::with_capacity(url.len());
    let mut rest = url;

    while let Some(open) = rest.find('{') {
        let (before, tail) = rest.split_at(open);
        kept.push_str(before);
        let inner = &tail[1..];

        match inner.find(['{', '}', '%']) {
            Some(end) if inner[end..].starts_with('}') => rest = &inner[end + 1..],
            _ => {
                kept.push('{');
                rest = inner;
            }
        }
    }
    kept.push_str(rest);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_engines_an_extension_adds_to_the_address_bar_are_kept() {
        let profile = ProfileId::new("work");
        let listed = json!({ "engines": [
            { "name": "Google", "keyword": "google.com", "url": "https://google.com/?q=%s", "default": false },
            { "name": "", "keyword": "find", "url": "https://find.example/?q=%s&{google:RLZ}x=1",
              "suggestionsUrl": "https://find.example/suggest", "default": true, "isOmniboxExtension": false,
              "extension": { "id": "aaa", "name": "Finder" } },
            { "name": "Again", "keyword": "again", "url": "https://again.example/?q=%s",
              "extension": { "id": "aaa", "name": "Finder" } },
            { "name": "Notes", "keyword": "n", "url": "chrome-extension://bbb/?q=%s", "isOmniboxExtension": true,
              "extension": { "id": "bbb", "name": "Notes" } },
            { "name": "Fixed", "keyword": "f", "url": "https://fixed.example/",
              "extension": { "id": "ccc", "name": "Fixed" } }
        ] });

        assert_eq!(
            extension_engines(&profile, &listed),
            Some(vec![ExtensionSearchEngine {
                profile: "work".into(),
                extension_id: "aaa".into(),
                extension_name: "Finder".into(),
                name: "Finder".into(),
                keyword: "find".into(),
                url: "https://find.example/?q=%s&x=1".into(),
                suggest_url: None,
                is_default: true,
            }])
        );
        assert_eq!(extension_engines(&profile, &json!({})), None);
    }

    #[test]
    fn only_closed_placeholders_are_removed() {
        assert_eq!(without_placeholders("a{b}c{%s}d{e"), "ac{%s}d{e");
        assert_eq!(without_placeholders("{a{b}%s"), "{a%s");
    }
}
