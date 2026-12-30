use gpui::{Context, Window};

use super::OnboardingWindowView;
use super::flow::{self, QuestionId};

impl OnboardingWindowView {
    pub(crate) fn can_key_forward_in(&self, flow_cx: &flow::Context) -> bool {
        match self.flow.current(flow_cx) {
            Some(QuestionId::Source) => self.setup_code.is_none(),
            Some(QuestionId::Outro) | None => false,
            Some(_) => true,
        }
    }

    pub(crate) fn key_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fcx = self.context();
        let Some(id) = self.flow.current(&fcx) else {
            return;
        };
        match id {
            QuestionId::Source if self.setup_code.is_some() => {}
            QuestionId::Source if self.flow.source.is_none() => self.skip(true, window, cx),
            QuestionId::Pins if self.flow.extras.pins.is_none() => self.skip(true, window, cx),
            QuestionId::Default => self.skip(false, window, cx),
            QuestionId::Plugins => self.plugins_key_forward(window, cx),
            QuestionId::Outro => {}
            QuestionId::Source
            | QuestionId::Tabs
            | QuestionId::Color
            | QuestionId::Style
            | QuestionId::Address
            | QuestionId::Cmdl
            | QuestionId::NewTab
            | QuestionId::NewTabPosition
            | QuestionId::CtrlTab
            | QuestionId::Tidy
            | QuestionId::Quit
            | QuestionId::Windows
            | QuestionId::TabsMore
            | QuestionId::Appearance
            | QuestionId::Frame
            | QuestionId::SiteColor
            | QuestionId::LookMore
            | QuestionId::Engine
            | QuestionId::Pins
            | QuestionId::Links => self.forward(window, cx),
        }
    }
}
