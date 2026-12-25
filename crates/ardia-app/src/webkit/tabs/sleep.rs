use std::collections::HashSet;

use ardia_state::TabId;
use ardia_state::model::PageKind;
use ardia_state::tabs::Tab;

use crate::coordinator::AppCoordinator;
use crate::tab_lifecycle::KeptAwake;
use crate::webkit::page;

fn kept_by_page(capturing: bool, typed_in: bool) -> Option<KeptAwake> {
    if capturing {
        Some(KeptAwake::Capturing)
    } else {
        typed_in.then_some(KeptAwake::TypedInput)
    }
}

impl AppCoordinator {
    pub(crate) fn webkit_typed_in(&self, tab: &TabId) {
        self.bridge.lock().webkit.typed_in.insert(tab.clone());
    }

    pub(crate) fn webkit_typing_left(&self, tab: &TabId) {
        self.bridge.lock().webkit.typed_in.remove(tab);
    }

    fn webkit_kept_by(&self, listed: &Tab) -> Option<KeptAwake> {
        if self.tab_in_use(listed) {
            return Some(self.why_in_use(listed));
        }
        let typed_in = self.bridge.lock().webkit.typed_in.contains(&listed.id);
        kept_by_page(page::is_capturing(&listed.id), typed_in)
    }

    pub(super) fn webkit_page_rests(&self, listed: &Tab, shown: &HashSet<TabId>) -> bool {
        if shown.contains(&listed.id) {
            return false;
        }
        match listed.page.kind {
            PageKind::Frozen { .. } => true,
            PageKind::Asleep => {
                let kept_by = self.webkit_kept_by(listed);
                self.settle_menu_sleep(&listed.id, kept_by, false);
                if kept_by.is_some() {
                    log::info!("{} stays awake: it's busy", listed.id);
                    self.mark_page_awake(listed);
                }
                kept_by.is_none()
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::Action;

    use crate::tab_lifecycle::tests::World;
    use crate::webkit::services::PageMessage;

    fn typed(world: &World, tab: &TabId) {
        world.app.on_webkit_message(
            tab,
            PageMessage {
                kind: "typed".into(),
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
            ardia_state::store::now_ms(),
            None,
        );
        let state = world.app.store().snapshot();
        let listed = state.tab(tab.as_str()).expect("the tab");
        assert!(listed.page.is_asleep(), "the menu asks for sleep");
        world.app.webkit_page_rests(listed, &HashSet::new())
    }

    #[test]
    fn a_webkit_page_someone_typed_in_stays_awake_until_it_is_left() {
        let world = World::new(2);
        let (written, read) = (&world.hidden[0], &world.hidden[1]);
        typed(&world, written);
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
    fn a_webkit_page_using_the_camera_or_microphone_stays_awake() {
        assert_eq!(kept_by_page(true, true), Some(KeptAwake::Capturing));
        assert_eq!(kept_by_page(false, true), Some(KeptAwake::TypedInput));
        assert_eq!(kept_by_page(false, false), None);
    }
}
