use std::sync::Arc;

use ardia_state::actions::ProfilePatch;
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, ProfileId};
use gpui::{
    AppContext as _, Bounds, Quad, Rgba, TestAppContext, VisualTestContext,
    WindowBackgroundAppearance, WindowHandle, point, px,
};

use super::support::Browser;
use crate::little_ardia::LittleArdiaWindowView;
use crate::mock::MockUiHost;
use crate::settings::SettingsWindowView;
use crate::window::backdrop::BackdropDriver;
use crate::window::backdrop_fallback::{FallbackBackdrop, FallbackFill};
use crate::{OpenWindowTarget, UiHost, open_little_ardia_window, open_settings_window};

const GREEN: Rgba = Rgba {
    r: 0.239,
    g: 0.741,
    b: 0.471,
    a: 1.0,
};

fn green_space(host: &MockUiHost, appearance: &str) {
    host.dispatch(Action::UpdateSettings {
        patch: SettingsPatch::new()
            .set("appearance", appearance)
            .set("spacesFollowAppearance", false),
        from_sync: false,
    });
    let green = serde_json::json!({"a": 1, "r": GREEN.r, "g": GREEN.g, "b": GREEN.b});
    let theme: Arc<ardia_theme::ProfileTheme> = Arc::new(
        serde_json::from_value(serde_json::json!({
            "angle": 135, "grain": 0, "intensity": 1, "mode": appearance, "texture": "grain", "translucency": 0,
            "stops": [
                {"color": green, "x": 0.3, "y": 0.3},
                {"color": green, "x": 0.7, "y": 0.7}
            ]
        }))
        .expect("a profile theme"),
    );
    let profiles: Vec<ProfileId> = host.store().snapshot().profile_order.to_vec();
    for profile in profiles {
        host.dispatch(Action::UpdateProfile {
            profile,
            patch: ProfilePatch {
                theme: Some(Some(Arc::clone(&theme))),
                ..Default::default()
            },
        });
    }
}

fn appearance(host: &MockUiHost, appearance: &str) {
    host.dispatch(Action::UpdateSettings {
        patch: SettingsPatch::new()
            .set("appearance", appearance)
            .set("spacesFollowAppearance", false),
        from_sync: false,
    });
}

fn draw<V: 'static + gpui::Render>(handle: WindowHandle<V>, cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .expect("the window is open");
    cx.run_until_parked();
}

struct Painted {
    backdrop: Option<FallbackBackdrop>,
    shown: Option<gpui::BackdropLayerSpec>,
    quads: Vec<Quad>,
    frame: Bounds<gpui::Pixels>,
    scale: f32,
}

fn painted<V: 'static + gpui::Render>(
    handle: WindowHandle<V>,
    cx: &mut TestAppContext,
    driver: fn(&V) -> &BackdropDriver,
) -> Painted {
    draw(handle, cx);
    handle
        .update(cx, |view, window, _| {
            let driver = driver(view);
            let mut quads = window.painted_quads();
            quads.sort_by_key(|quad| quad.order);
            Painted {
                backdrop: driver.fallback_backdrop(window),
                shown: driver.shown().copied(),
                quads,
                frame: Bounds::new(point(px(0.0), px(0.0)), window.viewport_size()),
                scale: window.scale_factor(),
            }
        })
        .expect("the window is open")
}

fn near(a: Bounds<gpui::ScaledPixels>, b: Bounds<gpui::ScaledPixels>) -> bool {
    [
        (a.origin.x.0, b.origin.x.0),
        (a.origin.y.0, b.origin.y.0),
        (a.size.width.0, b.size.width.0),
        (a.size.height.0, b.size.height.0),
    ]
    .iter()
    .all(|(x, y)| (x - y).abs() < 1.5)
}

fn assert_fallback_under_everything(painted: &Painted, what: &str) -> FallbackBackdrop {
    let backdrop = painted
        .backdrop
        .unwrap_or_else(|| panic!("{what} without native materials paints a backdrop of its own"));
    let layers = backdrop.layers(painted.frame);
    assert!(!layers.is_empty(), "{what} paints at least the material");
    assert_eq!(
        layers[0].fill,
        FallbackFill::Solid(backdrop.material()),
        "{what} paints the opaque material first"
    );
    assert_eq!(backdrop.material().a, 1.0, "{what}'s material is opaque");
    assert_eq!(
        layers[0].bounds, painted.frame,
        "{what}'s material fills the window"
    );
    for (index, layer) in layers.iter().enumerate() {
        let quad = painted
            .quads
            .get(index)
            .unwrap_or_else(|| panic!("{what} paints backdrop layer {index} of {}", layers.len()));
        assert!(
            near(quad.bounds, layer.bounds.scale(painted.scale)),
            "{what}'s backdrop layer {index} sits at {:?}, not {:?}",
            quad.bounds,
            layer.bounds.scale(painted.scale)
        );
        assert_eq!(
            quad.background,
            layer.fill.background(),
            "{what}'s backdrop layer {index} paints beneath everything else"
        );
    }
    backdrop
}

