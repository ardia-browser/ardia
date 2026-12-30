use std::time::Duration;

use gpui::accesskit::{Action as Press, NodeId, Role};
use gpui::{AppContext as _, Bounds, Pixels, TestAppContext};
use state::model::{EffectiveLayout, SidebarSide};

use super::support::{Browser, InWindow, MacGlass, SteppedClock};
use crate::msg::Msg;
use crate::sidebar::motion_clock;

type Patch = state::settings::SettingsPatch;

const FRAME: Duration = Duration::from_micros(8_333);
const SETTLE_FRAMES: usize = 48;

fn open(cx: &mut TestAppContext, bar: &str, side: SidebarSide) -> Browser {
    let browser = Browser::open(cx);
    browser.patch(
        cx,
        Patch::new().set("sidebarSide", side).set("addressBar", bar),
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
    browser
}

fn layout_of(browser: &Browser, cx: &mut TestAppContext) -> crate::window::layout::ChromeLayout {
    browser
        .view(cx, |view| view.chrome_layout())
        .expect("the window is laid out")
}

fn frame(browser: &Browser, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    motion_clock::advance(FRAME);
    browser.redraw(cx);
    browser.bounds(cx, "sidebar")
}

#[gpui::test]
fn the_docked_sidebar_holds_still_while_the_card_slides_over_it(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (bar, side) in [
        ("toolbar", SidebarSide::Left),
        ("toolbar", SidebarSide::Right),
        ("sidebar", SidebarSide::Left),
        ("sidebar", SidebarSide::Right),
    ] {
        let case = format!("{bar} {side:?}");
        let browser = open(cx, bar, side);
        let rest = browser.drawn(cx, "sidebar");
        let trailing = side == SidebarSide::Right;
        for collapsing in [true, false] {
            browser.toggle_sidebar(cx);
            let mut edges = Vec::new();
            for _ in 0..SETTLE_FRAMES {
                let sidebar = frame(&browser, cx);
                let layout = layout_of(&browser, cx);
                let Some(sidebar) = sidebar else {
                    assert!(layout.sidebar.is_none(), "{case}");
                    continue;
                };
                assert_eq!(sidebar, rest, "{case}: the sidebar moved under the card");
                let clip = layout.sidebar_clip.expect("a docked sidebar has a clip");
                let card = layout.card;
                if trailing {
                    assert!(clip.x >= card.right() - 0.5, "{case}: {clip:?} {card:?}");
                    edges.push(card.right());
                } else {
                    assert!(clip.right() <= card.x + 0.5, "{case}: {clip:?} {card:?}");
                    edges.push(card.x);
                }
            }
            let closing_left = collapsing != trailing;
            assert!(
                edges.windows(2).all(|pair| if closing_left {
                    pair[1] <= pair[0]
                } else {
                    pair[1] >= pair[0]
                }),
                "{case}: the card edge turned back mid-slide: {edges:?}"
            );
            let shown = browser.bounds(cx, "sidebar").is_some();
            assert_eq!(shown, !collapsing, "{case}");
            assert!(!browser.view(cx, |view| view.dock.running(motion_clock::now())));
        }
        browser.update(cx, |_, window, _| window.remove_window());
    }
}

#[gpui::test]
fn a_dock_toggled_back_mid_slide_turns_without_a_jump(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open(cx, "toolbar", SidebarSide::Left);
    let card_x = |cx: &mut TestAppContext| layout_of(&browser, cx).card.x;
    browser.toggle_sidebar(cx);
    let mut xs = vec![card_x(cx)];
    for _ in 0..7 {
        frame(&browser, cx);
        xs.push(card_x(cx));
    }
    browser.toggle_sidebar(cx);
    for _ in 0..SETTLE_FRAMES {
        frame(&browser, cx);
        xs.push(card_x(cx));
    }
    let steps: Vec<f32> = xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let largest = steps
        .iter()
        .fold(0.0_f32, |most, step| most.max(step.abs()));
    assert!(largest < 40.0, "the card jumped: {xs:?}");
    let turn = steps
        .windows(2)
        .position(|pair| pair[0] < 0.0 && pair[1] > 0.0)
        .expect("the card turned back");
    assert!(
        steps[turn].abs() < 25.0 && steps[turn + 1].abs() < 25.0,
        "the card stopped dead: {xs:?}"
    );
    assert_eq!(xs.last(), xs.first(), "{xs:?}");
    browser.update(cx, |_, window, _| window.remove_window());
}

fn peek_out(browser: &Browser, cx: &mut TestAppContext) {
    browser.toggle_sidebar(cx);
    browser.update(cx, |view, _, _| view.snap_dock(0.0));
    browser.redraw(cx);
    browser.update(cx, |view, window, cx| {
        view.handle(Msg::EdgeHover(true), window, cx);
        view.handle(Msg::EdgeHover(false), window, cx);
        view.handle(Msg::EdgeHover(true), window, cx);
        view.peek.snap(1.0);
    });
    browser.redraw(cx);
    browser.settle_rows(cx);
    assert!(
        browser.bounds(cx, "peek-sidebar").is_some(),
        "the peek is out"
    );
}

#[gpui::test]
fn the_new_tab_search_glass_stays_behind_the_floating_sidebar(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let browser = open(cx, "sidebar", side);
        browser.visual(cx).composite_mac_glass(true);
        crate::look::note_liquid_glass_available(true);
        cx.simulate_window_resize(
            browser.handle.into(),
            gpui::size(gpui::px(900.), gpui::px(700.)),
        );
        browser.patch(
            cx,
            Patch::new()
                .set("interfaceStyle", "glass")
                .set("pageFrame", 12),
        );
        browser.keys(cx, "cmd-t");
        peek_out(&browser, cx);
        let sidebar = browser.drawn(cx, "peek-sidebar");
        let search = browser.drawn(cx, "command-panel");
        assert!(
            sidebar.intersects(&search),
            "{side:?} {sidebar:?} {search:?}"
        );
        cx.in_window(browser.handle.into(), |_, window, _| {
            let scale = window.scale_factor();
            let bounds = search.scale(scale);
            let scene = window.rendered_scene().flatten_groups();
            let plate = scene
                .liquid_glass_regions
                .iter()
                .find(|region| region.bounds.contains(&bounds.center()))
                .expect("the search box has native glass");
            let shown = plate.bounds.intersect(&plate.content_mask);
            assert!(!shown.is_empty());
            assert!(
                shown.intersect(&sidebar.scale(scale)).is_empty(),
                "{side:?} {shown:?} {sidebar:?}"
            );
        });
        browser.update(cx, |_, window, _| window.remove_window());
    }
}

