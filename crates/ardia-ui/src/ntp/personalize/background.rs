mod framing;

use std::rc::Rc;
use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_theme::tokens::radius;
use ardia_theme::{ProfileColor, RgbaColor};
use gpui::{App, Div, Entity, IntoElement, ParentElement, Styled, Window, div, img, prelude::*};

use super::{PersonalizeCorner, PersonalizeUi};
use crate::host::UiHost;
use crate::look::Palette;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, PushButton, Segmented, Toggle, tooltip};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::theme_bridge::hsla;
use crate::primitives::tokens::{space, typography::TextRole};
use crate::scale::px;
use crate::theme_editor::hex::HexEntry;
use crate::wallpaper::{self, Frame, Mode, Panel, Preferences};

const STRENGTH: [f32; 3] = [0.64, 0.76, 0.91];

#[derive(Clone)]
struct Target {
    host: Arc<dyn UiHost>,
    profile: ProfileId,
}

impl Target {
    fn change(&self, cx: &mut App, edit: impl FnOnce(&mut Preferences)) {
        wallpaper::change(&self.host, &self.profile, edit, cx)
    }

    fn choose(&self, window: &mut Window, cx: &mut App) {
        wallpaper::choose(&self.host, &self.profile, window, cx)
    }
}

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .justify_between()
        .gap(px(space::M))
}

fn label(text: &'static str, p: &Palette) -> Div {
    TextRole::Supporting
        .apply(div())
        .text_color(p.text)
        .child(crate::i18n::t(text))
}

pub(super) fn body(
    corner: &PersonalizeCorner,
    profile: &ProfileId,
    ui: Entity<PersonalizeUi>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let p = &corner.p;
    let panel = wallpaper::panel(&corner.host, profile, cx);
    let prefs = panel.prefs;
    let target = Target {
        host: corner.host.clone(),
        profile: profile.clone(),
    };
    let mut body = div().flex().flex_col().gap(px(space::L));
    let image = panel.backdrop.as_ref().and_then(|b| b.image.as_ref());
    let edit = window.use_keyed_state(
        gpui::SharedString::from(format!(
            "wallpaper-frame:{}:{:?}:{:?}",
            profile.as_str(),
            prefs.mode,
            image.map(|i| i.id)
        )),
        cx,
        |_, _| None::<Frame>,
    );
    if let (Some(mut backdrop), Some(frame)) = (panel.backdrop.clone(), *edit.read(cx)) {
        backdrop.frame = frame;
        backdrop.contain = false;
        return framing::editor(corner, target, edit, backdrop);
    }
    body = body.child(
        row()
            .child(
                TextRole::Title
                    .apply(div())
                    .text_color(p.text)
                    .child(crate::i18n::t("Background")),
            )
            .child(
                PushButton::new("wallpaper-back", "Personalize", p)
                    .selector("wallpaper-back")
                    .icon(Icon::ChevronLeft)
                    .on_click(move |_, _, cx| {
                        ui.update(cx, |state, cx| {
                            state.background = false;
                            cx.notify();
                        })
                    }),
            ),
    );
    if let Some(error) = panel.error {
        body = body.child(
            label(error, p)
                .id("wallpaper-error")
                .a11y(Role::Alert, error)
                .text_color(p.destructive),
        );
    }
    if panel.loading {
        return body.child(label("Loading background…", p));
    }
    let pick = target.clone();
    let remove = target.clone();
    body = body.child(gallery(&target, &panel, p)).child(
        row()
            .child(
                PushButton::new("wallpaper-choose", "Choose image…", p)
                    .selector("wallpaper-choose")
                    .icon(Icon::Photo)
                    .on_click(move |_, window, cx| pick.choose(window, cx)),
            )
            .when(panel.photo.is_some(), |this| {
                this.child(
                    PushButton::new("wallpaper-remove", "Remove image", p)
                        .selector("wallpaper-remove")
                        .kind(ButtonKind::DestructiveLink)
                        .on_click(move |_, _, cx| {
                            wallpaper::remove_photo(&remove.host, &remove.profile, cx)
                        }),
                )
            }),
    );
    if prefs.mode == Mode::Default {
        return body;
    }
    if prefs.mode == Mode::Daily {
        body = body
            .child(label("Dawn and Morning alternate each day.", p).text_color(p.text_secondary));
    }
    if prefs.mode == Mode::Solid {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .child(label("Background color", p))
                .child(colors(&target, false, prefs.color, p)),
        );
    } else if image.is_some() {
        let fit = target.clone();
        let frame = prefs.frame();
        let manual = frame != Frame::default();
        let adjust = edit.clone();
        body = body.child(
            row()
                .child(
                    Segmented::new(
                        "wallpaper-fit",
                        if manual {
                            2
                        } else {
                            usize::from(prefs.contain)
                        },
                        p,
                    )
                    .label("Image size")
                    .selector("wallpaper-fit")
                    .option("Fill", None)
                    .option("Fit", None)
                    .when(manual, |control| control.option("Manual", None))
                    .on_select(move |index, _, cx| {
                        if index == 2 {
                            adjust.write(cx, Some(frame));
                        } else {
                            fit.change(cx, |value| {
                                value.set_frame(Frame::default());
                                value.contain = index == 1;
                            });
                        }
                    }),
                )
                .child(
                    PushButton::new("wallpaper-adjust", "Adjust framing…", p)
                        .selector("wallpaper-adjust")
                        .on_click(move |_, _, cx| edit.write(cx, Some(frame))),
                ),
        );
    }
    body = body.child(toggle(
        &target,
        "Show behind sidebar and toolbar",
        prefs.window_background,
        p,
        |v, on| v.window_background = on,
    ));
    if prefs.window_background {
        let tint = target.clone();
        let strength = target.clone();
        let index = STRENGTH
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - prefs.strength)
                    .abs()
                    .total_cmp(&(*b - prefs.strength).abs())
            })
            .map_or(1, |(index, _)| index);
        body = body
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S))
                    .child(
                        row().child(label("Sidebar and toolbar tint", p)).child(
                            PushButton::new("wallpaper-auto", "Auto", p)
                                .disabled(prefs.tint.is_none())
                                .on_click(move |_, _, cx| tint.change(cx, |v| v.tint = None)),
                        ),
                    )
                    .child(colors(
                        &target,
                        true,
                        prefs.tint.unwrap_or(corner.swatch.to_u32() >> 8),
                        p,
                    )),
            )
            .child(
                row().child(label("Tint strength", p)).child(
                    Segmented::new("wallpaper-strength", index, p)
                        .label("Tint strength")
                        .selector("wallpaper-strength")
                        .option("Subtle", None)
                        .option("Balanced", None)
                        .option("Strong", None)
                        .on_select(move |index, _, cx| {
                            strength.change(cx, |v| v.strength = STRENGTH[index])
                        }),
                ),
            );
    }
    body.child(toggle(
        &target,
        "Match theme colors",
        prefs.match_colors,
        p,
        |v, on| v.match_colors = on,
    ))
}

