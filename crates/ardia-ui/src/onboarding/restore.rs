use std::rc::Rc;

use ardia_state::Action;
use ardia_state::actions::ProfilePatch;
use gpui::Context;

use super::OnboardingWindowView;
use crate::window::caption_buttons::CloseWith;

impl OnboardingWindowView {
    pub(super) fn revert_color(&mut self, touched: bool) {
        if !touched {
            return;
        }
        if let Some(baseline) = self.look_baseline.take() {
            self.host.dispatch(Action::UpdateProfile {
                profile: baseline.profile,
                patch: ProfilePatch {
                    color: Some(baseline.color),
                    theme: Some(baseline.theme),
                    ..ProfilePatch::default()
                },
            });
            self.refresh_state();
        }
    }

    pub(super) fn restore_previews(&mut self) {
        let (effects, color) = self.flow.revert_all();
        self.apply(effects);
        self.revert_color(color.is_some());
    }

    pub(super) fn closes_a_redo(&self, cx: &Context<Self>) -> CloseWith {
        let view = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = view.update(cx, |view, _| {
                if view.flow.redo {
                    view.restore_previews();
                }
            });
            window.remove_window();
        })
    }
}