#[gpui::test]
fn the_sidebar_blends_its_tint_without_exposing_page_content(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for bar in ["sidebar", "toolbar"] {
        let browser = open(cx, bar, SidebarSide::Left);
        browser.visual(cx).composite_mac_glass(true);
        crate::look::note_liquid_glass_available(true);
        browser.patch(cx, Patch::new().set("interfaceStyle", "glass"));
        peek_out(&browser, cx);
        let docked = browser.view(cx, |view| view.look().treatment.base_tint.a);
        let floating = crate::primitives::glass::GlassRole::Sidebar.opacity();
        browser.toggle_sidebar(cx);
        browser.redraw(cx);
        for _ in 0..18 {
            let _ = frame(&browser, cx);
            let progress = layout_of(&browser, cx).float_morph;
            let panel = browser.drawn(cx, "peek-sidebar");
            let clip = browser.drawn(cx, "docking-page-clip");
            assert!(
                (clip.left() - panel.right()).abs() <= gpui::px(1.),
                "{bar} {clip:?} {panel:?}"
            );
            cx.in_window(browser.handle.into(), |_, window, _| {
                let bounds = panel.scale(window.scale_factor());
                let scene = window.rendered_scene();
                let region = scene
                    .visual_effect_regions
                    .iter()
                    .find(|region| {
                        (region.bounds.size.width - bounds.size.width).0.abs() <= 1.
                            && (region.bounds.size.height - bounds.size.height).0.abs() <= 1.
                    })
                    .expect("floating sidebar material");
                assert!(
                    (region.alpha - progress).abs() < 0.001,
                    "{bar} at {progress}"
                );
                let tint = region.layers.as_ref().unwrap().tint.unwrap().a;
                let blended = docked + (tint - docked) * region.alpha;
                let expected = docked + (floating - docked) * progress;
                assert!(
                    (blended - expected).abs() < 0.001,
                    "{bar} {blended} at {progress}"
                );
            });
        }
    }
}

