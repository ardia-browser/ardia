use super::*;

fn extension(id: &str, version: &str, hosts: &[&str]) -> WebExtension {
    WebExtension {
        id: id.into(),
        version: version.into(),
        folder: PathBuf::from(format!("/profile/Extensions/{id}/{version}_0")),
        apis: BTreeSet::from(["storage".to_owned()]),
        hosts: hosts.iter().map(|host| (*host).to_owned()).collect(),
    }
}

fn applied(
    mut loaded: BTreeMap<String, WebExtension>,
    change: Change,
) -> BTreeMap<String, WebExtension> {
    for id in &change.unload {
        assert!(loaded.remove(id).is_some(), "{id} wasn't loaded");
    }
    for next in change.load {
        assert!(
            loaded.insert(next.id.clone(), next).is_none(),
            "loaded twice"
        );
    }
    for next in change.regrant {
        assert!(
            loaded.insert(next.id.clone(), next).is_some(),
            "wasn't loaded"
        );
    }
    loaded
}

#[test]
fn only_wider_site_access_changes_grants_without_a_reload() {
    let one = extension("speed", "1", &["https://a.example/*"]);
    let two = extension(
        "speed",
        "1",
        &["https://a.example/*", "https://b.example/*"],
    );
    let loaded = |held: &WebExtension| BTreeMap::from([("speed".to_owned(), held.clone())]);
    assert_eq!(
        change(&loaded(&one), std::slice::from_ref(&two)),
        Change {
            regrant: vec![two.clone()],
            ..Change::default()
        }
    );
    assert_eq!(
        change(&loaded(&two), std::slice::from_ref(&one)),
        Change {
            unload: vec!["speed".into()],
            load: vec![one],
            ..Change::default()
        }
    );
}

#[test]
fn an_update_unloads_the_old_version_first() {
    let loaded = BTreeMap::from([("speed".to_owned(), extension("speed", "1", &[]))]);
    let updated = extension("speed", "2", &[]);
    assert_eq!(
        change(&loaded, std::slice::from_ref(&updated)),
        Change {
            unload: vec!["speed".into()],
            load: vec![updated],
            ..Change::default()
        }
    );
}

#[test]
fn every_step_between_small_sets_reaches_exactly_what_is_wanted() {
    let mut choices: Vec<Vec<WebExtension>> = vec![Vec::new()];
    for id in ["a", "b"] {
        let kinds = [
            None,
            Some(extension(id, "1", &[])),
            Some(extension(id, "1", &["https://x.example/*"])),
            Some(extension(id, "2", &[])),
        ];
        choices = choices
            .iter()
            .flat_map(|set| {
                kinds.iter().map(move |kind| {
                    let mut next = set.clone();
                    next.extend(kind.clone());
                    next
                })
            })
            .collect();
    }
    assert_eq!(choices.len(), 16);
    let keyed = |set: &[WebExtension]| -> BTreeMap<String, WebExtension> {
        set.iter().map(|e| (e.id.clone(), e.clone())).collect()
    };
    for from in &choices {
        for to in &choices {
            let step = change(&keyed(from), to);
            assert_eq!(applied(keyed(from), step), keyed(to));
        }
        assert_eq!(change(&keyed(from), from), Change::default());
    }
}
