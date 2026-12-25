use crate::common::World;
use ardia_state::actions::Action;
use ardia_state::ids::ProfileId;
use ardia_state::settings::SettingsMeta;
use ardia_state::windows::WindowKind;
use serde_json::json;

const FINDER: &str = "https://find.example/?q=rust%20book";

fn world_with_finder_in_work() -> (World, ProfileId) {
    let mut w = World::new();
    w.open();
    let work = w.create_profile("Work");
    w.set_setting(
        "extensionSearchEngines",
        json!([{
            "profile": work.as_str(), "extensionId": "aaa", "extensionName": "Finder",
            "name": "Finder", "keyword": "find", "url": "https://find.example/?q=%s",
            "isDefault": true,
        }]),
    );
    (w, work)
}

#[test]
fn an_extension_controls_search_only_in_the_profile_that_has_it() {
    let (w, work) = world_with_finder_in_work();
    let personal = w.default_profile();
    let window = w.state.window_order[0].clone();
    let private = ProfileId::incognito(&window, &work);

    for profile in [&work, &private] {
        assert_eq!(w.state.default_search_engine(profile).name, "Finder");
    }
    assert_eq!(w.state.default_search_engine(&personal).id, "google");
    assert!(w.state.controlling_search_extension(&personal).is_none());
    assert!(
        !w.state
            .search_engines(&personal)
            .iter()
            .any(|e| e.name == "Finder")
    );
}

#[test]
fn typed_words_search_with_the_engine_of_the_profile_that_opens_them() {
    let (mut w, work) = world_with_finder_in_work();
    let personal = w.default_profile();

    for (profile, uses_finder) in [(&work, true), (&personal, false)] {
        let window = w
            .act(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(profile.clone()),
                url: None,
                frame: None,
            })
            .window
            .expect("a window");
        w.open_tab(&window, "rust book");

        assert_eq!(w.active_url(&window) == FINDER, uses_finder, "{profile}");
    }
}

#[test]
fn deleting_a_profile_forgets_the_engines_its_extensions_added() {
    let (mut w, work) = world_with_finder_in_work();

    w.act(Action::DeleteProfile { profile: work });

    assert!(w.state.settings.extension_search_engines.is_empty());
}

#[test]
fn moving_a_profile_to_other_data_forgets_the_engines_its_extensions_added() {
    let (mut w, work) = world_with_finder_in_work();
    let personal = w.default_profile();
    let share = Action::ShareProfileData {
        profile: work.clone(),
        with: personal,
    };

    w.act(share.clone());
    assert!(w.state.settings.extension_search_engines.is_empty());
    assert_eq!(w.state.default_search_engine(&work).id, "google");

    w.set_setting(
        "extensionSearchEngines",
        json!([{
            "profile": work.as_str(), "extensionId": "bbb", "extensionName": "Seeker",
            "name": "Seeker", "keyword": "seek", "url": "https://seek.example/?q=%s",
            "isDefault": true,
        }]),
    );
    w.act(share);
    assert_eq!(w.state.default_search_engine(&work).name, "Seeker");
}

#[test]
fn picking_an_extensions_engine_keeps_other_profiles_on_their_last_choice() {
    let (mut w, work) = world_with_finder_in_work();
    let personal = w.default_profile();
    let mut finder = w.state.settings.extension_search_engines.clone();
    finder[0].is_default = false;
    w.set_setting("extensionSearchEngines", json!(finder));
    w.set_setting("searchEngine", json!("duckduckgo"));

    for id in ["extension:aaa", "extension:bbb", "extension:aaa"] {
        w.set_setting("searchEngine", json!(id));
        assert_eq!(w.state.default_search_engine(&personal).id, "duckduckgo");
    }
    assert_eq!(w.state.default_search_engine(&work).name, "Finder");

    let saved = serde_json::to_value(&*w.state.settings_meta).unwrap();
    assert_eq!(
        SettingsMeta::from_value(Some(&saved)).engine_before_extension,
        Some("duckduckgo".into())
    );

    w.set_setting("searchEngine", json!("kagi"));
    assert_eq!(w.state.default_search_engine(&personal).id, "kagi");
}
