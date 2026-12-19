use super::*;
use gpui::accesskit::{Action, Toggled};
use gpui::{Context, Render, TestAppContext, VisualTestContext};

struct Form {
    p: Palette,
    last: Rc<Cell<f32>>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let last = self.last.clone();
        let seek = self.last.clone();
        let p = &self.p;
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(space::XL))
            .gap(px(space::XL))
            .child(Slider::new("inert", 0.2, p).keyboard("Inert", "20%"))
            .child(
                Slider::new("size", 0.4, p)
                    .whole_range(10, 20)
                    .keyboard("Size", "14 pt")
                    .on_change(move |value, _, _| last.set(value)),
            )
            .child(
                Toggle::new("locked", true, p)
                    .disabled(true)
                    .label("Locked")
                    .on_toggle(|_, _, _| unreachable!()),
            )
            .child(
                Checkbox::new("checked", false, "", p)
                    .mixed(true)
                    .accessibility_label("Selection")
                    .on_toggle(|_, _, _| {}),
            )
            .child(
                Slider::new("seek", 0.5, p)
                    .maximum(30.)
                    .steps(30)
                    .keyboard("Playback position", "0:15")
                    .on_change(move |value, _, _| seek.set(value))
                    .adjustable_track()
                    .h(px(20.)),
            )
    }
}

#[gpui::test]
fn form_controls_report_real_units_state_and_available_actions(cx: &mut TestAppContext) {
    let state = ardia_state::BrowserState::from_session(
        ardia_state::persistence::session::SessionData::fresh(
            ardia_state::persistence::session::LoadOptions::default(),
        ),
        0,
    );
    let p = crate::look::Look::new(&state, "missing", gpui::WindowAppearance::Light).p;
    let last = Rc::new(Cell::new(0.));
    let saved = last.clone();
    let handle = cx.add_window(move |_, _| Form { p, last: saved });
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    visual.update(|window, _| window.activate_a11y_for_tests());
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.refresh();
        cx.refresh_windows();
    });
    visual.run_until_parked();
    let tree = visual
        .update(|window, _| window.a11y_tree_for_tests())
        .expect("tree");
    let find = |role, name: &str| {
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == role && node.label() == Some(name))
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let (id, size) = find(Role::Slider, "Size");
    assert_eq!(size.numeric_value(), Some(14.));
    assert_eq!(size.min_numeric_value(), Some(10.));
    assert_eq!(size.max_numeric_value(), Some(20.));
    assert_eq!(size.numeric_value_step(), Some(1.));
    assert_eq!(size.value(), Some("14 pt"));
    assert!(size.supports_action(Action::SetValue));
    let (_, inert) = find(Role::Slider, "Inert");
    let (_, locked) = find(Role::Switch, "Locked");
    assert_eq!(locked.toggled(), Some(Toggled::True));
    for node in [inert, locked] {
        assert!(node.is_disabled());
        for action in [
            Action::Focus,
            Action::Click,
            Action::SetValue,
            Action::Increment,
            Action::Decrement,
        ] {
            assert!(!node.supports_action(action));
        }
    }
    let (_, selection) = find(Role::CheckBox, "Selection");
    assert_eq!(selection.toggled(), Some(Toggled::Mixed));
    assert!(selection.supports_action(Action::Click));
    visual.update(|window, cx| window.perform_a11y_action_for_tests(*id, Action::Focus, cx));
    visual.run_until_parked();
    assert!(visual.debug_bounds("focus-ring").is_some());
    visual.simulate_keystrokes("right");
    assert_eq!(last.get(), 0.5);
    for (action, next) in [(Action::Decrement, 0.3), (Action::Increment, 0.5)] {
        assert!(size.supports_action(action));
        visual.update(|window, cx| window.perform_a11y_action_for_tests(*id, action, cx));
        visual.run_until_parked();
        assert_eq!(last.get(), next);
    }
    let (seek_id, seek) = find(Role::Slider, "Playback position");
    assert_eq!(seek.numeric_value(), Some(15.));
    assert_eq!(seek.max_numeric_value(), Some(30.));
    assert_eq!(seek.numeric_value_step(), Some(1.));
    assert!(seek.supports_action(Action::Focus));
    visual.update(|window, cx| window.perform_a11y_action_for_tests(*seek_id, Action::Focus, cx));
    visual.run_until_parked();
    visual.simulate_keystrokes("end");
    assert_eq!(last.get(), 1.);
    visual.simulate_keystrokes("left");
    assert_eq!(last.get(), 14. / 30.);
}

#[test]
fn set_value_clamps_and_snaps_the_announced_units() {
    let range = SliderRange { min: 10., max: 20. };
    let set = |v| range.requested_value(Some(&ActionData::NumericValue(v)), Some(10));
    assert_eq!(set(17.6), Some(0.8));
    assert_eq!(set(9.), Some(0.));
    assert_eq!(set(30.), Some(1.));
    assert_eq!(set(f64::NAN), None);
    assert_eq!(
        range.requested_value(Some(&ActionData::Value("12".into())), Some(10)),
        Some(0.2)
    );
    assert_eq!(range.requested_value(None, None), None);
}
