use gpui::Corners;

use super::{ChromeLayout, Rect};

const TOUCHING: f32 = 0.5;

impl ChromeLayout {
    pub fn card_corners(&self) -> Corners<f32> {
        let base = self.page_corner_radius();
        let square = if self.frame.inset > 0.0 {
            let card = self.card;
            let left = card.x.max(0.0);
            let top = card.y.max(0.0);
            let right = (self.width - card.right()).max(0.0);
            let bottom = (self.height - card.bottom()).max(0.0);
            let edges = self.window_edge_corners;
            let outer = |edge: f32, gap_x: f32, gap_y: f32| {
                if edge <= self.window_edge_radius {
                    return base;
                }
                base.max(self.concentric_page_corner(edge, gap_x.max(gap_y)))
            };
            Corners {
                top_left: outer(edges.top_left, left, top),
                top_right: outer(edges.top_right, right, top),
                bottom_right: outer(edges.bottom_right, right, bottom),
                bottom_left: outer(edges.bottom_left, left, bottom),
            }
        } else {
            Corners::all(base)
        };
        if !self.frame.rounds_frameless_cards() {
            return square;
        }
        let (card, beside_sidebar) = (self.card, self.unreserved_card);
        let (out_from_the_window_edge, past_a_panel) = if self.trailing {
            (
                self.width - card.right(),
                beside_sidebar.right() - card.right(),
            )
        } else {
            (card.x, card.x - beside_sidebar.x)
        };
        let radius = self.frame.card_radius.min(out_from_the_window_edge) - past_a_panel.abs();
        let top = (radius - (card.y - beside_sidebar.y).abs()).max(0.0);
        let bottom = (radius - (card.bottom() - beside_sidebar.bottom()).abs()).max(0.0);
        if self.trailing {
            Corners {
                top_right: top,
                bottom_right: bottom,
                ..square
            }
        } else {
            Corners {
                top_left: top,
                bottom_left: bottom,
                ..square
            }
        }
    }

    pub fn corners_in_card(&self, piece: Rect) -> Corners<f32> {
        let card = self.card_corners();
        let left = piece.x <= TOUCHING;
        let top = piece.y <= TOUCHING;
        let right = piece.right() >= self.card.w - TOUCHING;
        let bottom = piece.bottom() >= self.card.h - TOUCHING;
        let inner = if self.frame.rounds_frameless_cards() {
            0.0
        } else {
            self.page_corner_radius()
        };
        let on = |touches: bool, radius: f32| if touches { radius } else { inner };
        Corners {
            top_left: on(top && left, card.top_left),
            top_right: on(top && right, card.top_right),
            bottom_right: on(bottom && right, card.bottom_right),
            bottom_left: on(bottom && left, card.bottom_left),
        }
    }

    pub fn corners_of_pane(&self, pane: Rect) -> Corners<f32> {
        let toolbar = self.toolbar.max(0.0);
        let corners = self.corners_in_card(Rect {
            y: pane.y + toolbar,
            ..pane
        });
        if toolbar > 0.0 && pane.y <= TOUCHING {
            square_top(corners)
        } else {
            corners
        }
    }

    pub fn corners_under_toolbar(&self, pane: Rect) -> Corners<f32> {
        let corners = self.corners_of_pane(pane);
        if self.toolbar > 0.0 {
            square_top(corners)
        } else {
            corners
        }
    }

    pub fn corners_in_window(&self, pane: Rect) -> Corners<f32> {
        let page = self.page();
        self.corners_under_toolbar(Rect {
            x: pane.x - page.x,
            y: pane.y - page.y,
            ..pane
        })
    }
}

fn square_top(corners: Corners<f32>) -> Corners<f32> {
    Corners {
        top_left: 0.0,
        top_right: 0.0,
        ..corners
    }
}

pub trait RoundEach: gpui::Styled + Sized {
    fn round_each(self, corners: Corners<f32>) -> Self {
        self.rounded_tl(crate::scale::px(corners.top_left))
            .rounded_tr(crate::scale::px(corners.top_right))
            .rounded_br(crate::scale::px(corners.bottom_right))
            .rounded_bl(crate::scale::px(corners.bottom_left))
    }

