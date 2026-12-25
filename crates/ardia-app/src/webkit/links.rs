use std::time::Instant;

use ardia_state::model::PageEngine;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, BrowserState, TabId};
use ardia_ui::{HostCommand, UiHost};

use crate::coordinator::AppCoordinator;
use crate::new_tab_links::{LinkRoute, click_keys, leaves_site, route};
use crate::peek_links::{
    KEY_OPTION, KEY_SHIFT, LinkAction, MouseUp, last_mouse_up, link_action, link_keys,
    peeks_other_sites, web_url,
};
use crate::webkit::page;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LinkClick {
    pub keys: u8,
    pub main_frame: bool,
}

pub(crate) fn action_for(
    state: &BrowserState,
    tab: &TabId,
    url: &str,
    click: LinkClick,
) -> Option<LinkAction> {
    let source = state.tab(tab.as_str())?;
    let window = state.window(source.window_id.as_str())?;
    if window.kind != WindowKind::Main || source.live.peek || !web_url(url) {
        return None;
    }
    let (peek, split) = link_keys(state);
    const BOTH: u8 = KEY_OPTION | KEY_SHIFT;
    match click.keys {
        0 => (click.main_frame && peeks_other_sites(state, tab) && leaves_site(url, &source.url))
            .then_some(LinkAction::Peek),
        KEY_SHIFT => link_action("shift", peek, split),
        KEY_OPTION => link_action("alt", peek, split),
        BOTH => link_action("altShift", peek, split),
        _ => None,
    }
}

fn with_mouse_keys(click: Option<u8>, mouse: &MouseUp, now: Instant) -> Option<u8> {
    click.map(|keys| keys | click_keys(mouse, now, false).unwrap_or(0))
}

fn popup_route(
    state: &BrowserState,
    opener: &Tab,
    url: &str,
    background: bool,
    click: Option<u8>,
) -> LinkRoute {
    let disposition = match (background, click) {
        (true, _) => "background_tab",
        (false, Some(KEY_SHIFT)) => "window",
        (false, _) => "foreground_tab",
    };
    route(
        state,
        &opener.window_id,
        Some(&opener.id),
        url,
        disposition,
        click,
    )
}

impl AppCoordinator {
    pub(crate) fn open_webkit_link(&self, tab: &TabId, url: String, click: LinkClick) {
        if let Some(action) = action_for(&self.store().snapshot(), tab, &url, click) {
            self.open_link(tab.clone(), action, url, None);
        }
    }

    pub(crate) fn adopt_webkit_popup(
        &self,
        opener: &Tab,
        held: &str,
        url: String,
        background: bool,
        click: Option<u8>,
    ) {
        let click = with_mouse_keys(click, &last_mouse_up(), self.clock_now());
        let route = popup_route(&self.store().snapshot(), opener, &url, background, click);
        match route {
            LinkRoute::Peek if page::holds(held) => self.peek_webkit_popup(opener, held, url),
            LinkRoute::InPlace => {
                page::drop_held(held);
                self.send(HostCommand::Navigate(
                    opener.window_id.clone(),
                    opener.id.clone(),
                    url,
                ));
            }
            _ => self.adopt_held_tab(
                opener.window_id.clone(),
                opener.profile_id.clone(),
                Some(opener.id.clone()),
                held,
                url,
                background,
            ),
        }
    }

    fn peek_webkit_popup(&self, opener: &Tab, held: &str, url: String) {
        let opened = self.dispatch_quietly(Action::OpenPeek {
            window: opener.window_id.clone(),
            url: url.clone(),
            source: Some(opener.id.clone()),
        });
        let Some(peek) = opened.and_then(|outcome| outcome.tab) else {
            page::drop_held(held);
            return;
        };
        self.bridge.lock().set_link_peek(&peek, Instant::now());
        self.note_page_made_tab(&peek, PageEngine::Webkit);
        self.give_held_page(&peek, held, &url);
    }
}

#[cfg(test)]
mod tests {
    use ardia_state::ids::IdGen;
    use ardia_state::persistence::session::{LoadOptions, SessionData};
    use ardia_state::settings::SettingsPatch;

    use super::*;
    use crate::peek_links::{KEY_COMMAND, KEY_CONTROL};

    const SAME: &str = "https://page.example/more";
    const OTHER: &str = "https://other.example/";

    struct Page {
        state: BrowserState,
        ids: IdGen,
        tab: TabId,
    }

    impl Page {
        fn in_window(kind: WindowKind) -> Self {
            let ids = IdGen::with_launch("webkit-links");
            let mut state =
                BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 1);
            let window = state
                .apply(
                    Action::OpenWindow {
                        kind,
                        profile: None,
                        url: Some("https://page.example/".into()),
                        frame: None,
                    },
                    2,
                    &ids,
                )
                .expect("a window")
                .window
                .expect("its id");
            let tab = state.active_tab(window.as_str()).expect("a tab").id.clone();
            Self { state, ids, tab }
        }

        fn act(&mut self, action: Action) {
            self.state.apply(action, 2, &self.ids).expect("the action");
        }