fn assert_no_fallback(painted: &Painted, what: &str) {
    assert!(
        painted.backdrop.is_none(),
        "{what} leaves the backdrop to the native materials"
    );
    let spec = painted.shown.expect("the native backdrop layer is set");
    let material = FallbackBackdrop {
        spec,
        gradients: gpui::BackdropGradients::default(),
        active: true,
    }
    .material();
    let full = painted.frame.scale(painted.scale);
    assert!(
        !painted.quads.iter().any(|quad| near(quad.bounds, full)
            && quad.background == FallbackFill::Solid(material).background()),
        "{what} paints no material over the native backdrop"
    );
}

fn little_ardia(
    cx: &mut TestAppContext,
    prepare: impl FnOnce(&MockUiHost),
) -> WindowHandle<LittleArdiaWindowView> {
    cx.update(crate::bind_global_keybindings);
    let host = MockUiHost::fresh();
    let id = host
        .open_window(WindowKind::LittleArdia, Some("https://news.example/story"))
        .expect("a little window");
    prepare(&host);
    let shared: Arc<dyn UiHost> = host;
    let handle = cx
        .update(|cx| {
            open_little_ardia_window(
                shared,
                OpenWindowTarget {
                    window_id: id,
                    ..OpenWindowTarget::default()
                },
                cx,
            )
        })
        .expect("little ardia opens")
        .downcast::<LittleArdiaWindowView>()
        .expect("a little ardia window");
    handle
        .update(cx, |_, window, _| window.activate_window())
        .expect("open");
    cx.run_until_parked();
    handle
}

fn settings(
    cx: &mut TestAppContext,
    prepare: impl FnOnce(&MockUiHost),
) -> WindowHandle<SettingsWindowView> {
    cx.update(crate::bind_global_keybindings);
    let host = MockUiHost::fresh();
    host.open_window(WindowKind::Main, Some("https://example.com"))
        .expect("a main window");
    prepare(&host);
    let shared: Arc<dyn UiHost> = host;
    let handle = cx
        .update(|cx| open_settings_window(shared, cx))
        .expect("settings open")
        .downcast::<SettingsWindowView>()
        .expect("a settings window");
    handle
        .update(cx, |_, window, _| window.activate_window())
        .expect("open");
    cx.run_until_parked();
    handle
}

fn browser_driver(view: &crate::BrowserWindowView) -> &BackdropDriver {
    view.backdrop()
}

fn little_driver(view: &LittleArdiaWindowView) -> &BackdropDriver {
    &view.backdrop
}

fn settings_driver(view: &SettingsWindowView) -> &BackdropDriver {
    &view.backdrop
}

#[test]
fn chrome_windows_ask_for_glass_only_where_the_platform_draws_it() {
    let options = crate::window::window_options(crate::window::WindowSpec {
        bounds: Bounds::default(),
        title: "Ardia",
        lights: point(px(18.), px(23.)),
        min: gpui::size(px(500.), px(400.)),
        background: false,
        host_window: None,
        resizable: true,
        deep_color: false,
    });
    let expected = if cfg!(target_os = "macos") {
        WindowBackgroundAppearance::LiquidGlass
    } else {
        WindowBackgroundAppearance::Opaque
    };
    assert_eq!(options.window_background, expected);
    assert_eq!(crate::window::chrome_background(), expected);
}

#[gpui::test]
fn a_light_browser_window_paints_an_opaque_light_backdrop_without_native_materials(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open_with(cx, |host| appearance(host, "light"));
    let painted = painted(browser.handle, cx, browser_driver);
    let backdrop = assert_fallback_under_everything(&painted, "a light browser window");
    assert!(!backdrop.dark());
    assert!(!browser.view(cx, |view| view.look().dark));
    assert!(backdrop.material().r > 0.8, "{:?}", backdrop.material());
    assert_eq!(
        backdrop.layers(painted.frame)[1].fill,
        FallbackFill::Solid(backdrop.spec.base_tint),
        "the light window's base tint sits on the material"
    );
}