#[gpui::test]
fn the_native_page_stays_beside_the_peek_while_it_docks(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let browser = open(cx, "sidebar", side);
        browser.host.set_native_views(
            browser.active(),
            Some(engine::NativeViewHandle(
                0x4400_0200 as *mut std::ffi::c_void,
            )),
            None,
        );
        peek_out(&browser, cx);
        browser.toggle_sidebar(cx);
        browser.redraw(cx);
        let mut morphing = 0;
        for _ in 0..SETTLE_FRAMES {
            let _ = frame(&browser, cx);
            if layout_of(&browser, cx).float_morph <= 0.0 {
                continue;
            }
            morphing += 1;
            let panel = browser.drawn(cx, "peek-sidebar");
            let shown = browser.update(cx, |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                let page = scene.attached_native_views().next().expect("native page");
                page.bounds.intersect(&page.content_mask.bounds)
            });
            let panel = panel.scale(browser.update(cx, |_, window, _| window.scale_factor()));
            let overlap = shown.intersect(&panel);
            assert!(
                overlap.size.width.0 <= 1.0,
                "{side:?} the page shows under the docking sidebar: {shown:?} {panel:?}"
            );
        }
        assert!(
            morphing > 0,
            "{side:?} the peek never morphed into the dock"
        );
        browser.update(cx, |_, window, _| window.remove_window());
    }
}

#[gpui::test]
fn the_address_glass_keeps_its_identity_through_docking(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open(cx, "sidebar", SidebarSide::Left);
    browser.visual(cx).composite_mac_glass(true);
    crate::look::note_liquid_glass_available(true);
    browser.patch(cx, Patch::new().set("interfaceStyle", "glass"));
    browser.redraw(cx);
    let field_glass = |cx: &mut TestAppContext| {
        let field = browser.drawn(cx, "side-address");
        cx.in_window(browser.handle.into(), |_, window, _| {
            let bounds = field.scale(window.scale_factor());
            let mut regions = window
                .rendered_scene()
                .liquid_glass_regions
                .iter()
                .filter(|r| r.bounds.contains(&bounds.center()));
            let id = regions.next().expect("address glass").id;
            assert!(
                regions.next().is_none(),
                "stacked glass in the address field"
            );
            id
        })
    };
    let original = field_glass(cx);
    peek_out(&browser, cx);
    assert_eq!(field_glass(cx), original);
    browser.toggle_sidebar(cx);
    for _ in 0..SETTLE_FRAMES {
        let _ = frame(&browser, cx);
        assert_eq!(field_glass(cx), original);
    }
}

#[gpui::test]
fn a_peeking_sidebar_docks_by_morphing_in_place(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (bar, side) in [
        ("toolbar", SidebarSide::Left),
        ("sidebar", SidebarSide::Left),
        ("toolbar", SidebarSide::Right),
    ] {
        let case = format!("{bar} {side:?}");
        let browser = open(cx, bar, side);
        peek_out(&browser, cx);
        let peeking = layout_of(&browser, cx);
        let floating = peeking.peek.expect("the peek is laid out");
        let inset = peeking.frame.inset;
        browser.toggle_sidebar(cx);
        browser.redraw(cx);
        let first = layout_of(&browser, cx);
        assert_eq!(
            first.peek,
            Some(floating),
            "{case}: the peek jumped on the toggle"
        );
        assert!(first.sidebar.is_none(), "{case}");
        assert!((first.card.x - peeking.card.x).abs() < 0.01, "{case}");
        let mut morphs = vec![first.float_morph];
        let mut rects = vec![floating];
        let mut docked_at = None;
        for index in 0..SETTLE_FRAMES {
            let _ = frame(&browser, cx);
            let layout = layout_of(&browser, cx);
            match (layout.peek, layout.sidebar) {
                (Some(rect), None) => {
                    assert!(browser.bounds(cx, "peek-sidebar").is_some(), "{case}");
                    assert!(layout.float_morph > 0.0, "{case}");
                    assert_eq!(rect.w, floating.w, "{case}: the peek changed width");
                    rects.push(rect);
                    morphs.push(layout.float_morph);
                }
                (None, Some(docked)) => {
                    docked_at.get_or_insert((index, docked));
                }
                other => panic!("{case}: {other:?}"),
            }
        }
        assert!(
            morphs.windows(2).all(|pair| pair[1] <= pair[0]),
            "{case}: {morphs:?}"
        );
        assert!(rects.len() > 10, "{case}: the morph snapped: {rects:?}");
        let ys: Vec<f32> = rects.iter().map(|rect| rect.y).collect();
        assert!(
            ys.windows(2).all(|pair| pair[1] <= pair[0]),
            "{case}: {ys:?}"
        );
        let last = *rects.last().expect("frames");
        let (_, docked) = docked_at.expect("the sidebar docked");
        assert!(
            (last.x - docked.x).abs() < 0.5,
            "{case}: {last:?} {docked:?}"
        );
        assert!(
            last.y.abs() < 0.5 && (last.h - docked.h).abs() < 1.0,
            "{case}"
        );
        assert!(first.card.x <= inset + 0.01 || side == SidebarSide::Right);
        let settled = layout_of(&browser, cx);
        assert_eq!(settled.float_morph, 0.0);
        assert!(
            settled.peek.is_none() && settled.sidebar.is_some(),
            "{case}"
        );
        browser.update(cx, |_, window, _| window.remove_window());
    }
}

