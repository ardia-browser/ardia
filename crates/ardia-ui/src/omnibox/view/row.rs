use super::{
    ROW_ARROW, ROW_ARROW_GAP, ROW_GAP, ROW_GAP_Y, ROW_HEIGHT, ROW_ICON, ROW_ICON_BOX,
    ROW_PAD_RIGHT, ROW_PAD_X, ROW_RADIUS, ROW_TILE, ROW_TILE_RADIUS, font_panel, suggestion_icon,
};
use crate::msg::Msg;
use crate::omnibox::PanelMsg;
use crate::omnibox::labels::{removable_url, row_hint, switches_tab};
use crate::primitives::controls::{CommandOptionLook, IconButton};
use crate::primitives::favicon::{Favicon, favicon_of, favicon_of_image, render_favicon};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::ListRow;
use crate::primitives::suggestion;
use crate::primitives::theme_bridge::hsla;
use crate::primitives::tokens::line_height;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::window::chrome::Chrome;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_theme::tokens::{icon_button, opacity};
use gpui::{AnyElement, Hsla, SharedString, div, prelude::*};

fn page_favicon(c: &Chrome, s: &Suggestion) -> Option<Favicon> {
    let (url, given, title) = match s {
        Suggestion::Page {
            url,
            title,
            favicon,
            ..
        } => (url, favicon, title),
        Suggestion::Provider {
            url, icon, title, ..
        } => (url, icon, title),
        _ => return None,
    };
    let shown = favicon_of(url, given.as_deref(), None, title);
    Some(c.resolve_page_favicon(shown, url, &c.window.profile_id))
}

fn tile_favicon(c: &Chrome, favicon: Favicon, selected: bool) -> (Favicon, Option<Hsla>) {
    let favicon = if selected {
        favicon
    } else {
        c.classic_dark(favicon)
    };
    let photo = matches!(favicon, Favicon::Emoji(_) | Favicon::Template { .. })
        || crate::primitives::favicon::drawn_image(&favicon, c.p).is_some();
    let white = (selected && photo).then_some(ardia_theme::tokens::COMMAND_BAR_SELECTED_TILE);
    let fill = white.map_or(c.p.text.opacity(opacity::WASH), hsla);
    let under = crate::sidebar::row_look::surfaces_under(c.look, &[c.p.ntp_bar, fill]);
    let chip = crate::sidebar::row_look::favicon_lift_on(c.look, &favicon, under).chip;
    let tile = match (chip, white) {
        (Some(chip), Some(white)) => Some(chip.over(white)),
        (chip, white) => chip.or(white),
    };
    (favicon, tile.map(hsla))
}

fn extension_favicon(c: &Chrome, s: &Suggestion) -> Option<Favicon> {
    let Suggestion::Extension { id, .. } = s else {
        return None;
    };
    let extensions = c.host.extensions(&c.window.id);
    favicon_of_image(extensions.find(id)?.icon.as_ref()?)
}

fn row_tile(c: &Chrome, index: usize, s: &Suggestion, ink: Option<Hsla>) -> AnyElement {
    let tint = ink.unwrap_or(c.p.text_secondary);
    let (glyph, tile) = match page_favicon(c, s) {
        Some(Favicon::Glyph(name)) => (icon(name, ROW_ICON, tint).into_any_element(), None),
        Some(Favicon::Site(site)) if ink.is_some() => (
            gpui::img(site.image(false))
                .flex_none()
                .size(px(ROW_ICON_BOX))
                .into_any_element(),
            Some(hsla(ardia_theme::tokens::COMMAND_BAR_SELECTED_TILE)),
        ),
        Some(favicon) => {
            let (favicon, tile) = tile_favicon(c, favicon, ink.is_some());
            let p = match (&favicon, ink) {
                (Favicon::Letter(_), Some(ink)) => &crate::look::Palette {
                    text_secondary: ink,
                    favicon_tile: ink.opacity(opacity::TINT_WASH),
                    ..*c.p
                },
                _ => c.p,
            };
            (render_favicon(&favicon, ROW_ICON_BOX, p), tile)
        }
        None => {
            let tile = extension_favicon(c, s)
                .and_then(|favicon| tile_favicon(c, favicon, ink.is_some()).1);
            (suggestion_icon(c, s, tint), tile)
        }
    };
    let fill = tile.unwrap_or_else(|| match ink {
        Some(ink) => ink.opacity(opacity::TINT_WASH),
        None => c.p.text.opacity(opacity::WASH),
    });
    div()
        .flex_none()
        .debug_selector(move || format!("suggestion-icon-{index}"))
        .size(px(ROW_TILE))
        .rounded(px(ROW_TILE_RADIUS))
        .bg(fill)
        .flex()
        .items_center()
        .justify_center()
        .child(glyph)
        .into_any_element()
}

