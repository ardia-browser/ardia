use gpui::{AnyElement, InteractiveElement, IntoElement, MouseButton, Styled, div};

use crate::window::layout::{ChromeLayout, Rect};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameDragArea {
    pub claimed: Vec<Rect>,
}

impl FrameDragArea {
    pub fn of(layout: &ChromeLayout) -> Self {
        let claimed = [
            Some(layout.card),
            layout.sidebar,
            layout.peek,
            layout.strip,
            layout.resize,
        ]
        .into_iter()
        .flatten()
        .filter(|rect| rect.w > 0.0 && rect.h > 0.0)
        .collect();
        FrameDragArea { claimed }
    }

    pub fn moves_window(&self, x: f32, y: f32) -> bool {
        !self.claimed.iter().any(|rect| rect.contains(x, y))
    }
}

pub fn frame_drag_layer(area: FrameDragArea, full_screen: bool) -> AnyElement {
    if full_screen {
        return div().into_any_element();
    }
    div()
        .id("window-frame-drag")
        .debug_selector(|| "window-frame-drag".into())
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, move |event, window, _| {
            let (x, y) = crate::scale::logical_point(event.position);
            if !area.moves_window(x, y) {
                return;
            }
            if event.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                crate::sidebar::header::move_window_natively(window);
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> FrameDragArea {
        FrameDragArea {
            claimed: vec![Rect::new(9.0, 9.0, 982.0, 682.0)],
        }
    }

    #[test]
    fn the_frame_around_the_card_moves_the_window() {
        let area = area();
        assert!(area.moves_window(500.0, 4.0));
        assert!(area.moves_window(4.0, 300.0));
        assert!(area.moves_window(995.0, 300.0));
        assert!(area.moves_window(500.0, 695.0));
    }

    #[test]
    fn a_press_on_the_card_stays_with_the_card() {
        assert!(!area().moves_window(500.0, 300.0));
        assert!(!area().moves_window(9.0, 9.0));
    }

    #[test]
    fn a_shown_sidebar_keeps_its_presses() {
        let mut area = area();
        area.claimed.push(Rect::new(0.0, 0.0, 190.0, 700.0));
        assert!(!area.moves_window(4.0, 300.0));
        assert!(area.moves_window(995.0, 300.0));
    }
}