    fn round_top(self, corners: Corners<f32>) -> Self {
        self.round_each(Corners {
            bottom_left: 0.0,
            bottom_right: 0.0,
            ..corners
        })
    }
}

impl<T: gpui::Styled> RoundEach for T {}

#[cfg(test)]
mod tests {
    use super::super::{LayoutInput, chrome_layout};
    use super::*;
    use state::model::EffectiveLayout;

    const WINDOW_RADIUS: f32 = 26.0;

    fn laid(layout: EffectiveLayout, inset: f32, trailing: bool, dock: f32) -> ChromeLayout {
        let mut laid = chrome_layout(LayoutInput {
            width: 1512.0,
            height: 949.0,
            inset,
            sidebar_width: 190.0,
            trailing,
            dock,
            window_radius: WINDOW_RADIUS,
            window_edge_radius: WINDOW_RADIUS,
            ..LayoutInput::for_tests(layout)
        });
        laid.frame = laid.frame.rounding_frameless_cards(WINDOW_RADIUS);
        laid
    }

    fn beside_and_away(corners: Corners<f32>, trailing: bool) -> ([f32; 2], [f32; 2]) {
        let left = [corners.top_left, corners.bottom_left];
        let right = [corners.top_right, corners.bottom_right];
        if trailing {
            (right, left)
        } else {
            (left, right)
        }
    }

    #[test]
    fn the_card_curves_only_beside_a_docked_sidebar_in_a_frameless_window() {
        for layout in [EffectiveLayout::Sidebar, EffectiveLayout::FieldSidebar] {
            for trailing in [false, true] {
                let docked = laid(layout, 0.0, trailing, 1.0);
                assert_eq!(
                    beside_and_away(docked.card_corners(), trailing),
                    ([WINDOW_RADIUS; 2], [0.0; 2]),
                    "{layout:?} trailing {trailing}"
                );
                let hidden = laid(layout, 0.0, trailing, 0.0);
                assert_eq!(hidden.card_corners(), Corners::all(0.0));
                let framed = laid(layout, 9.0, trailing, 1.0);
                assert_eq!(
                    framed.card_corners(),
                    Corners::all(framed.page_corner_radius())
                );
            }
        }
        let strip = laid(EffectiveLayout::TopStrip, 0.0, false, 1.0);
        assert_eq!(strip.card_corners(), Corners::all(0.0));
    }

    #[test]
    fn the_curve_grows_with_the_gap_as_the_sidebar_docks_and_never_reaches_past_it() {
        for trailing in [false, true] {
            let mut last = 0.0;
            for step in 0..=1000 {
                let at = laid(
                    EffectiveLayout::Sidebar,
                    0.0,
                    trailing,
                    step as f32 / 1000.0,
                );
                let gap = if trailing {
                    at.width - at.card.right()
                } else {
                    at.card.x
                };
                let ([top, bottom], away) = beside_and_away(at.card_corners(), trailing);
                assert_eq!((top, away), (bottom, [0.0; 2]), "step {step}");
                assert!(top <= gap + 0.001, "step {step}: {top} past a {gap} pt gap");
                assert!(top >= last - 0.001, "step {step}: {top} after {last}");
                last = top;
            }
            assert_eq!(last, WINDOW_RADIUS);
        }
    }

    #[test]
    fn a_panel_between_the_sidebar_and_the_page_squares_the_page_off_as_it_opens() {
        let mut last = WINDOW_RADIUS;
        for size in 0..=60 {
            let mut at = laid(EffectiveLayout::Sidebar, 0.0, false, 1.0);
            at.reserve_docks_and_side_panels([size as f32, 0.0, 0.0, 0.0], 0.0);
            let radius = at.card_corners().bottom_left;
            assert!(radius <= last, "{size} pt: {radius} after {last}");
            last = radius;
        }
        assert_eq!(last, 0.0);
        let mut far = laid(EffectiveLayout::Sidebar, 0.0, false, 1.0);
        far.reserve_docks_and_side_panels([0.0, 240.0, 0.0, 0.0], 300.0);
        assert_eq!(
            beside_and_away(far.card_corners(), false),
            ([WINDOW_RADIUS; 2], [0.0; 2]),
            "panels on the far side leave the curve alone"
        );
    }

