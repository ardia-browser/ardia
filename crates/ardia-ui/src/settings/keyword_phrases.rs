use std::collections::HashMap;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("keyword_phrases.json");

fn table() -> &'static HashMap<String, Vec<String>> {
    static TABLE: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(SOURCE).unwrap_or_default())
}

pub fn phrases(id: &str) -> Option<&'static [String]> {
    table().get(id).map(Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_keep_the_old_keyword_lists() {
        assert_eq!(
            phrases("general.defaultBrowser"),
            Some(&["default", "set as default", "links"].map(String::from)[..])
        );
        assert_eq!(
            phrases("general.language").and_then(|list| list.last()),
            Some(&"中文".to_owned())
        );
        assert!(phrases("nope").is_none());
        assert!(table().len() > 150);
        assert!(table().values().map(Vec::len).sum::<usize>() > 1400);
    }

    #[test]
    fn every_id_is_listed_once_and_has_phrases() {
        for (id, list) in table() {
            assert_eq!(SOURCE.matches(&format!("\"{id}\":")).count(), 1, "{id}");
            assert!(
                !list.is_empty() && list.iter().all(|phrase| !phrase.trim().is_empty()),
                "{id}"
            );
        }
    }
}
