use std::time::Duration;

use gpui::{Modifiers, TestAppContext, point, px};
use state::Action;
use state::platform::Platform;

use super::support::{Browser, SteppedClock, split_enter};
pub(crate) use super::usage_sharing::Sharing;
use crate::sidebar::motion_clock;

pub(crate) fn sharing_on(tag: &str) -> Sharing {
    Sharing::start(tag, "11111111-2222-4333-8444-55555555555a")
}

pub(crate) fn taken(sharing: &Sharing) -> impl Fn(&str) -> u64 {
    sharing.take_counts()
}

fn use_address_bar(browser: &Browser, cx: &mut TestAppContext, place: &str) {
    browser.patch(
        cx,
        state::settings::SettingsPatch::new().set("addressBar", place),
    );
    browser.redraw(cx);
}

fn swipe(browser: &Browser, cx: &mut TestAppContext, selector: &'static str, dx: f32) {
    let at = browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"))
        .center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    for (phase, step) in [
        (gpui::TouchPhase::Started, dx / 2.0),
        (gpui::TouchPhase::Moved, dx / 2.0),
        (gpui::TouchPhase::Moved, dx / 2.0),
    ] {
        visual.simulate_event(gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(point(px(step), px(0.0))),
            touch_phase: phase,
            ..gpui::ScrollEvent::default()
        });
    }
    visual.run_until_parked();
}

fn ordered(browser: &Browser) -> Vec<state::TabId> {
    crate::sidebar::model::sections(&browser.state(), browser.window.as_str()).ordered_tabs()
}

#[gpui::test]
fn tab_swipes_count_by_surface_and_a_swipe_past_the_last_tab_counts_an_end(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("tab-swipes");
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://a.test/");
    let order = ordered(&browser);
    assert_eq!(order.len(), 2);
    browser.activate_tab(cx, &order[1]);
    use_address_bar(&browser, cx, "toolbar");
    let _ = taken(&sharing);
    swipe(&browser, cx, "toolbar", 40.0);
    assert_eq!(browser.active(), order[0], "the swipe steps back a tab");
    swipe(&browser, cx, "toolbar", 40.0);
    assert_eq!(browser.active(), order[0]);
    let field = taken(&sharing);
    assert_eq!(field("tab_swipes"), 1);
    assert_eq!(field("tab_swipe_ends"), 1);
    assert_eq!(field("tab_swipes_in_sidebar_field"), 0);

    use_address_bar(&browser, cx, "sidebar");
    let _ = taken(&sharing);
    swipe(&browser, cx, "side-address", -40.0);
    assert_eq!(browser.active(), order[1], "the field swipe steps forward");
    let field = taken(&sharing);
    assert_eq!(field("tab_swipes_in_sidebar_field"), 1);
    assert_eq!(field("tab_swipes"), 0);
    assert_eq!(field("tab_swipe_ends"), 0);
}

fn open_pane(browser: &Browser, cx: &mut TestAppContext, url: &str) {
    browser.update(cx, |view, window, cx| {
        view.handle(
            crate::msg::Msg::Store(Action::OpenSplitPane {
                window: view.window_id.clone(),
                side: state::splits::SplitSide::Right,
                url: Some(url.into()),
            }),
            window,
            cx,
        )
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_bar_split_into_a_full_split_opens_a_background_tab_and_counts_it(cx: &mut TestAppContext) {
    let sharing = sharing_on("bar-split-full");
    let browser = Browser::open(cx);
    let first = browser.active();
    open_pane(&browser, cx, "https://b.test/");
    open_pane(&browser, cx, "https://c.test/");
    let panes = browser
        .state()
        .split_of(first.as_str())
        .map(|s| s.pane_count())
        .expect("a split");
    assert_eq!(panes, state::splits::MAX_SPLIT_PANES);
    let before = browser.tab_count();
    let active = browser.active();
    let _ = taken(&sharing);
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "split-full.test");
    browser.keys(cx, split_enter(Platform::current()));
    let state = browser.state();
    assert_eq!(browser.tab_count(), before + 1, "the page opens as a tab");
    assert_eq!(browser.active(), active, "behind the split");
    assert!(
        state
            .view_tabs(browser.window.as_str(), None)
            .iter()
            .any(|t| t.url.contains("split-full.test"))
    );
    assert_eq!(
        state.split_of(first.as_str()).map(|s| s.pane_count()),
        Some(state::splits::MAX_SPLIT_PANES)
    );
    let field = taken(&sharing);
    assert_eq!(field("bar_split_full_tabs"), 1);
    assert_eq!(field("bar_split_opens"), 0);
}

#[gpui::test]
fn a_bar_split_with_room_counts_an_open_and_no_full_tab(cx: &mut TestAppContext) {
    let sharing = sharing_on("bar-split-open");
    let browser = Browser::open(cx);
    let first = browser.active();
    let _ = taken(&sharing);
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "split-room.test");
    browser.keys(cx, split_enter(Platform::current()));
    assert!(browser.state().split_of(first.as_str()).is_some());
    let field = taken(&sharing);
    assert_eq!(field("bar_split_opens"), 1);
    assert_eq!(field("bar_split_full_tabs"), 0);
}

#[gpui::test]
fn a_lasting_load_counts_one_loading_field_show(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let sharing = sharing_on("loading-field");
    let browser = Browser::open(cx);
    use_address_bar(&browser, cx, "sidebar");
    let tab = browser.new_tab(cx, "https://slow.test/");
    browser.redraw(cx);
    let _ = taken(&sharing);
    browser.update_page(
        cx,
        &tab,
        state::actions::PageUpdate {
            loading: Some(true),
            progress: Some(0.4),
            ..Default::default()
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "sidebar-field-load").is_some());
    motion_clock::advance(crate::content::load_fill::LASTING_AFTER + Duration::from_millis(20));
    browser.redraw(cx);
    browser.redraw(cx);
    assert!(
        taken(&sharing)("loading_field_shows") >= 1,
        "the lasting load shows the field fill"
    );
    motion_clock::advance(Duration::from_millis(40));
    browser.redraw(cx);
    assert_eq!(taken(&sharing)("loading_field_shows"), 0, "once per load");
    browser.act(
        cx,
        Action::UpdatePage {
            tab,
            update: state::actions::PageUpdate {
                loading: Some(false),
                progress: Some(1.0),
                ..Default::default()
            },
        },
    );
    browser.redraw(cx);
    assert_eq!(taken(&sharing)("loading_field_shows"), 0);
}

#[gpui::test]
fn a_lasting_load_glows_over_the_page_when_minimalism_hides_the_sidebar_field(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    use_address_bar(&browser, cx, "sidebar");
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: state::settings::SettingsPatch::new().set("minimalismMode", true),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    let tab = browser.new_tab(cx, "https://slow-minimal.test/");
    browser.redraw(cx);
    let _clock = SteppedClock::start();
    browser.act(
        cx,
        Action::UpdatePage {
            tab,
            update: state::actions::PageUpdate {
                loading: Some(true),
                progress: Some(0.4),
                ..Default::default()
            },
        },
    );
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "sidebar-field-load").is_none(),
        "minimalism drops the sidebar field"
    );
    motion_clock::advance(crate::content::load_fill::LASTING_AFTER + Duration::from_millis(20));
    browser.redraw(cx);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "loading-glow").is_some(),
        "the page glow carries the load when no field can"
    );
}
