use gpui_util::ResultExt as _;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::wrapper::ConnectionExt as _;
use x11rb::xcb_ffi::XCBConnection;

pub(crate) fn refuse_keys(xcb: &XCBConnection, window: xproto::Window, user_time: xproto::Atom) {
    xcb.change_property32(
        xproto::PropMode::REPLACE,
        window,
        user_time,
        xproto::AtomEnum::CARDINAL,
        &[0],
    )
    .log_err();
}

pub(crate) fn accept_keys(xcb: &XCBConnection, window: xproto::Window, user_time: xproto::Atom) {
    xcb.delete_property(window, user_time).log_err();
    xcb.flush().log_err();
}

pub(crate) fn place_behind(
    xcb: &XCBConnection,
    root: xproto::Window,
    window: xproto::Window,
    front: xproto::Window,
) {
    let manager_runs = xcb
        .get_window_attributes(root)
        .ok()
        .and_then(|cookie| cookie.reply().log_err())
        .is_some_and(|root| {
            root.all_event_masks
                .contains(xproto::EventMask::SUBSTRUCTURE_REDIRECT)
        });
    if manager_runs {
        let request = xproto::ConfigureRequestEvent {
            response_type: xproto::CONFIGURE_REQUEST_EVENT,
            stack_mode: xproto::StackMode::BELOW,
            parent: root,
            window,
            sibling: front,
            value_mask: xproto::ConfigWindow::SIBLING | xproto::ConfigWindow::STACK_MODE,
            ..Default::default()
        };
        let watched =
            xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY;
        xcb.send_event(false, root, watched, request).log_err();
    } else {
        let below = xproto::ConfigureWindowAux::new()
            .sibling(front)
            .stack_mode(xproto::StackMode::BELOW);
        xcb.configure_window(window, &below).log_err();
    }
    xcb.flush().log_err();
}
