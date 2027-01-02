use gpui::AnyElement;
use state::shortcuts::Platform;

use super::{
    CaptionInk, CloseWith, Control, LIGHT_METRICS, Metrics, Sides, WindowFrame, caption_metrics_of,
    corner_row, inked_caption_button, lights, platform, sides, traffic_light,
};
use crate::look::Palette;

pub struct UtilityButtons {
    sides: Sides,
    first: [f32; 2],
    metrics: Metrics,
}

pub fn caption_buttons(
    first_light: [f32; 2],
    maximized: bool,
    frame: WindowFrame,
) -> UtilityButtons {
    let platform = platform();
    let mut sides = sides(platform, maximized, frame);
    let traffic_lights = lights(&sides.trailing);
    if traffic_lights {
        sides.leading = std::mem::take(&mut sides.trailing);
    }
    let [x, y] = first_light;
    let (metrics, start) = if traffic_lights {
        (LIGHT_METRICS, x - LIGHT_METRICS.lead)
    } else if platform == Platform::Windows {
        let metrics = corner_row::flush_metrics(corner_row::TOOLBAR_BUTTON_WIDTH, y * 2.0);
        (metrics, metrics.button / 2.0)
    } else {
        let metrics = caption_metrics_of(platform);
        (metrics, x - metrics.lead)
    };
    UtilityButtons {
        sides,
        first: [start, y],
        metrics,
    }
}

impl UtilityButtons {
    pub fn within(mut self, width: f32) -> Self {
        if platform() == Platform::Windows {
            let button = corner_row::small_window_button_width(width);
            self.metrics = corner_row::flush_metrics(button, self.metrics.height);
            self.first[0] = button / 2.0;
        }
        self
    }

    fn room(&self, row: &[Control]) -> f32 {
        if row.is_empty() {
            return 0.0;
        }
        self.first[0] + (row.len() - 1) as f32 * self.metrics.pitch + self.metrics.button / 2.0
    }

    pub fn leading(&self) -> f32 {
        self.room(&self.sides.leading)
    }

    pub fn trailing(&self) -> f32 {
        self.room(&self.sides.trailing)
    }

    pub fn draw(self, width: f32, p: &Palette, close: CloseWith) -> Vec<AnyElement> {
        let m = self.metrics;
        let right = width - self.trailing() + m.button / 2.0;
        let mut buttons = Vec::with_capacity(self.sides.leading.len() + self.sides.trailing.len());
        for (start, row) in [
            (self.first[0], self.sides.leading),
            (right, self.sides.trailing),
        ] {
            for (index, control) in row.into_iter().enumerate() {
                let center = [start + index as f32 * m.pitch, self.first[1]];
                let close = std::rc::Rc::clone(&close);
                buttons.push(if control.is_light() {
                    traffic_light(control, center, p.dark, close)
                } else {
                    let ink = CaptionInk::of_palette(p);
                    inked_caption_button(control, center, ink, m, m.radius, close)
                });
            }
        }
        buttons
    }
}
