use std::rc::Rc;

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};
use state::boosts::{BoostCase, BoostFont, MAX_SIZE_PCT, MIN_SIZE_PCT, SiteBoost};
use theme::profile_theme::LookSource;
use theme::tokens::{icon_button, radius, space};
use theme::{ProfileColor, ThemeMode};

use crate::host::boost::BoostSessionView;
use crate::msg::Msg;
use crate::primitives::controls::{
    ButtonKind, IconButton, PillButton, PushButton, Segmented, Slider, Toggle, ToggleLook,
};
use crate::primitives::icons::Icon;
use crate::primitives::text_input::multiline_text_field;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::theme_editor::{Presets, ThemeEditor};
use crate::window::chrome::Chrome;

use super::{
    BoostCodeTab, BoostMsg, BoostRender, BoostTray, BoostUiState, active_theme_or_default,
    snippet_for, theme_subject,
};

const TYPE_TRAY_WIDTH: f32 = 468.0;
const CODE_TRAY_WIDTH: f32 = 500.0;
const CODE_EDITOR_HEIGHT: f32 = 148.0;

pub(super) fn render(ctx: &BoostRender<'_>) -> Option<AnyElement> {
    match ctx.ui.tray {
        BoostTray::None | BoostTray::Zap => None,
        BoostTray::Theme => Some(theme_tray(
            ctx.chrome,
            ctx.ui,
            ctx.engine_profile,
            ctx.origin,
            ctx.boost,
        )),
        BoostTray::Type => Some(type_tray(ctx.chrome, ctx.boost)),
        BoostTray::Code => Some(code_tray(ctx.chrome, ctx.ui, ctx.boost, ctx.session)),
    }
}

fn theme_tray(
    chrome: &Chrome,
    ui: &BoostUiState,
    engine_profile: &str,
    origin: &str,
    boost: &SiteBoost,
) -> AnyElement {
    let p = chrome.p;
    let theme = active_theme_or_default(boost);
    let app_dark = chrome.look.app_dark(chrome.state);
    let subject = theme_subject(engine_profile, origin);
    let (changed, textured) = (subject.clone(), subject.clone());

    let mode_idx = match theme.mode {
        ThemeMode::Light => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Auto => 2,
    };
    let mode_emit = chrome.emit.clone();
    let modes = Segmented::new("boost-theme-mode", mode_idx, p)
        .selector("boost-theme-mode")
        .label("Page appearance")
        .option("Light", Some(Icon::Sun))
        .option("Dark", Some(Icon::Moon))
        .option("Auto", None)
        .on_select(move |idx, window, cx| {
            let mode = match idx {
                0 => ThemeMode::Light,
                1 => ThemeMode::Dark,
                _ => ThemeMode::Auto,
            };
            mode_emit.send(Msg::Boost(BoostMsg::SetThemeMode(mode)), window, cx);
        })
        .into_any_element();

    let preset_emit = chrome.emit.clone();
    let presets = Presets {
        prefix: "boost-preset:",
        chosen: ProfileColor::ALL.into_iter().find(|color| {
            let start = crate::theme_editor::preset_starting_theme(color.spec().swatch);
            crate::theme_editor::same_look(&theme.look, &start.look)
        }),
        choose: Rc::new(move |color, window, cx| {
            preset_emit.send(Msg::Boost(BoostMsg::ChoosePreset(color)), window, cx);
        }),
    };

    let change_emit = chrome.emit.clone();
    let select_emit = chrome.emit.clone();
    let texture_emit = chrome.emit.clone();
    let editor = ThemeEditor {
        id: "boost-theme-editor".into(),
        subject,
        editing_dark: None,
        theme,
        start: boost.theme.clone(),
        selected: ui.selected_stop,
        presets,
        p: *p,
        host: chrome.host.clone(),
        shown: Rc::new(move |t| t.shown(app_dark, LookSource::Own)),
        on_change: Rc::new(move |next, _settle, window, cx| {
            change_emit.send(
                Msg::Boost(BoostMsg::SetTheme(changed.clone(), next)),
                window,
                cx,
            );
        }),
        on_select: Rc::new(move |idx, window, cx| {
            select_emit.send(Msg::Boost(BoostMsg::SelectStop(idx)), window, cx);
        }),
        on_reset: None,
        on_texture: Rc::new(move |texture, window, cx| {
            texture_emit.send(
                Msg::Boost(BoostMsg::SetTexture(textured.clone(), texture)),
                window,
                cx,
            );
        }),
        native_form: false,
    }
    .render_horizontal(Some(modes));

    p.popover_panel("boost-tray-theme", radius::panel())
        .debug_selector(|| "boost-tray-theme".into())
        .p(px(space::L))
        .child(editor)
        .into_any_element()
}

