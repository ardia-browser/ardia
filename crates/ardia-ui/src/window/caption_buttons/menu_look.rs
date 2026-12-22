use super::{CaptionInk, Metrics};
use crate::look::Palette;
use crate::primitives::icons::Icon;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLook {
    pub icon: Icon,
    pub size: f32,
    pub height: f32,
    pub radius: f32,
    pub glyph: f32,
}

impl MenuLook {
    pub fn of(m: Metrics) -> MenuLook {
        MenuLook {
            icon: Icon::Ellipsis,
            size: m.button,
            height: m.height,
            radius: m.radius,
            glyph: m.glyph,
        }
    }
}

impl CaptionInk {
    pub(super) fn onto(self, p: &Palette) -> Palette {
        Palette {
            icon: self.icon,
            toolbar_hover: self.hover,
            toolbar_pressed: self.pressed,
            ..*p
        }
    }
}
