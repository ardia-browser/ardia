use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};
use state::boosts::{SiteBoost, ZappedGroup};
use state::platform::PlatformProfile;
use state::shortcuts::Shortcut;
use theme::tokens::{capsule, icon_button, opacity, space};

use crate::host::boost::BoostSessionView;
use crate::look::Palette;
use crate::msg::Msg;
use crate::primitives::controls::{
    ButtonKind, IconButton, PillButton, PushButton, Segmented, Slider, Toggle, ToggleLook, tooltip,
};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::shapes::Divider;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::window::chrome::Chrome;

use super::{BoostMsg, BoostRender, BoostTray, BoostUiState, ZAP_SCOPES, trays};

const DOCK_HEIGHT: f32 = 48.0;
const GHOST_STRIP_HEIGHT: f32 = 36.0;
const ZAP_SLIDER_WIDTH: f32 = 104.0;
const CHIPS_MAX_WIDTH: f32 = 520.0;
const STRIP_CHROME_WIDTH: f32 = 260.0;

pub(super) fn render(ctx: BoostRender<'_>) -> AnyElement {
    let p = ctx.chrome.p;
    let in_zap = ctx.ui.tray == BoostTray::Zap || ctx.session.zap_active;
    let upper = if in_zap {
        ghost_undo_strip(ctx.chrome, ctx.boost, ctx.page.w)
    } else {
        trays::render(&ctx)
    };
    let bar = if in_zap {
        zap_dock(ctx.chrome, ctx.boost, ctx.session)
    } else {
        resting_dock(ctx.chrome, ctx.ui, ctx.boost)
    };

    div()
        .id(SharedString::from(format!("boost-overlay:{}", ctx.tab.id)))
        .absolute()
        .left(px(ctx.page.x))
        .top(px(ctx.page.y))
        .w(px(ctx.page.w))
        .h(px(ctx.page.h))
        .flex()
        .flex_col()
        .justify_end()
        .items_center()
        .pb(px(space::XL))
        .gap(px(space::S))
        .text_color(p.text)
        .children(upper)
        .child(bar)
        .into_any_element()
}

fn dock_tab_button(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    badge: Option<usize>,
    active: bool,
    tray: BoostTray,
    chrome: &Chrome,
) -> AnyElement {
    let p = chrome.p;
    let next = if active { BoostTray::None } else { tray };
    let button = PillButton::new(id, label, p)
        .selector(id)
        .chip()
        .leading(glyph)
        .primary(active)
        .on_click(chrome.emit.click(Msg::Boost(BoostMsg::SetTray(next))));

    match badge.filter(|&n| n > 0) {
        Some(count) => div()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .child(button)
            .child(
                TextRole::BadgeStrong
                    .apply(div())
                    .px(px(space::XS))
                    .rounded_full()
                    .bg(p.panel_text.destructive.opacity(opacity::TINT_HOVER))
                    .text_color(p.panel_text.destructive)
                    .child(count.to_string()),
            )
            .into_any_element(),
        None => button.into_any_element(),
    }
}