#[gpui::test]
fn a_dock_from_a_peek_toggled_back_floats_away_without_a_jump(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open(cx, "toolbar", SidebarSide::Left);
    peek_out(&browser, cx);
    browser.toggle_sidebar(cx);
    let mut rects = Vec::new();
    let mut cards = Vec::new();
    for _ in 0..7 {
        frame(&browser, cx);
        let layout = layout_of(&browser, cx);
        rects.push(layout.peek.expect("still morphing"));
        cards.push(layout.card.x);
    }
    browser.toggle_sidebar(cx);
    assert!(!browser.state().sidebar_shown(browser.window.as_str()));
    let mut gone = false;
    for _ in 0..SETTLE_FRAMES {
        frame(&browser, cx);
        let layout = layout_of(&browser, cx);
        assert!(
            layout.sidebar.is_none(),
            "the dock reappeared behind the card"
        );
        cards.push(layout.card.x);
        match layout.peek {
            Some(rect) if !gone => rects.push(rect),
            Some(rect) => panic!("the floating sidebar came back: {rect:?}"),
            None => gone = true,
        }
    }
    assert!(gone, "the floating sidebar never left");
    let xs: Vec<f32> = rects.iter().map(|rect| rect.x).collect();
    let steps: Vec<f32> = xs
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .collect();
    assert!(
        steps.iter().all(|step| *step < 60.0),
        "the sidebar jumped: {xs:?}"
    );
    let card_steps: Vec<f32> = cards
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .collect();
    assert!(
        card_steps.iter().all(|step| *step < 40.0),
        "the card jumped: {cards:?}"
    );
    let settled = layout_of(&browser, cx);
    assert_eq!(settled.card.x, settled.frame.inset);
    assert_eq!(settled.float_morph, 0.0);
    browser.update(cx, |_, window, _| window.remove_window());
}

#[gpui::test]
fn reduced_motion_docks_a_peek_at_once(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open(cx, "toolbar", SidebarSide::Left);
    cx.update(|cx| cx.set_reduce_motion(true));
    peek_out(&browser, cx);
    browser.toggle_sidebar(cx);
    browser.redraw(cx);
    let layout = layout_of(&browser, cx);
    assert!(layout.sidebar.is_some() && layout.peek.is_none());
    assert_eq!(layout.sidebar_clip, layout.sidebar);
    assert_eq!(layout.layout, EffectiveLayout::Sidebar);
    browser.update(cx, |_, window, _| window.remove_window());
}

fn fill(browser: &Browser) {
    use crate::UiHost as _;
    for i in 1..200 {
        browser
            .host
            .store()
            .dispatch(state::Action::NewTab {
                window: browser.window.clone(),
                tab: state::NewTab {
                    url: Some(format!("https://dock-{i}.test/")),
                    background: true,
                    ..Default::default()
                },
            })
            .unwrap();
    }
}