fn toggle(
    target: &Target,
    title: &'static str,
    on: bool,
    p: &Palette,
    apply: fn(&mut Preferences, bool),
) -> Div {
    let target = target.clone();
    row().child(label(title, p)).child(
        Toggle::new(title, on, p)
            .label(title)
            .on_toggle(move |on, _, cx| target.change(cx, |v| apply(v, on))),
    )
}

fn colors(target: &Target, tint: bool, value: u32, p: &Palette) -> Div {
    let id = if tint {
        "wallpaper-tint"
    } else {
        "wallpaper-solid"
    };
    let apply = move |target: &Target, color: RgbaColor, cx: &mut App| {
        let rgb = color.to_u32() >> 8;
        target.change(cx, |v| {
            if tint {
                v.tint = Some(rgb)
            } else {
                v.color = rgb
            }
        });
    };
    let hex = target.clone();
    row()
        .child(
            div()
                .id(gpui::SharedString::from(format!("{id}-choices")))
                .a11y(
                    Role::RadioGroup,
                    if tint {
                        "Sidebar and toolbar tint"
                    } else {
                        "Background color"
                    },
                )
                .flex()
                .flex_wrap()
                .gap(px(space::XS))
                .children(ProfileColor::ALL.map(|preset| {
                    let color = preset.spec().swatch;
                    let title = preset.spec().name;
                    let pick = target.clone();
                    PushButton::solid_swatch(
                        format!("{id}-{}", preset.key()).into(),
                        title,
                        hsla(color),
                        color.to_u32() >> 8 == value,
                        22.,
                    )
                    .tooltip(tooltip(title.into(), p))
                    .on_click(move |_, _, cx| apply(&pick, color, cx))
                })),
        )
        .child(HexEntry {
            id: id.into(),
            target: format!("{id}-{}", target.profile.as_str()).into(),
            color: RgbaColor::hex(value),
            apply: Rc::new(move |color, _, _, cx| apply(&hex, color, cx)),
            p: *p,
            width: 116.,
        })
}

