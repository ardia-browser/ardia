use std::sync::Arc;

use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, TabId, WindowId};
use gpui::{Context, KeyDownEvent, Subscription, Window};

use super::{asking_tab, share, with_picker};
use crate::host::UiHost;
use crate::little_ardia::LittleArdiaWindowView;
use crate::omnibox::CommandPanel;
use crate::window::browser_window::BrowserWindowView;

pub(crate) struct Asked<'a> {
    host: &'a Arc<dyn UiHost>,
    state: &'a BrowserState,
    window: &'a WindowId,
    panel: &'a CommandPanel,
}

impl Asked<'_> {
    fn bar_open(&self) -> bool {
        self.panel.is_open() && !self.panel.is_hero()
    }

    fn refuses(&self) -> bool {
        asking_tab(self.host, self.state, self.window)
            .is_some_and(|tab| picker_key(self.host, &tab, "escape"))
    }

    fn answers(&self, event: &KeyDownEvent) -> bool {
        asking_tab(self.host, self.state, self.window).is_some_and(|tab| {
            (self.in_main_page(&tab) || self.means_the_picker(&tab, event))
                && picker_key(self.host, &tab, &event.keystroke.key)
        })
    }

    fn means_the_picker(&self, tab: &TabId, event: &KeyDownEvent) -> bool {
        let plain = !event.is_held && !event.keystroke.modifiers.modified();
        event.keystroke.key == "escape" || (plain && pressed_last(self.host, tab))
    }

    fn in_main_page(&self, tab: &TabId) -> bool {
        let window = self.window.as_str();
        self.state
            .window(window)
            .is_some_and(|window| window.kind != WindowKind::LittleArdia)
            && self
                .state
                .active_tab(window)
                .is_some_and(|active| active.id == *tab)
    }

    fn answers_over_page(&self, event: &KeyDownEvent) -> bool {
        if event.is_held
            || event.keystroke.modifiers.modified()
            || self.bar_open()
            || self.state.fullscreen_tab(self.window.as_str()).is_some()
        {
            return false;
        }
        asking_tab(self.host, self.state, self.window).is_some_and(|tab| {
            self.means_the_picker(&tab, event) && picker_key(self.host, &tab, &event.keystroke.key)
        })
    }
}

fn pressed_last(host: &Arc<dyn UiHost>, tab: &TabId) -> bool {
    host.display_request(tab)
        .is_some_and(|request| with_picker(tab, &request.id, |state| state.pressed_last))
}

pub(crate) trait SharesScreen: Sized + 'static {
    fn asked(&self) -> Asked<'_>;

    fn refuses_to_share(&self) -> bool {
        let asked = self.asked();
        !asked.bar_open() && asked.refuses()
    }

    fn share_picker_takes_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self.asked();
        if !asked.bar_open() && asked.answers(event) {
            cx.stop_propagation();
            window.refresh();
        }
    }

    fn share_picker_keys_over_page(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let me = window.window_handle().window_id();
        let view = cx.weak_entity();
        cx.take_keys_before_native_views(move |event, window, cx| {
            let taken = window.window_handle().window_id() == me
                && view
                    .read_with(cx, |view, _| view.asked().answers_over_page(event))
                    .unwrap_or(false);
            if taken {
                window.refresh();
            }
            taken
        })
    }
}

impl SharesScreen for BrowserWindowView {
    fn asked(&self) -> Asked<'_> {
        Asked {
            host: &self.host,
            state: &self.state,
            window: &self.window_id,
            panel: &self.panel,
        }
    }
}

impl SharesScreen for LittleArdiaWindowView {
    fn asked(&self) -> Asked<'_> {
        Asked {
            host: &self.host,
            state: &self.state,
            window: &self.window_id,
            panel: &self.panel,
        }
    }
}

fn picker_key(host: &Arc<dyn UiHost>, tab: &TabId, key: &str) -> bool {
    let Some(request) = host.display_request(tab) else {
        return false;
    };
    let (order, columns, selected) = with_picker(tab, &request.id, |state| {
        (
            state.order.clone(),
            state.columns.max(1),
            state.picked.get(&state.segment).cloned(),
        )
    });
    let at = selected
        .as_ref()
        .and_then(|id| order.iter().position(|(card, _)| card == id));
    let step = |delta: isize| -> Option<usize> {
        if order.is_empty() {
            return None;
        }
        Some(match at {
            None => 0,
            Some(at) => (at as isize + delta).clamp(0, order.len() as isize - 1) as usize,
        })
    };
    let next = match key {
        "escape" => {
            host.screen_share_command(crate::host::ScreenShareCommand::AnswerRequest {
                tab: tab.clone(),
                request: request.id,
                source: None,
                audio: false,
            });
            return true;
        }
        "enter" => {
            share(host, tab, &request.id, at.map(|i| order[i].clone()));
            return true;
        }
        "left" => step(-1),
        "right" => step(1),
        "up" => step(-(columns as isize)),
        "down" => step(columns as isize),
        _ => return false,
    };
    if let Some(next) = next {
        let id = order[next].0.clone();
        with_picker(tab, &request.id, |state| {
            let segment = state.segment;
            state.picked.insert(segment, id);
        });
    }
    true
}
