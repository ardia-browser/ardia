use super::Metrics;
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
