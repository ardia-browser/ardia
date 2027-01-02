use gpui::{
    AppContext, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window, div, px,
    size,
};
use state::settings::SettingsPatch;

use super::support::open_settings;
use crate::alert::default_palette;
use crate::host::{NativeMenuItem, UiHost};
use crate::look::Palette;
use crate::mock::MockUiHost;
use crate::msg::Msg;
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
    let trigger_moved = menu == "select-panel" && gone == Gone::Above;
    let closed = cx.debug_bounds(menu).is_none();
    assert_eq!(closed, trigger_moved, "{menu} with {gone:?} gone");
    if !closed {
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds(menu).is_none(), "{menu} closes");
    }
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
fn a_settings_menu_gives_focus_to_the_window_only_when_its_field_is_gone(cx: &mut TestAppContext) {
    let toggle = "settings:fittedMenu:tabs.newTabPosition";
    for (close, new_tab) in [
        (toggle, "page"),
        (toggle, "commandBar"),
        ("escape", "page"),
        ("escape", "commandBar"),
    ] {
        let (host, handle) = open_settings(cx);
        let opens = |cx: &mut TestAppContext, value: &str| {
            host.store()
                .dispatch(state::Action::UpdateSettings {
                    patch: SettingsPatch::new().set("newTabOpens", serde_json::json!(value)),
                    from_sync: false,
                })
                .expect("the setting saves");
            cx.run_until_parked();
        };
        opens(cx, "page");
        handle
            .update(cx, |view, _, cx| view.reveal("tabs.newTabUrl", cx))
            .expect("open");
        cx.run_until_parked();
        handle
            .update(cx, |view, window, cx| {
                let field = view.new_tab_url.read(cx).focus_handle(cx);
                assert!(field.is_rendered(window), "the address field shows");
                window.focus(&field, cx);
                view.handle(Msg::Command(toggle.into()), window, cx);
            })
            .expect("open");
        cx.run_until_parked();
        opens(cx, new_tab);
        if close == "escape" {
            VisualTestContext::from_window(handle.into(), cx).simulate_keystrokes(close);
        } else {
            handle
                .update(cx, |view, window, cx| {
                    view.handle(Msg::Command(close.into()), window, cx)
                })
                .expect("open");
        }
        cx.run_until_parked();
        handle
            .update(cx, |view, window, cx| {
                let field = view.new_tab_url.read(cx).focus_handle(cx);
                let expected = match new_tab {
                    "page" => &field,
                    _ => &view.focus,
                };
                assert!(view.menu.is_none(), "{close} closes the menu");
                assert!(expected.is_focused(window), "{close} with {new_tab}");
            })
            .expect("open");
    }
}
