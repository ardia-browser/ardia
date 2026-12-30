use gpui::{Context, Window};

use super::OnboardingWindowView;
use super::flow::{QuestionId, Step};

impl OnboardingWindowView {
    pub(crate) fn scroll_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current() == Some(QuestionId::Plugins) {
            self.move_past_plugins(window, cx);
        } else {
            self.key_forward(window, cx);
        }
    }

    pub(crate) fn click_next_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current() == Some(QuestionId::Plugins) {
            self.move_past_plugins(window, cx);
        } else if self.flow.step == Step::Source {
            self.key_forward(window, cx);
        } else {
            self.forward(window, cx);
        }
    }
}
