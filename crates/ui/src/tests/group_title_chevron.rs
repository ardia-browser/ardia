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

#[gpui::test]
fn group_and_new_tab_corners_follow_the_tab_corner_setting(cx: &mut TestAppContext) {
    use theme::layout::sidebar::GROUP_INSET;
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.test/");
    let b = browser.new_tab(cx, "https://b.test/");
    browser.settle_rows(cx);
    let id = group(&browser, cx, &[&a, &b], LONG_TOP);
    let drawn = if cfg!(target_vendor = "apple") {
        gpui::BorderStyle::Continuous
    } else {
        gpui::BorderStyle::Solid
    };
    for corner in [4.0_f32, 14.0] {
        browser.patch(
            cx,
            state::settings::SettingsPatch::new().set("tabCornerRadius", corner as i64),
        );
        browser.settle_rows(cx);
        let header = lead(&browser, cx, &id).center();
        point_at(&browser, cx, header);
        let new_tab = browser.drawn(cx, "new-tab-row");
        let (quads, scale) = browser.update(cx, |_, window, _| {
            (window.painted_quads(), window.scale_factor())
        });
        let reach = |radius: f32, room: f32| {
            (radius * gpui::BorderStyle::CONTINUOUS_EXTENT).min(room) * scale
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        let plus = quads
            .iter()
            .find(|quad| {
                near(quad.bounds.origin.y.0, f32::from(new_tab.top()) * scale)
                    && near(
                        quad.bounds.size.height.0,
                        f32::from(new_tab.size.height) * scale,
                    )
                    && near(
                        quad.bounds.size.width.0,
                        f32::from(new_tab.size.width) * scale,
                    )
                    && quad.corner_radii.top_left.0 > 0.0
            })
            .expect("New Tab paints a rounded fill");
        let height = f32::from(new_tab.size.height);
        let (style, radius) = if crate::sidebar::group_corners::continuous_fits(corner, height) {
            (drawn, reach(corner, height / 2.0))
        } else {
            (gpui::BorderStyle::Solid, corner * scale)
        };
        assert_eq!(plus.border_style, style, "New Tab at {corner}");
        assert!(
            near(plus.corner_radii.top_left.0, radius),
            "New Tab at {corner}: {:?}",
            plus.corner_radii
        );
        let around = f32::from(header.y) * scale;
        let frame = quads
            .iter()
            .find(|quad| {
                let (top, height) = (quad.bounds.origin.y.0, quad.bounds.size.height.0);
                top <= around
                    && top + height >= around
                    && height > 2.0 * f32::from(new_tab.size.height) * scale
                    && near(
                        quad.bounds.size.width.0,
                        f32::from(new_tab.size.width) * scale,
                    )
                    && quad.border_widths.top.0 > 0.0
            })
            .expect("the hovered group paints its box");
        assert_eq!(frame.border_style, drawn, "the group at {corner}");
        assert!(
            near(
                frame.corner_radii.top_left.0,
                reach(corner + GROUP_INSET, f32::MAX)
            ),
            "the group at {corner}: {:?}",
            frame.corner_radii
        );
    }
}
