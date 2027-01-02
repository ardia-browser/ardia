use gpui::{AnyElement, Context, IntoElement, Styled, Window, canvas};

use super::{dismiss, interrupt, pointer_in_card, shown_tab, with_state};
use crate::media::seek;
use crate::window::browser_window::BrowserWindowView;

fn owner(window_key: &str) -> String {
    format!("mini:{window_key}")
}

pub(crate) fn mini_held(window_key: &str) -> bool {
    with_state(window_key, |s| s.shown.is_some()) && seek::player_held_under(&owner(window_key))
}

pub(super) fn release(window_key: &str) {
    seek::release_player_under(&owner(window_key));
}

impl BrowserWindowView {
    pub(crate) fn drop_departed_player(&self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.window_id.as_str();
        if !mini_held(key) {
            return;
        }

        let departed = shown_tab(key)
            .is_some_and(|tab| !self.state.view_tabs(key, None).iter().any(|t| t.id == tab));
        if departed {
            interrupt(key, window, cx);
        }
    }
}

pub(super) fn dismiss_after_loss(window_key: &str, was_held: bool) -> Option<AnyElement> {
    if !was_held || mini_held(window_key) {
        return None;
    }

    let key = window_key.to_owned();

    Some(
        canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                window.defer(cx, move |window, cx| {
                    let pointer = window.mouse_position();
                    let resting = with_state(&key, |s| {
                        s.shown.as_ref().is_some_and(|shown| {
                            shown.anchor.contains(&pointer) || pointer_in_card(s, pointer)
                        })
                    });
                    if !resting {
                        dismiss(&key, window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element(),
    )
}
