use std::sync::Arc;

use ardia_state::tabs::Tab;
use gpui::{AnyElement, Hsla, ObjectFit, RenderImage, canvas, div, img, prelude::*};

use crate::host_data::TabMemory;
use crate::look::Palette;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::{line_height, type_size};
use crate::scale::px;
use crate::sidebar::hover_card::{PAD, WIDTH};
use crate::sidebar::row_look::SPACE_XS;
use crate::window::chrome::Chrome;

pub const PREVIEW_HEIGHT: f32 = 152.0;
pub const PREVIEW_RADIUS: f32 = 8.0;
pub const STATUS_HEIGHT: f32 = 14.0;
pub const HIGH_MEMORY_BYTES: u64 = 800 * 1024 * 1024;
const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
const UNIT_FROM: [u64; 5] = [0, 3 * 1024, 2 * 1024 * 1024, 1 << 30, 1 << 40];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardSlots {
    pub preview: bool,
    pub status: bool,
}

pub fn memory_amount(bytes: u64) -> String {
    let unit = UNIT_FROM
        .iter()
        .rposition(|from| bytes >= *from)
        .unwrap_or(0);
    if unit == 0 {
        return format!("{bytes} B");
    }
    let amount = bytes as f64 / (1u64 << (10 * unit)) as f64;
    if amount < 100.0 {
        format!("{amount:.1} {}", UNITS[unit])
    } else {
        format!("{} {}", amount.round(), UNITS[unit])
    }
}

pub fn memory_line(memory: TabMemory) -> String {
    match memory {
        TabMemory::Measuring => "Memory usage: measuring…".to_owned(),
        TabMemory::Unknown => "Memory usage: unknown".to_owned(),
        TabMemory::Bytes(bytes) if bytes >= HIGH_MEMORY_BYTES => {
            format!("High memory usage: {}", memory_amount(bytes))
        }
        TabMemory::Bytes(bytes) => format!("Memory usage: {}", memory_amount(bytes)),
    }
}

pub fn latch_slots(c: &Chrome, tab: &Tab) -> CardSlots {
    let settings = &c.state.settings;
    let asleep = tab.page.is_asleep();
    let slots = CardSlots {
        preview: settings.show_page_preview_in_tab_hover_menu
            && !asleep
            && !tab.live.loading
            && c.host.tab_hover_preview(&tab.id).is_some(),
        status: settings.show_memory_usage_in_tab_hover_menu
            && (asleep || c.host.tab_memory(&tab.id).is_some()),
    };
    if slots.preview {
        ardia_telemetry::counts::count("tab_hover_card_previews_shown");
    }
    if slots.status {
        ardia_telemetry::counts::count("tab_hover_card_memory_lines");
    }
    slots
}

pub fn latched(
    kept: Option<CardSlots>,
    entering: bool,
    c: &Chrome,
    tab: &Tab,
    keep: impl FnOnce(CardSlots),
) -> CardSlots {
    match kept {
        Some(slots) => slots,
        None if entering => {
            let slots = latch_slots(c, tab);
            keep(slots);
            slots
        }
        None => CardSlots::default(),
    }
}

pub fn sleeping_line(p: &Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .child(
            div()
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::MoonZzz, 10., p.text_tertiary)),
        )
        .child(
            div()
                .text_size(px(type_size::caption()))
                .text_color(p.text_tertiary)
                .child("This tab needs to reload"),
        )
}

pub fn status_slot(asleep: bool, memory: Option<TabMemory>, p: &Palette) -> AnyElement {
    let slot = div()
        .mt(px(SPACE_XS))
        .h(px(STATUS_HEIGHT))
        .flex()
        .items_center()
        .overflow_hidden();
    if asleep {
        return slot
            .child(
                div()
                    .id("discarded")
                    .a11y(Role::Group, "Web content has been discarded")
                    .line_height(px(line_height::caption()))
                    .child(sleeping_line(p)),
            )
            .into_any_element();
    }
    slot.children(memory.map(|memory| {
        div()
            .debug_selector(|| "hover-card-memory".into())
            .text_size(px(type_size::caption()))
            .line_height(px(line_height::caption()))
            .text_color(p.text_secondary)
            .truncate()
            .child(memory_line(memory))
    }))
    .into_any_element()
}

fn backdrop(p: &Palette) -> Hsla {
    if p.dark {
        Hsla::white().opacity(0.07)
    } else {
        Hsla::black().opacity(0.0525)
    }
}

fn drawn_in(window_key: &str, picture: Arc<RenderImage>) -> AnyElement {
    let key = window_key.to_owned();
    canvas(
        move |_, window, _| crate::sidebar::hover_card::retire_drawn_preview(&key, picture, window),
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
    .into_any_element()
}

pub fn preview_slot(
    picture: Option<Arc<RenderImage>>,
    window_key: &str,
    p: &Palette,
) -> AnyElement {
    let slot = div()
        .debug_selector(|| "hover-card-preview".into())
        .relative()
        .mt(px(SPACE_XS * 2.0))
        .w(px(WIDTH - 2.0 * PAD))
        .h(px(PREVIEW_HEIGHT))
        .rounded(px(PREVIEW_RADIUS))
        .overflow_hidden()
        .bg(backdrop(p));
    let Some(picture) = picture else {
        return slot.into_any_element();
    };
    slot.child(
        div()
            .id("page-preview")
            .a11y(Role::Image, "Page preview")
            .absolute()
            .inset_0()
            .child(
                img(gpui::ImageSource::Render(Arc::clone(&picture)))
                    .size_full()
                    .rounded(px(PREVIEW_RADIUS))
                    .object_fit(ObjectFit::Cover),
            ),
    )
    .child(drawn_in(window_key, picture))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_reads_like_chromes_card() {
        assert_eq!(memory_amount(512), "512 B");
        assert_eq!(memory_amount(5 * 1024), "5.0 KB");
        assert_eq!(memory_amount(97_400_000), "92.9 MB");
        assert_eq!(memory_amount(250 * 1024 * 1024), "250 MB");
        assert_eq!(memory_amount(104_805_171), "99.9 MB");
        assert_eq!(memory_amount(100 * 1024 * 1024), "100 MB");
        assert_eq!(memory_amount((1 << 30) - (1 << 20)), "1023 MB");
        assert_eq!(memory_amount(1 << 30), "1.0 GB");
        assert_eq!(memory_amount(1_288_490_189), "1.2 GB");
        assert_eq!(
            memory_line(TabMemory::Bytes(97_400_000)),
            "Memory usage: 92.9 MB"
        );
        assert_eq!(
            memory_line(TabMemory::Bytes(HIGH_MEMORY_BYTES - 1)),
            "Memory usage: 800 MB"
        );
        assert_eq!(
            memory_line(TabMemory::Bytes(HIGH_MEMORY_BYTES)),
            "High memory usage: 800 MB"
        );
        assert_eq!(
            memory_line(TabMemory::Bytes(1_288_490_189)),
            "High memory usage: 1.2 GB"
        );
        assert_eq!(
            memory_line(TabMemory::Measuring),
            "Memory usage: measuring…"
        );
        assert_eq!(memory_line(TabMemory::Unknown), "Memory usage: unknown");
    }
}
