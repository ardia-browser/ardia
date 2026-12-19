use super::*;

pub const LISTED_SLOT_SIZE: f32 = 32.0;

pub const LISTED_SLOT_SHIFT: f32 = 1.75;

pub const LISTED_SLOT_RISE: f32 = 3.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FooterSlot {
    pub left: f32,
    pub bottom: f32,
    pub size: f32,
}

impl FooterSlot {
    pub fn centre_from_top(self) -> f32 {
        sidebar::FOOTER_HEIGHT - self.bottom - self.size / 2.0
    }
}

pub fn stock_footer_slot() -> FooterSlot {
    FooterSlot {
        left: footer_downloads_inset(),
        bottom: footer_downloads_inset(),
        size: DOWNLOADS_SIZE,
    }
}

pub fn listed_footer_slot() -> FooterSlot {
    let stock = stock_footer_slot();
    FooterSlot {
        left: stock.left + LISTED_SLOT_SHIFT,
        bottom: stock.bottom + (stock.size - LISTED_SLOT_SIZE) / 2.0 + LISTED_SLOT_RISE,
        size: LISTED_SLOT_SIZE,
    }
}

pub fn footer_slot() -> FooterSlot {
    if crate::sidebar::space_look::footer_slot_follows_space_title() {
        listed_footer_slot()
    } else {
        stock_footer_slot()
    }
}

pub fn side_room_beside_downloads() -> f32 {
    let slot = footer_slot();
    slot.left + slot.size + 4.0
}