#[gpui::test]
fn a_dark_browser_window_paints_an_opaque_dark_backdrop_without_native_materials(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open_with(cx, |host| appearance(host, "dark"));
    let painted = painted(browser.handle, cx, browser_driver);
    let backdrop = assert_fallback_under_everything(&painted, "a dark browser window");
    assert!(backdrop.dark());
    assert!(browser.view(cx, |view| view.look().dark));
    assert!(backdrop.material().r < 0.3, "{:?}", backdrop.material());
}

#[gpui::test]
fn a_themed_space_paints_its_gradient_behind_the_chrome(cx: &mut TestAppContext) {
    let browser = Browser::open_with(cx, |host| green_space(host, "dark"));
    let painted = painted(browser.handle, cx, browser_driver);
    let backdrop = assert_fallback_under_everything(&painted, "a themed browser window");
    assert!(
        !backdrop.gradients.is_empty(),
        "the space theme sets the backdrop gradients"
    );
    let gradient = backdrop
        .layers(painted.frame)
        .into_iter()
        .find_map(|layer| match layer.fill {
            FallbackFill::Gradient { from, .. } => Some(from.0),
            FallbackFill::Solid(_) => None,
        })
        .expect("the theme gradient paints");
    assert!(
        (gradient.r - GREEN.r).abs() < 0.02
            && (gradient.g - GREEN.g).abs() < 0.02
            && (gradient.b - GREEN.b).abs() < 0.02,
        "the gradient carries the space's green: {gradient:?}"
    );
    assert!(gradient.a > 0.0);
    let center = point(
        f32::from(painted.frame.size.width) / 2.0,
        f32::from(painted.frame.size.height) / 2.0,
    );
    let shown =
        crate::window::backdrop_fallback::srgb_composite(&backdrop.layers(painted.frame), center);
    let tint = browser.view(cx, |view| view.look().theme.window_tint[0]);
    assert!(
        (shown.r - tint.r).abs() < 0.03
            && (shown.g - tint.g).abs() < 0.03
            && (shown.b - tint.b).abs() < 0.03,
        "the painted backdrop composites to the theme's own window tint, which its text contrast is \
         chosen against: painted {shown:?}, tint {tint:?}"
    );
}

#[gpui::test]
fn an_inactive_browser_window_keeps_its_opaque_backdrop(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    VisualTestContext::from_window(browser.handle.into(), cx).deactivate_window();
    let painted = painted(browser.handle, cx, browser_driver);
    let backdrop = assert_fallback_under_everything(&painted, "an inactive browser window");
    assert!(
        !backdrop.active,
        "the backdrop follows the window's key state"
    );
}

#[gpui::test]
fn a_browser_window_with_native_materials_paints_no_fallback(cx: &mut TestAppContext) {
    let browser = Browser::open_with(cx, |host| green_space(host, "dark"));
    VisualTestContext::from_window(browser.handle.into(), cx).set_composites_visual_effects(true);
    let painted = painted(browser.handle, cx, browser_driver);
    assert_no_fallback(&painted, "a browser window on macOS");
}

#[gpui::test]
fn little_ardia_paints_an_opaque_backdrop_without_native_materials(cx: &mut TestAppContext) {
    let handle = little_ardia(cx, |host| green_space(host, "light"));
    let painted = painted(handle, cx, little_driver);
    let backdrop = assert_fallback_under_everything(&painted, "Little Ardia");
    assert!(!backdrop.dark());
    assert!(!backdrop.gradients.is_empty());
}

#[gpui::test]
fn little_ardia_with_native_materials_paints_no_fallback(cx: &mut TestAppContext) {
    let handle = little_ardia(cx, |_| {});
    VisualTestContext::from_window(handle.into(), cx).set_composites_visual_effects(true);
    let painted = painted(handle, cx, little_driver);
    assert_no_fallback(&painted, "Little Ardia on macOS");
}

#[gpui::test]
fn settings_paints_an_opaque_backdrop_without_native_materials(cx: &mut TestAppContext) {
    let handle = settings(cx, |host| appearance(host, "dark"));
    let painted = painted(handle, cx, settings_driver);
    let backdrop = assert_fallback_under_everything(&painted, "Settings");
    assert!(backdrop.dark());
}

#[gpui::test]
fn settings_with_native_materials_paints_no_fallback(cx: &mut TestAppContext) {
    let handle = settings(cx, |host| appearance(host, "light"));
    VisualTestContext::from_window(handle.into(), cx).set_composites_visual_effects(true);
    let painted = painted(handle, cx, settings_driver);
    assert_no_fallback(&painted, "Settings on macOS");
}
