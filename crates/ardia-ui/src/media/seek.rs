use std::collections::HashMap;

use ardia_state::TabId;
use gpui::{Bounds, Pixels};

use crate::media::volume;

const HOVER_SEGMENTS: f32 = 40.0;

crate::window::forget::window_state! {
    static SEEKS: HashMap<String, SeekState> where crate::media::mini_player::player_of;
}

#[derive(Clone, Debug, Default)]
pub(super) struct SeekState {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) hover: Option<f32>,
    pub(super) drag: Option<f32>,
    pub(super) dragged_tab: Option<TabId>,
}

impl SeekState {
    fn end_drag(&mut self) {
        self.drag = None;
        self.dragged_tab = None;
    }
}

pub(super) fn seek_state(key: &str) -> SeekState {
    SEEKS.with(|s| s.borrow().get(key).cloned().unwrap_or_default())
}

pub(super) fn begin_seek(key: &str, tab: &TabId, fraction: f32) {
    update_seek(key, |s| {
        s.drag = Some(fraction);
        s.dragged_tab = Some(tab.clone());
    });
}

pub fn end_seek(key: &str) {
    SEEKS.with(|s| {
        if let Some(state) = s.borrow_mut().get_mut(key) {
            state.end_drag();
        }
    });
}

pub(super) fn seek_for_tab(key: &str, tab: &TabId) -> SeekState {
    let state = seek_state(key);
    if state.drag.is_some() && state.dragged_tab.as_ref() != Some(tab) {
        end_seek(key);
        return seek_state(key);
    }
    state
}

pub(super) fn update_seek(key: &str, change: impl FnOnce(&mut SeekState)) {
    SEEKS.with(|s| change(s.borrow_mut().entry(key.to_owned()).or_default()));
}

pub(super) fn shown_seek_drag(key: &str, tab: &TabId, duration: Option<f64>) -> Option<f32> {
    if duration.is_none() {
        end_seek(key);
        return None;
    }
    seek_for_tab(key, tab).drag
}

pub fn seek_dragging(key: &str) -> bool {
    seek_state(key).drag.is_some()
}

pub fn player_held_under(owner: &str) -> bool {
    let prefix = format!("{owner}:");
    volume::held_under(owner)
        || SEEKS.with(|s| {
            s.borrow()
                .iter()
                .any(|(key, state)| key.starts_with(&prefix) && state.drag.is_some())
        })
}

pub fn release_player_under(owner: &str) {
    let prefix = format!("{owner}:");
    volume::release_under(owner);
    SEEKS.with(|s| {
        for (key, state) in s.borrow_mut().iter_mut() {
            if key.starts_with(&prefix) {
                state.end_drag();
            }
        }
    });
}

pub fn end_player_drags(player: &str) {
    end_seek(&format!("{player}:seek"));
    volume::end_drag(player);
    volume::prune_pills(player, |_| false);
}

pub(super) fn fraction_at(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    let width = f32::from(bounds.size.width).max(1.0);
    ((f32::from(x) - f32::from(bounds.origin.x)) / width).clamp(0.0, 1.0)
}

pub fn hover_segment(fraction: f32) -> f32 {
    ((fraction * HOVER_SEGMENTS)
        .floor()
        .min(HOVER_SEGMENTS - 1.0)
        + 0.5)
        / HOVER_SEGMENTS
}
