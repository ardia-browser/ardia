use super::*;
use state::actions::{NewTab, ProfilePatch};
use state::model::TabPin;
use state::pin_share::holder_of;
use state::windows::WindowKind;

#[test]
fn a_search_typed_in_a_shared_top_app_asks_about_the_page_that_opens() {
    for shown in [false, true] {
        search_typed_in_a_copy(shown);
    }
}

fn search_typed_in_a_copy(shown: bool) {
    let _scope = ControlScope::isolated();
    let f = Fixture::new("shared-top-app");
    let now = Instant::now();
    f.app.set_clock(move || now);
    f.subscribe(json!([]));
    let act = |action: Action| {
        let outcome = f.app.dispatch_action(action).expect("done");
        f.pump();
        outcome
    };

    let personal = f.app.store().snapshot().last_active_profile();
    let window = f.app.store().snapshot().window_order[0].clone();
    let work = act(Action::CreateProfile {
        name: "Work".into(),
        color: None,
        icon: None,
    })
    .profile
    .unwrap();
    act(Action::ShareProfileData {
        profile: work.clone(),
        with: personal.clone(),
    });
    for profile in [&personal, &work] {
        act(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                share_top_apps: Some(true),
                ..ProfilePatch::default()
            },
        });
    }

    let holder = act(Action::NewTab {
        window: window.clone(),
        tab: NewTab {
            url: Some("https://app.example/".into()),
            ..NewTab::default()
        },
    })
    .tab
    .unwrap();
    act(Action::PinTabs {
        tabs: vec![holder.clone()],
        pin: Some(TabPin::TILE),
    });
    act(Action::OpenWindow {
        kind: WindowKind::Main,
        profile: Some(work.clone()),
        url: Some("https://work.example/".into()),
        frame: None,
    });
    let state = f.app.store().snapshot();
    let copy = state
        .tabs
        .values()
        .find(|t| t.profile_id == work && t.is_pinned())
        .expect("a copy in Work")
        .id
        .clone();

    if shown {
        act(Action::ActivateTab { tab: copy.clone() });
    }
    let state = f.app.store().snapshot();
    let active = state.windows[&window].active_tab();
    assert_eq!(active == Some(&copy), shown);
    assert_eq!(holder_of(&state, &copy).map(|t| &t.id), Some(&holder));

    f.settings(SettingsPatch::new().set(
        "extensionSearchEngines",
        json!([{
            "profile": personal.as_str(), "extensionId": "aaa", "extensionName": "Finder",
            "name": "Finder", "keyword": "find",
            "url": "https://ask.test/find?q=%s", "isDefault": true,
        }]),
    ));

    f.app
        .dispatch_action(Action::Navigate {
            tab: copy,
            input: "rust book".into(),
        })
        .expect("typed");
    f.wait_for(Duration::from_secs(3), |_| !f.decides().is_empty());

    let decides = f.decides();
    assert_eq!(decides.len(), 1, "shown={shown}: {decides:?}");
    assert_eq!(
        decides[0]["data"]["url"], "https://ask.test/find",
        "shown={shown}"
    );

    crate::control_decide::answer(
        f.connection,
        &json!({"decide": decides[0]["decide"], "answer": null}),
    )
    .expect("answered");
    f.pump();

    let tab = f.app.store().snapshot().tabs[&holder].clone();
    assert_eq!(
        tab.live.navigation.clone().unwrap_or(tab.url.clone()),
        "https://ask.test/find?q=rust%20book",
        "shown={shown}"
    );
    assert_eq!(f.decides().len(), 1);
}