fn gallery(target: &Target, panel: &Panel, p: &Palette) -> impl IntoElement {
    let corner = px(radius::control());
    let scene = |morning| {
        img(wallpaper::scene(morning))
            .size_full()
            .object_fit(gpui::ObjectFit::Cover)
    };
    let tile = |id: &'static str, title: &'static str, mode: Mode| {
        let selected = mode == panel.prefs.mode;
        let pick = target.clone();
        let choose = mode == Mode::Custom && panel.photo.is_none();
        let content = match mode {
            Mode::Default => icon(Icon::Palette, super::GLYPH, p.icon).into_any_element(),
            Mode::Dawn => scene(false).rounded(corner).into_any_element(),
            Mode::Morning => scene(true).rounded(corner).into_any_element(),
            Mode::Solid => div()
                .size_full()
                .rounded(corner)
                .bg(hsla(RgbaColor::hex(panel.prefs.color)))
                .into_any_element(),
            Mode::Daily => div()
                .size_full()
                .flex()
                .children([false, true].map(|morning| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(if morning {
                            scene(morning).rounded_r(corner)
                        } else {
                            scene(morning).rounded_l(corner)
                        })
                }))
                .into_any_element(),
            Mode::Custom => match panel.photo.clone() {
                Some(photo) => img(photo)
                    .size_full()
                    .rounded(corner)
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element(),
                None => icon(Icon::Photo, super::GLYPH, p.icon).into_any_element(),
            },
        };
        PushButton::card_tile(id, title, selected, p)
            .debug_selector(move || id.into())
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(space::XS))
            .on_click(move |_, window, cx| {
                if choose {
                    pick.choose(window, cx)
                } else if !selected {
                    pick.change(cx, |v| v.mode = mode)
                }
            })
            .child(
                div()
                    .w_full()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(corner)
                    .overflow_hidden()
                    .bg(p.group_fill)
                    .child(content),
            )
            .child(label(title, p).truncate())
    };
    let line = || div().flex().gap(px(space::M));
    div()
        .id("wallpaper-gallery")
        .a11y(Role::RadioGroup, "New Tab background")
        .flex()
        .flex_col()
        .gap(px(space::M))
        .child(
            line()
                .child(tile("wallpaper-default", "Profile theme", Mode::Default))
                .child(tile("wallpaper-dawn", "Dawn", Mode::Dawn))
                .child(tile("wallpaper-morning", "Morning", Mode::Morning)),
        )
        .child(
            line()
                .child(tile("wallpaper-color", "Solid color", Mode::Solid))
                .child(tile("wallpaper-daily", "Daily image", Mode::Daily))
                .child(tile("wallpaper-photo", "My image", Mode::Custom)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::{Browser, InWindow};

    #[gpui::test]
    fn wallpaper_gallery_selects_a_solid_color_and_restores_the_theme(
        cx: &mut gpui::TestAppContext,
    ) {
        let browser = Browser::open(cx);
        browser.keys(cx, "cmd-t");
        let host: Arc<dyn UiHost> = browser.host.clone();
        let profile = browser.profile();
        let selection = |cx: &mut gpui::TestAppContext| {
            cx.update(|cx| wallpaper::panel(&host, &profile, cx).prefs.mode)
        };
        for selector in ["ntp-customize", "personalize-background", "wallpaper-color"] {
            browser.click(cx, selector);
        }
        assert_eq!(selection(cx), Mode::Solid);
        browser.click(cx, "wallpaper-default");
        assert_eq!(selection(cx), Mode::Default);
        browser.click(cx, "wallpaper-back");
        assert!(browser.bounds(cx, "personalize-layout-sidebar").is_some());
    }

    #[gpui::test]
    fn wallpaper_framing_can_be_canceled_and_applied(cx: &mut gpui::TestAppContext) {
        let browser = Browser::open(cx);
        browser.keys(cx, "cmd-t");
        let host: Arc<dyn UiHost> = browser.host.clone();
        let profile = browser.profile();
        let saved = |cx: &mut gpui::TestAppContext| {
            cx.update(|cx| wallpaper::panel(&host, &profile, cx).prefs.frame())
        };
        for selector in ["ntp-customize", "personalize-background", "wallpaper-dawn"] {
            browser.click(cx, selector);
        }
        for action in ["wallpaper-cancel", "wallpaper-apply"] {
            browser.click(cx, "wallpaper-adjust");
            browser.click(cx, "wallpaper-zoom-track");
            assert_eq!(saved(cx), Frame::default());
            browser.click(cx, action);
        }
        assert!(saved(cx).zoom > 1.);
    }

    #[gpui::test]
    fn a_solid_color_swatch_keeps_the_tile_corners(cx: &mut gpui::TestAppContext) {
        let browser = Browser::open(cx);
        browser.keys(cx, "cmd-t");
        for selector in ["ntp-customize", "personalize-background", "wallpaper-color"] {
            browser.click(cx, selector);
        }
        let host: Arc<dyn UiHost> = browser.host.clone();
        let profile = browser.profile();
        cx.update(|cx| wallpaper::change(&host, &profile, |p| p.color = 0x873491, cx));
        browser.redraw(cx);
        let tile = browser.drawn(cx, "wallpaper-color");
        let swatch = hsla(RgbaColor::hex(0x873491));
        cx.in_window(browser.handle.into(), |_, window, _| {
            let scale = window.scale_factor();
            let tile = tile.scale(scale);
            let scene = window.rendered_scene().flatten_groups();
            let fills: Vec<_> = scene
                .quads
                .iter()
                .filter(|q| {
                    q.background.as_solid() == Some(swatch)
                        && tile.contains(&q.bounds.origin)
                        && q.bounds.size.width <= tile.size.width
                        && q.bounds.size.height <= tile.size.height
                })
                .collect();
            let expected = radius::control() * scale;
            let rounded = |corner: gpui::ScaledPixels| (corner.0 - expected).abs() < 0.01;
            assert!(
                fills.iter().any(|fill| {
                    let c = fill.corner_radii;
                    [c.top_left, c.top_right, c.bottom_right, c.bottom_left]
                        .into_iter()
                        .all(rounded)
                }),
                "the swatch is painted with the tile's {expected} corners: {fills:?}"
            );
        });
    }

    #[gpui::test]
    fn the_personalize_button_stays_readable_on_a_wallpaper_that_ignores_the_theme(
        cx: &mut gpui::TestAppContext,
    ) {
        let browser = Browser::open(cx);
        browser.patch(
            cx,
            ardia_state::settings::SettingsPatch::new()
                .set("appearance", serde_json::json!("light")),
        );
        browser.keys(cx, "cmd-t");
        let host: Arc<dyn UiHost> = browser.host.clone();
        let profile = browser.profile();
        cx.update(|cx| {
            wallpaper::change(
                &host,
                &profile,
                |prefs| {
                    prefs.mode = Mode::Solid;
                    prefs.color = 0x000000;
                    prefs.match_colors = false;
                },
                cx,
            )
        });
        browser.redraw(cx);
        assert!(!browser.view(cx, |view| view.look().dark));
        let button = browser.drawn(cx, "ntp-customize");
        let rgba = |color: gpui::Hsla| {
            let c = gpui::Rgba::from(color);
            RgbaColor::new(c.r, c.g, c.b, c.a)
        };
        cx.in_window(browser.handle.into(), |_, window, _| {
            let button = button.scale(window.scale_factor());
            let center = button.center();
            let scene = window.rendered_scene().flatten_groups();
            let behind = scene
                .quads
                .iter()
                .filter(|q| q.bounds.contains(&center))
                .filter_map(|q| q.background.as_solid())
                .filter(|color| color.a > 0.99)
                .last()
                .map(rgba)
                .expect("something opaque is drawn behind the button");
            let glyphs: Vec<_> = window
                .rendered_scene()
                .monochrome_sprites
                .iter()
                .filter(|sprite| button.contains(&sprite.bounds.center()))
                .map(|sprite| rgba(sprite.color))
                .collect();
            assert!(!glyphs.is_empty());
            for glyph in glyphs {
                let ratio = glyph.over(behind).contrast_ratio(behind);
                assert!(ratio >= 4.5, "{glyph:?} over {behind:?}: {ratio}");
            }
        });
    }
}
