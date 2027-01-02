use gpui::{Bounds, Modifiers, Pixels, Point, TestAppContext};
use state::{GroupId, TabId};

use super::support::{Browser, FRAME, InWindow, SteppedClock, leak};
use crate::sidebar::motion_clock;

const LONG_TOP: &str = "Research reading list for the quarterly planning review";
const LONG_NESTED: &str = "Nested notes from every design critique this month";

fn group(browser: &Browser, cx: &mut TestAppContext, tabs: &[&TabId], name: &str) -> GroupId {
    browser.group_tabs(cx, tabs.iter().map(|t| (*t).clone()).collect(), name, false);
    browser.redraw(cx);
    browser.settle_rows(cx);
    browser
        .state()
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the group")
}

fn painted_labels(browser: &Browser, cx: &mut TestAppContext) -> Vec<Bounds<Pixels>> {
    let _ = crate::primitives::fade_label::take_painted_labels();
    cx.in_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx);
    });
    crate::primitives::fade_label::take_painted_labels()
        .into_iter()
        .map(|(bounds, _)| bounds)
        .collect()
}

fn lead(browser: &Browser, cx: &mut TestAppContext, group: &GroupId) -> Bounds<Pixels> {
    browser.drawn(cx, leak(format!("group-lead:{group}")))
}

fn title(browser: &Browser, cx: &mut TestAppContext, group: &GroupId) -> Bounds<Pixels> {
    let lead = lead(browser, cx, group);
    let row = lead.center().y;
    painted_labels(browser, cx)
        .into_iter()
        .filter(|label| label.top() <= row && label.bottom() >= row)
        .filter(|label| label.left() >= lead.right())
        .max_by(|x, y| f32::from(x.right()).total_cmp(&f32::from(y.right())))
        .expect("the group paints its title beside its folder")
}

fn point_at(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
    for _ in 0..20 {
        motion_clock::advance(FRAME);
        browser.redraw(cx);
    }
}

#[gpui::test]
fn a_group_header_gives_its_title_the_row_until_the_pointer_arrives(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.test/");
    let b = browser.new_tab(cx, "https://b.test/");
    let c = browser.new_tab(cx, "https://c.test/");
    browser.settle_rows(cx);
    let top = group(&browser, cx, &[&a, &b, &c], LONG_TOP);
    let nested = group(&browser, cx, &[&b, &c], LONG_NESTED);
    assert_eq!(
        browser.state().groups[&nested].parent_id.as_ref(),
        Some(&top),
        "the second group nests in the first"
    );
    for (name, id) in [("top-level", &top), ("nested", &nested)] {
        let chevron = leak(format!("group-chevron:{id}"));
        let away = browser.drawn(cx, "new-tab-row").center();
        point_at(&browser, cx, away);
        assert_eq!(browser.bounds(cx, chevron), None, "{name} at rest");
        assert_eq!(browser.bounds(cx, "group-close"), None, "{name} at rest");
        let resting = title(&browser, cx, id);

        point_at(&browser, cx, resting.center());
        let folder = lead(&browser, cx, id);
        let turned = browser.drawn(cx, chevron);
        let off = turned.center() - folder.center();
        assert!(
            f32::from(off.x).abs() <= 0.5 && f32::from(off.y).abs() <= 0.5,
            "the {name} chevron sits where the folder was: {off:?}"
        );
        let close = browser.drawn(cx, "group-close");
        let hovered = title(&browser, cx, id);
        let gap = f32::from(close.left() - hovered.right());
        assert!(
            gap + 0.01 >= theme::tokens::space::XS,
            "the {name} title ends {gap:.1} pt before its close button"
        );
        assert!(
            resting.right() > close.left(),
            "the {name} title runs under the close button's place at rest"
        );
        assert_eq!(
            resting.left(),
            hovered.left(),
            "the {name} title holds still"
        );
    }
}