fn resting_dock(chrome: &Chrome, ui: &BoostUiState, boost: &SiteBoost) -> AnyElement {
    let p = chrome.p;
    let emit = chrome.emit.clone();
    let zapped = boost.zapped_count();
    let toggle = Toggle::new("boost-master-toggle", boost.enabled, p)
        .look(ToggleLook::Panel)
        .label("Enable Boost for this site")
        .on_toggle(move |on, window, cx| {
            emit.send(Msg::Boost(BoostMsg::SetEnabled(on)), window, cx);
        });

    let reset = IconButton::new("boost-reset-all", Icon::Reload, p)
        .selector("boost-reset-all")
        .size(icon_button::L)
        .disabled(!boost.has_changes())
        .label("Reset Boost")
        .tooltip("Reset Boost for this site", p)
        .on_click(chrome.emit.click(Msg::Boost(BoostMsg::ResetAll)));

    let close = IconButton::new("boost-close", Icon::XMark, p)
        .selector("boost-close")
        .size(icon_button::L)
        .label("Close Boosts")
        .tooltip("Close Boosts (Esc)", p)
        .on_click(chrome.emit.click(Msg::Boost(BoostMsg::Close)));

    p.control_panel("boost-dock", capsule(DOCK_HEIGHT))
        .debug_selector(|| "boost-dock".into())
        .h(px(DOCK_HEIGHT))
        .px(px(space::M))
        .flex()
        .items_center()
        .gap(px(space::XS))
        .child(div().px(px(space::XS)).child(toggle))
        .child(Divider::vertical(p).length(18.))
        .child(dock_tab_button(
            "boost-tab-theme",
            Icon::Palette,
            "Theme",
            None,
            ui.tray == BoostTray::Theme,
            BoostTray::Theme,
            chrome,
        ))
        .child(dock_tab_button(
            "boost-tab-type",
            Icon::TextFormat,
            "Type",
            None,
            ui.tray == BoostTray::Type,
            BoostTray::Type,
            chrome,
        ))
        .child(dock_tab_button(
            "boost-tab-zap",
            Icon::Bolt,
            "Zap",
            Some(zapped),
            ui.tray == BoostTray::Zap,
            BoostTray::Zap,
            chrome,
        ))
        .child(dock_tab_button(
            "boost-tab-code",
            Icon::DevTools,
            "Code",
            None,
            ui.tray == BoostTray::Code,
            BoostTray::Code,
            chrome,
        ))
        .child(Divider::vertical(p).length(18.))
        .child(reset)
        .child(close)
        .into_any_element()
}

fn undo_tip() -> String {
    Shortcut::parse_glyphs("⌘Z").map_or_else(
        || "Undo last zap".to_owned(),
        |keys| {
            format!(
                "Undo last zap ({})",
                keys.format(PlatformProfile::current().platform)
            )
        },
    )
}

fn zap_dock(chrome: &Chrome, boost: &SiteBoost, session: &BoostSessionView) -> AnyElement {
    let p = chrome.p;
    let level = session.zap_intensity.clamp(1, 4);
    let slider_emit = chrome.emit.clone();
    let slider = Slider::new("boost-zap-slider", f32::from(level - 1) / 3.0, p)
        .steps(3)
        .on_change(move |value, window, cx| {
            let next = ((value * 3.0).round() as u8 + 1).clamp(1, 4);
            slider_emit.send(Msg::Boost(BoostMsg::SetZapIntensity(next)), window, cx);
        });

    let seg_emit = chrome.emit.clone();
    let scopes = Segmented::new("boost-zap-scopes", usize::from(level - 1), p)
        .selector("boost-zap-scopes")
        .label("Zap scope")
        .option(ZAP_SCOPES[0], None)
        .option(ZAP_SCOPES[1], None)
        .option(ZAP_SCOPES[2], None)
        .option(ZAP_SCOPES[3], None)
        .on_select(move |idx, window, cx| {
            let next = (idx as u8 + 1).clamp(1, 4);
            seg_emit.send(Msg::Boost(BoostMsg::SetZapIntensity(next)), window, cx);
        });

    let undo_label = if boost.zapped.is_empty() {
        SharedString::from("Undo")
    } else {
        SharedString::from(format!("Undo ({})", boost.zapped.len()))
    };
    let undo = PushButton::new("boost-zap-undo", undo_label, p)
        .selector("boost-zap-undo")
        .icon(Icon::Undo)
        .disabled(boost.zapped.is_empty())
        .tooltip(undo_tip())
        .on_click(chrome.emit.click(Msg::Boost(BoostMsg::UndoZap)));

    let done = PushButton::new("boost-zap-done", "Done", p)
        .selector("boost-zap-done")
        .kind(ButtonKind::Primary)
        .icon(Icon::Check)
        .tooltip("Finish zapping (Esc)")
        .on_click(
            chrome
                .emit
                .click(Msg::Boost(BoostMsg::SetTray(BoostTray::None))),
        );

    p.control_panel("boost-zap-dock", capsule(DOCK_HEIGHT))
        .debug_selector(|| "boost-zap-dock".into())
        .h(px(DOCK_HEIGHT))
        .px(px(space::L))
        .flex()
        .items_center()
        .gap(px(space::M))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(icon(Icon::BoltFill, 14., p.panel_text.destructive))
                .child(
                    TextRole::SupportingStrong
                        .apply(div())
                        .text_color(p.panel_text.destructive)
                        .whitespace_nowrap()
                        .child("Zap"),
                ),
        )
        .child(Divider::vertical(p).length(18.))
        .child(div().w(px(ZAP_SLIDER_WIDTH)).child(slider))
        .child(scopes)
        .child(Divider::vertical(p).length(18.))
        .child(undo)
        .child(done)
        .into_any_element()
}

