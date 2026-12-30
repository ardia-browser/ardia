use super::{ActionError, Topics, Tx};
use crate::ids::WindowId;
use crate::model::Frame;
use crate::state::BrowserState;
use crate::windows::{BrowserWindow, LAST_WINDOW_PLACEMENT, WindowKind, WindowPlacement};
use serde::Deserialize;
use std::sync::Arc;

impl BrowserState {
    pub fn last_window_placement(&self) -> Option<WindowPlacement> {
        let saved = self.persisted.extra.get(LAST_WINDOW_PLACEMENT)?;
        WindowPlacement::deserialize(saved)
            .ok()
            .filter(|last| last.frame.is_valid())
    }
}

impl Tx<'_> {
    pub(super) fn set_window_frame(
        &mut self,
        window: &WindowId,
        frame: Option<Frame>,
        position_known: Option<bool>,
        maximized: bool,
        fitted: bool,
    ) -> Result<(), ActionError> {
        let frame = frame.filter(Frame::is_valid);
        let current = self.require_window(window)?;
        let resized = match (current.frame, frame) {
            (Some(was), Some(now)) => was.width != now.width || was.height != now.height,
            (None, Some(_)) => true,
            (_, None) => false,
        };
        let little = current.kind == WindowKind::LittleArdia;
        self.edit_window(window, Topics::WINDOWS, |w| {
            if maximized && !w.maximized {
                w.restored_frame = w.frame;
            }
            w.frame = frame;
            w.position_known = frame.and(position_known);
            w.maximized = maximized;
        })?;
        if let Some(frame) = frame.filter(|_| little && resized && !fitted) {
            self.remember_little_ardia_size(frame);
        }
        Ok(())
    }

    fn remember_little_ardia_size(&mut self, frame: Frame) {
        let size = [frame.width.round(), frame.height.round()];
        if self.s.settings.little_ardia_size == size {
            return;
        }
        Arc::make_mut(&mut self.s.settings).little_ardia_size = size;
        self.out.changes.note(Topics::SETTINGS, false);
    }

    pub(super) fn is_last_main_window(&self, window: &WindowId) -> bool {
        self.s
            .windows
            .get(window)
            .is_some_and(|w| w.kind == WindowKind::Main)
            && self
                .s
                .windows
                .values()
                .all(|o| o.id == *window || o.kind != WindowKind::Main)
    }

    pub(super) fn remember_last_window_placement(&mut self, w: &BrowserWindow) {
        let Some(frame) = w.frame.filter(Frame::is_valid) else {
            return;
        };
        let placement = WindowPlacement {
            frame,
            position_known: w.position_known,
            maximized: w.maximized,
        };
        if let Ok(saved) = serde_json::to_value(placement) {
            Arc::make_mut(&mut self.s.persisted)
                .extra
                .insert(LAST_WINDOW_PLACEMENT.to_owned(), saved);
        }
    }
}
