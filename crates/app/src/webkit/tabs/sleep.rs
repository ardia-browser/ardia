use std::collections::HashSet;

use state::model::{PageEngine, PageKind};
use state::tabs::Tab;
use state::{Action, TabId};

use crate::coordinator::AppCoordinator;
use crate::tab_lifecycle::{KeptAwake, SleepVeto};
use crate::webkit::page;
use crate::webkit::services::{FRAMES_PER_TAB, PageMessage};

fn kept_by_page(capturing: bool, typed_in: bool) -> Option<KeptAwake> {
    if capturing {
        Some(KeptAwake::Capturing)
    } else {
        typed_in.then_some(KeptAwake::TypedInput)
    }
}

impl AppCoordinator {
    pub(crate) fn sleep_hidden_webkit(&self, tab: &TabId) -> Result<(), SleepVeto> {
        let state = self.store().snapshot();
        let listed = state.tab(tab.as_str()).ok_or(SleepVeto::NotSleepable)?;
        if !self.on_main_thread()
            || !listed.page.has_page()
            || listed.is_incognito()
            || state::engines::page_engine_of(&state, listed) != PageEngine::Webkit
            || self.webkit_store_changed(&state, listed)
            || crate::busy_tabs::kept_active(&listed.url, &state.settings.keep_active_sites)
        {
            return Err(SleepVeto::NotSleepable);
        }
        let shown = self.shown_family(&state);
        if shown.contains(tab) || crate::reader::shown_tabs(&state).contains(tab) {
            return Err(SleepVeto::Shown);
        }
        if let Some(kept) = self.webkit_kept_by(listed) {
            return Err(match kept {
                KeptAwake::Capturing => SleepVeto::Call,
                KeptAwake::TypedInput => SleepVeto::TypedInput,
                KeptAwake::PictureInPicture => SleepVeto::PictureInPicture,
                _ => SleepVeto::Other,
            });
        }
        {
            let book = &self.bridge.lock().webkit;
            if book.switching.contains(tab) {
                return Err(SleepVeto::Other);
            }
            if book.live_frames.contains_key(tab) {
                return Err(SleepVeto::LiveConnection);
            }
        }
        self.dispatch_quietly(Action::SleepTabs {
            tabs: vec![tab.clone()],
        });
        let state = self.store().snapshot();
        let sleeping = state.tab(tab.as_str()).filter(|t| t.page.is_asleep());
        if sleeping.is_some_and(|t| self.close_webkit_page_to_sleep(t, &shown)) {
            Ok(())
        } else {
            Err(SleepVeto::Other)
        }
    }

    pub(super) fn close_webkit_page_to_sleep(&self, listed: &Tab, shown: &HashSet<TabId>) -> bool {
        if !self.webkit_page_rests(listed, shown) {
            return false;
        }
        ::telemetry::counts::count("webkit_pages_closed_to_sleep");
        self.close_webkit_page(&listed.id);
        true
    }

    pub(crate) fn webkit_typed_in(&self, tab: &TabId) {
        self.bridge.lock().webkit.typed_in.insert(tab.clone());
    }

    #[cfg(test)]
    pub(crate) fn hold_engine_switch_for_test(&self, tab: &TabId, held: bool) {
        let switching = &mut self.bridge.lock().webkit.switching;
        if held {
            switching.insert(tab.clone());
        } else {
            switching.remove(tab);
        }
    }

    pub(crate) fn webkit_document_left(&self, tab: &TabId) {
        let book = &mut self.bridge.lock().webkit;
        book.typed_in.remove(tab);
        book.live_frames.remove(tab);
    }

    pub(crate) fn webkit_live_connection(&self, tab: &TabId, message: &PageMessage) {
        let open = message
            .data
            .get("open")
            .and_then(serde_json::Value::as_bool);
        let live = &mut self.bridge.lock().webkit.live_frames;
        if open == Some(true) {
            let frames = live.entry(tab.clone()).or_default();
            if frames.len() < FRAMES_PER_TAB {
                frames.insert(message.frame.clone());
            }
        } else if let Some(frames) = live.get_mut(tab) {
            frames.remove(&message.frame);
            if frames.is_empty() {
                live.remove(tab);
            }
        }
    }

