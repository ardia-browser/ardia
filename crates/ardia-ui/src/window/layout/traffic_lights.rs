use super::{ChromeLayout, LayoutInput};
use crate::chrome_slots::SlotId;
use crate::window::browser_window::BrowserWindowView;
use crate::window::caption_buttons::platform;
use ardia_state::model::EffectiveLayout;
use ardia_state::shortcuts::Platform;
use ardia_theme::layout::sidebar;

fn toolbar_owns_lights(trailing: bool, layout: EffectiveLayout) -> bool {
    trailing && layout == EffectiveLayout::Sidebar && platform() == Platform::Mac
}

pub(super) fn placement(
    input: LayoutInput,
    center: [f32; 2],
    sidebar_spot: Option<[f32; 2]>,
) -> Option<[f32; 2]> {
    if input.full_screen {
        None
    } else if toolbar_owns_lights(input.trailing, input.layout) {
        Some(center)
    } else {
        sidebar_spot
    }
}

const LIGHT_GLYPH_HALF: f32 = 6.0;

pub const STRIP_LANDING_FADE: f32 = 6.0;

fn uncovered_share(cover: f32, center: f32) -> f32 {
    ((cover - (center - LIGHT_GLYPH_HALF)) / (2.0 * LIGHT_GLYPH_HALF)).clamp(0.0, 1.0)
}

impl ChromeLayout {
    pub fn strip_hidden(&self) -> bool {
        self.layout == EffectiveLayout::TopStrip
            && self.strip.is_none()
            && !self.window_frame.full_screen
            && !self.page_full_screen
    }

    pub fn strip_cover(&self, peek: f32) -> f32 {
        if !self.strip_hidden() {
            return self.card.y;
        }
        let travel = (ardia_theme::layout::tab_strip::CARD_TOP - self.card.y).max(0.0);
        (self.card.y + travel * peek.clamp(0.0, 1.0)).round()
    }

    pub fn shown_lights(&self, cover: f32) -> Option<[f32; 2]> {
        self.lights.or_else(|| {
            (self.strip_hidden() && cover > self.card.y)
                .then_some(ardia_theme::layout::lights::TOP_STRIP_CENTER)
        })
    }

    fn lights_beside_the_card(&self, [center, _]: [f32; 2]) -> f32 {
        let Some(clip) = self.sidebar_clip.filter(|_| !self.lights_in_toolbar()) else {
            return 1.0;
        };
        let left = center - crate::sidebar::header::mac_lights_lead();
        let right =
            center + crate::sidebar::header::mac_lights_end() - ardia_theme::layout::lights::X;
        let shown = if self.trailing {
            right - clip.x
        } else {
            clip.right() - left
        };
        (shown / (right - left).max(1.0)).clamp(0.0, 1.0)
    }

    pub fn lights_alpha(&self, cover: f32) -> f32 {
        if self.morph.active {
            return 1.0;
        }
        match (self.strip, self.lights) {
            (Some(_), Some([_, center])) => uncovered_share(cover, center),
            (None, Some(spot)) => self.lights_beside_the_card(spot),
            (None, None) if self.strip_hidden() => {
                uncovered_share(cover, ardia_theme::layout::lights::TOP_STRIP_CENTER[1])
            }
            _ => 1.0,
        }
    }

    pub fn tuck_share(&self, cover: f32) -> f32 {
        if self.layout != EffectiveLayout::TopStrip && !self.morph.active {
            return 0.0;
        }
        let rest = ardia_theme::layout::tab_strip::CARD_TOP;
        let risen = ((rest - cover) / (rest - self.frame.inset).max(1.0)).clamp(0.0, 1.0);
        1.0 - (1.0 - risen).powi(2)
    }

    pub fn strip_alpha(&self, cover: f32) -> f32 {
        ((cover - self.frame.inset) / STRIP_LANDING_FADE).clamp(0.0, 1.0)
    }

    pub fn lights_in_toolbar(&self) -> bool {
        let layout = if self.morph.active {
            self.morph.sidebar_layout
        } else {
            self.layout
        };
        let in_toolbar = self
            .lights
            .is_some_and(|[_, y]| !self.morph.active || y + LIGHT_GLYPH_HALF > self.card.y);
        in_toolbar && toolbar_owns_lights(self.trailing, layout)
    }

    pub(crate) fn toolbar_corner_share(&self) -> f32 {
        if let Some(strip) = self.strip {
            let handoff = self
                .caption_corner
                .map_or(self.frame.inset, |corner| corner[1]);
            let travel = (strip.bottom() - handoff).max(1.0);
            ((strip.bottom() - self.card.y) / travel).clamp(0.0, 1.0)
        } else if let Some(clip) = self.sidebar_clip.filter(|_| self.sidebar_width > 0.0) {
            1.0 - clip.w / self.sidebar_width
        } else if self.peek.is_some() && self.float_morph == 0.0 {
            1.0
        } else {
            self.float_morph
        }
    }

    pub fn toolbar_lights_inset(&self) -> f32 {
        let full = (crate::sidebar::header::mac_lights_end() - self.card.x).max(0.0);
        if self.lights_in_toolbar() {
            full
        } else if self.morph.active
            && toolbar_owns_lights(self.trailing, self.morph.sidebar_layout)
            && let Some([_, y]) = self.lights
        {
            let cleared = (self.card.y - (y + LIGHT_GLYPH_HALF)).max(0.0);
            let max_gap = (ardia_theme::layout::tab_strip::CARD_TOP
                - (ardia_theme::layout::lights::TOP_STRIP_CENTER[1] + LIGHT_GLYPH_HALF))
                .max(1.0);
            let share = (1.0 - cleared / max_gap).clamp(0.0, 1.0);
            (full * share).round()
        } else {
            0.0
        }
    }

    pub(crate) fn collapse_empty_header(&mut self, view: &BrowserWindowView, private: bool) {
        if self.lights_in_toolbar()
            && !private
            && view.state.profile_order.len() < 2
            && view.host.pending_update().is_none()
            && crate::pages::downloads::shown_downloads(&view.state, &view.window_id)
                .items
                .is_empty()
            && !crate::chrome_slots::shown_in(SlotId::SidebarHeader, view.window_id.as_str())
            && (view.state.minimalism_in(view.window_id.as_str())
                || ardia_theme::theme_look::hides("tabLayoutButton"))
        {
            self.first_row_top -= self.header - sidebar::INSET;
            self.header = sidebar::INSET;
        }
    }

    pub(crate) fn align_toolbar_lights(&mut self, full_height: f32) {
        if self.toolbar == full_height {
            return;
        }
        let in_toolbar = self.lights_in_toolbar();
        let Some(center) = self.lights.as_mut() else {
            return;
        };
        if self.morph.active {
            if toolbar_owns_lights(self.trailing, self.morph.sidebar_layout) {
                let from_y = self.frame.inset + self.toolbar / 2.0;
                let to_y = ardia_theme::layout::lights::TOP_STRIP_CENTER[1];
                center[1] = from_y + (to_y - from_y) * self.morph.t;
            }
        } else if in_toolbar {
            center[1] = self.card.y + self.toolbar / 2.0;
        }
    }
}
