use std::collections::{BTreeMap, HashSet};

use crate::archive::AutoArchiveInterval;

use super::{
    EntryList, Kind, LONGEST_SITE_SEARCHES, SettingError, SettingKey, SettingValue, Settings,
    clamp_number, engine_id, format_number, host_key, keyboard_heights, language_code,
    stored_search_engines,
};

#[test]
fn every_key_is_unique_round_trips_and_default_validates() {
    let mut seen = HashSet::new();
    let defaults = Settings::default();
    let all = defaults.all();
    assert_eq!(all.len(), SettingKey::ALL.len());
    for (key, value, explicit) in all {
        assert!(seen.insert(key.key()), "{}", key.key());
        assert_eq!(SettingKey::from_key(key.key()), Some(key));
        assert!(!explicit, "{}", key.key());
        assert_eq!(value, key.default_value(), "{}", key.key());
        let stored = key.validate(&value).unwrap();
        if let Some(raw) = stored {
            assert_eq!(key.parse(&raw), Some(value), "{}", key.key());
        } else {
            assert_eq!(value, SettingValue::Unset, "{}", key.key());
        }
    }
    assert_eq!(SettingKey::from_key("unknown.key"), None);
}

#[test]
fn auto_archive_uses_shared_archive_intervals() {
    assert_eq!(
        Settings::default().get(SettingKey::AutoArchiveInterval),
        SettingValue::Text(AutoArchiveInterval::Never.key().into())
    );
    for interval in AutoArchiveInterval::ALL {
        assert_eq!(
            SettingKey::AutoArchiveInterval.parse(interval.key()),
            Some(SettingValue::Text(interval.key().into()))
        );
    }
    assert_eq!(SettingKey::AutoArchiveInterval.parse("twoDays"), None);
}

#[test]
fn numbers_are_clamped_stepped_and_formatted() {
    assert_eq!(clamp_number(99.0, 0.0, 24.0, 1.0), 24.0);
    assert_eq!(clamp_number(-5.0, 0.0, 24.0, 1.0), 0.0);
    assert_eq!(clamp_number(0.333, 0.0, 1.0, 0.01), 0.33);
    assert_eq!(clamp_number(1.23, 0.5, 3.0, 0.0), 1.23);
    assert_eq!(format_number(16.0), "16");
    assert_eq!(format_number(0.1 + 0.2), "0.3");

    assert_eq!(
        SettingKey::PageCornerRadius.parse("99"),
        Some(SettingValue::Number(24.0))
    );
    assert_eq!(
        SettingKey::PageCornerRadius.parse("-4"),
        Some(SettingValue::Number(0.0))
    );
    assert_eq!(
        SettingKey::GlassClarity.parse("0.333"),
        Some(SettingValue::Number(0.33))
    );
    assert_eq!(
        SettingKey::TalkToMeSpeed.parse("1.24"),
        Some(SettingValue::Number(1.25))
    );
    assert_eq!(SettingKey::GlassClarity.parse("NaN"), None);
    assert_eq!(SettingKey::GlassClarity.parse("inf"), None);
    assert_eq!(SettingKey::ReaderSizeStep.parse("1e3"), None);
    assert_eq!(SettingKey::ReaderSizeStep.parse(""), None);
    assert_eq!(
        SettingKey::GlassClarity.validate(&SettingValue::Number(f64::NAN)),
        Err(SettingError::InvalidNumber)
    );
    assert_eq!(
        SettingKey::GlassClarity.validate(&SettingValue::Number(f64::INFINITY)),
        Err(SettingError::InvalidNumber)
    );
    assert_eq!(
        SettingError::InvalidNumber.to_string(),
        "invalid setting number"
    );
    assert_eq!(
        SettingError::InvalidValue.to_string(),
        "invalid setting value"
    );
}