    fn webkit_kept_by(&self, listed: &Tab) -> Option<KeptAwake> {
        if self.tab_in_use(listed) {
            return Some(self.why_in_use(listed));
        }
        self.webkit_page_holds(&listed.id)
    }

    pub(crate) fn webkit_page_holds(&self, tab: &TabId) -> Option<KeptAwake> {
        let typed_in = self.bridge.lock().webkit.typed_in.contains(tab);
        kept_by_page(page::is_capturing(tab), typed_in)
    }

    pub(super) fn webkit_page_rests(&self, listed: &Tab, shown: &HashSet<TabId>) -> bool {
        if shown.contains(&listed.id) {
            self.bridge.lock().lifecycle.menu_sleeps.forget(&listed.id);
            return false;
        }
        let mut kept_by = match listed.page.kind {
            PageKind::Frozen { .. } => None,
            PageKind::Asleep => self.webkit_kept_by(listed),
            _ => return false,
        };
        if kept_by.is_none()
            && page::has(&listed.id)
            && !page::prepare_sleep(&listed.id, super::webkit_destination(listed))
        {
            kept_by = Some(KeptAwake::Other);
        }
        self.settle_menu_sleep(&listed.id, kept_by, false);
        if kept_by.is_some() {
            self.mark_page_awake(listed);
        } else if listed.page.made_by.is_some() {
            self.dispatch_quietly(Action::MarkPageMade {
                tab: listed.id.clone(),
                engine: None,
            });
        }
        kept_by.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tab_lifecycle::tests::World;
    use crate::webkit::services::PageMessage;

    fn page_message(world: &World, tab: &TabId, kind: &str) {
        world.app.on_webkit_message(
            tab,
            PageMessage {
                kind: kind.into(),
                data: serde_json::Value::Null,
                frame: "webkit".into(),
                main_frame: false,
                origin: None,
                autofill: false,
                page_url: None,
            },
        );
    }

    fn rests_after_menu_sleep(world: &World, tab: &TabId) -> bool {
        let tabs = vec![tab.clone()];
        world.app.dispatch_quietly(Action::SleepTabs { tabs });
        world.app.bridge.lock().lifecycle.menu_sleeps.note(
            std::slice::from_ref(tab),
            crate::tab_lifecycle::lifecycle_now(),
            None,
        );
        let state = world.app.store().snapshot();
        let listed = state.tab(tab.as_str()).expect("the tab");
        assert!(listed.page.is_asleep(), "the menu asks for sleep");
        world.app.webkit_page_rests(listed, &HashSet::new())
    }

    #[test]
    fn a_webkit_form_choice_blocks_both_cleanup_and_menu_sleep_until_navigation() {
        let output = std::process::Command::new("node")
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../webkit/tests"))
            .args([
                "--input-type=module",
                "-e",
                r#"
                import { page } from "./form_edits.mjs";
                const { send, posted } = page();
                send("change", { tagName: "SELECT" });
                process.stdout.write(JSON.stringify(posted));
            "#,
            ])
            .output()
            .expect("run the WebKit edit tracker");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let messages: Vec<[String; 1]> = serde_json::from_slice(&output.stdout).unwrap();
        let world = World::new(2);
        let [edited, clean] = [&world.hidden[0], &world.hidden[1]];
        for [kind] in messages {
            page_message(&world, edited, &kind);
        }
        let candidates = || world.app.without_unsaved_work(world.hidden.clone());
        assert_eq!(candidates(), vec![clean.clone()]);
        assert!(!rests_after_menu_sleep(&world, edited));
        world.app.webkit_services_committed(edited);
        assert_eq!(candidates(), world.hidden);
        assert!(rests_after_menu_sleep(&world, edited));
    }

    #[test]
    fn a_webkit_page_someone_typed_in_stays_awake_until_it_is_left() {
        let world = World::new(2);
        let (written, read) = (&world.hidden[0], &world.hidden[1]);
        page_message(&world, written, "typed");
        assert!(
            rests_after_menu_sleep(&world, read),
            "a page nobody typed in goes to sleep"
        );
        assert!(
            !rests_after_menu_sleep(&world, written),
            "typed text is never thrown away"
        );
        world.app.tell_menu_sleeps_kept_awake();
        let state = world.app.store().snapshot();
        let listed = state.tab(written.as_str()).expect("the tab");
        assert!(listed.page.has_page(), "its tab shows as awake");
        let toasts = &state.windows[&listed.window_id].chrome.toasts;
        assert_eq!(toasts.len(), 1);
        assert!(
            toasts[0].message.ends_with("stayed awake: you typed in it"),
            "{}",
            toasts[0].message
        );
        world.app.webkit_services_committed(written);
        assert!(
            rests_after_menu_sleep(&world, written),
            "the next page has no typed text"
        );
    }

    #[test]
    fn a_webkit_page_shown_again_drops_the_menu_sleep_it_was_asked_for() {
        let world = World::new(1);
        let tab = &world.hidden[0];
        page_message(&world, tab, "typed");
        world.app.bridge.lock().lifecycle.menu_sleeps.note(
            std::slice::from_ref(tab),
            crate::tab_lifecycle::lifecycle_now(),
            None,
        );
        let rests = |shown: &HashSet<TabId>| {
            let state = world.app.store().snapshot();
            let listed = state.tab(tab.as_str()).expect("the tab");
            world.app.webkit_page_rests(listed, shown)
        };
        assert!(!rests(&HashSet::from([tab.clone()])));
        world.app.dispatch_quietly(Action::SleepTabs {
            tabs: vec![tab.clone()],
        });
        assert!(!rests(&HashSet::new()), "typed text keeps it awake");
        world.app.tell_menu_sleeps_kept_awake();
        let state = world.app.store().snapshot();
        let window = &state.tabs[tab].window_id;
        assert!(
            state.windows[window].chrome.toasts.is_empty(),
            "nobody asked for this sleep from the menu"
        );
    }

    #[test]
    fn a_webkit_popup_without_its_opener_keeps_typed_text_and_can_sleep_otherwise() {
        use state::engines::tab_engine;
        use state::model::PageEngine;

        let world = World::new(3);
        let [opener, written, read] = [&world.hidden[0], &world.hidden[1], &world.hidden[2]];
        for popup in [written, read] {
            world.app.dispatch_quietly(Action::MarkPageMade {
                tab: popup.clone(),
                engine: Some(PageEngine::Webkit),
            });
        }
        world.app.dispatch_quietly(Action::CloseTabs {
            tabs: vec![opener.clone()],
            last_closes_window: false,
        });
        page_message(&world, written, "typed");
        assert!(!rests_after_menu_sleep(&world, written));
        assert!(rests_after_menu_sleep(&world, read));
        let state = world.app.store().snapshot();
        for popup in [written, read] {
            assert_eq!(
                tab_engine(&state, popup.as_str()),
                PageEngine::Webkit,
                "a tab that turns to Chromium closes its page before it is asked"
            );
        }
        assert!(state.tabs[written].page.has_page());
        assert!(
            world.app.opened_by_page(written),
            "a popup that stayed awake still asks for its opener before it changes engine"
        );
        assert_eq!(
            state.tabs[read].page.made_by, None,
            "the mark goes with the page"
        );
    }

    #[test]
    fn a_webkit_page_using_the_camera_or_microphone_stays_awake() {
        assert_eq!(kept_by_page(true, true), Some(KeptAwake::Capturing));
        assert_eq!(kept_by_page(false, true), Some(KeptAwake::TypedInput));
        assert_eq!(kept_by_page(false, false), None);
    }
}
