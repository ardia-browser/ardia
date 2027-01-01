use gpui::{
    AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement, Modifiers,
    ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window, div, px, size,
};

use super::support::open_settings;
use crate::alert::default_palette;
use crate::host::NativeMenuItem;
use crate::look::Palette;
use crate::mock::MockUiHost;
use crate::primitives::controls::{PopUp, Select};
use crate::settings::fitted_menu::Popup;

struct Fields {
    above: FocusHandle,
    below: FocusHandle,
    gone: Gone,
    popup: Entity<Popup>,
    p: Palette,
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = |focus: &FocusHandle, place| {
            (self.gone != place).then(|| div().h(px(30.)).track_focus(focus))
        };
        let choices = vec![("One".into(), None), ("Two".into(), None)];
        div()
            .size_full()
            .children(field(&self.above, Gone::Above))
            .child(
                div()
                    .debug_selector(|| "pick".into())
                    .w(px(200.))
                    .child(Select::new(
                        PopUp::raw("pick", "Pick", "One", &self.p),
                        choices,
                        0,
                        |_, _, _| {},
                    )),
            )
            .children(field(&self.below, Gone::Below))
            .child(self.popup.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gone {
    Nothing,
    Above,
    Below,
}

fn close_after(
    cx: &mut TestAppContext,
    gone: Gone,
    menu: &'static str,
    open: impl FnOnce(&Entity<Fields>, &mut VisualTestContext),
) {
    let (fields, cx) = cx.add_window_view(|_, cx| Fields {
        above: cx.focus_handle(),
        below: cx.focus_handle(),
        gone: Gone::Nothing,
        popup: cx.new(|_| Popup::in_settings()),
        p: default_palette(gpui::WindowAppearance::Dark),
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    let focused = fields.update_in(cx, |fields, window, cx| {
        let field = match gone {
            Gone::Above => fields.above.clone(),
            Gone::Nothing | Gone::Below => fields.below.clone(),
        };
        window.focus(&field, cx);
        field
    });
    cx.run_until_parked();
    open(&fields, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds(menu).is_some(), "{menu} opens");
    fields.update(cx, |fields, cx| {
        fields.gone = gone;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds(menu).is_none(), "{menu} closes");
    let now = cx.update(|window, cx| window.focused(cx));
    let expected = (gone == Gone::Nothing).then_some(&focused);
    assert!(now.as_ref() == expected, "{menu} with {gone:?} gone");
}

#[gpui::test]
fn a_select_gives_focus_back_only_to_a_field_still_on_screen(cx: &mut TestAppContext) {
    for gone in [Gone::Nothing, Gone::Below, Gone::Above] {
        close_after(cx, gone, "select-panel", |_, cx| {
            let trigger = cx.debug_bounds("pick").expect("the select shows");
            cx.simulate_click(trigger.center(), Modifiers::none());
        });
    }
}

#[gpui::test]
fn a_fitted_popup_gives_focus_back_only_to_a_field_still_on_screen(cx: &mut TestAppContext) {
    for gone in [Gone::Nothing, Gone::Below, Gone::Above] {
        close_after(cx, gone, "fitted-popup", |fields, cx| {
            fields.update_in(cx, |fields, window, cx| {
                drop(Popup::show(
                    &fields.popup,
                    &*MockUiHost::fresh(),
                    vec![NativeMenuItem::new("row", "Row", "")],
                    Bounds::new(gpui::point(px(300.), px(100.)), size(px(60.), px(24.))),
                    fields.p,
                    window,
                    cx,
                ));
            });
        });
    }
}

#[gpui::test]
fn a_settings_menu_gives_focus_to_the_window_when_its_field_is_gone(cx: &mut TestAppContext) {
    let (_host, handle) = open_settings(cx);
    for close in ["settings:fittedMenu:general.windowsAndTabs", "escape"] {
        handle
            .update(cx, |view, window, cx| {
                view.reveal("general.windowsAndTabs", cx);
                let open = "settings:fittedMenu:general.windowsAndTabs";
                view.handle(crate::msg::Msg::Command(open.into()), window, cx);
                view.menu_return = Some(cx.focus_handle());
            })
            .expect("open");
        cx.run_until_parked();
        if close == "escape" {
            VisualTestContext::from_window(handle.into(), cx).simulate_keystrokes(close);
        } else {
            handle
                .update(cx, |view, window, cx| {
                    view.handle(crate::msg::Msg::Command(close.into()), window, cx)
                })
                .expect("open");
        }
        cx.run_until_parked();
        let (open, focused) = handle
            .update(cx, |view, window, _| {
                (view.menu.is_some(), view.focus.is_focused(window))
            })
            .expect("open");
        assert!(!open && focused, "{close}");
    }
}
