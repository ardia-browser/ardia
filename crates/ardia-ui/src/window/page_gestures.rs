use std::collections::HashMap;
use std::rc::Rc;

use ardia_state::{BrowserState, TabId, WindowId};
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, HitboxLayer, IntoElement, Pixels, Point, Styled,
    canvas,
};

use super::layout::Rect;
use super::swipe_tracker::pane_at;
use crate::pages::PageKind;

struct Area {
    handle: AnyWindowHandle,
    cx: AsyncApp,
    layer: HitboxLayer,
    panes: Vec<(TabId, Rect)>,
}

super::forget::window_state! {
    static AREAS: HashMap<WindowId, Rc<Area>>;
}

pub(super) fn marker(
    state: &BrowserState,
    window: &WindowId,
    panes: &[(TabId, Rect)],
) -> Option<impl IntoElement + use<>> {
    if !state.settings.mouse_gestures {
        return None;
    }
    let panes: Vec<_> = panes
        .iter()
        .filter(|(id, _)| {
            state
                .tab(id.as_str())
                .is_some_and(|tab| PageKind::of_tab(tab).is_some())
        })
        .cloned()
        .collect();
    if panes.is_empty() {
        return None;
    }
    let id = window.clone();
    Some(
        canvas(
            move |_, window, cx| {
                let area = Area {
                    handle: window.window_handle(),
                    cx: cx.to_async(),
                    layer: window.hitbox_layer(),
                    panes,
                };
                AREAS.with_borrow_mut(|areas| areas.insert(id, Rc::new(area)));
            },
            |_, _, _, _| {},
        )
        .absolute(),
    )
}

pub fn tab_at(window: &WindowId, point: Point<Pixels>) -> Option<TabId> {
    let area = AREAS.with_borrow(|areas| areas.get(window).cloned())?;
    let (x, y) = crate::scale::logical_point(point);
    let tab = pane_at(&area.panes, x, y)?;
    let visible = area
        .cx
        .clone()
        .update_window(area.handle, |_, window, _| {
            area.layer.is_hovered_at(point, window)
        })
        .ok()?;
    visible.then(|| tab.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::{Browser, apply_settings_and_redraw, leaked};
    use ardia_state::Action;
    use ardia_state::model::Orientation;
    use ardia_state::settings::SettingsPatch;
    use gpui::{TestAppContext, point, px};

    #[gpui::test]
    fn mouse_gestures_reach_drawn_tabs_but_leave_chrome_and_engine_pages_alone(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        browser.keys(cx, "cmd-t");
        browser.redraw(cx);
        let bounds = browser.bounds(cx, "page").unwrap();
        let inside = point(bounds.center().x, bounds.bottom() - px(80.));
        assert_eq!(tab_at(&browser.window, inside), None);
        apply_settings_and_redraw(
            &browser,
            cx,
            SettingsPatch::new().set("mouseGestures", true),
        );
        assert_eq!(tab_at(&browser.window, inside), Some(browser.active()));
        let field = browser.bounds(cx, "command-panel").unwrap().center();
        assert!(bounds.contains(&field));
        assert_eq!(tab_at(&browser.window, field), None);
        assert_eq!(tab_at(&browser.window, point(px(20.), inside.y)), None);
        assert_eq!(tab_at(&browser.window, point(inside.x, px(12.))), None);
        for url in [
            "ardia://history",
            "ardia://bookmarks",
            "ardia://downloads",
            "ardia://plugin/demo",
        ] {
            let tab = browser.new_tab(cx, url);
            browser.redraw(cx);
            assert_eq!(tab_at(&browser.window, inside), Some(tab), "{url}");
        }
        browser.new_tab(cx, "https://example.com/");
        browser.redraw(cx);
        assert_eq!(tab_at(&browser.window, inside), None);
    }

    #[gpui::test]
    fn mouse_gestures_follow_each_drawn_split_pane(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        apply_settings_and_redraw(
            &browser,
            cx,
            SettingsPatch::new().set("mouseGestures", true),
        );
        let left = browser.new_tab(cx, "ardia://history");
        let right = browser.new_tab(cx, "ardia://downloads");
        browser.act(
            cx,
            Action::SplitTabs {
                tabs: vec![left.clone(), right.clone()],
                orientation: Orientation::Horizontal,
            },
        );
        browser.redraw(cx);
        for tab in [left, right] {
            let pane = browser.bounds(cx, leaked(format!("pane:{tab}"))).unwrap();
            assert_eq!(tab_at(&browser.window, pane.center()), Some(tab));
        }
        let divider = browser.bounds(cx, "split-handle-0").unwrap().center();
        assert_eq!(tab_at(&browser.window, divider), None);
    }
}
