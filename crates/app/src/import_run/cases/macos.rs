use crate::import_readers::SpaceSuggestion;
use crate::import_readers::fixture;
use crate::import_run::cases::{
    SentByProfile, apply, apply_counted, chrome, coordinator, coordinator_and_engine, map_by_owner,
    plan_for, profile_dirs, record_cookies, stage,
};
use crate::import_run::*;
use serde_json::{Value, json};
use std::sync::{Arc, atomic::AtomicBool};
use ui::host_data::{ImportBrowserProfile, ImportPlan, StageState};

#[test]
fn firefox_notes_the_container_and_private_cookies_it_left_behind() {
    let plan = plan_for(
        "firefox",
        "home/Library/Application Support/Firefox/Profiles/abcd1234.default-release",
        &["cookies"],
    );
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    assert!(
        read[0]
            .notes
            .contains(&"3 cookies from containers or private windows weren't imported.".to_owned()),
        "{:?}",
        read[0].notes
    );
}

fn zen_main(kinds: &[&str]) -> ImportPlan {
    let root = fixture("home/Library/Application Support/zen");
    let zen = crate::import::definition("zen").unwrap();
    let main = crate::import::firefox_profiles(zen, &root)
        .into_iter()
        .find(|p| p.is_default)
        .unwrap();
    ImportPlan {
        source_id: "zen".into(),
        source_name: "Zen".into(),
        profiles: vec![main],
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
        ..Default::default()
    }
}

#[test]
fn zen_with_every_space_unchecked_imports_no_space() {
    let mut plan = zen_main(&["tabs", "spaces", "pinnedTabs"]);
    plan.spaces_chosen = true;
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    assert!(
        read[0]
            .spaces
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zen_essentials_alone_still_come_over() {
    let plan = zen_main(&["favorites"]);
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    let app = coordinator(|_| {});
    let before = app.store().snapshot().profile_order.len();
    apply(&app, plan, read);
    let favorites = stage(&app, "favorites");
    assert!(favorites.done > 0, "{favorites:?}");
    assert_eq!(app.store().snapshot().profile_order.len(), before);
}

#[test]
fn undecryptable_secrets_fail_the_kind_or_leave_a_note() {
    use crate::import_readers::chromium_secrets::Outcome;
    let mut read = ReadProfile::default();
    let none: Outcome<u8> = Outcome {
        items: Vec::new(),
        undecryptable: 3,
    };
    assert!(read::chromium::decrypted(none, "password", "Chrome", &mut read).is_err());
    let some = Outcome {
        items: vec![1u8],
        undecryptable: 1,
    };
    assert_eq!(
        read::chromium::decrypted(some, "cookie", "Chrome", &mut read).unwrap(),
        vec![1]
    );
    assert_eq!(
        read.notes,
        vec!["1 cookie couldn't be decrypted.".to_owned()]
    );
    assert_eq!(read.secrets_left, 2);

    let secrets: Value =
        serde_json::from_slice(&std::fs::read(fixture("secrets.json")).unwrap()).unwrap();
    let key = crate::import_readers::chromium_secrets::derive_key(
        secrets["chromiumSafeStorageSecret"]
            .as_str()
            .unwrap()
            .as_bytes(),
    );
    let read = read_plan_with(
        &chrome(&["passwords"]),
        None,
        &AtomicBool::new(false),
        Some(key),
    )
    .unwrap();
    assert!(
        read[0]
            .notes
            .contains(&"1 password couldn't be decrypted.".to_owned()),
        "{:?}",
        read[0].notes
    );
}

#[test]
fn chrome_addresses_come_over_without_the_key_and_cards_with_it() {
    let landed = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let seen = Arc::clone(&landed);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_autofill_import", move |_, args| {
            let count = |key: &str| args[key].as_array().map_or(0, Vec::len);
            seen.lock().push((count("addresses"), count("cards")));
            Ok(json!({ "addresses": count("addresses"), "cards": count("cards") }))
        });
    });
    let mut plan = chrome(&["autofill"]);
    plan.without_key = true;
    assert!(!needs_unlock(&plan));
    assert!(needs_unlock(&chrome(&["autofill"])));
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    assert!(
        read[0].notes.iter().any(|n| n.contains("3 saved cards")),
        "{:?}",
        read[0].notes
    );
    apply(&app, plan, read);
    assert_eq!(*landed.lock(), vec![(3, 0)]);
    let progress = app.import_progress().unwrap();
    assert_eq!(progress.addresses, 3);
    assert_eq!(progress.stage("autofill").unwrap().done, 3);
}

