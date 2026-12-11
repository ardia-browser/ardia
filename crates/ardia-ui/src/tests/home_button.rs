use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::TestAppContext;
use gpui::accesskit::Role;

use super::support::Browser;
use crate::mock::HostCall;

type Layout = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

const LAYOUTS: &[Layout] = &[
    ("toolbar", &[], "toolbar-home"),
    (
        "address in the sidebar",
        &[("addressBar", "sidebar")],
        "arc-home",
    ),
];

fn open(cx: &mut TestAppContext, layout: &[(&str, &str)], home: &[(&str, &str)]) -> Browser {
    let browser = Browser::open(cx);
    let mut patch = SettingsPatch::new().set("sidebarWidth", 280);
    for (key, value) in layout {
        patch = patch.set(key, *value);
    }
    update(&browser, cx, patch);
    for (key, value) in home {
        update(&browser, cx, SettingsPatch::new().set(key, *value));
    }
    browser
}

fn update(browser: &Browser, cx: &mut TestAppContext, patch: SettingsPatch) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
    browser.redraw(cx);
}

fn show(browser: &Browser, cx: &mut TestAppContext) {
    update(
        browser,
        cx,
        SettingsPatch::new().set("showHomeButton", true),
    );
}

fn navigations(browser: &Browser) -> Vec<(ardia_state::TabId, String)> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::Navigate { tab, input, .. } => Some((tab, input)),
            _ => None,
        })
        .collect()
}

fn home_node(browser: &Browser, cx: &mut TestAppContext) -> Option<(String, bool)> {
    browser
        .handle
        .update(cx, |_, window, _| window.activate_a11y_for_tests())
        .expect("open");
    cx.run_until_parked();
    browser
        .handle
        .update(cx, |_, window, cx| {
            window.refresh();
            cx.refresh_windows();
        })
        .expect("open");
    cx.run_until_parked();
    let tree = browser
        .handle
        .update(cx, |_, window, _| window.a11y_tree_for_tests())
        .expect("open")
        .expect("a tree once assistive technology is active");
    tree.nodes
        .iter()
        .map(|(_, data)| data)
        .find(|data| data.role() == Role::Button && data.label() == Some("Home"))
        .map(|data| {
            (
                data.label().unwrap_or_default().to_owned(),
                data.is_disabled(),
            )
        })
}

#[gpui::test]
fn the_home_button_is_hidden_until_it_is_switched_on(cx: &mut TestAppContext) {
    for (name, layout, selector) in LAYOUTS {
        let browser = open(cx, layout, &[("homePageUrl", "https://home.example/")]);
        assert!(
            browser.bounds(cx, selector).is_none(),
            "{name}: off by default, even with an address"
        );
        assert_eq!(home_node(&browser, cx), None, "{name}");
        show(&browser, cx);
        assert!(browser.bounds(cx, selector).is_some(), "{name}: on");
        update(
            &browser,
            cx,
            SettingsPatch::new().set("showHomeButton", false),
        );
        assert!(browser.bounds(cx, selector).is_none(), "{name}: off again");
    }
}

#[gpui::test]
fn the_home_button_opens_its_address_in_the_active_tab_only(cx: &mut TestAppContext) {
    for (name, layout, selector) in LAYOUTS {
        let browser = open(cx, layout, &[("homePageUrl", "https://home.example/")]);
        let tab = browser.active();
        show(&browser, cx);
        assert_eq!(
            home_node(&browser, cx),
            Some(("Home".to_owned(), false)),
            "{name}: labelled and enabled"
        );
        browser.click(cx, selector);
        assert_eq!(
            navigations(&browser),
            vec![(tab, "https://home.example/".to_owned())],
            "{name}: one navigation of the active tab, to the home address"
        );
        let tabs = browser.state().tabs.len();
        browser.click(cx, selector);
        assert_eq!(browser.state().tabs.len(), tabs, "{name}: no tab is opened");
    }
}

#[gpui::test]
fn the_home_button_without_a_valid_address_goes_nowhere(cx: &mut TestAppContext) {
    for (name, layout, selector) in LAYOUTS {
        let browser = open(cx, layout, &[("newTabUrl", "https://new-tab.example/")]);
        show(&browser, cx);
        assert_eq!(
            home_node(&browser, cx),
            Some(("Home".to_owned(), true)),
            "{name}: dimmed with no address, whatever the New Tab address is"
        );
        browser.click(cx, selector);
        assert!(navigations(&browser).is_empty(), "{name}: empty");
        update(
            &browser,
            cx,
            SettingsPatch::new().set("homePageUrl", "javascript:alert(1)"),
        );
        browser.click(cx, selector);
        assert!(navigations(&browser).is_empty(), "{name}: unsafe");
    }
}