#[gpui::test]
fn dock_interior_frames_reuse_the_stationary_pane(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (side, assisted) in [
        (SidebarSide::Left, false),
        (SidebarSide::Right, false),
        (SidebarSide::Left, true),
        (SidebarSide::Right, true),
    ] {
        let browser = open(cx, "toolbar", side);
        fill(&browser);
        if assisted {
            browser.update(cx, |_, window, _| window.activate_a11y_for_tests());
        }
        cx.run_until_parked();
        browser.redraw(cx);
        browser.settle_rows(cx);
        let counts = |cx: &mut TestAppContext| {
            browser.update(cx, |view, _, cx| view.pane_render_counts(cx)[0])
        };
        for collapsing in [true, false] {
            browser.toggle_sidebar(cx);
            let mut widths = Vec::new();
            let mut draws = Vec::new();
            for _ in 0..10 {
                motion_clock::advance(FRAME);
                super::support::advance_frames(&browser, cx, 1);
                widths.push(layout_of(&browser, cx).sidebar_clip.unwrap().w);
                draws.push(counts(cx));
            }
            assert!(
                widths.windows(2).all(|pair| if collapsing {
                    pair[0] > pair[1]
                } else {
                    pair[0] < pair[1]
                }),
                "{widths:?}"
            );
            assert_eq!(draws[3], draws[9], "{draws:?}");
            motion_clock::advance(Duration::from_secs(1));
            super::support::advance_frames(&browser, cx, 1);
            assert_eq!(layout_of(&browser, cx).sidebar.is_some(), !collapsing);
        }
        browser.update(cx, |_, window, _| window.remove_window());
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum During {
    Nothing,
    NobodyListens,
    FocusMoves,
    TitleChanges,
    TabCloses,
    TabIsPressed,
    AssistanceStarts,
}

type Ids = std::collections::HashMap<NodeId, usize>;

struct Told {
    lines: Vec<String>,
    tabs: Vec<(NodeId, String)>,
    focused: NodeId,
}

fn told(browser: &Browser, cx: &mut TestAppContext, ids: &mut Ids) -> Told {
    let tree = browser.update(cx, |_, window, _| {
        assert!(window.is_a11y_active(), "a frame without a tree");
        window.a11y_tree_for_tests().unwrap()
    });
    let node = |wanted: NodeId| {
        let found = tree.nodes.iter().find(|(id, _)| *id == wanted);
        &found.expect("every child is in the tree").1
    };
    let (mut lines, mut tabs) = (Vec::new(), Vec::new());
    let mut open = vec![(tree.tree.as_ref().unwrap().root, 0)];
    while let Some((id, depth)) = open.pop() {
        let mut shown = node(id).clone();
        open.extend(shown.children().iter().rev().map(|id| (*id, depth + 1)));
        shown.clear_children();
        let next = ids.len();
        let seen = ids.entry(id).or_insert(next);
        let focus = if tree.focus == id { "focused " } else { "" };
        lines.push(format!("{depth} id {seen} {focus}{shown:?}"));
        if shown.role() == Role::Tab {
            tabs.push((id, shown.label().unwrap_or_default().to_owned()));
        }
    }
    for line in lines.iter_mut().filter(|line| line.contains("node: #")) {
        for (id, seen) in ids.iter() {
            *line = line.replace(&format!("{id:?}"), &format!("id {seen}"));
        }
    }
    Told {
        lines,
        tabs,
        focused: tree.focus,
    }
}

fn picture(browser: &Browser, cx: &mut TestAppContext) -> Vec<String> {
    let quads = browser.update(cx, |_, window, _| window.painted_quads());
    let shown = quads.iter().map(|quad| {
        let bounds = quad.bounds.intersect(&quad.content_mask.bounds);
        (bounds, format!("{bounds:?} {:?}", quad.background))
    });
    shown
        .filter(|(bounds, _)| !bounds.is_empty())
        .map(|(_, line)| line)
        .collect()
}

fn keeps_its_ids(known: &mut std::collections::HashMap<String, NodeId>, told: &Told) {
    for (id, name) in &told.tabs {
        let name = name.trim_end_matches(" renamed").to_owned();
        let before = *known.entry(name.clone()).or_insert(*id);
        assert_eq!(before, *id, "{name} got another id");
    }
}

fn act_on(browser: &Browser, cx: &mut TestAppContext, node: NodeId, action: Press) {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.perform_a11y_action_for_tests(node, action, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn tab_named(browser: &Browser, name: &str) -> state::TabId {
    let state = browser.state();
    let found = state.tabs.values().find(|tab| tab.url.contains(name));
    found.expect("the tab the row names").id.clone()
}

fn ready(cx: &mut TestAppContext, bar: &str, side: SidebarSide, listens: bool) -> Browser {
    let browser = open(cx, bar, side);
    fill(&browser);
    if listens {
        browser.update(cx, |_, window, _| window.activate_a11y_for_tests());
    }
    cx.run_until_parked();
    browser.redraw(cx);
    browser.settle_rows(cx);
    browser
}

fn slide(browser: &Browser, cx: &mut TestAppContext, frames: usize) {
    for _ in 0..frames {
        motion_clock::advance(FRAME);
        super::support::advance_frames(browser, cx, 1);
    }
}

fn land(browser: &Browser, cx: &mut TestAppContext) {
    motion_clock::advance(Duration::from_secs(1));
    super::support::advance_frames(browser, cx, 1);
    browser.redraw(cx);
    browser.settle_rows(cx);
}

fn close(browser: &Browser, cx: &mut TestAppContext) {
    browser.update(cx, |_, window, _| window.remove_window());
    cx.run_until_parked();
}

fn dock_and_undock(
    cx: &mut TestAppContext,
    bar: &str,
    side: SidebarSide,
    during: During,
    fresh: bool,
) -> Vec<Vec<String>> {
    const FRAMES: usize = 16;
    const AT: usize = 10;
    let mut listens = !matches!(during, During::AssistanceStarts | During::NobodyListens);
    let browser = ready(cx, bar, side, listens);
    let case = format!("{bar} {side:?} {during:?}");
    let mut frames = Vec::new();
    let mut ids = Ids::new();
    let mut known = std::collections::HashMap::new();
    let renders =
        |cx: &mut TestAppContext| browser.update(cx, |view, _, cx| view.pane_render_counts(cx)[0]);
    if listens {
        keeps_its_ids(&mut known, &told(&browser, cx, &mut ids));
    }
    for docking in [false, true] {
        browser.toggle_sidebar(cx);
        for at in 0..FRAMES {
            if at == AT && during == During::AssistanceStarts && !listens {
                browser.update(cx, |_, window, _| window.activate_a11y_for_tests());
                listens = true;
            } else if at == AT && listens {
                let now = told(&browser, cx, &mut ids);
                let (node, name) = now.tabs[4 + usize::from(docking)].clone();
                let tab = tab_named(&browser, &name);
                match during {
                    During::FocusMoves => {
                        browser.keys(cx, "cmd-l");
                        browser.redraw(cx);
                        let then = told(&browser, cx, &mut ids).focused;
                        assert!(docking || then != now.focused, "{case}: the focus stays");
                    }
                    During::TabIsPressed => {
                        act_on(&browser, cx, node, Press::Click);
                        let reached = browser.active() == tab;
                        assert!(reached || !docking, "{case}: {name} was pressed");
                        frames.push(vec![format!("{name} opened: {reached}")]);
                    }
                    During::TabCloses => browser.close_tabs(cx, vec![tab]),
                    During::TitleChanges => browser.act(
                        cx,
                        state::Action::RenameTab {
                            tab,
                            title: Some(format!("{name} renamed")),
                        },
                    ),
                    _ => {}
                }
            }
            let before = renders(cx);
            slide(&browser, cx, 1);
            if fresh {
                browser.redraw(cx);
            } else if (3..AT).contains(&at) || at > AT + 2 {
                assert!(
                    renders(cx) == before
                        || matches!(
                            during,
                            During::TabCloses | During::FocusMoves | During::TabIsPressed
                        ),
                    "{case}, frame {at}: the sidebar was rendered again"
                );
            }
            let mut lines = picture(&browser, cx);
            if listens {
                let told = told(&browser, cx, &mut ids);
                keeps_its_ids(&mut known, &told);
                lines.extend(told.lines);
            }
            frames.push(lines);
        }
        assert!(layout_of(&browser, cx).sidebar_clip.is_some());
        land(&browser, cx);
        if listens {
            keeps_its_ids(&mut known, &told(&browser, cx, &mut ids));
        }
    }
    assert!(!listens || known.len() > 8, "the rows are in the tree");
    close(&browser, cx);
    frames
}

#[gpui::test]
fn every_dock_frame_tells_what_a_fresh_draw_tells(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (bar, side, during) in [
        ("toolbar", SidebarSide::Left, During::Nothing),
        ("toolbar", SidebarSide::Left, During::NobodyListens),
        ("toolbar", SidebarSide::Right, During::NobodyListens),
        ("toolbar", SidebarSide::Left, During::FocusMoves),
        ("toolbar", SidebarSide::Left, During::TitleChanges),
        ("toolbar", SidebarSide::Right, During::TitleChanges),
        ("toolbar", SidebarSide::Left, During::TabCloses),
        ("toolbar", SidebarSide::Left, During::TabIsPressed),
        ("toolbar", SidebarSide::Right, During::TabIsPressed),
        ("toolbar", SidebarSide::Left, During::AssistanceStarts),
        ("sidebar", SidebarSide::Left, During::Nothing),
        ("sidebar", SidebarSide::Left, During::NobodyListens),
        ("sidebar", SidebarSide::Right, During::TitleChanges),
    ] {
        let reused = dock_and_undock(cx, bar, side, during, false);
        let fresh = dock_and_undock(cx, bar, side, during, true);
        assert_eq!(reused.len(), fresh.len());
        for (at, (reused, fresh)) in reused.iter().zip(&fresh).enumerate() {
            let case = format!("{bar} {side:?} {during:?}, frame {at}");
            for (reused, fresh) in reused.iter().zip(fresh) {
                assert_eq!(reused, fresh, "{case}");
            }
            assert_eq!(reused.len(), fresh.len(), "{case}");
        }
    }
}

#[gpui::test]
fn a_press_read_before_a_dock_starts_or_ends_reaches_its_tab(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let browser = ready(cx, "toolbar", side, true);
        let mut ids = Ids::new();
        let mut read =
            |cx: &mut TestAppContext, row: usize| told(&browser, cx, &mut ids).tabs[row].clone();

        let (node, name) = read(cx, 4);
        browser.toggle_sidebar(cx);
        slide(&browser, cx, 2);
        act_on(&browser, cx, node, Press::Click);
        assert_eq!(browser.active(), tab_named(&browser, &name), "undocking");

        slide(&browser, cx, 12);
        let (node, _) = read(cx, 6);
        let active = browser.active();
        land(&browser, cx);
        act_on(&browser, cx, node, Press::Click);
        assert_eq!(browser.active(), active, "a press on a hidden sidebar");

        browser.toggle_sidebar(cx);
        slide(&browser, cx, 4);
        let (node, name) = read(cx, 7);
        land(&browser, cx);
        act_on(&browser, cx, node, Press::Click);
        assert_eq!(browser.active(), tab_named(&browser, &name), "docked");
        close(&browser, cx);
    }
}

#[gpui::test]
fn a_reversed_dock_and_a_docking_peek_keep_every_id(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (bar, side) in [
        ("toolbar", SidebarSide::Left),
        ("toolbar", SidebarSide::Right),
        ("sidebar", SidebarSide::Left),
    ] {
        let browser = ready(cx, bar, side, true);
        let mut ids = Ids::new();
        let mut known = std::collections::HashMap::new();
        let mut keep = |cx: &mut TestAppContext| {
            let told = told(&browser, cx, &mut ids);
            keeps_its_ids(&mut known, &told);
            assert!(told.tabs.len() > 8, "{bar} {side:?}: the rows are told");
        };
        keep(cx);
        for _ in 0..4 {
            browser.toggle_sidebar(cx);
            for _ in 0..5 {
                slide(&browser, cx, 1);
                keep(cx);
            }
        }
        land(&browser, cx);
        keep(cx);

        peek_out(&browser, cx);
        keep(cx);
        browser.toggle_sidebar(cx);
        for _ in 0..16 {
            slide(&browser, cx, 1);
            keep(cx);
        }
        land(&browser, cx);
        keep(cx);
        close(&browser, cx);
    }
}
