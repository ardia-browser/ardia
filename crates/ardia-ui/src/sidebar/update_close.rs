use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_theme::layout::sidebar;
use ardia_theme::motion::CubicBezier;
use ardia_theme::motion::duration;
use ardia_theme::tokens::space;
use gpui::{
    Animation, AnimationExt, AnyElement, Hsla, IntoElement, ParentElement, Styled, div, prelude::*,
};

use crate::content::toolbar::mix;
use crate::host::UpdateNotice;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::shapes::dot;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::sidebar::header::{DOWNLOADS_SIZE, footer_downloads_inset};
use crate::sidebar::update_button::{GLYPH, appear_level};
use crate::sidebar::{motion_clock, row_look, update_row};
use crate::window::chrome::Chrome;

pub const FLIGHT: Duration = duration::SLOWER;
pub const ROW_FADE: Duration = duration::BASE;
pub const DOT_LANDED: Duration = duration::LONG;
const REMEMBERED: Duration = duration::LONGER;
const RECOLORED_BY: f32 = 0.3;

crate::window::forget::window_state! {
    static CLOSED: HashMap<String, Closed>;
}

#[derive(Clone, Copy, Debug)]
struct Closed {
    at: Instant,
    row_bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    left: f32,
    up: f32,
    from: Hsla,
}

impl Flight {
    pub fn offset(self, delta: f32) -> (f32, f32) {
        let remaining = |curve: CubicBezier| 1.0 - curve.ease(f64::from(delta)) as f32;
        (
            -self.left * remaining(CubicBezier::FOLD_ACROSS),
            -self.up * remaining(CubicBezier::FOLD_DOWN),
        )
    }
}

pub fn begin(window: &str, row_bottom: f32) {
    let closed = Closed {
        at: motion_clock::now(),
        row_bottom,
    };
    CLOSED.with_borrow_mut(|windows| windows.insert(window.to_owned(), closed));
}

fn just_closed(c: &Chrome) -> Option<Closed> {
    if c.host.update_notice() != Some(UpdateNotice::Ready { closed: true }) {
        return None;
    }
    CLOSED
        .with_borrow(|windows| windows.get(c.window.id.as_str()).copied())
        .filter(|closed| motion_clock::since(closed.at) < REMEMBERED)
}

pub fn flight(c: &Chrome) -> Option<Flight> {
    just_closed(c).map(|closed| {
        let corner = footer_downloads_inset() + DOWNLOADS_SIZE / 2.0;
        let row_mark = sidebar::INSET + sidebar::ROW_CONTENT_LEFT + GLYPH / 2.0;
        Flight {
            left: c.layout.sidebar_width - corner - row_mark,
            up: closed.row_bottom + sidebar::row_height() / 2.0 - corner,
            from: update_row::tint(c, UpdateNotice::Ready { closed: false }).ink(),
        }
    })
}

pub fn flying_mark(flight: Flight, glyph: f32, to: Hsla) -> AnyElement {
    div()
        .debug_selector(|| "update-button-mark".into())
        .relative()
        .size(px(glyph))
        .with_animation(
            "update-close-flight",
            Animation::new(FLIGHT),
            move |mark, delta| {
                let (x, y) = flight.offset(delta);
                let color = mix(flight.from, to, (delta / RECOLORED_BY).min(1.0));
                mark.left(px(x))
                    .top(px(y))
                    .child(icon(Icon::Reload, glyph, color))
            },
        )
        .into_any_element()
}

pub fn dot_level(delta: f32) -> f32 {
    let landing = FLIGHT.as_secs_f32() / DOT_LANDED.as_secs_f32();
    appear_level((delta - landing) / (1.0 - landing))
}

pub fn landing_dot(color: Hsla) -> AnyElement {
    div()
        .child(dot(space::S, color))
        .with_animation(
            "update-close-dot",
            Animation::new(DOT_LANDED),
            |dot, delta| dot.opacity(dot_level(delta)),
        )
        .into_any_element()
}

pub fn fading_row(c: &Chrome) -> Option<AnyElement> {
    let closed = just_closed(c)?;
    let notice = UpdateNotice::Ready { closed: false };
    let tint = update_row::tint(c, notice);
    let title = update_row::shown_title(c, notice);
    let ink = tint.ink();
    let height = sidebar::row_height();
    Some(
        update_row::sized_text(c, TextRole::BodyStrong)
            .debug_selector(|| "update-row-fading".into())
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(closed.row_bottom))
            .h(px(height))
            .pl(px(sidebar::ROW_CONTENT_LEFT + GLYPH + space::S))
            .flex()
            .items_center()
            .rounded(px(row_look::chrome_radius()))
            .bg(tint.fill().unwrap_or(c.p.text))
            .with_animation(
                "update-row-fade",
                Animation::new(ROW_FADE),
                move |row, delta| {
                    let words = (1.0 - 2.0 * delta).max(0.0);
                    row.opacity(1.0 - appear_level(delta))
                        .text_color(ink.opacity(words))
                        .child(title.clone())
                },
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_leaves_the_row_and_lands_home_without_overshooting() {
        let flight = Flight {
            left: 200.0,
            up: 40.0,
            from: gpui::black(),
        };
        let path: Vec<(f32, f32)> = (0..=60).map(|i| flight.offset(i as f32 / 60.0)).collect();
        assert_eq!(path[0], (-200.0, -40.0));
        assert_eq!(path[60], (0.0, 0.0));
        for step in path.windows(2) {
            assert!(step[1].0 >= step[0].0 - 1e-3 && step[1].1 >= step[0].1 - 1e-3);
        }
        assert!(path.iter().all(|(x, y)| *x <= 0.0 && *y <= 0.0));
    }

    #[test]
    fn the_dot_waits_for_the_icon_to_land() {
        let landing = FLIGHT.as_secs_f32() / DOT_LANDED.as_secs_f32();
        assert_eq!(dot_level(0.0), 0.0);
        assert_eq!(dot_level(landing), 0.0);
        assert!(dot_level(landing + 0.1) > 0.0);
        assert_eq!(dot_level(1.0), 1.0);
    }

    #[test]
    fn a_close_is_forgotten_only_after_everything_has_settled() {
        assert!(REMEMBERED > FLIGHT.max(DOT_LANDED).max(ROW_FADE));
    }
}
