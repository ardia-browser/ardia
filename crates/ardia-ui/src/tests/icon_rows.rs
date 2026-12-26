use ardia_state::model::TabLayout;
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, WindowId};
use ardia_state::{PageUpdate, TabId};
use gpui::TestAppContext;

use super::favicon_contrast::{dark_glyph, drawn};
use super::support::Browser;
use crate::sidebar::tab_row::rows_built;
use crate::window::icon_reads::{IconKey, redraw_readers};
use crate::{OpenWindowTarget, UiHost, open_browser_window};

const SHARED: &str = "https://icons.test/shared.png";

fn icon_of(row: usize) -> String {
    match row {
        3 | 7 => SHARED.to_owned(),
        _ => format!("https://icons.test/{row}.png"),
    }
}

fn dark_sidebar_waiting_for_icons(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.patch(cx, SettingsPatch::new().set("appearance", "dark"));
    let tabs: Vec<TabId> = (0..12)
        .map(|row| {
            let tab = browser.new_tab(cx, &format!("https://site{row}.test/"));
            browser.update_page(
                cx,
                &tab,
                PageUpdate {
                    favicon: Some(Some(icon_of(row))),
                    engine_tab_id: Some(Some(format!("engine-{row}"))),
                    ..PageUpdate::default()
                },
            );
            tab
        })
        .collect();
    browser.redraw(cx);
    browser.settle_rows(cx);
    let placeholder = IconKey::of_url(&icon_of(tabs.len() - 1));
    let only_rows = cx.update(|cx| redraw_readers(&[placeholder], cx));
    assert!(
        !only_rows,
        "a tab without its page shows the icon there too"
    );
    browser.redraw(cx);
    assert!(drawn(&browser, cx, "favicon-chip").is_none());
    browser
}

fn arrives(browser: &Browser, cx: &mut TestAppContext, icon: &str) -> bool {
    browser.host.set_favicon_image(icon, dark_glyph());
    let only_rows = cx.update(|cx| redraw_readers(&[IconKey::of_url(icon)], cx));
    cx.run_until_parked();
    only_rows
}

#[gpui::test]
fn an_arriving_icon_redraws_only_the_rows_that_show_it(cx: &mut TestAppContext) {
    let browser = dark_sidebar_waiting_for_icons(cx);
    let before = rows_built();
    assert!(arrives(&browser, cx, SHARED));
    assert_eq!(rows_built() - before, 2, "two of the twelve rows show it");
    assert!(drawn(&browser, cx, "favicon-chip").is_some());

    let before = rows_built();
    assert!(arrives(&browser, cx, "https://icons.test/nobody.png"));
    assert_eq!(rows_built(), before, "no row shows this one");
}

#[gpui::test]
fn an_icon_that_arrives_while_its_rows_are_away_is_there_when_they_return(cx: &mut TestAppContext) {
    let browser = dark_sidebar_waiting_for_icons(cx);
    let home = browser.profile();
    browser.create_profile(cx, "Work", None);
    let work = browser
        .state()
        .profile_order
        .iter()
        .find(|profile| **profile != home)
        .cloned()
        .expect("the work profile");
    browser.switch_profile(cx, &work);
    browser.settle_rows(cx);
    arrives(&browser, cx, SHARED);
    assert!(drawn(&browser, cx, "favicon-chip").is_none());
    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    assert!(drawn(&browser, cx, "favicon-chip").is_some());
}

#[gpui::test]
fn an_icon_shown_outside_the_cached_rows_asks_for_the_whole_window(cx: &mut TestAppContext) {
    let browser = dark_sidebar_waiting_for_icons(cx);
    browser.set_tab_layout(cx, TabLayout::Top);
    browser.redraw(cx);
    assert!(!arrives(&browser, cx, SHARED));
}

#[gpui::test]
fn an_arriving_icon_reaches_the_rows_of_every_window(cx: &mut TestAppContext) {
    let browser = dark_sidebar_waiting_for_icons(cx);
    let second: WindowId = browser
        .host
        .open_window(WindowKind::Main, Some("https://second.test/"))
        .expect("a second window");
    let store = browser.host.store();
    let shown_there = store
        .dispatch(Action::NewTab {
            window: second.clone(),
            tab: ardia_state::NewTab {
                url: Some("https://also.test/".to_owned()),
                background: true,
                ..ardia_state::NewTab::default()
            },
        })
        .ok()
        .and_then(|outcome| outcome.tab)
        .expect("a tab");
    browser.update_page(
        cx,
        &shown_there,
        PageUpdate {
            favicon: Some(Some(SHARED.to_owned())),
            ..PageUpdate::default()
        },
    );
    let host: std::sync::Arc<dyn UiHost> = browser.host.clone();
    let target = OpenWindowTarget {
        window_id: second,
        ..OpenWindowTarget::default()
    };
    cx.update(|cx| open_browser_window(host, target, cx))
        .expect("the second window opens");
    cx.run_until_parked();
    browser.settle_rows(cx);
    arrives(&browser, cx, SHARED);
    let before = rows_built();
    assert!(arrives(&browser, cx, SHARED));
    assert_eq!(rows_built() - before, 3, "two rows here and one there");
}