fn row_title(
    c: &Chrome,
    index: usize,
    (title, accessory): (String, Option<String>),
    ink: Option<Hsla>,
) -> AnyElement {
    div()
        .debug_selector(move || format!("suggestion-title-{index}"))
        .flex_shrink(1.)
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_size(px(font_panel()))
        .line_height(px(line_height::title()))
        .child(
            TextRole::BodyEmphasis
                .apply(div())
                .line_height(px(line_height::title()))
                .flex_shrink(0.)
                .max_w_full()
                .truncate()
                .text_color(ink.unwrap_or(c.p.text))
                .child(SharedString::from(title)),
        )
        .when_some(accessory, |this, accessory| {
            this.child(
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .truncate()
                    .text_color(ink.unwrap_or(c.p.text_secondary))
                    .child(SharedString::from(format!(" \u{2014} {accessory}"))),
            )
        })
        .into_any_element()
}

fn switch_to_tab(index: usize, ink: Hsla, arrow: Hsla) -> AnyElement {
    div()
        .debug_selector(move || format!("suggestion-switch-{index}"))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(ROW_ARROW_GAP))
        .child(
            TextRole::BodyEmphasis
                .apply(div())
                .text_color(ink)
                .child(crate::i18n::shared("Switch to Tab".into())),
        )
        .child(
            div()
                .size(px(ROW_TILE))
                .rounded(px(ROW_TILE_RADIUS))
                .bg(ink)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::ArrowRight, ROW_ARROW, arrow)),
        )
        .into_any_element()
}

pub(super) fn suggestion_row(
    c: &Chrome,
    index: usize,
    (s, text): (&Suggestion, (String, Option<String>)),
    selected: bool,
    trailing: Option<String>,
    live: bool,
) -> AnyElement {
    let hint = trailing.or_else(|| row_hint(s));
    let removable = live && removable_url(Some(s)).is_some();
    let group = SharedString::from(format!("suggestion-row-{index}"));
    let (selected_fill, selected_ink) = c.look.theme.command_bar_selection();
    let arrow_ink = selected_fill
        .over(c.look.theme.roles.ntp_bar_solid)
        .opaque();
    let (selected_fill, selected_ink) = (hsla(selected_fill), hsla(selected_ink));
    let ink = selected.then_some(selected_ink);
    let switch = selected && switches_tab(s);
    let pick = c.emit.clone();
    let remove = c.emit.clone();
    let remove_shown = removable;
    let spoken = [
        Some(text.0.as_str()),
        text.1.as_deref(),
        switches_tab(s).then(|| crate::i18n::t("Switch to Tab")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{2014} ");
    let hint_ink = ink.unwrap_or(c.p.text_tertiary);
    let parsed_hint = hint.map(|hint| {
        match hint
            .strip_suffix("  \u{21e5}")
            .or_else(|| hint.strip_suffix('\u{21e5}'))
        {
            Some(prefix) => (prefix.trim_end().to_owned(), true),
            None => (hint, false),
        }
    });
    let spoken = match &parsed_hint {
        Some((label, true)) => format!("{spoken} \u{2014} {label}, Press Tab"),
        Some((label, false)) => format!("{spoken} \u{2014} {label}"),
        None => spoken,
    };
    ListRow::command_option_with(
        ("suggestion", index),
        crate::i18n::shared(spoken.into()),
        selected,
        CommandOptionLook {
            fill: selected_fill,
            hover: c.p.command_hover,
            inset: ROW_PAD_X,
            trailing: Some(ROW_PAD_RIGHT),
            gap: ROW_GAP,
            radius: ROW_RADIUS,
        },
    )
    .debug_selector(move || format!("suggestion-{index}"))
    .group(group.clone())
    .h(px(ROW_HEIGHT))
    .my(px(ROW_GAP_Y))
    .when(live, |this| {
        this.on_click(move |_, window, cx| pick.send(Msg::Panel(PanelMsg::Pick(index)), window, cx))
    })
    .child(row_tile(c, index, s, ink))
    .child(row_title(c, index, text, ink))
    .child(div().flex_1())
    .when_some(parsed_hint, |this, (label, has_tab)| {
        this.child(
            suggestion::hint(hint_ink, label, has_tab)
                .debug_selector(move || format!("suggestion-hint-{index}")),
        )
    })
    .when(switch, |this| {
        this.child(switch_to_tab(index, selected_ink, hsla(arrow_ink)))
    })
    .when(remove_shown, |this| {
        this.child(
            div()
                .debug_selector(move || format!("suggestion-remove-{index}"))
                .flex_none()
                .when(!selected, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(
                    IconButton::new(("suggestion-remove", index), Icon::XMark, c.p)
                        .size(icon_button::S)
                        .when_some(ink, IconButton::color)
                        .tooltip("Remove from History", c.p)
                        .on_click(move |_, window, cx| {
                            remove.send(Msg::Panel(PanelMsg::Remove(index)), window, cx);
                        }),
                ),
        )
    })
    .into_any_element()
}
