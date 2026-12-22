use std::fmt;

use ardia_theme::{RgbaColor, Theme};
use gpui::{
    AnyElement, Bounds, Corners, IntoElement, Pixels, Styled, Window, canvas, fill, point, size,
};

use super::Backdrop;
use crate::look::Look;
use crate::primitives::theme_bridge::hsla;
use crate::scale::{logical_size, px};
use crate::window::backdrop::BackdropDriver;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub(crate) fn image_rect(background: &Backdrop, width: f32, height: f32) -> Rect {
    let (w, h) = background.size;
    if w == 0 || h == 0 || width <= 0. || height <= 0. {
        return Rect::default();
    }
    let horizontal = width / w as f32;
    let vertical = height / h as f32;
    let fit = if background.contain {
        horizontal.min(vertical)
    } else {
        horizontal.max(vertical)
    };
    let frame = background.frame;
    let w = w as f32 * fit * frame.zoom;
    let h = h as f32 * fit * frame.zoom;
    Rect::new((width - w) * frame.x, (height - h) * frame.y, w, h)
}

fn canvas_layer(
    background: &Backdrop,
    across_window: bool,
    corners: Corners<Pixels>,
    tint: Option<RgbaColor>,
) -> impl IntoElement + Styled + use<> {
    let source = background.image.clone();
    let background = background.clone();
    canvas(
        move |_, window, cx| source.and_then(|image| image.use_render_image(window, cx)),
        move |bounds, image, window, _| {
            let color = hsla(RgbaColor::hex(background.color));
            window.paint_quad(fill(bounds, color).corner_radii(corners));
            if let Some(image) = image {
                let area = if across_window {
                    Bounds::new(point(Pixels::ZERO, Pixels::ZERO), window.viewport_size())
                } else {
                    bounds
                };
                let (w, h) = logical_size(area.size);
                let rect = image_rect(&background, w, h);
                let painted = Bounds::new(
                    area.origin + point(px(rect.x), px(rect.y)),
                    size(px(rect.w), px(rect.h)),
                );
                if let Err(error) = window.paint_image(bounds, painted, corners, image, 0, false) {
                    log::warn!("Could not paint the wallpaper: {error:#}");
                }
            }
            if let Some(tint) = tint {
                window.paint_quad(fill(bounds, hsla(tint)).corner_radii(corners));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
}

pub(crate) fn preview(background: &Backdrop, radius: f32) -> AnyElement {
    canvas_layer(background, false, Corners::all(px(radius)), None)
        .h_full()
        .into_any_element()
}

pub(crate) struct Layer {
    pub(crate) background: Backdrop,
    pub(crate) tint: Option<RgbaColor>,
}

impl fmt::Debug for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layer")
            .field("size", &self.background.size)
            .field("tint", &self.tint)
            .finish_non_exhaustive()
    }
}

pub(crate) fn new_tab(c: &Chrome, tab: &ardia_state::tabs::Tab) -> Option<AnyElement> {
    let layer = c.look.wallpaper.as_ref()?;
    let radius = px(c.layout.frame.radius);
    let page = c.layout.page();
    let below_header = c.layout.toolbar > 0.
        && c.state.split_of(tab.id.as_str()).is_none_or(|split| {
            crate::content::split_view::visible_pane_rects(c, split, page)
                .iter()
                .any(|(id, rect)| {
                    id == &tab.id
                        && (rect.y <= 0.5
                            || crate::content::toolbar::lower_pane_bar(c, tab, *rect) > 0.)
                })
        });
    let corners = Corners {
        top_left: if below_header { Pixels::ZERO } else { radius },
        top_right: if below_header { Pixels::ZERO } else { radius },
        ..Corners::all(radius)
    };
    Some(
        canvas_layer(
            &layer.background,
            layer.background.window_background,
            corners,
            None,
        )
        .h_full()
        .into_any_element(),
    )
}

pub(crate) fn chrome(look: &Look, radius: f32) -> Option<AnyElement> {
    let layer = look.wallpaper.as_ref()?;
    Some(
        canvas_layer(
            &layer.background,
            true,
            Corners::all(px(radius)),
            Some(layer.tint?),
        )
        .h_full()
        .into_any_element(),
    )
}

pub(crate) fn window_backdrop(
    driver: &mut BackdropDriver,
    c: &Chrome,
    window: &mut Window,
) -> Option<AnyElement> {
    let layer =
        chrome(c.look, 0.).or_else(|| driver.fallback(window).map(IntoElement::into_any_element));
    crate::sidebar::hover_card::note_painted_backdrop(
        c.window.id.as_str(),
        driver.panel_fallback(window),
    );
    layer
}

pub(crate) fn toolbar(c: &Chrome, height: f32) -> Option<AnyElement> {
    let layer = c.look.wallpaper.as_ref().filter(|_| height > 0.)?;
    let radius = px(c.layout.frame.radius);
    let corners = Corners {
        top_left: radius,
        top_right: radius,
        ..Corners::default()
    };
    Some(
        canvas_layer(&layer.background, true, corners, Some(layer.tint?))
            .h(px(height))
            .into_any_element(),
    )
}

fn extremes(color: RgbaColor) -> [RgbaColor; 2] {
    [RgbaColor::BLACK, RgbaColor::WHITE].map(|base| color.over(base))
}

fn contrast(fill: RgbaColor, ink: RgbaColor) -> f32 {
    extremes(fill)
        .map(|bg| ink.over(bg).contrast_ratio(bg))
        .into_iter()
        .fold(f32::INFINITY, f32::min)
}

pub(crate) fn chrome_theme(theme: &Theme, backdrop: &Backdrop, opaque: bool) -> (Theme, RgbaColor) {
    let increase = theme.high_contrast_text;
    let alpha = if opaque {
        1.
    } else {
        backdrop
            .strength
            .clamp(if increase { 0.91 } else { 0.64 }, 0.94)
    };
    let tint = backdrop
        .tint
        .map_or(theme.window_tint[0], RgbaColor::hex)
        .with_alpha(alpha);
    let label_alpha = if increase { 1. } else { 0.88 };
    let dark = contrast(tint, RgbaColor::white(label_alpha))
        > contrast(tint, RgbaColor::black(label_alpha));
    let (ink, pole) = if dark {
        (RgbaColor::WHITE, RgbaColor::BLACK)
    } else {
        (RgbaColor::BLACK, RgbaColor::WHITE)
    };
    let label = ink.with_alpha(label_alpha);
    let target = if increase { 7. } else { 4.5 };
    let mut fill = tint;
    if contrast(tint, label) < target {
        let (mut low, mut high) = (0., 1.);
        for _ in 0..9 {
            let mid = (low + high) * 0.5;
            if contrast(tint.mix(pole, mid).with_alpha(alpha), label) >= target {
                high = mid;
            } else {
                low = mid;
            }
        }
        fill = tint.mix(pole, high).with_alpha(alpha);
    }
    let mut chrome = theme.clone();
    if dark != chrome.dark() {
        chrome.roles = ardia_theme::theme_file::base_roles(dark);
        if increase {
            chrome.high_contrast_text = false;
            chrome = chrome.high_contrast();
        }
    }
    chrome.adaptive_ink = false;
    chrome.window_tint = extremes(fill);
    chrome.roles.text_primary = ink;
    chrome.roles.text_tab = label;
    chrome.roles.text_secondary = label;
    chrome.roles.icon = label;
    chrome.roles.tab_selected = ink.with_alpha(ardia_theme::tokens::opacity::STRONG);
    chrome.roles.tab_selected_text = ink;
    chrome.row_selected_text = pole;
    chrome.pinned_divider = chrome.roles.divider;
    (chrome, fill)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ardia_theme::ProfileColor;
    use ardia_theme::profile_theme::ThemeFamily;

    use super::*;
    use crate::host::UiHost;
    use crate::tests::support::{Browser, InWindow};
    use crate::wallpaper::{Frame, Mode, change};

    fn sample() -> Backdrop {
        Backdrop {
            image: None,
            size: (1600, 900),
            color: 0,
            contain: false,
            frame: Frame::default(),
            window_background: true,
            tint: None,
            strength: 0.76,
            theme: None,
        }
    }

    #[test]
    fn crop_and_preview_share_the_same_normalized_frame_at_all_sizes() {
        let mut background = sample();
        assert_eq!(
            image_rect(&background, 800., 900.),
            Rect::new(-400., 0., 1600., 900.)
        );
        background.contain = true;
        assert_eq!(
            image_rect(&background, 800., 900.),
            Rect::new(0., 225., 800., 450.)
        );
        background.contain = false;
        background.frame = Frame {
            x: 1.,
            y: 0.25,
            zoom: 2.,
        };
        for scale in [0.25, 0.5, 1., 2.] {
            let rect = image_rect(&background, 800. * scale, 900. * scale);
            assert_eq!(rect.right(), 800. * scale);
            assert_eq!(rect.y, -225. * scale);
            assert_eq!(rect.w, 3200. * scale);
        }
        assert_eq!(image_rect(&background, 0., 900.), Rect::default());
    }

    #[test]
    fn custom_tints_keep_labels_readable_across_light_and_dark_photos() {
        let base = Theme::preset(ThemeFamily::Preset(ProfileColor::Blue), false);
        for (theme, target) in [(&base, 4.5), (&base.high_contrast(), 7.)] {
            for strength in [0., 0.64, 0.76, 0.91, 1.] {
                for channel in (0..=255).step_by(5) {
                    let color = RgbaColor::rgb8(channel, channel, channel);
                    let backdrop = Backdrop {
                        tint: Some(color.to_u32() >> 8),
                        strength,
                        ..sample()
                    };
                    let (chrome, tint) = chrome_theme(theme, &backdrop, false);
                    assert!(contrast(tint, chrome.roles.text_tab) >= target);
                    if channel == 0 || channel == 255 {
                        assert_eq!(chrome.dark(), channel == 0);
                    }
                }
            }
        }
        assert!(chrome_theme(&base, &sample(), true).1.is_opaque());
    }

    #[gpui::test]
    fn wallpaper_follows_the_new_tab_without_replacing_its_controls_or_saved_theme(
        cx: &mut gpui::TestAppContext,
    ) {
        let browser = Browser::open(cx);
        let host: Arc<dyn UiHost> = browser.host.clone();
        let profile = browser.profile();
        let original = browser.view(cx, |view| view.look().clone());
        let blank = browser.new_tab(cx, "");
        browser.activate_tab(cx, &blank);
        let bar = browser.drawn(cx, "ntp-bar");
        for extend in [false, true] {
            cx.update(|cx| {
                change(
                    &host,
                    &profile,
                    |p| {
                        p.mode = Mode::Solid;
                        p.color = 0x873491;
                        p.tint = Some(0xffffff);
                        p.window_background = extend;
                    },
                    cx,
                )
            });
            browser.redraw(cx);
            assert_eq!(bar, browser.drawn(cx, "ntp-bar"));
            let page = browser.drawn(cx, "new-tab-page");
            cx.in_window(browser.handle.into(), |_, window, _| {
                let color = hsla(RgbaColor::hex(0x873491));
                let scene = window.rendered_scene().flatten_groups();
                let painted = |bounds: Bounds<Pixels>| {
                    scene.quads.iter().any(|q| {
                        q.background.as_solid() == Some(color)
                            && q.bounds == bounds.scale(window.scale_factor())
                    })
                };
                assert!(painted(page));
                let viewport =
                    Bounds::new(point(Pixels::ZERO, Pixels::ZERO), window.viewport_size());
                assert_eq!(painted(viewport), extend);
            });
            browser.view(cx, |view| {
                assert!(view.look().theme.custom.is_some());
                if extend {
                    assert!(!view.look().ink().dark);
                }
            });
            assert!(
                browser
                    .state()
                    .profile(profile.as_str())
                    .unwrap()
                    .theme
                    .is_none()
            );
        }
        cx.update(|cx| change(&host, &profile, |p| p.mode = Mode::Default, cx));
        browser.redraw(cx);
        browser.view(cx, |view| {
            assert!(view.look().wallpaper.is_none());
            assert_eq!(view.look().theme, original.theme);
        });
    }
}
