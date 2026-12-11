use gpui::{
    App, CursorStyle, Decorations, MouseButton, ResizeEdge, Tiling, Window, WindowDecorations, div,
    prelude::*, px,
};

pub(crate) fn decorations(cx: &App) -> Option<WindowDecorations> {
    (cx.compositor_name() == "Wayland").then_some(WindowDecorations::Client)
}

pub(crate) fn resize_handles(window: &Window) -> Option<impl IntoElement + use<>> {
    if window.is_fullscreen() || window.is_maximized() {
        return None;
    }
    let Decorations::Client { tiling } = window.window_decorations() else {
        return None;
    };
    Some(div().absolute().inset_0().children(handles(tiling)))
}

fn handles(tiling: Tiling) -> impl Iterator<Item = gpui::Div> {
    use CursorStyle::{
        ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft,
    };
    use ResizeEdge::*;

    let grip = px(4.);
    let side = || div().absolute().w(grip).h_full();
    let end = || div().absolute().h(grip).w_full();
    let corner = || div().absolute().size(grip);
    [
        (Left, ResizeLeftRight, tiling.left, side().left_0()),
        (Right, ResizeLeftRight, tiling.right, side().right_0()),
        (Top, ResizeUpDown, tiling.top, end().top_0()),
        (Bottom, ResizeUpDown, tiling.bottom, end().bottom_0()),
        (
            TopLeft,
            ResizeUpLeftDownRight,
            tiling.top || tiling.left,
            corner().top_0().left_0(),
        ),
        (
            TopRight,
            ResizeUpRightDownLeft,
            tiling.top || tiling.right,
            corner().top_0().right_0(),
        ),
        (
            BottomLeft,
            ResizeUpRightDownLeft,
            tiling.bottom || tiling.left,
            corner().bottom_0().left_0(),
        ),
        (
            BottomRight,
            ResizeUpLeftDownRight,
            tiling.bottom || tiling.right,
            corner().bottom_0().right_0(),
        ),
    ]
    .into_iter()
    .filter(|(_, _, tiled, _)| !tiled)
    .map(|(edge, cursor, _, handle)| {
        handle
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    })
}
