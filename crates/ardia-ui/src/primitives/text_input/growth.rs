use std::ops::RangeInclusive;

use gpui::{AvailableSpace, Context, LayoutId, Pixels, Style, Window, size};

use super::{InputLine, TextInput, WrappedText};
use crate::scale::px;

impl TextInput {
    pub fn set_multiline(&mut self, multiline: bool, cx: &mut Context<Self>) {
        if self.options.multiline != multiline {
            self.options.multiline = multiline;
            self.viewport.shape = None;
            if self.normalized(&self.text) != self.text {
                self.set_text(self.text.clone(), false, cx);
                self.clear_history_state();
            }
            cx.notify();
        }
    }

    pub fn set_passes_escape(&mut self, passes: bool) {
        self.options.passes.escape = passes;
    }

    pub fn set_growth(&mut self, rows: Option<RangeInclusive<u16>>, cx: &mut Context<Self>) {
        if self.options.grows != rows {
            self.options.grows = rows;
            cx.notify();
        }
    }
}

impl InputLine {
    fn grown_height(&self, rows: &RangeInclusive<u16>, content: Pixels) -> Pixels {
        let least = self.line_height * f32::from((*rows.start()).max(1));
        let most = self.line_height * f32::from((*rows.end()).max(*rows.start()).max(1));
        content.max(least).min(most)
    }

    pub(super) fn request_growing_layout(
        &self,
        style: Style,
        rows: RangeInclusive<u16>,
        window: &mut Window,
    ) -> LayoutId {
        let line = self.clone();
        let font = window.text_style().font();
        window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(0.),
            });
            let shape = line.shape_in(line.input.read(cx), width, font.clone(), window);
            let content = shape.wrapped.as_ref().map_or(px(0.), WrappedText::height);
            size(width, line.grown_height(&rows, content))
        })
    }
}