#[gpui::test]
fn a_new_tab_still_opens_the_new_tab_address_not_the_home_one(cx: &mut TestAppContext) {
    let browser = open(
        cx,
        &[],
        &[
            ("homePageUrl", "https://home.example/"),
            ("newTabUrl", "https://new-tab.example/"),
        ],
    );
    show(&browser, cx);
    let settings = browser.state().settings.clone();
    assert_eq!(
        ardia_state::new_tab_home::home_url(&settings).as_deref(),
        Some("https://new-tab.example/")
    );
    assert_eq!(
        ardia_state::new_tab_home::home_page_target(&settings).as_deref(),
        Some("https://home.example/")
    );
}

#[gpui::test]
fn the_home_button_sits_right_after_reload_on_the_same_row(cx: &mut TestAppContext) {
    for (name, layout, selector) in LAYOUTS {
        let reload = if *selector == "arc-home" {
            "arc-reload"
        } else {
            "toolbar-reload"
        };
        let browser = open(cx, layout, &[("homePageUrl", "https://home.example/")]);
        show(&browser, cx);
        let home = browser.bounds(cx, selector).expect("home");
        let reload = browser.bounds(cx, reload).expect("reload");
        assert_eq!(home.size, reload.size, "{name}: the same plate as Reload");
        assert_eq!(
            home.center().y,
            reload.center().y,
            "{name}: on Reload's row"
        );
        assert_eq!(
            home.center().x - reload.center().x,
            gpui::px(35.0),
            "{name}: one pitch after Reload"
        );
    }
}

fn resize(browser: &Browser, cx: &mut TestAppContext, width: f32) {
    let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_resize(gpui::size(gpui::px(width), gpui::px(700.0)));
    visual.run_until_parked();
    browser.redraw(cx);
}

fn homes_drawn(browser: &Browser, cx: &mut TestAppContext) -> usize {
    browser
        .handle
        .update(cx, |_, window, _| window.debug_bounds_count("toolbar-home"))
        .expect("open")
}

#[gpui::test]
fn a_narrow_toolbar_drops_home_before_it_squeezes_or_covers_the_field(cx: &mut TestAppContext) {
    let browser = open(cx, &[], &[("homePageUrl", "https://home.example/")]);
    show(&browser, cx);
    let mut seen_home = false;
    let mut seen_dropped = false;
    for width in [
        ardia_theme::layout::MIN_WINDOW_WIDTH,
        560.0,
        620.0,
        680.0,
        760.0,
        900.0,
        1200.0,
    ] {
        resize(&browser, cx, width);
        let bar = browser.bounds(cx, "toolbar").expect("toolbar");
        let field = browser.bounds(cx, "url-field").expect("field");
        let reload = browser.bounds(cx, "toolbar-reload").expect("reload");
        assert!(
            field.right() <= bar.right(),
            "field runs past the toolbar at {width}pt"
        );
        match browser.bounds(cx, "toolbar-home") {
            Some(home) => {
                seen_home = true;
                assert!(
                    home.right() <= field.left(),
                    "home covers the field at {width}pt"
                );
                assert!(
                    field.size.width >= gpui::px(crate::content::toolbar::FIELD_MIN_WIDTH),
                    "home squeezes the field to {:?} at {width}pt",
                    field.size.width
                );
            }
            None => {
                seen_dropped = true;
                assert!(
                    reload.right() <= field.left(),
                    "reload covers the field at {width}pt"
                );
            }
        }
    }
    assert!(seen_home, "home is drawn once there is room");
    assert!(seen_dropped, "home gives way at the narrowest window");
}

#[gpui::test]
fn split_panes_reserve_home_only_where_it_fits(cx: &mut TestAppContext) {
    let browser = open(cx, &[], &[("homePageUrl", "https://home.example/")]);
    show(&browser, cx);
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second.example/");
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first.clone(), second],
            orientation: ardia_state::model::Orientation::Horizontal,
        },
    );
    browser.act(cx, Action::ActivateTab { tab: first });
    resize(&browser, cx, 900.0);
    assert_eq!(
        homes_drawn(&browser, cx),
        0,
        "neither narrow pane has room for home beside its pane buttons"
    );
    let field = browser.bounds(cx, "url-field").expect("field");
    let reload = browser.bounds(cx, "toolbar-reload").expect("reload");
    assert!(reload.right() <= field.left());
    resize(&browser, cx, 1800.0);
    assert_eq!(homes_drawn(&browser, cx), 2, "both wide panes show home");
}
