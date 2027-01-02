use super::pages::page_script;
use super::world::{call_on, installing};
use super::*;
use crate::page_script::{posts_its_result, posts_only_strings};
use serde_json::json;
use state::boosts::{BoostCase, BoostFont, SiteBoost};

#[test]
fn page_script_satisfies_page_script_guard_and_names_its_origin() {
    let script = page_script("https://one.example", "return \"</script>\"");
    assert!(posts_its_result(&script));
    assert!(posts_only_strings(&script));
    assert!(script.starts_with("if (location.origin !== \"https://one.example\") return"));
    assert!(script.contains(r#"new Function("return \"</script>\"")"#));
}

#[test]
fn boosts_run_apart_from_the_page_and_install_only_when_missing() {
    let call = call_on(
        Some("https://one.example"),
        "apply",
        &[json!({"enabled": true})],
    );
    assert!(
        call.contains(
            "if (location.origin !== \"https://one.example\") return { elsewhere: true };"
        )
    );
    assert!(call.contains("if (!globalThis.ardiaBoosts) return { missing: true };"));
    assert!(call.contains("ardiaBoosts.apply(...[{\"enabled\":true}])"));
    assert!(!call.contains("makeReadable"));
    assert!(installing(&call).contains("const makeReadable"));
    assert!(installing(&call).ends_with(&call));
    assert_eq!(
        answered(Some(&json!({ "missing": true })), "missing"),
        Some(true)
    );
    assert_eq!(
        answered(Some(&json!({ "applied": false })), "applied"),
        Some(false)
    );
    assert_eq!(answered(None, "applied"), None);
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
    active
        .push_zap("z1".into(), "Promo".into(), vec![".promo".into()])
        .unwrap();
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
        saved
            .push_zap(id.into(), "Promo".into(), vec![format!(".{id}")])
            .unwrap();
    }
    let mut book = BoostBook::default();
    let id = book.next_group_id(&saved.zapped);
    assert!(
        saved
            .push_zap(id, "Card".into(), vec![".card".into()])
            .unwrap()
    );
    assert_eq!(saved.zapped.len(), 3);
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
}

#[test]
fn a_new_document_ends_what_the_old_one_was_doing_and_keeps_the_boost_to_take_off() {
    let tab = TabId::new("t1");
    let mut book = BoostBook::default();
    assert!(
        !book.note_document(&tab),
        "a tab without Boosts stays unknown"
    );
    let entry = book.tabs.entry(tab.clone()).or_default();
    (entry.applied, entry.zap_active, entry.zap_gen) = (true, true, 4);
    entry.js_status = Some("done".into());
    assert!(book.note_document(&tab));
    let entry = &book.tabs[&tab];
    assert!(entry.applied && !entry.zap_active && entry.js_status.is_none());
    assert_eq!((entry.document, entry.zap_gen, entry.world), (1, 5, None));
    assert!(
        !book.note_document(&tab),
        "nothing is left to tell the window"
    );
}