fn type_tray(chrome: &Chrome, boost: &SiteBoost) -> AnyElement {
    let p = chrome.p;
    let font_cards =
        div()
            .grid()
            .grid_cols(3)
            .gap(px(space::S))
            .children(BoostFont::ALL.into_iter().map(|font| {
                let selected = boost.font == font;
                PillButton::new(
                    SharedString::from(format!("boost-font:{}", font.key())),
                    format!("Aa  {}", font.label()),
                    p,
                )
                .chip()
                .primary(selected)
                .on_click(chrome.emit.click(Msg::Boost(BoostMsg::SetFont(font))))
            }));

    let span = f32::from(MAX_SIZE_PCT - MIN_SIZE_PCT);
    let slider_val = f32::from(boost.size_pct.saturating_sub(MIN_SIZE_PCT)) / span;
    let size_emit = chrome.emit.clone();
    let size_slider = Slider::new("boost-size-slider", slider_val, p)
        .steps(9)
        .on_change(move |value, window, cx| {
            let pct = MIN_SIZE_PCT + (value * span).round() as u16;
            size_emit.send(Msg::Boost(BoostMsg::SetSizePct(pct)), window, cx);
        });

    let size_row = div()
        .flex()
        .items_center()
        .gap(px(space::S))
        .child(
            IconButton::new("boost-size-down", Icon::Minus, p)
                .selector("boost-size-down")
                .size(icon_button::M)
                .disabled(boost.size_pct <= MIN_SIZE_PCT)
                .label("Smaller text")
                .on_click(chrome.emit.click(Msg::Boost(BoostMsg::StepSizePct(-5)))),
        )
        .child(div().flex_1().min_w_0().child(size_slider))
        .child(
            IconButton::new("boost-size-up", Icon::Plus, p)
                .selector("boost-size-up")
                .size(icon_button::M)
                .disabled(boost.size_pct >= MAX_SIZE_PCT)
                .label("Larger text")
                .on_click(chrome.emit.click(Msg::Boost(BoostMsg::StepSizePct(5)))),
        )
        .child(
            TextRole::SupportingEmphasis
                .apply(div())
                .w(px(40.))
                .text_right()
                .font_features(crate::primitives::fade_label::tabular_digits())
                .text_color(p.text_secondary)
                .child(format!("{}%", boost.size_pct)),
        );

    let case_idx = BoostCase::ALL
        .iter()
        .position(|&c| c == boost.text_case)
        .unwrap_or(0);
    let case_emit = chrome.emit.clone();
    let mut case_seg = Segmented::new("boost-case-seg", case_idx, p)
        .selector("boost-case-seg")
        .label("Text case");
    for case in BoostCase::ALL {
        case_seg = case_seg.option(case.short(), None);
    }
    let case_seg = case_seg.on_select(move |idx, window, cx| {
        if let Some(&case) = BoostCase::ALL.get(idx) {
            case_emit.send(Msg::Boost(BoostMsg::SetTextCase(case)), window, cx);
        }
    });

    let case_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::M))
        .child(
            TextRole::Supporting
                .apply(div())
                .text_color(p.text_secondary)
                .child("Case"),
        )
        .child(case_seg);

    p.popover_panel("boost-tray-type", radius::panel())
        .debug_selector(|| "boost-tray-type".into())
        .w(px(TYPE_TRAY_WIDTH))
        .p(px(space::L))
        .flex()
        .flex_col()
        .gap(px(space::M))
        .child(font_cards)
        .child(size_row)
        .child(case_row)
        .into_any_element()
}

fn code_tray(
    chrome: &Chrome,
    ui: &BoostUiState,
    boost: &SiteBoost,
    session: &BoostSessionView,
) -> AnyElement {
    let p = chrome.p;
    let tab_idx = usize::from(ui.code_tab == BoostCodeTab::Js);
    let tab_emit = chrome.emit.clone();
    let tabs = Segmented::new("boost-code-tabs", tab_idx, p)
        .selector("boost-code-tabs")
        .label("Code language")
        .option("CSS", None)
        .option("JS", None)
        .on_select(move |idx, window, cx| {
            let next = if idx == 0 {
                BoostCodeTab::Css
            } else {
                BoostCodeTab::Js
            };
            tab_emit.send(Msg::Boost(BoostMsg::SetCodeTab(next)), window, cx);
        });

    let snippets = (0..2).filter_map(|idx| {
        let (title, _) = snippet_for(ui.code_tab, idx)?;
        Some(
            PushButton::new(
                SharedString::from(format!("boost-snippet:{title}")),
                title,
                p,
            )
            .kind(ButtonKind::QuietLink)
            .caption()
            .on_click(chrome.emit.click(Msg::Boost(BoostMsg::InsertSnippet(idx)))),
        )
    });

    let toggle_emit = chrome.emit.clone();
    let code_toggle = Toggle::new("boost-code-enabled", boost.code_enabled, p)
        .look(ToggleLook::Panel)
        .label("Enable custom CSS")
        .on_toggle(move |on, window, cx| {
            toggle_emit.send(Msg::Boost(BoostMsg::SetCodeEnabled(on)), window, cx);
        });

    let live = boost.enabled && boost.code_enabled;
    let action = match ui.code_tab {
        BoostCodeTab::Css => TextRole::CaptionEmphasis
            .apply(div())
            .text_color(if live { p.accent } else { p.text_secondary })
            .child(if live { "● Live" } else { "Paused" })
            .into_any_element(),
        BoostCodeTab::Js => PushButton::new("boost-run-js", "Run", p)
            .selector("boost-run-js")
            .kind(ButtonKind::Primary)
            .on_click(chrome.emit.click(Msg::Boost(BoostMsg::RunJs)))
            .into_any_element(),
    };

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::M))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(tabs)
                .children(snippets),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::M))
                .child(action)
                .child(code_toggle),
        );

    let field = multiline_text_field(&ui.code_input, p, false).h(px(CODE_EDITOR_HEIGHT));

    p.popover_panel("boost-tray-code", radius::panel())
        .debug_selector(|| "boost-tray-code".into())
        .w(px(CODE_TRAY_WIDTH))
        .p(px(space::L))
        .flex()
        .flex_col()
        .gap(px(space::M))
        .child(header)
        .child(field)
        .when_some(session.js_status.clone(), |this, status| {
            this.child(
                TextRole::Caption
                    .apply(div())
                    .text_color(p.text_secondary)
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(status),
            )
        })
        .into_any_element()
}
