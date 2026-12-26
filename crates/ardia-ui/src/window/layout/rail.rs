use ardia_theme::layout::PageFrame;

use super::{ChromeLayout, PEEK_OVERRUN, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarSpan {
    #[default]
    Card,
    Window,
}

impl ToolbarSpan {
    pub fn of(top_bar: bool) -> Self {
        if top_bar {
            ToolbarSpan::Window
        } else {
            ToolbarSpan::Card
        }
    }
}

impl ChromeLayout {
    pub fn top_bar_end(&self, size: f32, inset: f32) -> Rect {
        let row = self.toolbar_row.max(self.toolbar);
        Rect::new(
            self.card.right() - inset - size,
            self.card.y + row / 2.0 - size / 2.0,
            size,
            size,
        )
    }

    pub fn sidebar_peek_radius(&self) -> f32 {
        if self.top_bar() {
            return 0.0;
        }
        self.frame.radius
    }

    pub fn resting_peek(&self) -> Rect {
        let dx = if self.trailing {
            -self.side_shift
        } else {
            self.side_shift
        };
        let rest = resting_peek(
            self.frame,
            self.width,
            self.height,
            self.sidebar_width,
            self.trailing,
            self.rail.is_some().then_some(self.side_top),
        );
        Rect::new(rest.x + dx, rest.y, rest.w, rest.h)
    }

    pub fn peek_shown(&self) -> f32 {
        let Some(peek) = self.peek else {
            return 0.0;
        };
        if self.float_morph > 0.0 {
            return 1.0 + (self.float_peek - 1.0) * self.float_morph;
        }
        let resting = self.resting_peek();
        let rest = resting.x;
        let travel = peek_travel(
            resting,
            self.width,
            self.rail.map_or(0.0, |rail| rail.w + self.side_shift),
            self.trailing,
        );
        if travel <= 0.0 {
            return 1.0;
        }
        (1.0 - (peek.x - rest).abs() / travel).clamp(0.0, 1.0)
    }

    pub fn floating_band(&self) -> Option<Rect> {
        let peek = self.peek?;
        Some(if self.trailing {
            let left = peek.x.min(self.width);
            Rect::new(left, 0.0, (self.width - left).max(0.0), self.height)
        } else {
            Rect::new(0.0, 0.0, peek.right().max(0.0), self.height)
        })
    }

    pub fn sidebar_under_toolbar(&self) -> bool {
        self.layout == ardia_state::model::EffectiveLayout::Sidebar
            && self.toolbar > 0.0
            && !self.top_bar()
    }

    pub fn top_bar(&self) -> bool {
        self.toolbar_span == ToolbarSpan::Window
    }

    pub(super) fn shift_sides_inward(&mut self, shift: f32) {
        if shift == 0.0 {
            return;
        }
        self.side_shift = shift;
        let dx = if self.trailing { -shift } else { shift };
        for rect in [
            &mut self.sidebar,
            &mut self.sidebar_clip,
            &mut self.rail,
            &mut self.peek,
            &mut self.resize,
        ]
        .into_iter()
        .flatten()
        {
            rect.x += dx;
        }
    }

    pub fn rail_reach(&self) -> Option<f32> {
        let rail = self.rail?;
        Some(if self.trailing {
            self.width - rail.x
        } else {
            rail.right()
        })
    }

    pub fn seat_sides_below_toolbar(&mut self) {
        if !self.top_bar() {
            return;
        }
        let top = self.card.y + self.toolbar;
        let shift = top - self.side_top;
        if shift == 0.0 {
            return;
        }
        self.side_top = top;
        for rect in [
            &mut self.sidebar,
            &mut self.sidebar_clip,
            &mut self.rail,
            &mut self.peek,
            &mut self.resize,
        ]
        .into_iter()
        .flatten()
        {
            rect.y += shift;
            rect.h = (rect.h - shift).max(0.0);
        }
    }

    pub fn rail_handed_over(&self) -> bool {
        let Some(rail) = self.rail else {
            return true;
        };
        self.peek.is_some() || self.sidebar_clip.is_some_and(|clip| clip.w >= rail.w)
    }

    pub fn peek_unveiled(&self) -> Option<(Rect, Rect)> {
        let peek = self.peek?;
        let rail = self.rail.filter(|_| self.float_morph <= 0.0)?;
        let rest = self.resting_peek();
        let shown = if self.trailing {
            Rect::new(peek.x, rest.y, (rest.right() - peek.x).max(0.0), rest.h)
        } else {
            Rect::new(rest.x, rest.y, (peek.right() - rest.x).max(0.0), rest.h)
        };
        let favicons_on_rail = rail.x - ardia_theme::layout::SIDEBAR_RAIL_TO_ROW_FAVICON;
        let glide = (1.0 - self.peek_shown()) * (favicons_on_rail - rest.x);
        Some((
            Rect {
                x: rest.x + glide,
                ..rest
            },
            shown,
        ))
    }

    pub fn pane_bar_span(&self, pane: Rect) -> (f32, f32) {
        if !self.top_bar() {
            return (pane.x, pane.w);
        }
        let page = self.page();
        let shift = page.x - self.card.x;
        let left = if pane.x <= 0.5 { 0.0 } else { pane.x + shift };
        let right = if pane.right() >= page.w - 0.5 {
            self.card.w
        } else {
            pane.right() + shift
        };
        (left, (right - left).max(0.0))
    }

    pub fn rail_tabs_top(&self) -> f32 {
        self.resting_peek().y + self.first_row_top
    }
}

pub(super) fn rail_rect(trailing: bool, width: f32, height: f32, rail: f32) -> Option<Rect> {
    if rail <= 0.0 {
        return None;
    }
    let x = if trailing { width - rail } else { 0.0 };
    Some(Rect::new(x, 0.0, rail, height))
}

pub(super) fn top_bar_card(
    top_bar: bool,
    page_card: Rect,
    inset: f32,
    width: f32,
    trailing: bool,
) -> (Rect, f32) {
    if !top_bar {
        return (page_card, 0.0);
    }
    let card = Rect::new(inset, inset, (width - 2.0 * inset).max(0.0), page_card.h);
    let side = if trailing {
        card.right() - page_card.right()
    } else {
        page_card.x - card.x
    };
    (card, side.max(0.0))
}

pub fn peek_travel(rest: Rect, width: f32, rail: f32, trailing: bool) -> f32 {
    if rail <= 0.0 {
        rest.w + PEEK_OVERRUN
    } else if trailing {
        (width - rail - rest.x).max(0.0)
    } else {
        (rest.right() - rail).max(0.0)
    }
}

pub(super) fn resting_peek(
    frame: PageFrame,
    width: f32,
    height: f32,
    sidebar_width: f32,
    trailing: bool,
    beside_rail: Option<f32>,
) -> Rect {
    if let Some(top) = beside_rail {
        let x = if trailing { width - sidebar_width } else { 0.0 };
        return Rect::new(x, top, sidebar_width, (height - top).max(0.0));
    }
    let inset = frame.inset;
    let x = if trailing {
        width - inset - sidebar_width
    } else {
        inset
    };
    Rect::new(x, inset, sidebar_width, height - 2.0 * inset)
}
