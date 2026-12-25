use std::collections::HashMap;

use ardia_engine::{BrowserEngine, EngineEvent, EngineTabId, PageMessage};
use ardia_state::{BrowserState, TabId};

use super::{link_keys, peek_config, peeks_other_sites};
use crate::coordinator::AppCoordinator;

const FRAMES_KEPT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PageKeys {
    keys: (&'static str, &'static str),
    other_sites: bool,
}

impl PageKeys {
    fn of(state: &BrowserState, tab: &TabId) -> Self {
        Self {
            keys: link_keys(state),
            other_sites: peeks_other_sites(state, tab),
        }
    }
}

#[derive(Debug, Default)]
struct OpenPage {
    told: Option<PageKeys>,
    frames: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct OpenPages {
    pages: HashMap<EngineTabId, OpenPage>,
}

impl OpenPages {
    fn answered(&mut self, page: EngineTabId, message: &PageMessage, keys: Option<PageKeys>) {
        let known = self.pages.entry(page).or_default();
        if message.main_frame && message.kind == "hello" {
            *known = OpenPage {
                told: keys,
                frames: Vec::new(),
            };
            return;
        }
        if known.told != keys {
            known.told = None;
        }
        if !message.main_frame && !known.frames.contains(&message.frame_id) {
            if known.frames.len() == FRAMES_KEPT {
                known.frames.remove(0);
            }
            known.frames.push(message.frame_id.clone());
        }
    }

    fn outdated(
        &mut self,
        wanted: impl Fn(EngineTabId) -> Option<PageKeys>,
    ) -> Vec<(EngineTabId, Vec<String>)> {
        self.pages
            .iter_mut()
            .filter_map(|(page, known)| {
                let keys = wanted(*page)?;
                (known.told.replace(keys) != Some(keys)).then(|| (*page, known.frames.clone()))
            })
            .collect()
    }

    fn forget(&mut self, page: EngineTabId) {
        self.pages.remove(&page);
    }
}

fn send(engine: &dyn BrowserEngine, page: EngineTabId, frame: Option<&str>, config: &str) {
    let sent = match frame {
        Some(frame) => engine.call_frame(page, frame, "peekConfig", config),
        None => engine.call_page(page, "peekConfig", config),
    };
    if let Err(problem) = sent {
        log::debug!("peek config didn't reach frame {frame:?} of {page}: {problem}");
    }
}

impl AppCoordinator {
    pub(super) fn answer_page_link_keys(&self, page: EngineTabId, message: &PageMessage) {
        let state = self.store.snapshot();
        let tab = self.state_tab(page);
        let keys = tab.as_ref().map(|tab| PageKeys::of(&state, tab));
        self.bridge
            .lock()
            .open_link_pages
            .answered(page, message, keys);
        if let (Some(tab), Some(engine)) = (tab, self.engine()) {
            let frame = (!message.main_frame).then_some(message.frame_id.as_str());
            send(engine.as_ref(), page, frame, &peek_config(&state, &tab));
        }
    }

    pub(crate) fn tell_open_pages_link_keys(
        &self,
        state: &BrowserState,
        engine: &dyn BrowserEngine,
    ) {
        let outdated: Vec<(EngineTabId, TabId, Vec<String>)> = {
            let mut bridge = self.bridge.lock();
            let bridge = &mut *bridge;
            let tabs = &bridge.tabs;
            let listed = |page: EngineTabId| {
                tabs.by_right(&page)
                    .filter(|tab| state.tab(tab.as_str()).is_some())
            };
            bridge
                .open_link_pages
                .outdated(|page| listed(page).map(|tab| PageKeys::of(state, tab)))
                .into_iter()
                .filter_map(|(page, frames)| Some((page, listed(page)?.clone(), frames)))
                .collect()
        };
        for (page, tab, frames) in outdated {
            let config = peek_config(state, &tab);
            send(engine, page, None, &config);
            for frame in &frames {
                send(engine, page, Some(frame), &config);
            }
        }
    }

