use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use accesskit::{Action, NodeId, Role};

use super::a11y::{a11y_difference, a11y_snapshot};
use crate::{
    AnyView, App, Bounds, Context, Entity, EntityId, FocusHandle, IntoElement, Render,
    StyleRefinement, TestAppContext, Window, WindowHandle, div, point, prelude::*, px, size,
};

const ROWS: usize = 4;
const WIDTHS: [f32; 5] = [200., 120., 37.5, 0., 160.];

struct Pane {
    rows: Vec<usize>,
    says: usize,
    focus: Vec<FocusHandle>,
    renders: Rc<Cell<usize>>,
    pressed: Rc<RefCell<Vec<(usize, usize)>>>,
    state: Rc<RefCell<Vec<EntityId>>>,
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = window.use_keyed_state("state", cx, |_, _| ());
        self.state.borrow_mut().push(state.entity_id());
        self.renders.set(self.renders.get() + 1);
        div().size_full().children(self.rows.iter().map(|&row| {
            let (pressed, says) = (self.pressed.clone(), self.says);
            div()
                .id(("row", row))
                .role(Role::Button)
                .aria_label(format!("row {row} says {says}"))
                .track_focus(&self.focus[row])
                .bg(crate::rgb(0x101010 * (row as u32 + 1) + says as u32 % 9))
                .on_a11y_action(Action::Increment, {
                    let pressed = pressed.clone();
                    move |_, _, _| pressed.borrow_mut().push((ROWS + row, says))
                })
                .on_click(move |_, _, _| pressed.borrow_mut().push((row, says)))
                .w(px(200.))
                .h(px(20.))
        }))
    }
}

struct Slide {
    width: usize,
    docked: bool,
    pane: Entity<Pane>,
}

impl Render for Slide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = point(px(10.), px(10.));
        let clip = Bounds::new(at, size(px(WIDTHS[self.width]), px(100.)));
        let pane = AnyView::from(self.pane.clone());
        let pane = if self.docked {
            pane.cached(StyleRefinement::default().size_full())
                .into_any_element()
        } else {
            pane.stationary_clip(clip, false)
        };
        div().size_full().child(
            div()
                .absolute()
                .left(at.x)
                .top(at.y)
                .w(px(200.))
                .h(px(100.))
                .child(pane),
        )
    }
}

#[derive(Clone)]
struct Scene {
    window: WindowHandle<Slide>,
    pane: Entity<Pane>,
    focus: Vec<FocusHandle>,
    renders: Rc<Cell<usize>>,
    pressed: Rc<RefCell<Vec<(usize, usize)>>>,
    state: Rc<RefCell<Vec<EntityId>>>,
    fresh: bool,
}

impl Scene {
    fn open(cx: &mut TestAppContext, fresh: bool) -> Self {
        let renders = Rc::new(Cell::new(0));
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let state = Rc::new(RefCell::new(Vec::new()));
        let focus: Vec<_> = cx.update(|cx| (0..ROWS).map(|_| cx.focus_handle()).collect());
        let pane = cx.new(|_| Pane {
            rows: (0..ROWS).collect(),
            says: 0,
            focus: focus.clone(),
            renders: renders.clone(),
            pressed: pressed.clone(),
            state: state.clone(),
        });
        let shown = pane.clone();
        let window = cx.add_window(|_, _| Slide {
            width: 0,
            docked: false,
            pane: shown,
        });
        Self {
            window,
            pane,
            focus,
            renders,
            pressed,
            state,
            fresh,
        }
    }