fn ghost_undo_strip(chrome: &Chrome, boost: &SiteBoost, page: f32) -> Option<AnyElement> {
    if boost.zapped.is_empty() {
        return None;
    }
    let p = chrome.p;
    let total = boost.zapped.len();
    let chips = boost
        .zapped
        .iter()
        .map(|group| ghost_chip(chrome, group, p));
    let chips_width = (page - STRIP_CHROME_WIDTH).clamp(0.0, CHIPS_MAX_WIDTH);

    Some(
        p.control_panel("boost-ghost-strip", capsule(GHOST_STRIP_HEIGHT))
            .debug_selector(|| "boost-ghost-strip".into())
            .h(px(GHOST_STRIP_HEIGHT))
            .px(px(space::M))
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(
                TextRole::CaptionEmphasis
                    .apply(div())
                    .text_color(p.text_secondary)
                    .whitespace_nowrap()
                    .child(format!("Hidden ({total})")),
            )
            .child(
                div()
                    .id("boost-ghost-chips")
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .max_w(px(chips_width))
                    .overflow_x_scroll()
                    .children(chips),
            )
            .when(total > 1, |this| {
                this.child(Divider::vertical(p).length(14.)).child(
                    PushButton::new("boost-restore-all", "Restore all", p)
                        .selector("boost-restore-all")
                        .kind(ButtonKind::QuietLink)
                        .caption()
                        .on_click(chrome.emit.click(Msg::Boost(BoostMsg::ClearZaps))),
                )
            })
            .into_any_element(),
    )
}

fn ghost_chip(chrome: &Chrome, group: &ZappedGroup, p: &Palette) -> AnyElement {
    let hover_emit = chrome.emit.clone();
    let selectors = group.selectors.clone();
    let wrap_id = SharedString::from(format!("boost-ghost-wrap:{}", group.id));
    let chip_id = SharedString::from(format!("boost-ghost-chip:{}", group.id));
    let group_id = group.id.clone();
    let label = SharedString::from(group.label.clone());
    let selector = wrap_id.clone();
    div()
        .id(wrap_id)
        .debug_selector(move || selector.to_string())
        .flex_none()
        .tooltip(tooltip("Hover to preview · Click to restore".into(), p))
        .on_hover(move |entered, window, cx| {
            let msg = if *entered {
                Msg::Boost(BoostMsg::GhostPreview(selectors.clone()))
            } else {
                Msg::Boost(BoostMsg::ClearGhostPreview)
            };
            hover_emit.send(msg, window, cx);
        })
        .child(
            PillButton::new(chip_id, label, p)
                .chip()
                .leading(Icon::Undo)
                .on_click(
                    chrome
                        .emit
                        .click(Msg::Boost(BoostMsg::RestoreZap(group_id))),
                ),
        )
        .into_any_element()
}