        fn set(&mut self, key: &str, value: impl Into<serde_json::Value>) {
            self.act(Action::UpdateSettings {
                patch: SettingsPatch::new().set(key, value.into()),
                from_sync: false,
            });
        }

        fn pin(&mut self) {
            self.act(Action::SetPin {
                tab: self.tab.clone(),
                pin: Some(ardia_state::model::TabPin::Row),
            });
            assert!(self.listed().pin.is_some());
        }

        fn listed(&self) -> &Tab {
            self.state.tab(self.tab.as_str()).expect("the tab")
        }

        fn beside(&self, url: &str, keys: u8) -> Option<LinkAction> {
            let main_frame = true;
            action_for(&self.state, &self.tab, url, LinkClick { keys, main_frame })
        }

        fn popup(&self, background: bool, click: Option<u8>) -> LinkRoute {
            popup_route(&self.state, self.listed(), OTHER, background, click)
        }
    }

    #[test]
    fn only_the_chosen_keys_open_a_webkit_link_beside_its_page() {
        let mut page = Page::in_window(WindowKind::Main);
        for url in [SAME, OTHER] {
            assert_eq!(page.beside(url, KEY_SHIFT), Some(LinkAction::Peek));
            assert_eq!(
                page.beside(url, KEY_SHIFT | KEY_OPTION),
                Some(LinkAction::Split)
            );
            for keys in [0, KEY_COMMAND, KEY_CONTROL, KEY_SHIFT | KEY_COMMAND] {
                assert_eq!(page.beside(url, keys), None, "{url} {keys}");
            }
        }
        assert_eq!(page.beside("mailto:a@b.example", KEY_SHIFT), None);
        page.set("peekModifier", "off");
        assert_eq!(page.beside(OTHER, KEY_SHIFT), None);
    }

    #[test]
    fn a_pinned_webkit_page_peeks_only_links_that_leave_its_site() {
        let mut page = Page::in_window(WindowKind::Main);
        assert_eq!(page.beside(OTHER, 0), None);
        page.pin();
        assert_eq!(page.beside(OTHER, 0), Some(LinkAction::Peek));
        assert_eq!(page.beside(SAME, 0), None);
        let framed = LinkClick {
            keys: 0,
            main_frame: false,
        };
        assert_eq!(action_for(&page.state, &page.tab, OTHER, framed), None);
        page.set("peekLinksToOtherSites", false);
        assert_eq!(page.beside(OTHER, 0), None);
    }

    #[test]
    fn a_clicked_webkit_new_tab_link_follows_the_setting() {
        let mut page = Page::in_window(WindowKind::Main);
        assert_eq!(page.popup(false, Some(0)), LinkRoute::Peek);
        assert_eq!(page.popup(false, Some(KEY_SHIFT)), LinkRoute::Peek);
        assert_eq!(page.popup(true, Some(KEY_COMMAND)), LinkRoute::Tab);
        assert_eq!(page.popup(false, None), LinkRoute::Tab, "no click, no peek");
        page.set("newTabLinksOpenIn", "tab");
        assert_ne!(page.popup(false, Some(0)), LinkRoute::Peek);
    }

    #[test]
    fn a_window_a_webkit_script_opens_counts_the_keys_of_the_click() {
        let page = Page::in_window(WindowKind::Main);
        let now = Instant::now();
        let mouse = |keys| MouseUp {
            at: Some(now),
            keys,
            seq: 1,
            ..MouseUp::default()
        };
        let opened = |click, keys| page.popup(false, with_mouse_keys(click, &mouse(keys), now));
        assert_eq!(opened(Some(0), 0), LinkRoute::Peek);
        assert_eq!(opened(Some(0), KEY_OPTION), LinkRoute::Tab);
        assert_eq!(opened(Some(0), KEY_COMMAND), LinkRoute::Tab);
        assert_eq!(opened(None, 0), LinkRoute::Tab, "no click, no peek");
        let long_ago = now + std::time::Duration::from_secs(60);
        assert_eq!(
            with_mouse_keys(Some(0), &mouse(KEY_OPTION), long_ago),
            Some(0)
        );
    }

    #[test]
    fn webkit_links_in_other_windows_and_peeks_stay_where_they_are() {
        for kind in [WindowKind::Incognito, WindowKind::LittleArdia] {
            let page = Page::in_window(kind);
            assert_eq!(page.beside(OTHER, KEY_SHIFT), None, "{kind:?}");
            assert_ne!(page.popup(false, Some(0)), LinkRoute::Peek, "{kind:?}");
        }
        let mut page = Page::in_window(WindowKind::Main);
        let window = page.listed().window_id.clone();
        page.act(Action::OpenPeek {
            window,
            url: OTHER.into(),
            source: Some(page.tab.clone()),
        });
        page.tab = page
            .state
            .tabs
            .values()
            .find(|tab| tab.live.peek)
            .expect("the peek")
            .id
            .clone();
        assert_eq!(page.beside(SAME, KEY_SHIFT), None);
        assert_eq!(page.popup(false, Some(0)), LinkRoute::Tab);
    }
}
