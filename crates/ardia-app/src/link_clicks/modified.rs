use std::time::Instant;

use ardia_engine::EngineTabId;
use ardia_state::TabId;
use ardia_state::windows::WindowKind;

use crate::coordinator::AppCoordinator;

static MODIFIED_LINK: crate::control_scope::PerScope<Option<(TabId, bool, Instant)>> =
    crate::control_scope::PerScope::new();

pub fn note_modified_link(source: Option<TabId>, shift: bool, at: Instant) {
    MODIFIED_LINK.with(|click| *click = source.map(|tab| (tab, shift, at)));
}

fn take_modified_link(source: &TabId, disposition: &str, now: Instant) -> bool {
    MODIFIED_LINK
        .with(Option::take)
        .is_some_and(|(tab, shifted, at)| {
            &tab == source
                && now.saturating_duration_since(at) <= crate::new_tab_links::CLICK_LIFETIME
                && matches!(
                    (shifted, disposition),
                    (false, "background_tab") | (true, "foreground_tab")
                )
        })
}

pub(super) fn clear() {
    MODIFIED_LINK.with(|click| *click = None);
}

impl AppCoordinator {
    pub(crate) fn clicked_disposition<'a>(
        &self,
        tab: EngineTabId,
        opener: EngineTabId,
        disposition: &'a str,
        url: &str,
        modified: bool,
    ) -> &'a str {
        let Some(source) = self.state_tab(opener) else {
            return disposition;
        };
        let clicked = modified || take_modified_link(&source, disposition, self.clock_now());
        if !clicked || !self.reverse_link_click(&source, url) {
            return disposition;
        }
        match disposition {
            "background_tab" => {
                self.note_unmatched_link(tab);
                "foreground_tab"
            }
            "foreground_tab" => "background_tab",
            other => other,
        }
    }

    pub(crate) fn reverse_link_click(&self, source: &TabId, url: &str) -> bool {
        let state = self.store().snapshot();
        state.settings.links_open_in_front
            && state
                .tab(source.as_str())
                .and_then(|tab| state.window(tab.window_id.as_str()))
                .is_some_and(|window| {
                    matches!(window.kind, WindowKind::Main | WindowKind::Incognito)
                })
            && !crate::content_blocker::is_blocked_page(url)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::link_clicks::note_input;

    #[test]
    fn modified_links_expire_on_input_and_apply_to_one_matching_opener() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let ids = ardia_state::ids::IdGen::with_launch("click");
        let source = ids.tab();
        let other = ids.tab();
        let at = Instant::now();
        for shift in [false, true] {
            for opener in [&source, &other] {
                for disposition in [
                    "foreground_tab",
                    "background_tab",
                    "popup",
                    "window",
                    "adopted",
                ] {
                    for age in [0, 2000, 2001] {
                        for pressed in [true, false] {
                            note_modified_link(Some(source.clone()), shift, at);
                            let now = at + Duration::from_millis(age);
                            if pressed {
                                note_input(now);
                            }
                            let expected = if shift {
                                "foreground_tab"
                            } else {
                                "background_tab"
                            };
                            assert_eq!(
                                take_modified_link(opener, disposition, now),
                                !pressed
                                    && age <= 2000
                                    && opener == &source
                                    && disposition == expected
                            );
                            assert!(!take_modified_link(&source, expected, now));
                        }
                    }
                }
            }
        }
    }
}
