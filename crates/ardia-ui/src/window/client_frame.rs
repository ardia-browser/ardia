use std::cell::Cell;

use ardia_state::settings::WindowButtons;
use ardia_state::shortcuts::Platform;
use gpui::{
    AnyElement, CursorStyle, Decorations, IntoElement, MouseButton, ParentElement, ResizeEdge,
    Styled, Tiling, Window, WindowDecorations, div, prelude::*, px,
};

use crate::window::caption_buttons::platform;

pub const EDGE: f32 = 5.0;
pub const CORNER: f32 = 10.0;

thread_local! {
    static OWN_CHROME_ON_SERVER: Cell<bool> = const { Cell::new(false) };
}

pub fn set_own_chrome_on_server(on: bool) -> bool {
    OWN_CHROME_ON_SERVER.with(|cell| cell.replace(on) != on)
}

fn own_chrome_on_server() -> bool {
    OWN_CHROME_ON_SERVER.with(Cell::get)
}

pub fn wanted_decorations(style: WindowButtons) -> WindowDecorations {
    match style {
        WindowButtons::Hidden => WindowDecorations::Server,
        WindowButtons::Native | WindowButtons::TrafficLights => WindowDecorations::Client,
    }
}

fn wanted_decorations_with(
    style: WindowButtons,
    transparent_window: bool,
    border_background: bool,
) -> WindowDecorations {
    if transparent_window && border_background {
        WindowDecorations::Server
    } else {
        wanted_decorations(style)
    }
}

pub fn wanted_decorations_for(style: WindowButtons, transparent_window: bool) -> WindowDecorations {
    wanted_decorations_with(
        style,
        transparent_window,
        crate::window::compositor_paints_border_background(),
    )
}

pub fn follow_decorations(
    style: WindowButtons,
    transparent_window: bool,
    asked: &mut WindowDecorations,
    window: &Window,
) {
    let wanted = wanted_decorations_for(style, transparent_window);
    if wanted != *asked {
        *asked = wanted;
        window.request_decorations(wanted);
    }
}

pub fn owns_frame(window: &Window) -> bool {
    owns_frame_with(window.window_decorations(), own_chrome_on_server())
}

fn owns_frame_with(decorations: Decorations, own_chrome_on_server: bool) -> bool {
    match decorations {
        Decorations::Client { .. } => true,
        Decorations::Server => own_chrome_on_server,
    }
}

fn open_edges(window: &Window) -> Option<Tiling> {
    if platform() != Platform::Linux
        || !window.is_resizable()
        || window.is_maximized()
        || window.is_fullscreen()
    {
        return None;
    }
    match window.window_decorations() {
        Decorations::Client { tiling } => Some(tiling),
        Decorations::Server if own_chrome_on_server() => Some(Tiling::default()),
        Decorations::Server => None,
    }
}

pub fn decorate<T: ParentElement>(root: T, window: &mut Window) -> T {
    let Some(tiling) = open_edges(window) else {
        window.set_client_corner_radii(Default::default());
        return root;
    };
    let side = |edge: ResizeEdge| match edge {
        ResizeEdge::Top => tiling.top,
        ResizeEdge::Bottom => tiling.bottom,
        ResizeEdge::Left => tiling.left,
        ResizeEdge::Right => tiling.right,
        ResizeEdge::TopLeft => tiling.top || tiling.left,
        ResizeEdge::TopRight => tiling.top || tiling.right,
        ResizeEdge::BottomLeft => tiling.bottom || tiling.left,
        ResizeEdge::BottomRight => tiling.bottom || tiling.right,
    };
    let edges = [
        ResizeEdge::Top,
        ResizeEdge::Bottom,
        ResizeEdge::Left,
        ResizeEdge::Right,
        ResizeEdge::TopLeft,
        ResizeEdge::TopRight,
        ResizeEdge::BottomLeft,
        ResizeEdge::BottomRight,
    ]
    .into_iter()
    .filter(|edge| !side(*edge))
    .map(|edge| edge_grip(edge, tiling));
    let radius = |edge| {
        px(if side(edge) {
            0.
        } else {
            super::layout::WINDOW_CORNER_RADIUS
        })
    };
    window.set_client_corner_radii(gpui::Corners {
        top_left: radius(ResizeEdge::TopLeft),
        top_right: radius(ResizeEdge::TopRight),
        bottom_left: radius(ResizeEdge::BottomLeft),
        bottom_right: radius(ResizeEdge::BottomRight),
    });
    root.child(div().absolute().inset_0().children(edges))
}

