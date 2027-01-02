use super::Settings;
use crate::json::Fields;
use crate::omnibox::engines::{CustomSearchEngine, custom_engines_from};
use crate::omnibox::site_search::{CustomSiteSearch, readable_site_searches};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

pub type KeptRows = IndexMap<&'static str, Vec<Value>>;

const ENGINES: &str = "customSearchEngines";
const SITES: &str = "customSiteSearches";

fn rows<'a>(fields: &'a Fields, key: &str) -> &'a [Value] {
    fields
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

impl Settings {
    pub(super) fn read_search_lists(&mut self, fields: &Fields) {
        let stored = rows(fields, ENGINES);
        let engines: Vec<Option<CustomSearchEngine>> = stored
            .iter()
            .map(|row| custom_engines_from(&[CustomSearchEngine::deserialize(row).ok()?]).pop())
            .collect();
        self.keep_rows(ENGINES, stored, engines.iter().map(Option::is_some));
        self.custom_search_engines = engines.into_iter().flatten().collect();

        let stored = rows(fields, SITES);
        let parsed = stored
            .iter()
            .map(|row| CustomSiteSearch::deserialize(row).ok());
        let sites: Vec<_> = readable_site_searches(parsed).collect();
        self.custom_site_searches = sites.iter().map(|(_, site)| site.clone()).collect();
        self.keep_site_shortcuts_off_engines();
        let mut shown = vec![false; stored.len()];
        for (index, site) in sites {
            shown[index] = self.custom_site_searches.contains(&site);
        }
        self.keep_rows(SITES, stored, shown);
    }

    fn keep_rows(
        &mut self,
        key: &'static str,
        stored: &[Value],
        shown: impl IntoIterator<Item = bool>,
    ) {
        let kept: Vec<Value> = stored
            .iter()
            .zip(shown)
            .filter(|(_, shown)| !shown)
            .map(|(row, _)| row.clone())
            .collect();
        if !kept.is_empty() {
            self.kept_rows.insert(key, kept);
        }
    }

    pub fn to_value(&self) -> Value {
        let mut fields = self.to_fields();
        for (key, value) in &mut fields {
            *value = self.with_kept_rows(key, value.take());
        }
        Value::Object(fields)
    }

    pub(super) fn with_kept_rows(&self, key: &str, mut value: Value) -> Value {
        if let (Value::Array(rows), Some(kept)) = (&mut value, self.kept_rows.get(key)) {
            rows.extend_from_slice(kept);
        }
        value
    }
}