#[test]
fn invalid_values_are_refused() {
    let mut settings = Settings::default();
    assert_eq!(
        settings.set(
            SettingKey::NightShade,
            &SettingValue::Text("sometimes".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::SearchSuggestions,
            &SettingValue::Text("yes".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::CustomTheme,
            &SettingValue::Text("{bad json".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::TalkToMeVoice,
            &SettingValue::Text("bad\0voice".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::TalkToMeVoice,
            &SettingValue::Text("a".repeat(65))
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::KeyboardHeights,
            &SettingValue::Text("1x1=1;2x2=2;3x3=3;4x4=4;5x5=5".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings.set(
            SettingKey::BlockingExemptHosts,
            &SettingValue::Text("[\"a\u{0}\"]".into())
        ),
        Err(SettingError::InvalidValue)
    );
    assert_eq!(
        settings
            .set(
                SettingKey::KeyboardHeights,
                &SettingValue::Text("390x844=336".into())
            )
            .unwrap()
            .as_deref(),
        Some("390x844=336")
    );
}

#[test]
fn list_and_pattern_validators_enforce_bounds_and_syntax() {
    assert!(keyboard_heights(""));
    assert!(keyboard_heights("390x844=336;430x932=346"));
    assert!(!keyboard_heights("390x844"));
    assert!(!keyboard_heights("390=336"));
    assert!(!keyboard_heights("39000x844=336"));
    assert!(!keyboard_heights("390x844=abc"));

    let hosts = |raw: &str| SettingKey::BlockingExemptHosts.parse(raw).is_some();
    assert!(hosts("[]"));
    assert!(hosts(r#"["example.com","sub.example.com"]"#));
    assert!(!hosts(r#"[""]"#));
    assert!(!hosts(&format!(r#"["{}"]"#, "a".repeat(254))));
    assert!(!hosts("not-json"));

    let ids = |raw: &str| SettingKey::FilterSelection.parse(raw).is_some();
    assert!(ids("[]"));
    assert!(ids(r#"["easylist","ublock-filters"]"#));
    assert!(!ids(r#"[""]"#));
    assert!(!ids(r#"["bad\u0000id"]"#));
    assert!(!ids(&format!(r#"["{}"]"#, "a".repeat(129))));

    assert!(engine_id("google"));
    assert!(engine_id("duckduckgo-1"));
    assert!(!engine_id(""));
    assert!(!engine_id("bad\nengine"));
    assert!(!engine_id(&"a".repeat(129)));

    assert!(language_code("en"));
    assert!(language_code("zh-Hans-CN"));
    assert!(!language_code("e"));
    assert!(!language_code("a".repeat(17).as_str()));
    assert!(!language_code("en_US"));
}

#[test]
fn adaptive_dark_sites_only_take_clean_sites_and_site_searches_only_a_list() {
    assert_eq!(
        SettingKey::AdaptiveDarkSites.parse(r#"{"a.example":true,"b.example":false}"#),
        Some(SettingValue::Text(
            r#"{"a.example":true,"b.example":false}"#.into()
        ))
    );
    assert_eq!(
        SettingKey::AdaptiveDarkSites.parse(r#"{"A.example":true}"#),
        None
    );
    assert_eq!(SettingKey::AdaptiveDarkSites.parse(r#"{"a b":true}"#), None);
    assert_eq!(
        SettingKey::AdaptiveDarkSites.parse(r#"{"a.example":1}"#),
        None
    );

    let good = r#"[{"id":"s1","name":"Docs","keyword":"docs","url":"https://docs.example/?q=%s"}]"#;
    assert!(SettingKey::CustomSiteSearches.parse(good).is_some());
    assert_eq!(SettingKey::CustomSiteSearches.parse("{}"), None);
    let script = good.replace("https://docs.example/?q=%s", "javascript:%s");
    let mixed = format!(
        "[{},{}]",
        &good[1..good.len() - 1],
        &script[1..script.len() - 1]
    );
    assert!(SettingKey::CustomSearchEngines.parse(&mixed).is_some());
    let (engines, unreadable) = stored_search_engines(&mixed);
    assert_eq!(engines[0].url, "https://docs.example/?q=%s");
    assert_eq!((engines.len(), unreadable.len()), (1, 1));
    assert_eq!(SettingKey::CustomSearchEngines.parse("{}"), None);
    assert_eq!(
        SettingKey::CustomSiteSearches
            .parse(&format!("[{}]", " ".repeat(LONGEST_SITE_SEARCHES - 1))),
        None
    );
}

#[test]
fn site_searches_over_the_visible_limit_survive_a_removal() {
    use omnibox::site_search::MAX_CUSTOM_SITE_SEARCHES;

    let entries: Vec<_> = (0..=MAX_CUSTOM_SITE_SEARCHES)
        .map(|i| format!(r#"{{"id":"s{i}","name":"Docs","keyword":"docs{i}","url":"https://docs.example/?q=%s"}}"#))
        .collect();
    let raw = format!("[null,{}]", entries.join(","));
    let stored = super::StoredSiteSearches::read(&raw).unwrap();
    let sites = stored.sites();
    assert_eq!(sites.len(), MAX_CUSTOM_SITE_SEARCHES);
    let saved = stored.saving(&sites[1..]).unwrap();
    assert_eq!(saved, format!("[null,{}]", entries[1..].join(",")));
    let next = super::StoredSiteSearches::read(&saved).unwrap().sites();
    assert_eq!(next.len(), MAX_CUSTOM_SITE_SEARCHES);
    assert_eq!(
        next.last().unwrap().id,
        format!("s{MAX_CUSTOM_SITE_SEARCHES}")
    );
}

#[test]
fn duplicate_site_search_copies_with_the_same_id_are_dropped_on_save() {
    use omnibox::site_search::{CustomSiteSearch, MAX_CUSTOM_SITE_SEARCHES};

    let docs = r#"{"id":"s1","name":"Docs","keyword":"docs","url":"https://docs.example/?q=%s"}"#;
    let docs_padded =
        r#"{"id":" s1 ","name":"Docs","keyword":"docs","url":"https://docs.example/?q=%s"}"#;
    let wiki = r#"{"id":"s2","name":"Wiki","keyword":"wiki","url":"https://wiki.example/?q=%s"}"#;
    let alt_docs =
        r#"{"id":"s3","name":"AltDocs","keyword":"docs","url":"https://alt.example/?q=%s"}"#;
    let unreadable_same_id = r#"{"id":"s1","name":"Future","keyword":"docs","url":"future:%s"}"#;

    let raw = format!("[{docs},{wiki},{docs_padded}]");
    let stored = super::StoredSiteSearches::read(&raw).unwrap();
    let sites = stored.sites();
    assert_eq!(sites.len(), 2);
    let saved = stored.saving(&sites[1..]).unwrap();
    assert_eq!(saved, format!("[{wiki}]"));
    let reloaded = super::StoredSiteSearches::read(&saved).unwrap().sites();
    assert_eq!(reloaded, sites[1..]);

    let stored = super::StoredSiteSearches::read(&raw).unwrap();
    let mut edited = stored.sites();
    edited[0].name = "Manual".into();
    let saved = stored.saving(&edited).unwrap();
    let reloaded = super::StoredSiteSearches::read(&saved).unwrap().sites();
    assert_eq!(reloaded, edited);
    let saved_entries: Vec<serde_json::Value> = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved_entries.len(), 2);

    let raw_same_shortcut = format!("[{docs},{wiki},{alt_docs}]");
    let stored = super::StoredSiteSearches::read(&raw_same_shortcut).unwrap();
    let sites = stored.sites();
    let saved = stored.saving(&sites[1..]).unwrap();
    assert_eq!(saved, format!("[{wiki},{alt_docs}]"));

    let raw_unreadable = format!("[{docs},{wiki},{unreadable_same_id}]");
    let stored = super::StoredSiteSearches::read(&raw_unreadable).unwrap();
    let sites = stored.sites();
    let saved = stored.saving(&sites[1..]).unwrap();
    assert_eq!(saved, format!("[{wiki},{unreadable_same_id}]"));

    let entries: Vec<_> = (0..=MAX_CUSTOM_SITE_SEARCHES)
        .map(|i| {
            format!(
                r#"{{"id":"s{i}","name":"Docs","keyword":"docs{i}","url":"https://docs.example/?q=%s"}}"#
            )
        })
        .collect();
    let raw_overflow = format!("[{}]", entries.join(","));
    let stored = super::StoredSiteSearches::read(&raw_overflow).unwrap();
    let mut next_sites = stored.sites()[1..].to_vec();
    let added = CustomSiteSearch {
        id: format!("s{MAX_CUSTOM_SITE_SEARCHES}"),
        name: "Fresh".into(),
        keyword: "fresh".into(),
        url: "https://fresh.example/?q=%s".into(),
        brand_color: None,
    };
    next_sites.push(added.clone());
    let saved = stored.saving(&next_sites).unwrap();
    let saved_entries: Vec<serde_json::Value> = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved_entries.len(), MAX_CUSTOM_SITE_SEARCHES);
    let reloaded = super::StoredSiteSearches::read(&saved).unwrap().sites();
    assert_eq!(reloaded.last(), Some(&added));
}

#[test]
fn every_setting_that_holds_a_list_reads_it_entry_by_entry() {
    let whole: Vec<_> = SettingKey::ALL
        .iter()
        .filter(|key| matches!(key.kind(), super::Kind::Pattern(_)))
        .filter(|key| key.parse("[]").is_some() || key.parse("{}").is_some())
        .filter(|key| key.parse("not a list").is_none())
        .collect();
    assert_eq!(
        whole,
        [
            &SettingKey::CustomSearchEngines,
            &SettingKey::CustomSiteSearches
        ],
        "use Kind::Entries: one unreadable entry must not empty the list"
    );
}

#[test]
fn hosts_and_dark_pages_past_the_limit_stay_stored() {
    let sites: Vec<_> = (0..=10_000).map(|i| format!("s{i:05}.example")).collect();
    let all = serde_json::to_string(&sites).unwrap();
    let mut settings = Settings::from_pairs([("blocking.exemptHosts", &all)]);
    let key = SettingKey::BlockingExemptHosts;
    let shown = serde_json::to_string(&sites[..10_000]).unwrap();
    assert_eq!(settings.get(key), SettingValue::Text(shown));
    let fewer = serde_json::to_string(&sites[1..10_000]).unwrap();
    let saved = settings.set(key, &SettingValue::Text(fewer)).unwrap();
    assert_eq!(saved, serde_json::to_string(&sites[1..]).ok());
    for chosen in [&sites[1..], &sites[1..10_000]] {
        let chosen = serde_json::to_string(chosen).unwrap();
        let saved = settings.set(key, &SettingValue::Text(chosen.clone()));
        assert_eq!(saved, Ok(Some(chosen)));
    }

    let key = SettingKey::AdaptiveDarkSites;
    let choices = |sites: &[String]| {
        let on: BTreeMap<_, _> = sites.iter().map(|site| (site, true)).collect();
        serde_json::to_string(&on).unwrap()
    };
    let most = crate::adaptive_dark::MAX_SITES;
    let mut settings = Settings::from_pairs([(key.key(), choices(&sites[..=most]))]);
    assert_eq!(
        settings.get(key),
        SettingValue::Text(choices(&sites[..most]))
    );
    let fewer = SettingValue::Text(choices(&sites[1..most]));
    assert_eq!(
        settings.set(key, &fewer).unwrap(),
        Some(choices(&sites[1..=most]))
    );
    for chosen in [&sites[1..=most], &sites[1..most]] {
        let saved = settings.set(key, &SettingValue::Text(choices(chosen)));
        assert_eq!(saved, Ok(Some(choices(chosen))));
    }
}

#[test]
fn a_removed_entry_stays_gone_when_a_copy_was_stored_past_the_limit() {
    let mut checked = 0;
    for key in SettingKey::ALL {
        let Kind::Entries(EntryList::Texts { most, .. }) = key.kind() else {
            continue;
        };
        checked += 1;
        let entries: Vec<_> = (0..=most).map(|i| format!("s{i:05}")).collect();
        let list = |entries: &[String]| serde_json::to_string(entries).unwrap();
        let shown = list(&entries[..most]);
        let (removed, hidden) = (&entries[0], &entries[most]);
        let stored = format!(
            r#"{},null,"{removed}","{hidden}","{removed}"]"#,
            &shown[..shown.len() - 1]
        );
        let mut settings = Settings::from_pairs([(key.key(), &stored)]);
        assert_eq!(settings.get(*key), SettingValue::Text(shown));

        let fewer = list(&entries[1..most]);
        let saved = settings
            .set(*key, &SettingValue::Text(fewer.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(
            saved,
            format!(r#"{},null,"{hidden}"]"#, &fewer[..fewer.len() - 1])
        );
        assert_eq!(
            Settings::from_pairs([(key.key(), &saved)]).get(*key),
            SettingValue::Text(list(&entries[1..]))
        );

        let mut repeated = entries[..most].to_vec();
        repeated.push(removed.clone());
        assert_eq!(key.parse(&list(&repeated)), None);
    }
    assert_eq!(checked, 2);
}

fn site_spellings() -> BTreeMap<String, String> {
    serde_json::from_str(include_str!("../../tests/vectors/site-spellings.json")).unwrap()
}

#[test]
fn two_hosts_are_one_site_exactly_when_the_phones_say_so() {
    for (host, site) in site_spellings() {
        let key = if site.is_empty() { &host } else { &site };
        assert_eq!(host_key(&host).as_ref(), Some(key), "{host:?}");
    }
    for unreadable in ["", "www.example.com\n", &"a".repeat(254)] {
        assert_eq!(host_key(unreadable), None, "{unreadable:?}");
    }
}

#[test]
fn no_spelling_of_a_removed_site_comes_back_from_past_the_limit() {
    let key = SettingKey::BlockingExemptHosts;
    let others: Vec<_> = (0..9_999).map(|i| format!("s{i:05}.example")).collect();
    let sites = site_spellings();
    let site = |host: &String| match &sites[host] {
        site if site.is_empty() => host.clone(),
        site => site.clone(),
    };
    let spellings: Vec<String> = sites.keys().cloned().collect();
    let stored = |shown: &[String], kept: &[String]| {
        let list = |hosts: &[String]| {
            let text = serde_json::to_string(hosts).unwrap();
            text[1..text.len() - 1].to_owned()
        };
        let (shown, kept) = (list(shown), list(kept));
        format!(r#"[{shown},null,"www.example.com\n",{kept}]"#)
    };
    let without = SettingValue::Text(serde_json::to_string(&others).unwrap());
    for removed in &spellings {
        let with = [others.as_slice(), std::slice::from_ref(removed)].concat();
        let different = |host: &&String| site(host) != site(removed);
        let left: Vec<_> = spellings.iter().filter(different).cloned().collect();

        let mut settings = Settings::from_pairs([(key.key(), &stored(&with, &spellings))]);
        let with = SettingValue::Text(serde_json::to_string(&with).unwrap());
        assert_eq!(settings.get(key), with);
        let saved = settings.set(key, &without).unwrap();
        assert_eq!(saved, Some(stored(&others, &left)), "{removed:?}");
    }
}

#[test]
fn turning_a_site_on_and_off_drops_its_spellings_past_the_limit() {
    let key = SettingKey::BlockingExemptHosts;
    let mut hosts: Vec<_> = (0..10_000).map(|i| format!("s{i:05}.example")).collect();
    let text = |hosts: &[String]| serde_json::to_string(hosts).unwrap();
    let kept = ["www.example.com", "later.example"].map(str::to_owned);
    let all = [hosts.as_slice(), &kept].concat();
    let mut settings = Settings::from_pairs([(key.key(), text(&all))]);
    hosts[0] = "Example.com".into();
    for chosen in [&hosts[..], &hosts[1..]] {
        let saved = settings.set(key, &SettingValue::Text(text(chosen)));
        let expected = [chosen, &kept[1..]].concat();
        assert_eq!(saved, Ok(Some(text(&expected))));
    }
}

#[test]
fn filter_lists_whose_ids_differ_only_in_case_or_www_are_different() {
    let key = SettingKey::FilterSelection;
    let mut ids: Vec<_> = (0..1_000).map(|i| format!("f{i:04}")).collect();
    ids[0] = "easylist".into();
    let text = |ids: &[String]| serde_json::to_string(ids).unwrap();
    let kept = ["EasyList", "www.easylist"].map(str::to_owned);
    let all = [ids.as_slice(), &kept].concat();
    let mut settings = Settings::from_pairs([(key.key(), text(&all))]);
    let saved = settings.set(key, &SettingValue::Text(text(&ids[1..])));
    assert_eq!(saved, Ok(Some(text(&all[1..]))));
}

#[test]
fn removing_entries_drops_every_copy_and_nothing_else_from_any_short_list() {
    let list = EntryList::Texts {
        most: 2,
        key: |text| (!text.is_empty()).then(|| text.to_lowercase()),
    };
    let choices = [Some("a"), Some("A"), Some("b"), Some("c"), Some(""), None];
    for length in 0..=5 {
        for mut code in 0..choices.len().pow(length) {
            let stored: Vec<_> = (0..length)
                .map(|_| {
                    let choice = choices[code % choices.len()];
                    code /= choices.len();
                    choice
                })
                .collect();
            let raw = serde_json::to_string(&stored).unwrap();
            let (readable, kept) = list.load(&raw).unwrap();
            let readable: Vec<Option<&str>> = serde_json::from_str(&readable).unwrap();
            let holds = |entries: &[Option<&str>], site: &str| {
                let mut texts = entries.iter().flatten();
                texts.any(|text| text.eq_ignore_ascii_case(site))
            };
            let one = |site| vec![Some(site)];
            for removed in [vec![], one("a"), one("b"), one("c"), readable.clone()] {
                if removed.iter().flatten().any(|site| !holds(&readable, site)) {
                    continue;
                }
                let mut left = readable.clone();
                left.retain(|entry| !holds(&removed, entry.unwrap()));
                let chosen = serde_json::to_string(&left).unwrap();
                let saved = kept.clone().join_to(&chosen).unwrap();
                let saved: Vec<Option<&str>> = serde_json::from_str(&saved).unwrap();
                let unreadable = |entries: &[Option<&str>]| -> Vec<bool> {
                    entries
                        .iter()
                        .filter(|entry| entry.is_none_or(str::is_empty))
                        .map(Option::is_none)
                        .collect()
                };
                assert_eq!(unreadable(&saved), unreadable(&stored), "{raw} {removed:?}");
                for site in ["a", "b", "c"] {
                    assert_eq!(
                        holds(&saved, site),
                        holds(&stored, site) && !holds(&removed, site),
                        "{site} in {raw} without {removed:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn from_pairs_insert_loaded_and_unset_work_cleanly() {
    let mut settings = Settings::from_pairs([
        ("browsing.nightShade", "always"),
        ("browsing.pageCornerRadius", "99"),
        ("unknown.key", "ignored"),
        ("browsing.searchSuggestions", "not-a-bool"),
    ]);
    assert!(settings.is_explicit(SettingKey::NightShade));
    assert_eq!(
        settings.get(SettingKey::NightShade),
        SettingValue::Text("always".into())
    );
    assert_eq!(
        settings.get(SettingKey::PageCornerRadius),
        SettingValue::Number(24.0)
    );
    assert!(!settings.is_explicit(SettingKey::SearchSuggestions));
    assert_eq!(
        settings.get(SettingKey::SearchSuggestions),
        SettingValue::Bool(true)
    );

    assert!(settings.insert_loaded("browsing.searchSuggestions", "false"));
    assert!(!settings.insert_loaded("browsing.searchSuggestions", "nope"));
    assert!(!settings.insert_loaded("missing.key", "true"));
    assert_eq!(
        settings.get(SettingKey::SearchSuggestions),
        SettingValue::Bool(false)
    );
    assert_eq!(
        settings.get(SettingKey::SwitchToOpenTab),
        SettingValue::Bool(true)
    );
    assert!(settings.insert_loaded("browsing.switchToOpenTab", "false"));
    assert_eq!(
        settings.get(SettingKey::SwitchToOpenTab),
        SettingValue::Bool(false)
    );

    settings
        .set(SettingKey::NightShade, &SettingValue::Unset)
        .unwrap();
    assert!(!settings.is_explicit(SettingKey::NightShade));
    assert_eq!(
        settings.get(SettingKey::NightShade),
        SettingValue::Text("disabled".into())
    );
}
