use crate::ids::ProfileId;
use crate::omnibox::engines::{
    ExtensionSearchEngine, SearchEngine, all_engines, engine_by_id, extension_engine_id,
    is_extension_engine_id,
};

use super::BrowserState;

impl BrowserState {
    pub fn extension_search_engines(&self, profile: &ProfileId) -> Vec<ExtensionSearchEngine> {
        let owner = profile.suggestion_source();
        self.settings
            .extension_search_engines
            .iter()
            .filter(|e| e.profile == owner.as_str())
            .cloned()
            .collect()
    }

    pub fn controlling_search_extension(
        &self,
        profile: &ProfileId,
    ) -> Option<&ExtensionSearchEngine> {
        let owner = profile.suggestion_source();
        self.settings
            .extension_search_engines
            .iter()
            .find(|e| e.is_default && e.profile == owner.as_str())
    }

    pub fn search_engines(&self, profile: &ProfileId) -> Vec<SearchEngine> {
        all_engines(
            &self.settings.custom_search_engines,
            &self.extension_search_engines(profile),
            &self.settings.custom_search_url,
        )
    }

    pub fn default_search_engine(&self, profile: &ProfileId) -> SearchEngine {
        let engines = self.search_engines(profile);
        let controlling = self
            .controlling_search_extension(profile)
            .map(|e| extension_engine_id(&e.extension_id));
        match controlling {
            Some(id) => engine_by_id(&engines, &id),
            None => self.chosen_search_engine(&engines),
        }
    }

    pub fn chosen_search_engine(&self, engines: &[SearchEngine]) -> SearchEngine {
        let saved = &self.settings.search_engine;
        let missing = is_extension_engine_id(saved) && !engines.iter().any(|e| &e.id == saved);
        let chosen = self
            .settings_meta
            .engine_before_extension
            .as_ref()
            .filter(|_| missing)
            .unwrap_or(saved);

        engine_by_id(engines, chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnibox::engines::validate_engine;
    use crate::omnibox::site_search::{ScopeSources, keyword_scope};
    use crate::settings::{Settings, SettingsPatch};
    use serde_json::json;
    use std::sync::Arc;

    const TEMPLATE: &str = "https://docs.example/?q=%s";

    fn engine(keyword: &str, url: &str) -> serde_json::Value {
        json!([{ "id": "docs", "name": "Docs", "keyword": keyword, "url": url }])
    }

    #[test]
    fn saved_shortcuts_resolved_by_the_command_bar_are_taken_when_adding_or_editing() {
        let profile = ProfileId::default_profile();
        for saved in ["Docs", " Docs ", "\tDOCS\u{a0}"] {
            let settings = Settings::from_value(Some(&json!({
                "customSearchEngines": engine(saved, TEMPLATE)
            })));
            let state = BrowserState {
                settings: Arc::new(settings),
                ..BrowserState::default()
            };
            let engines = state.search_engines(&profile);
            let sources = ScopeSources {
                engines: &engines,
                custom_sites: &[],
                hosts: &[],
                hosts_sorted: false,
                providers: &[],
            };
            for typed in ["docs", " DoCs "] {
                let scope = keyword_scope(typed, &sources).expect("saved shortcut");
                assert_eq!(scope.engine_id.as_deref(), Some("docs"));
                for editing in [None, Some("another"), Some("docs")] {
                    let result = validate_engine("New", typed, TEMPLATE, &engines, editing);
                    assert_eq!(
                        result.is_ok(),
                        editing == Some("docs"),
                        "{saved:?} {typed:?} {editing:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn custom_default_survives_edits_and_reload_then_falls_back_on_removal() {
        let profile = ProfileId::default_profile();
        let fallback = BrowserState::default().default_search_engine(&profile);
        let updated = "https://new.example/find/%s?q=%s";
        let encoded = "C%2B%2B%20%26%20%25s%2F%C3%BC%3F%23";
        let add = SettingsPatch::new().set("customSearchEngines", engine("docs", TEMPLATE));
        let choose = SettingsPatch::new().set("searchEngine", "docs");
        let edit = SettingsPatch::new().set("customSearchEngines", engine("manual", updated));
        let remove = SettingsPatch::new().set("customSearchEngines", json!([]));
        for first_choice in [false, true] {
            let (first, second) = if first_choice {
                (&choose, &add)
            } else {
                (&add, &choose)
            };
            for origins in 0..16 {
                let mut state = BrowserState::default();
                for (step, patch) in [first, second, &edit, &remove].into_iter().enumerate() {
                    let settings = Arc::make_mut(&mut state.settings);
                    let report = settings.apply(
                        Arc::make_mut(&mut state.settings_meta),
                        patch,
                        origins & (1 << step) != 0,
                        false,
                    );
                    assert!(report.rejected.is_empty());
                    let reloaded = Settings::from_value(Some(&settings.to_value()));
                    assert_eq!(reloaded, *settings);
                    state.settings = Arc::new(reloaded);
                    let selected = state.default_search_engine(&profile);
                    let (id, keyword, template) = match step {
                        1 => ("docs", "docs", TEMPLATE),
                        2 => ("docs", "manual", updated),
                        _ => {
                            assert_eq!(selected, fallback);
                            continue;
                        }
                    };
                    assert_eq!(selected.id, id);
                    assert_eq!(selected.keyword, keyword);
                    assert_eq!(
                        selected.search_url(" C++ & %s/ü?# "),
                        template.replace("%s", encoded)
                    );
                }
            }
        }
    }
}
