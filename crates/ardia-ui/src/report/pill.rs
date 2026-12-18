use crate::primitives::tokens::typography::TextRole;
use std::sync::Arc;

use gpui::{
    Context, FontWeight, IntoElement, ParentElement, Render, Styled, Window, div, prelude::*,
};

use crate::host::UiHost;
use crate::primitives::theme_bridge::hsla;
use crate::scale::px;
use ardia_theme::tokens::{media, pill_height};

use super::format_duration;
use super::state::{RecordingState, ReportCommand};
use crate::primitives::tokens::space;

pub const HEIGHT: f32 = pill_height::BAR;
pub const STOP_HEIGHT: f32 = pill_height::CHIP;
pub const DOT: f32 = 8.0;
pub const PAD: f32 = ardia_theme::tokens::space::M;

pub fn pill_fill(dark: bool) -> gpui::Hsla {
    crate::primitives::controls::overlay_roles(dark)
        .report_pill
        .unwrap_or_else(|| hsla(media::HUD))
}

pub fn pill_seconds(recording: &RecordingState) -> f64 {
    match recording {
        RecordingState::Recording { seconds, .. } => *seconds,
        _ => 0.0,
    }
}

pub struct RecordingPillView {
    host: Arc<dyn UiHost>,
}

impl RecordingPillView {
    pub fn new(host: Arc<dyn UiHost>) -> Self {
        RecordingPillView { host }
    }
}

impl Render for RecordingPillView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let seconds = self
            .host
            .report()
            .map_or(0.0, |view| pill_seconds(&view.recording));
        let host = Arc::clone(&self.host);
        let white = hsla(media::FOREGROUND);
        let fill = pill_fill(crate::look::system_dark(window.appearance()));
        div()
            .debug_selector(|| "report-recording-pill".into())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                TextRole::BodyEmphasis
                    .apply(div())
                    .h(px(HEIGHT))
                    .pl(px((HEIGHT - DOT) / 2.))
                    .pr(px(space::XS))
                    .flex()
                    .items_center()
                    .gap(px(space::ML))
                    .rounded_full()
                    .bg(fill)
                    .border(px(crate::primitives::tokens::HAIRLINE))
                    .border_color(hsla(media::HUD_BORDER))
                    .text_color(white)
                    .child(
                        div()
                            .size(px(DOT))
                            .rounded_full()
                            .bg(hsla(media::RECORDING)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S))
                            .child(crate::i18n::t("Recording"))
                            .child(
                                div()
                                    .text_color(hsla(media::HUD_SECONDARY))
                                    .child(format_duration(seconds)),
                            ),
                    )
                    .child(
                        crate::primitives::controls::media_action(
                            "report-recording-stop",
                            "Stop",
                            STOP_HEIGHT,
                            move |_, _, _| host.report_command(ReportCommand::StopRecording),
                        )
                        .child(
                            div()
                                .size(px(DOT))
                                .rounded(px(ardia_theme::tokens::radius::badge().min(DOT / 4.)))
                                .bg(white),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::i18n::t("Stop")),
                        ),
                    ),
            )
            .p(px(PAD))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unthemed_pill_keeps_its_dark_glass() {
        let _base = ardia_theme::theme_file::base_theme_here(None);
        assert_eq!(pill_fill(true), hsla(media::HUD));
        assert_eq!(pill_fill(false), hsla(media::HUD));
    }
}