pub(super) fn slide_page(
    window: &Window,
    layout: &super::layout::ChromeLayout,
    viewport: super::layout::Rect,
    page: AnyElement,
) -> AnyElement {
    let Some(sidebar) = layout.sidebar else {
        return page;
    };
    let Some(area) = window.native_view_area() else {
        return page;
    };
    let (offset, edge, clearance) = if layout.trailing {
        (
            sidebar.right() - layout.width,
            layout.width - viewport.right(),
            window.viewport_size().width - area.right(),
        )
    } else {
        (-sidebar.x, viewport.x, area.left())
    };
    let hidden = (offset / sidebar.w).clamp(0.0, 1.0);
    let inset = (clearance - crate::scale::px(layout.frame.inset)) * hidden;
    if inset <= px(0.) || edge > layout.frame.card_left_at(1.0 - hidden, sidebar.w) + 0.01 {
        return page;
    }
    div()
        .size_full()
        .when(layout.trailing, |this| this.pr(inset))
        .when(!layout.trailing, |this| this.pl(inset))
        .child(page)
        .into_any_element()
}

fn edge_grip(edge: ResizeEdge, tiling: Tiling) -> AnyElement {
    let end = |tiled: bool| px(if tiled { 0.0 } else { CORNER });
    let (selector, cursor) = match edge {
        ResizeEdge::Top => ("resize-edge-top", CursorStyle::ResizeUpDown),
        ResizeEdge::Bottom => ("resize-edge-bottom", CursorStyle::ResizeUpDown),
        ResizeEdge::Left => ("resize-edge-left", CursorStyle::ResizeLeftRight),
        ResizeEdge::Right => ("resize-edge-right", CursorStyle::ResizeLeftRight),
        ResizeEdge::TopLeft => ("resize-edge-top-left", CursorStyle::ResizeUpLeftDownRight),
        ResizeEdge::BottomRight => (
            "resize-edge-bottom-right",
            CursorStyle::ResizeUpLeftDownRight,
        ),
        ResizeEdge::TopRight => ("resize-edge-top-right", CursorStyle::ResizeUpRightDownLeft),
        ResizeEdge::BottomLeft => (
            "resize-edge-bottom-left",
            CursorStyle::ResizeUpRightDownLeft,
        ),
    };
    let grip = div().absolute().debug_selector(move || selector.into());
    let grip = match edge {
        ResizeEdge::Top => grip
            .top_0()
            .left(end(tiling.left))
            .right(end(tiling.right))
            .h(px(EDGE)),
        ResizeEdge::Bottom => grip
            .bottom_0()
            .left(end(tiling.left))
            .right(end(tiling.right))
            .h(px(EDGE)),
        ResizeEdge::Left => grip
            .left_0()
            .top(end(tiling.top))
            .bottom(end(tiling.bottom))
            .w(px(EDGE)),
        ResizeEdge::Right => grip
            .right_0()
            .top(end(tiling.top))
            .bottom(end(tiling.bottom))
            .w(px(EDGE)),
        ResizeEdge::TopLeft => grip.top_0().left_0().size(px(CORNER)),
        ResizeEdge::TopRight => grip.top_0().right_0().size(px(CORNER)),
        ResizeEdge::BottomLeft => grip.bottom_0().left_0().size(px(CORNER)),
        ResizeEdge::BottomRight => grip.bottom_0().right_0().size(px(CORNER)),
    };
    grip.cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            ardia_telemetry::counts::count("window_resizes_native");
            window.start_window_resize(edge);
            cx.stop_propagation();
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn niri_transparent_windows_request_server_decorations() {
        for style in [
            WindowButtons::Native,
            WindowButtons::TrafficLights,
            WindowButtons::Hidden,
        ] {
            assert_eq!(
                wanted_decorations_with(style, true, true),
                WindowDecorations::Server
            );
        }
        assert_eq!(
            wanted_decorations_with(WindowButtons::Native, false, true),
            WindowDecorations::Client
        );
        assert_eq!(
            wanted_decorations_with(WindowButtons::TrafficLights, true, false),
            WindowDecorations::Client
        );
    }

    #[test]
    fn server_decorations_keep_the_own_frame_only_when_requested() {
        let client = Decorations::Client {
            tiling: Tiling::default(),
        };
        assert!(owns_frame_with(client, false));
        assert!(owns_frame_with(client, true));
        assert!(!owns_frame_with(Decorations::Server, false));
        assert!(owns_frame_with(Decorations::Server, true));
    }
}