#[test]
fn arc_on_duckduckgo_makes_it_the_search_engine_unless_one_was_chosen() {
    use ui::host_data::EngineChoice;
    let arc = || {
        plan_for(
            "arc",
            "home/Library/Application Support/Arc/User Data/Default",
            &["extensions"],
        )
    };
    let read =
        || read_plan_reading(&arc(), None, &AtomicBool::new(false), None, false, &|| None).unwrap();
    assert_eq!(
        read()[0].search_engine.as_ref().map(|e| e.name.as_str()),
        Some("DuckDuckGo")
    );
    let app = coordinator(|_| {});
    apply(&app, arc(), read());
    assert_eq!(app.store().snapshot().settings.search_engine, "duckduckgo");
    let notice = app.import_progress().unwrap().search_engine.unwrap();
    assert!(!notice.offered);
    assert_eq!(notice.name, "DuckDuckGo");

    let app = coordinator(|_| {});
    app.dispatch_quietly(state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new().set("searchEngine", "kagi"),
        from_sync: false,
    });
    apply(&app, arc(), read());
    assert_eq!(app.store().snapshot().settings.search_engine, "kagi");
    let notice = app.import_progress().unwrap().search_engine.unwrap();
    assert!(notice.offered);
    assert_eq!(notice.choice, EngineChoice::Known("duckduckgo".into()));
}

#[test]
fn cookies_count_what_the_engine_imported() {
    let _client = crate::telemetry::test_client::start_isolated(true);
    let on = telemetry::consent_now();
    telemetry::counts::take(on.as_ref());
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_cookies_import", |_, args| {
            let sent = args["cookies"].as_array().map_or(0, Vec::len);
            Ok(json!({ "imported": sent - 1, "rejected": 1, "existing": 0 }))
        });
    });
    let cookie = |name: &str| crate::import_readers::chromium_secrets::Cookie {
        domain: ".example.com".into(),
        name: name.into(),
        value: zeroize::Zeroizing::new("v".into()),
        path: "/".into(),
        created: None,
        expires: None,
        last_access: None,
        secure: true,
        http_only: false,
        same_site: "lax",
        priority: "medium",
        source_scheme: "secure",
        source_port: 443,
        partition: None,
    };
    let read = vec![ReadProfile {
        cookies: Some(Ok(vec![cookie("a"), cookie("b"), cookie("c")])),
        ..ReadProfile::default()
    }];
    apply_counted(&app, chrome(&["cookies"]), read, on.clone());
    assert_eq!(stage(&app, "cookies").done, 2);
    let taken = telemetry::counts::take(on.as_ref());
    assert_eq!(taken.get("import_cookies_rejected"), Some(&json!(1)));
}

#[test]
fn decrypted_cookies_reach_the_engine_only_through_a_secret_call() {
    let (app, mock) = coordinator_and_engine(|engine| {
        engine.set_service_handler("ac_cookies_import", |_, args| {
            let sent = args["cookies"].as_array().map_or(0, Vec::len);
            Ok(json!({ "imported": sent }))
        });
    });
    let read = vec![ReadProfile {
        cookies: Some(Ok(vec![crate::import_readers::chromium_secrets::Cookie {
            domain: ".example.com".into(),
            name: "session".into(),
            value: zeroize::Zeroizing::new("cookie-secret-value".into()),
            path: "/".into(),
            created: None,
            expires: None,
            last_access: None,
            secure: true,
            http_only: true,
            same_site: "lax",
            priority: "medium",
            source_scheme: "secure",
            source_port: 443,
            partition: None,
        }])),
        ..ReadProfile::default()
    }];
    apply(&app, chrome(&["cookies"]), read);
    assert_eq!(stage(&app, "cookies").done, 1);
    let sent: Vec<Value> = mock
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            engine::mock::MockCall::Service { name, args, .. } if name == "ac_cookies_import" => {
                Some(args)
            }
            _ => None,
        })
        .collect();
    assert_eq!(sent, vec![json!("<secret>")]);
}

