use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use state::TabId;
use state::boosts::safe_selector;
use ui::host_data::HostTopics;
use ui::site::model::ZapPick;

use crate::coordinator::AppCoordinator;

pub const MAX_ZAP_SELECTOR: usize = 4096;
pub const MAX_ZAP_MATCHES: u64 = 100;
pub const MAX_ZAP_LEVELS: usize = 15;

#[derive(Default)]
pub struct ZapPicks {
    picking: HashSet<TabId>,
    picks: HashMap<TabId, ZapPick>,
}

impl ZapPicks {
    fn start(&mut self, tab: &TabId) {
        self.picking.insert(tab.clone());
    }

    fn stop(&mut self, tab: &TabId) {
        self.forget_tab(tab);
    }

    fn note(&mut self, tab: &TabId, pick: ZapPick) -> bool {
        self.picking.contains(tab) && self.picks.insert(tab.clone(), pick.clone()) != Some(pick)
    }

    fn take(&mut self, tab: &TabId) -> Option<ZapPick> {
        self.picks.remove(tab)
    }

    pub fn forget_tab(&mut self, tab: &TabId) {
        self.picking.remove(tab);
        self.picks.remove(tab);
    }

    pub fn keep_tabs(&mut self, open: impl Fn(&TabId) -> bool) {
        self.picking.retain(|tab| open(tab));
        self.picks.retain(|tab, _| open(tab));
    }

    pub fn tab_count(&self) -> usize {
        self.picking.len() + self.picks.len()
    }
}

fn zap_selector(value: &Value) -> Option<String> {
    let selector = value.as_str()?;
    let hostile = selector
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
    (selector.chars().count() <= MAX_ZAP_SELECTOR && !hostile && safe_selector(selector))
        .then(|| selector.to_owned())
}

fn zap_matches(value: &Value) -> Option<u32> {
    let matches = value
        .as_u64()
        .filter(|matches| *matches <= MAX_ZAP_MATCHES)?;
    u32::try_from(matches).ok()
}

pub fn parse_zap_pick(json: &str) -> Option<ZapPick> {
    let value: Value = serde_json::from_str(json).ok()?;
    let levels = value.get("levels")?.as_array()?;
    if levels.is_empty() || levels.len() > MAX_ZAP_LEVELS {
        return None;
    }
    Some(ZapPick {
        selector: zap_selector(value.get("selector")?)?,
        matches: zap_matches(value.get("matches")?)?,
        levels: levels.iter().map(zap_selector).collect::<Option<_>>()?,
    })
}

impl AppCoordinator {
    pub(crate) fn start_zap_on(&self, tab: &TabId) {
        self.bridge.lock().site.zaps.start(tab);
        self.with_engine_tab(
            tab,
            "start picking elements to hide",
            |engine, engine_tab| engine.call_page(engine_tab, "zapStart", "{}"),
        );
    }

    pub(crate) fn stop_zap_on(&self, tab: &TabId) {
        self.bridge.lock().site.zaps.stop(tab);
        self.with_engine_tab(
            tab,
            "stop picking elements to hide",
            |engine, engine_tab| engine.call_page(engine_tab, "zapStop", "{}"),
        );
    }

    pub(crate) fn zap_related_on(&self, tab: &TabId, level: u32) {
        self.with_engine_tab(
            tab,
            "pick related elements to hide",
            |engine, engine_tab| {
                engine.call_page(
                    engine_tab,
                    "zapRelated",
                    &json!({ "level": level }).to_string(),
                )
            },
        );
    }

    pub(crate) fn note_zap_pick(&self, tab: &TabId, json: &str) {
        let Some(pick) = parse_zap_pick(json) else {
            log::debug!("{tab} sent a pick that isn't a selector to hide");
            return;
        };
        if self.bridge.lock().site.zaps.note(tab, pick) {
            self.signal.emit(HostTopics::SITE);
        }
    }

    pub(crate) fn take_zap_pick_of(&self, tab: &TabId) -> Option<ZapPick> {
        self.bridge.lock().site.zaps.take(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(selector: &str, matches: Value, levels: Value) -> String {
        json!({ "selector": selector, "matches": matches, "levels": levels }).to_string()
    }

    #[test]
    fn a_pick_from_the_page_script_parses() {
        let pick = parse_zap_pick(&message(
            ".card",
            json!(5),
            json!([".card:first-child", ".card"]),
        ))
        .expect("a pick");
        assert_eq!(pick.selector, ".card");
        assert_eq!(pick.matches, 5);
        assert_eq!(pick.levels, vec![".card:first-child", ".card"]);
    }

    #[test]
    fn hostile_picks_are_refused() {
        let levels = || json!([".a"]);
        let refused = [
            message(".a\n.b", json!(1), levels()),
            message(".a\r.b", json!(1), levels()),
            message(".a\u{0}", json!(1), levels()),
            message(".a\u{2028}.b", json!(1), levels()),
            message(".a{}", json!(1), levels()),
            message(".a;b", json!(1), levels()),
            message("@import", json!(1), levels()),
            message(".a/*", json!(1), levels()),
            message("a\\", json!(1), levels()),
            message("", json!(1), levels()),
            message("   ", json!(1), levels()),
            message(&"a".repeat(MAX_ZAP_SELECTOR + 1), json!(1), levels()),
            message(".a", json!(101), levels()),
            message(".a", json!(-1), levels()),
            message(".a", json!(1.5), levels()),
            message(".a", json!("1"), levels()),
            message(".a", json!(1), json!([])),
            message(".a", json!(1), json!(3)),
            message(".a", json!(1), json!([".a", 7])),
            message(".a", json!(1), json!([".a", "{}"])),
            message(".a", json!(1), json!(vec![".a"; MAX_ZAP_LEVELS + 1])),
            "null".to_owned(),
            "[]".to_owned(),
            "{\"selector\":\".a\"}".to_owned(),
            "not json".to_owned(),
        ];
        for text in refused {
            assert!(parse_zap_pick(&text).is_none(), "{text}");
        }
        assert!(
            parse_zap_pick(&message(
                &"a".repeat(MAX_ZAP_SELECTOR),
                json!(100),
                levels()
            ))
            .is_some()
        );
        assert!(
            parse_zap_pick(&message(".a", json!(1), json!(vec![".a"; MAX_ZAP_LEVELS]))).is_some()
        );
    }

    #[test]
    fn a_pick_is_kept_only_while_the_tab_is_picking_and_handed_over_once() {
        let mut picks = ZapPicks::default();
        let tab = TabId::new("t1");
        let pick = ZapPick {
            selector: ".a".into(),
            matches: 1,
            levels: vec![".a".into()],
        };
        assert!(!picks.note(&tab, pick.clone()));
        assert!(picks.take(&tab).is_none());
        picks.start(&tab);
        assert!(picks.note(&tab, pick.clone()));
        assert!(!picks.note(&tab, pick.clone()));
        assert_eq!(picks.take(&tab), Some(pick.clone()));
        assert!(picks.take(&tab).is_none());
        assert!(picks.note(&tab, pick));
        picks.stop(&tab);
        assert!(picks.take(&tab).is_none());
        assert_eq!(picks.tab_count(), 0);
    }

    #[test]
    fn closed_tabs_lose_their_picks() {
        let mut picks = ZapPicks::default();
        let (open, closed) = (TabId::new("t1"), TabId::new("t2"));
        for tab in [&open, &closed] {
            picks.start(tab);
        }
        picks.keep_tabs(|tab| tab == &open);
        assert_eq!(picks.tab_count(), 1);
        picks.forget_tab(&open);
        assert_eq!(picks.tab_count(), 0);
    }
}
