use super::*;
use crate::window::layout::{ChromeLayout, Rect};
use ardia_theme::dusk::{CAPTION_BUTTON as BUTTON, FLOATING_CAPTION_BUTTON as FLOATING_BUTTON};
use ardia_theme::layout::{sidebar, tab_strip};
use ardia_theme::tokens::{icon_button, radius, space};

const BAR_SLACK: f32 = 2.0;

pub const METRICS: Metrics = Metrics {
    button: BUTTON,
    height: sidebar::HEADER,
    pitch: BUTTON,
    lead: 0.0,
    glyph: icon_button::TOOLBAR.glyph,
    radius: 0.0,
    drop: 0.0,
};

pub const MENU_METRICS: Metrics = Metrics {
    button: icon_button::TOOLBAR.box_size,
    height: icon_button::TOOLBAR.box_size,
    pitch: icon_button::TOOLBAR.box_size,
    lead: 0.0,
    glyph: icon_button::TOOLBAR.glyph,
    radius: radius::TOOLBAR,
    drop: 0.0,
};

pub fn applies(platform: Platform) -> bool {
    platform == Platform::Windows && ardia_theme::dusk::enabled()
}

pub fn drawn() -> bool {
    applies(platform())
}

pub(super) fn placement(shown: Vec<Control>, spot: Spot) -> Placement {
    if shown.is_empty() {
        return Placement {
            spot: if spot == Spot::Strip {
                vec![Control::Menu]
            } else {
                Vec::new()
            },
            header_menu: spot.sidebar(),
            ..Placement::default()
        };
    }
    let row = std::iter::once(Control::Menu).chain(shown).collect();
    if spot == Spot::RightPeek {
        Placement {
            spot: row,
            ..Placement::default()
        }
    } else {
        Placement {
            corner: row,
            ..Placement::default()
        }
    }
}

pub fn sidebar_on_screen(first_light: [f32; 2], window_width: f32, sidebar_width: f32) -> bool {
    let left = first_light[0] - ardia_theme::layout::lights::X;
    left >= -0.5 && left + sidebar_width <= window_width + 0.5
}

pub fn pulled_left(corner: f32, shift: f32, card_right: f32) -> f32 {
    let moved = corner - shift;
    if drawn() && shift > 0.0 {
        moved.min(card_right)
    } else {
        moved
    }
}

pub fn rides_card(layout: &ChromeLayout) -> bool {
    !drawn()
        || layout
            .caption_corner
            .is_some_and(|corner| corner[1] >= layout.card.y && !over_sidebar(layout))
}

pub fn over_sidebar(layout: &ChromeLayout) -> bool {
    drawn() && layout.trailing && layout.sidebar.is_some()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub top: f32,
    pub right: f32,
    pub on_page: bool,
    pub in_toolbar: bool,
    pub metrics: Metrics,
}

impl Corner {
    pub fn of(layout: &ChromeLayout) -> Option<Corner> {
        let [right, center] = layout.caption_corner.filter(|_| drawn())?;
        let centred = |button: f32, height: f32, center: f32| Metrics {
            button,
            pitch: button,
            height,
            drop: (2.0 * center - height).max(0.0),
            ..METRICS
        };
        let resting = |button, height| Corner {
            top: 0.0,
            right,
            on_page: false,
            in_toolbar: false,
            metrics: centred(button, height, center),
        };
        if layout.strip.is_some() {
            return Some(resting(BUTTON, tab_strip::CARD_TOP));
        }
        if over_sidebar(layout) {
            let button = crate::sidebar::header_room::caption_share(layout)
                .map_or(BUTTON, |(_, button)| button);
            return Some(resting(button, layout.header.min(2.0 * center)));
        }
        if center < layout.card.y {
            return Some(resting(BUTTON, layout.unreserved_card.y));
        }
        let top = if layout.card.y > layout.unreserved_card.y {
            layout.card.y
        } else {
            0.0
        };
        let full = 2.0 * center - layout.card.y - top;
        let bar = layout.card.y + layout.toolbar_row - top;
        let holds = bar >= full - BAR_SLACK;
        Some(Corner {
            top,
            right,
            on_page: !holds,
            in_toolbar: holds,
            metrics: centred(
                BUTTON,
                if holds { full.min(bar) } else { full },
                center - top,
            ),
        })
    }