    #[test]
    fn split_panes_curve_only_where_they_touch_the_card_corner_beside_the_sidebar() {
        let at = laid(EffectiveLayout::Sidebar, 0.0, false, 1.0);
        let page = at.page();
        let half = page.w / 2.0;
        let round = |bottom_left: f32| Corners {
            bottom_left,
            ..Corners::default()
        };
        for (pane, bottom_left) in [
            (Rect::new(0.0, 0.0, half - 1.0, page.h), WINDOW_RADIUS),
            (Rect::new(half + 1.0, 0.0, half - 1.0, page.h), 0.0),
            (Rect::new(0.0, 0.0, page.w, 300.0), 0.0),
            (Rect::new(0.0, 302.0, page.w, page.h - 302.0), WINDOW_RADIUS),
        ] {
            assert_eq!(at.corners_of_pane(pane), round(bottom_left), "{pane:?}");
            assert_eq!(at.corners_under_toolbar(pane), round(bottom_left));
        }
        let framed = laid(EffectiveLayout::Sidebar, 9.0, false, 1.0);
        let r = framed.page_corner_radius();
        let lower = Rect::new(0.0, 302.0, 400.0, 200.0);
        assert_eq!(framed.corners_of_pane(lower), Corners::all(r));
        assert_eq!(
            framed.corners_under_toolbar(lower),
            square_top(Corners::all(r))
        );
    }

    #[test]
    fn oled_bottom_display_bezels_round_only_the_page_corners_that_touch_them() {
        let bezel = Corners {
            top_left: 16.0,
            top_right: 16.0,
            bottom_right: 37.0,
            bottom_left: 37.0,
        };
        let make = |layout: EffectiveLayout, trailing: bool, dock: f32| {
            chrome_layout(LayoutInput {
                width: 1512.0,
                height: 949.0,
                inset: 9.0,
                sidebar_width: 190.0,
                trailing,
                dock,
                window_radius: 16.0,
                window_edge_radius: 16.0,
                window_edge_corners: Some(bezel),
                ..LayoutInput::for_tests(layout)
            })
        };

        let left_dock = make(EffectiveLayout::FieldSidebar, false, 1.0);
        let base = left_dock.page_corner_radius();
        let nested = left_dock.concentric_page_corner(37.0, 9.0);
        assert!(nested > 27.9 && nested < 28.5, "{nested}");
        assert_eq!(
            left_dock.card_corners(),
            Corners {
                top_left: base,
                top_right: base,
                bottom_right: nested,
                bottom_left: base,
            }
        );

        let right_dock = make(EffectiveLayout::FieldSidebar, true, 1.0);
        assert_eq!(
            right_dock.card_corners(),
            Corners {
                top_left: base,
                top_right: base,
                bottom_right: base,
                bottom_left: nested,
            }
        );

        let top_strip = make(EffectiveLayout::TopStrip, false, 1.0);
        assert_eq!(
            top_strip.card_corners(),
            Corners {
                top_left: base,
                top_right: base,
                bottom_right: nested,
                bottom_left: nested,
            }
        );

        let mut with_side_panel = left_dock;
        with_side_panel.reserve_docks_and_side_panels([0.0; 4], 300.0);
        assert_eq!(with_side_panel.card_corners(), Corners::all(base));

        let page = left_dock.page();
        let half = page.w / 2.0;
        let left_pane = Rect::new(0.0, 0.0, half - 4.5, page.h);
        let right_pane = Rect::new(half + 4.5, 0.0, page.w - (half + 4.5), page.h);
        assert_eq!(left_dock.corners_of_pane(left_pane), Corners::all(base));
        assert_eq!(
            left_dock.corners_of_pane(right_pane),
            Corners {
                top_left: base,
                top_right: base,
                bottom_right: nested,
                bottom_left: base,
            }
        );
    }
}