struct ZenContainerImport {
    cookies: std::collections::BTreeMap<String, Vec<String>>,
    passwords: std::collections::BTreeMap<String, usize>,
    dirs: std::collections::BTreeMap<String, String>,
    chips_partition: Option<Value>,
    cookie_calls: Vec<Value>,
    cookies_stage: ui::host_data::ImportStage,
    passwords_stage: ui::host_data::ImportStage,
    notes: Vec<String>,
}

fn zen_containers_profile() -> ImportBrowserProfile {
    let root = fixture("home/Library/Application Support/zen");
    let zen = crate::import::definition("zen").unwrap();
    crate::import::firefox_profiles(zen, &root)
        .into_iter()
        .find(|p| p.id.contains("Containers"))
        .unwrap()
}

fn zen_containers_import(
    pick: impl FnOnce(&[SpaceSuggestion]) -> Option<Vec<String>>,
) -> ZenContainerImport {
    let boxes = zen_containers_profile();
    let spaces = crate::import_readers::zen::load(std::path::Path::new(&boxes.path), &boxes.id)
        .unwrap()
        .spaces;
    let mut plan = ImportPlan {
        source_id: "zen".into(),
        source_name: "Zen".into(),
        profiles: vec![boxes],
        kinds: ["tabs", "spaces", "pinnedTabs", "passwords", "cookies"]
            .iter()
            .map(|k| (*k).to_owned())
            .collect(),
        ..Default::default()
    };
    if let Some(chosen) = pick(&spaces) {
        plan.spaces = chosen;
        plan.spaces_chosen = true;
    }
    let cookies: SentByProfile = Arc::default();
    let passwords: SentByProfile = Arc::default();
    let chips_partition = Arc::new(parking_lot::Mutex::new(None::<Value>));
    let (sent_cookies, sent_passwords, seen_chips) = (
        Arc::clone(&cookies),
        Arc::clone(&passwords),
        Arc::clone(&chips_partition),
    );
    let (app, mock) = coordinator_and_engine(move |engine| {
        engine.set_service_handler("ac_cookies_import", move |dir, args| {
            let names = args["cookies"].as_array().map_or(&[][..], Vec::as_slice);
            for cookie in names {
                if cookie["name"].as_str() == Some("chips") {
                    *seen_chips.lock() = Some(cookie["partitionKey"].clone());
                }
            }
            sent_cookies
                .lock()
                .entry(dir.to_owned())
                .or_default()
                .extend(
                    names
                        .iter()
                        .map(|c| c["name"].as_str().unwrap_or_default().to_owned()),
                );
            Ok(json!({ "imported": names.len() }))
        });
        engine.set_service_handler("ac_passwords_add", move |dir, args| {
            sent_passwords
                .lock()
                .entry(dir.to_owned())
                .or_default()
                .push(args["origin"].as_str().unwrap_or_default().to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    let notes = read[0].notes.clone();
    apply(&app, plan, read);
    let dirs = profile_dirs(&app);
    let by_profile = map_by_owner(&app, std::mem::take(&mut *cookies.lock()));
    let password_counts: std::collections::BTreeMap<String, usize> =
        std::mem::take(&mut *passwords.lock())
            .into_iter()
            .map(|(dir, origins)| (dir, origins.len()))
            .collect();
    let saved = map_by_owner(&app, password_counts);
    let cookie_calls = mock
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            engine::mock::MockCall::Service { name, args, .. } if name == "ac_cookies_import" => {
                Some(args)
            }
            _ => None,
        })
        .collect();
    let chips_partition = chips_partition.lock().take();
    ZenContainerImport {
        cookies: by_profile,
        passwords: saved,
        dirs,
        chips_partition,
        cookie_calls,
        cookies_stage: stage(&app, "cookies"),
        passwords_stage: stage(&app, "passwords"),
        notes,
    }
}

#[test]
fn zen_container_cookies_land_in_the_profile_made_for_their_container() {
    let got = zen_containers_import(|_| None);
    assert_eq!(
        got.cookies,
        std::collections::BTreeMap::from([
            ("Bank".to_owned(), vec!["bank".to_owned()]),
            ("Home".to_owned(), vec!["home".to_owned()]),
            (
                "Work".to_owned(),
                vec!["work".to_owned(), "sso".to_owned(), "chips".to_owned()],
            ),
        ]),
        "the Personal container has no space, so its cookie stays behind"
    );
    assert_eq!(got.dirs.get("Side"), got.dirs.get("Home"));
    assert!(got.dirs.contains_key("Home"));
    assert_ne!(got.dirs["Home"], got.dirs["Work"]);
    assert_ne!(got.dirs["Home"], got.dirs["Bank"]);
    assert_ne!(got.dirs["Work"], got.dirs["Bank"]);
    assert_eq!(
        got.passwords,
        std::collections::BTreeMap::from([
            ("Bank".to_owned(), 4),
            ("Home".to_owned(), 4),
            ("Work".to_owned(), 4),
        ]),
        "every data profile gets Zen's shared logins"
    );
    assert_eq!(
        (got.passwords_stage.done, got.passwords_stage.state),
        (4, StageState::Done)
    );
    assert_eq!(
        (got.cookies_stage.done, got.cookies_stage.state),
        (5, StageState::Done)
    );
    assert_eq!(
        got.chips_partition,
        Some(json!({ "topLevelSite": "https://work.example", "crossSite": false }))
    );
    assert_eq!(got.cookie_calls, vec![json!("<secret>"); 3]);
    assert!(
        got.notes
            .contains(&"4 cookies from containers or private windows weren't imported.".to_owned()),
        "{:?}",
        got.notes
    );
}

#[test]
fn zen_spaces_that_all_use_containers_leave_the_uncontained_cookies_behind() {
    let got = zen_containers_import(|spaces| {
        Some(
            spaces
                .iter()
                .filter(|s| s.container.is_some())
                .map(|s| s.id.clone())
                .collect(),
        )
    });
    assert_eq!(
        got.cookies,
        std::collections::BTreeMap::from([
            ("Bank".to_owned(), vec!["bank".to_owned()]),
            (
                "Work".to_owned(),
                vec!["work".to_owned(), "sso".to_owned(), "chips".to_owned()],
            ),
        ])
    );
    assert_eq!(
        got.passwords,
        std::collections::BTreeMap::from([("Bank".to_owned(), 4), ("Work".to_owned(), 4)])
    );
    assert_eq!(
        (got.cookies_stage.done, got.cookies_stage.state),
        (4, StageState::Done)
    );
    assert_eq!(
        (got.passwords_stage.done, got.passwords_stage.state),
        (4, StageState::Done)
    );
    assert_eq!(got.cookie_calls, vec![json!("<secret>"); 2]);
}

#[test]
fn zen_with_every_space_unchecked_imports_no_cookies_or_passwords() {
    let got = zen_containers_import(|_| Some(Vec::new()));
    assert!(got.cookies.is_empty(), "{:?}", got.cookies);
    assert!(got.passwords.is_empty(), "{:?}", got.passwords);
    assert_eq!(got.cookies_stage.done, 0);
    assert_eq!(got.passwords_stage.done, 0);
    assert!(got.cookie_calls.is_empty());
}

#[test]
fn zen_without_spaces_kind_keeps_only_uncontained_cookies() {
    let plan = ImportPlan {
        source_id: "zen".into(),
        source_name: "Zen".into(),
        profiles: vec![zen_containers_profile()],
        kinds: vec!["cookies".into()],
        ..Default::default()
    };
    let cookies: SentByProfile = Arc::default();
    let sent_cookies = Arc::clone(&cookies);
    let app = coordinator(move |engine| {
        record_cookies(engine, sent_cookies);
    });
    let read = read_plan(&plan, None, &AtomicBool::new(false)).unwrap();
    let notes = read[0].notes.clone();
    apply(&app, plan, read);
    assert_eq!(app.store().snapshot().profile_order.len(), 1);
    let starter = app.store().snapshot().last_active_profile();
    let starter_dir = app.service_profile_dir(&starter).unwrap();
    assert_eq!(
        std::mem::take(&mut *cookies.lock()),
        std::collections::BTreeMap::from([(starter_dir, vec!["home".to_owned()])])
    );
    let cookies_stage = stage(&app, "cookies");
    assert_eq!(
        (cookies_stage.done, cookies_stage.state),
        (1, StageState::Done)
    );
    assert!(
        notes
            .contains(&"8 cookies from containers or private windows weren't imported.".to_owned()),
        "{notes:?}"
    );
}

#[test]
fn every_choice_of_zen_spaces_brings_only_the_cookies_of_their_containers() {
    let count = crate::import_readers::zen::load(
        std::path::Path::new(&zen_containers_profile().path),
        "containers",
    )
    .unwrap()
    .spaces
    .len();
    for pick in 0..1usize << count {
        let mut chosen_spaces: Vec<(String, i64)> = Vec::new();
        let got = zen_containers_import(|spaces| {
            let picked: Vec<_> = spaces
                .iter()
                .enumerate()
                .filter(|(n, _)| pick >> n & 1 == 1)
                .map(|(_, space)| space)
                .collect();
            chosen_spaces = picked
                .iter()
                .map(|space| (space.name.clone(), space.container.unwrap_or(0)))
                .collect();
            Some(picked.into_iter().map(|space| space.id.clone()).collect())
        });
        let mut owner_of: std::collections::BTreeMap<i64, String> =
            std::collections::BTreeMap::new();
        for (name, container) in &chosen_spaces {
            owner_of.entry(*container).or_insert_with(|| name.clone());
        }
        let mut expected_cookies = std::collections::BTreeMap::new();
        let mut expected_passwords = std::collections::BTreeMap::new();
        for (&container, owner) in &owner_of {
            let cookies = match container {
                0 => vec!["home".to_owned()],
                2 => vec!["chips".to_owned(), "sso".to_owned(), "work".to_owned()],
                3 => vec!["bank".to_owned()],
                other => panic!("unexpected container {other}"),
            };
            expected_cookies.insert(owner.clone(), cookies);
            expected_passwords.insert(owner.clone(), 4usize);
        }
        let landed: std::collections::BTreeMap<String, Vec<String>> = got
            .cookies
            .into_iter()
            .map(|(owner, mut names)| {
                names.sort_unstable();
                (owner, names)
            })
            .collect();
        assert_eq!(landed, expected_cookies, "choice {pick:04b}");
        assert_eq!(got.passwords, expected_passwords, "choice {pick:04b}");
        for (name, container) in &chosen_spaces {
            let owner = &owner_of[container];
            assert_eq!(got.dirs[name], got.dirs[owner], "choice {pick:04b}");
        }
        let distinct_dirs: std::collections::HashSet<&str> = owner_of
            .values()
            .map(|owner| got.dirs[owner].as_str())
            .collect();
        assert_eq!(distinct_dirs.len(), owner_of.len(), "choice {pick:04b}");
        let expected_state = if owner_of.is_empty() {
            StageState::Waiting
        } else {
            StageState::Done
        };
        let expected_cookie_count: usize = expected_cookies.values().map(Vec::len).sum();
        assert_eq!(
            (got.cookies_stage.done, got.cookies_stage.state),
            (expected_cookie_count, expected_state.clone()),
            "choice {pick:04b}"
        );
        assert_eq!(
            (got.passwords_stage.done, got.passwords_stage.state),
            (if owner_of.is_empty() { 0 } else { 4 }, expected_state),
            "choice {pick:04b}"
        );
        let expected_notes = if owner_of.is_empty() {
            Vec::new()
        } else {
            vec!["4 cookies from containers or private windows weren't imported.".to_owned()]
        };
        assert_eq!(got.notes, expected_notes, "choice {pick:04b}");
    }
}

#[test]
fn zen_notes_do_not_mention_cookies_from_spaces_left_out() {
    let only_containers = zen_containers_import(|spaces| {
        Some(
            spaces
                .iter()
                .filter(|s| s.container.is_some())
                .map(|s| s.id.clone())
                .collect(),
        )
    });
    assert_eq!(
        only_containers.notes,
        vec!["4 cookies from containers or private windows weren't imported.".to_owned()]
    );
    let only_uncontained = zen_containers_import(|spaces| {
        Some(
            spaces
                .iter()
                .filter(|s| s.container.is_none())
                .map(|s| s.id.clone())
                .collect(),
        )
    });
    assert_eq!(
        only_uncontained.notes,
        vec!["4 cookies from containers or private windows weren't imported.".to_owned()]
    );
}
