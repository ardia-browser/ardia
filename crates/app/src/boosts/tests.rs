use super::*;
use crate::page_script::{posts_its_result, posts_only_strings};
use serde_json::json;
use state::boosts::{BoostCase, BoostFont, SiteBoost};

#[test]
fn runtime_call_satisfies_page_script_guard_and_proves_challenge() {
    let keys = BoostKeys {
        secret: 98765,
        challenge: 4321,
    };
    let script = runtime_call(keys, "apply", &[json!({"enabled": true})]);
    assert!(posts_its_result(&script));
    assert!(posts_only_strings(&script));
    assert!(script.contains("98765"));
    assert!(script.contains(&format!("b.prove(4321) !== {}", keys.answer())));
    assert!(script.contains("b.apply(...[{\"enabled\":true}])"));
}

#[test]
fn boost_payload_disables_empty_or_off_boosts_and_serializes_active_ones() {
    assert_eq!(boost_payload(None, false), json!({ "enabled": false }));
    let empty = SiteBoost::default();
    assert_eq!(
        boost_payload(Some(&empty), false),
        json!({ "enabled": false })
    );

    let mut active = SiteBoost {
        enabled: true,
        font: BoostFont::Mono,
        size_pct: 120,
        text_case: BoostCase::Uppercase,
        css: ".banner { display: none; }".into(),
        ..SiteBoost::default()
    };
    active.push_zap("z1".into(), "Promo".into(), vec![".promo".into()]);
    let payload = boost_payload(Some(&active), true);
    assert_eq!(payload["enabled"], json!(true));
    assert_eq!(payload["uiDark"], json!(true));
    assert_eq!(payload["font"], json!("mono"));
    assert_eq!(payload["sizePct"], json!(120));
    assert_eq!(payload["textCase"], json!("uppercase"));
    assert_eq!(payload["zappedSelectors"], json!([".promo"]));
    assert_eq!(payload["css"], json!(".banner { display: none; }"));
}

#[test]
fn parse_zap_and_js_replies_reject_hostile_selectors_and_strip_controls() {
    assert_eq!(
        parse_zap_reply(&json!({
            "kind": "zapped",
            "selectors": [".ad", ".bad{color:red}", "body;"],
            "label": "Sponsored\n card\t"
        })),
        Some(ZapReply::Zapped {
            selectors: vec![".ad".into()],
            label: "Sponsored card".into()
        })
    );
    assert_eq!(
        parse_zap_reply(&json!({ "kind": "zapped", "selectors": ["{bad}"] })),
        None
    );
    assert_eq!(
        parse_zap_reply(&json!({ "kind": "intensity", "level": 99 })),
        Some(ZapReply::Intensity(4))
    );
    assert_eq!(
        parse_zap_reply(&json!({ "kind": "undo" })),
        Some(ZapReply::Undo)
    );
    assert_eq!(
        parse_zap_reply(&json!({ "kind": "done" })),
        Some(ZapReply::Done)
    );

    assert_eq!(
        parse_js_reply(Some(&json!({ "ok": true, "output": "ok\n\x07done" }))),
        "okdone"
    );
    assert_eq!(
        parse_js_reply(Some(&json!({ "ok": false, "error": "SyntaxError\r\n" }))),
        "Error: SyntaxError"
    );
    assert_eq!(parse_js_reply(None), "No reply from page");
}

#[test]
fn new_zaps_never_reuse_the_id_of_a_saved_one_after_a_restart() {
    let mut saved = SiteBoost::default();
    for id in ["zap-1", "zap-2"] {
        saved.push_zap(id.into(), "Promo".into(), vec![format!(".{id}")]);
    }
    let mut book = BoostBook::default();
    let id = book.next_group_id(&saved.zapped);
    assert!(saved.push_zap(id, "Card".into(), vec![".card".into()]));
    assert_eq!(saved.zapped.len(), 3);
}

#[test]
fn calls_made_for_one_origin_do_nothing_on_another() {
    let keys = BoostKeys {
        secret: 7,
        challenge: 9,
    };
    let script = runtime_call_on(keys, "https://one.example", "runJs", &[json!("return 1")]);
    assert!(posts_its_result(&script));
    assert!(posts_only_strings(&script));
    assert!(script.starts_with("if (location.origin !== \"https://one.example\")"));
    assert!(answered_elsewhere(Some(&json!({ "elsewhere": true }))));
    assert!(!answered_elsewhere(Some(&json!({ "applied": true }))));
    assert!(!answered_elsewhere(None));
}

#[test]
fn a_boost_counts_as_applied_until_the_page_confirms_its_newest_removal() {
    let tab = TabId::new("t1");
    let mut book = BoostBook::default();
    let entry = book.tabs.entry(tab.clone()).or_default();
    (entry.applied, entry.syncs) = (true, 2);
    book.note_removed(&tab, 1);
    assert!(book.has_applied_tabs());
    book.note_removed(&tab, 2);
    assert!(!book.has_applied_tabs());
    assert!(removed(Some(&json!({ "applied": false }))));
    assert!(!removed(Some(&json!({ "applied": true }))));
    assert!(!removed(None));
}