    pub(crate) fn forget_ended_link_page(&self, event: &EngineEvent) {
        if let EngineEvent::TabRemoved { tab, .. } | EngineEvent::RendererGone { tab, .. } = event {
            self.bridge.lock().open_link_pages.forget(*tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use ardia_state::actions::Action;
    use ardia_state::model::TabPin;
    use ardia_state::settings::SettingsPatch;
    use serde_json::{Value, json};

    use super::*;
    use crate::tab_lifecycle::tests::World;

    fn message(kind: &str, frame: Option<&str>) -> PageMessage {
        PageMessage {
            kind: kind.into(),
            json: "{}".into(),
            frame_id: frame.unwrap_or("main").into(),
            main_frame: frame.is_none(),
            origin: None,
        }
    }

    fn says(world: &World, tab: EngineTabId, kind: &str, frame: Option<&str>) {
        world.engine.emit(EngineEvent::PageMessage {
            tab,
            message: message(kind, frame),
        });
        world.pump();
    }

    fn told(world: &World, tab: EngineTabId) -> Vec<(String, Value)> {
        world
            .engine
            .page_calls(tab)
            .into_iter()
            .filter(|(kind, _, _)| kind == "peekConfig")
            .map(|(_, frame, json)| (frame, serde_json::from_str(&json).expect("a config")))
            .collect()
    }

    fn set(world: &World, key: &str, value: impl Into<Value>) {
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set(key, value.into()),
            from_sync: false,
        });
        world.pump();
    }

    #[test]
    fn a_page_that_is_already_open_learns_new_link_keys_in_every_frame() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let front = world.engine_tab(&world.front);
        let hidden = world.engine_tab(&world.hidden[0]);
        for page in [front, hidden] {
            says(&world, page, "hello", None);
            says(&world, page, "hello", Some("child"));
        }
        let before = [told(&world, front).len(), told(&world, hidden).len()];
        assert_eq!(before, [2, 2], "each frame is answered once");
        set(&world, "splitLinkModifier", "alt");
        for page in [front, hidden] {
            let news = told(&world, page).split_off(2);
            let frames: Vec<&str> = news.iter().map(|(frame, _)| frame.as_str()).collect();
            assert_eq!(frames, ["", "child"]);
            assert!(news.iter().all(|(_, config)| config["split"] == "alt"));
        }
        set(&world, "peekModifier", "off");
        assert_eq!(
            told(&world, front).last().expect("news").1["modifier"],
            "off"
        );
        let after = told(&world, front).len();
        set(&world, "openLinksInApps", false);
        assert_eq!(
            told(&world, front).len(),
            after,
            "other settings say nothing"
        );
    }

    #[test]
    fn a_page_pinned_while_open_learns_to_peek_links_to_other_sites() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(0);
        let page = world.engine_tab(&world.front);
        says(&world, page, "hello", None);
        assert_eq!(
            told(&world, page).last().expect("an answer").1["otherSites"],
            json!(false)
        );
        world.app.dispatch_quietly(Action::SetPin {
            tab: world.front.clone(),
            pin: Some(TabPin::Row),
        });
        world.pump();
        assert_eq!(
            told(&world, page).last().expect("news").1["otherSites"],
            json!(true)
        );
    }

    #[test]
    fn a_closed_page_is_forgotten() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let page = world.engine_tab(&world.hidden[0]);
        says(&world, page, "hello", None);
        assert!(
            world
                .app
                .bridge
                .lock()
                .open_link_pages
                .pages
                .contains_key(&page)
        );
        world
            .app
            .forget_ended_link_page(&EngineEvent::RendererGone {
                tab: page,
                status: String::new(),
                code: 0,
            });
        assert!(
            !world
                .app
                .bridge
                .lock()
                .open_link_pages
                .pages
                .contains_key(&page)
        );
    }

    #[test]
    fn a_page_full_of_frames_keeps_the_newest() {
        let page = EngineTabId::from_raw(1).expect("an id");
        let mut pages = OpenPages::default();
        for frame in 0..FRAMES_KEPT + 3 {
            pages.answered(page, &message("hello", Some(&frame.to_string())), None);
        }
        let frames = &pages.pages[&page].frames;
        assert_eq!(frames.len(), FRAMES_KEPT);
        assert_eq!(frames.last(), Some(&(FRAMES_KEPT + 2).to_string()));
    }

    #[test]
    fn every_order_of_loads_changes_and_updates_leaves_each_frame_with_the_current_keys() {
        const STEPS: usize = 7;
        const KINDS: usize = 5;
        let page = EngineTabId::from_raw(1).expect("an id");
        let keys = |split| PageKeys {
            keys: ("shift", split),
            other_sites: false,
        };
        for order in 0..KINDS.pow(STEPS as u32) {
            let mut pages = OpenPages::default();
            let mut wanted = keys("altShift");
            let (mut main, mut child) = (None, None);
            let mut rest = order;
            for step in 0..=STEPS {
                let kind = if step == STEPS { 4 } else { rest % KINDS };
                rest /= KINDS;
                match kind {
                    0 => {
                        pages.answered(page, &message("hello", None), Some(wanted));
                        (main, child) = (Some(wanted), None);
                    }
                    1 if main.is_some() => {
                        pages.answered(page, &message("hello", Some("child")), Some(wanted));
                        child = Some(wanted);
                    }
                    2 if main.is_some() => {
                        pages.answered(page, &message("peekHello", None), Some(wanted));
                        main = Some(wanted);
                    }
                    3 => {
                        wanted = keys(if wanted == keys("alt") {
                            "altShift"
                        } else {
                            "alt"
                        });
                    }
                    4 => {
                        for (_, frames) in pages.outdated(|_| Some(wanted)) {
                            main = main.map(|_| wanted);
                            if frames.iter().any(|frame| frame == "child") {
                                child = child.map(|_| wanted);
                            }
                        }
                    }
                    _ => {}
                }
            }
            for held in [main, child].into_iter().flatten() {
                assert_eq!(held, wanted, "order {order}");
            }
        }
    }
}