    pub fn rect(&self, count: usize) -> Rect {
        let width = count as f32 * self.metrics.button;
        Rect::new(self.right - width, self.top, width, self.metrics.height)
    }
}

pub fn edge_watch_top(layout: &ChromeLayout) -> f32 {
    Corner::of(layout)
        .filter(|_| layout.trailing)
        .map_or(0.0, |corner| corner.top + corner.metrics.height)
}

fn row(
    shown: Vec<Control>,
    m: Metrics,
    ink: CaptionInk,
    close: CloseWith,
    mut menu: impl FnMut([f32; 2]) -> AnyElement,
) -> Vec<AnyElement> {
    shown
        .into_iter()
        .enumerate()
        .map(|(index, control)| {
            let center = [(index as f32 + 0.5) * m.pitch, m.height / 2.0];
            if control == Control::Menu {
                menu(center)
            } else {
                inked_caption_button(control, center, ink, m, std::rc::Rc::clone(&close))
            }
        })
        .collect()
}

pub(super) fn captions(
    c: &Chrome,
    corner: Corner,
    maximized: bool,
    frame: WindowFrame,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let shown = corner_controls_in(c.layout, platform(), maximized, frame);
    if shown.is_empty() {
        return Vec::new();
    }
    let rect = corner.rect(shown.len());
    let ink = if corner.in_toolbar {
        CaptionInk::of_toolbar(&crate::content::toolbar::corner_ink(c))
    } else if corner.on_page {
        CaptionInk::of_palette(c.p)
    } else {
        CaptionInk::of_palette(&c.look.ink().p)
    };
    let menu_palette = Palette {
        icon: ink.icon,
        toolbar_hover: ink.hover,
        toolbar_pressed: ink.pressed,
        ..*c.p
    };
    let m = corner.metrics;
    let plate = corner.on_page.then(|| {
        div()
            .debug_selector(|| "caption-corner-plate".into())
            .place_at(rect)
            .rounded_bl(px(radius::toolbar()))
            .bg(c.p.panel)
            .occlude()
            .child(crate::content::web_slot::page_hole(0.0))
            .into_any_element()
    });
    let buttons = row(shown, m, ink, closes_the_browser_window(c), |center| {
        menu_element(
            c.emit,
            &menu_palette,
            MenuLook::of(m),
            center,
            [rect.x, rect.y],
            window,
            cx,
        )
        .into_any_element()
    });
    let group = div()
        .debug_selector(|| "caption-corner".into())
        .place_at(rect)
        .children(buttons)
        .into_any_element();
    plate.into_iter().chain([group]).collect()
}

pub(super) fn floating_row(
    c: &Chrome,
    first: [f32; 2],
    count: usize,
) -> Option<([f32; 2], Metrics)> {
    let layout = c.layout;
    layout.peek?;
    let (_, share) = crate::sidebar::header_room::caption_share(layout)?;
    let button = share.min(FLOATING_BUTTON);
    let metrics = Metrics {
        button,
        pitch: button,
        height: icon_button::TOOLBAR.box_size,
        radius: radius::toolbar(),
        ..METRICS
    };
    let center = if layout.sidebar_shows_address() {
        sidebar::HEADER / 2.0
    } else {
        first[1]
    };
    let left = layout.sidebar_width - space::S - (count as f32 - 0.5) * button;
    Some(([left, center], metrics))
}

pub fn utility_width(platform: Platform, frame: WindowFrame) -> f32 {
    if applies(platform) {
        super::captions(platform, false, frame).len() as f32 * BUTTON
    } else {
        0.0
    }
}

pub(super) fn utility_captions(
    p: &Palette,
    shown: Vec<Control>,
    height: f32,
    close: CloseWith,
) -> AnyElement {
    let m = Metrics { height, ..METRICS };
    div()
        .debug_selector(|| "caption-corner".into())
        .absolute()
        .top_0()
        .right_0()
        .w(px(shown.len() as f32 * m.button))
        .h(px(height))
        .children(row(shown, m, CaptionInk::of_palette(p), close, |_| {
            gpui::Empty.into_any_element()
        }))
        .into_any_element()
}