    fn with<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        cx.update_window(self.window.into(), |_, window, cx| f(window, cx))
            .unwrap()
    }

    fn draw(&self, cx: &mut TestAppContext) {
        let fresh = self.fresh;
        self.with(cx, |window, cx| {
            if fresh {
                window.refresh();
            }
            if window.invalidator.is_dirty() {
                window.draw(cx);
            }
        });
    }

    fn slide(&self, cx: &mut TestAppContext) {
        self.window
            .update(cx, |slide, _, cx| {
                slide.width = (slide.width + 1) % WIDTHS.len();
                cx.notify();
            })
            .unwrap();
        self.draw(cx);
    }

    fn change(&self, cx: &mut TestAppContext, change: impl FnOnce(&mut Pane)) {
        self.pane.update(cx, |pane, cx| {
            change(pane);
            cx.notify();
        });
        self.draw(cx);
    }

    fn listens(&self, cx: &mut TestAppContext) -> bool {
        self.with(cx, |window, _| window.is_a11y_active())
    }

    fn set_listens(&self, cx: &mut TestAppContext, listens: bool) {
        self.with(cx, |window, _| {
            crate::fast::a11y::set_active_flag(&window.a11y, listens)
        });
        self.slide(cx);
    }

    fn focus_next(&self, cx: &mut TestAppContext) {
        self.with(cx, |window, cx| {
            let at = self.focus.iter().position(|focus| focus.is_focused(window));
            window.focus(&self.focus[at.map_or(0, |at| (at + 1) % ROWS)], cx);
        });
        self.draw(cx);
    }

    fn dock(&self, cx: &mut TestAppContext) {
        self.window
            .update(cx, |slide, _, cx| {
                slide.docked = !slide.docked;
                cx.notify();
            })
            .unwrap();
        self.draw(cx);
    }

    fn ids(&self, cx: &mut TestAppContext) -> Vec<(NodeId, String)> {
        self.with(cx, |window, _| {
            let tree = window.a11y_tree_for_tests().expect("a tree");
            let labels = tree.nodes.iter().filter_map(|(id, node)| {
                let row = node.label()?.split(" says").next()?;
                Some((*id, row.to_owned()))
            });
            labels.collect()
        })
    }

    fn picture(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.with(cx, |window, _| {
            let quads = window.rendered_frame.scene.quads.iter();
            let visible = quads.filter(|quad| !quad.content_mask.bounds.is_empty());
            visible
                .map(|quad| {
                    let shown = quad.bounds.intersect(&quad.content_mask.bounds);
                    format!("{shown:?} {:?}", quad.background)
                })
                .collect()
        })
    }

    fn press(&self, cx: &mut TestAppContext, row: usize, action: Action) {
        let label = format!("row {row} says");
        self.with(cx, |window, cx| {
            let tree = window.a11y_tree_for_tests().expect("a tree");
            let named =
                |node: &accesskit::Node| node.label().is_some_and(|text| text.starts_with(&label));
            let (id, _) = tree.nodes.iter().find(|(_, node)| named(node)).unwrap();
            window.perform_a11y_action_for_tests(*id, action, cx);
        });
        self.draw(cx);
    }
}

#[crate::test]
fn a_sliding_clip_reuses_its_pane_with_accessibility_on(cx: &mut TestAppContext) {
    let scene = Scene::open(cx, false);
    scene.set_listens(cx, true);
    scene.slide(cx);
    let before = scene.renders.get();
    for _ in 0..12 {
        scene.slide(cx);
        assert!(scene.listens(cx));
    }
    assert_eq!(scene.renders.get(), before, "the pane was rendered again");
}

#[crate::test]
fn every_order_of_steps_tells_what_a_fresh_draw_tells(cx: &mut TestAppContext) {
    const STEPS: usize = 8;
    let reused = Scene::open(cx, false);
    let fresh = Scene::open(cx, true);
    let (mut compared, mut replayed) = (0, 0);
    let mut known = HashMap::new();
    for order in 0..STEPS.pow(4) {
        let steps: Vec<_> = (0..4).map(|at| order / STEPS.pow(at) % STEPS).collect();
        for step in &steps {
            let before = reused.renders.get();
            for scene in [&reused, &fresh] {
                let listens = scene.listens(cx);
                match step {
                    0 => scene.slide(cx),
                    1 => scene.change(cx, |pane| pane.says += 1),
                    2 => scene.change(cx, |pane| {
                        if pane.rows.len() == ROWS {
                            pane.rows.remove(0);
                        } else {
                            pane.rows.insert(0, 0);
                        }
                    }),
                    3 => scene.focus_next(cx),
                    4 => scene.set_listens(cx, !listens),
                    5 => scene.dock(cx),
                    6 if listens => scene.press(cx, 2, Action::Click),
                    7 if listens => scene.press(cx, 2, Action::Increment),
                    _ => {}
                }
            }
            let trees = [&reused, &fresh].map(|scene| {
                scene.with(cx, |window, _| {
                    window.is_a11y_active().then(|| a11y_snapshot(window))
                })
            });
            match trees {
                [Some(a), Some(b)] => {
                    compared += 1;
                    replayed += usize::from(*step == 0 && reused.renders.get() == before);
                    if let Some(difference) = a11y_difference(&a, &b, 0.) {
                        panic!("{steps:?}, step {step}: the trees differ:\n{difference}");
                    }
                }
                [None, None] => {}
                _ => panic!("{steps:?}, step {step}: only one window has a tree"),
            }
            assert_eq!(
                reused.picture(cx),
                fresh.picture(cx),
                "{steps:?}, step {step}: another picture"
            );
            if reused.listens(cx) {
                for (id, row) in reused.ids(cx) {
                    let before = known.entry(row.clone()).or_insert(id);
                    assert_eq!(*before, id, "{steps:?}, step {step}: {row} got another id");
                }
            }
            assert_eq!(
                *reused.pressed.borrow(),
                *fresh.pressed.borrow(),
                "{steps:?}: other rows were pressed"
            );
        }
    }
    let mut state = reused.state.borrow().clone();
    state.dedup();
    assert_eq!(state.len(), 1, "the state inside the pane started over");
    let pressed = reused.pressed.borrow().len();
    assert!(
        compared > 1000 && replayed > 200 && pressed > 100,
        "{compared} trees, {replayed} replayed, {pressed} presses"
    );
}
