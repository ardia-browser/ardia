use gpui::{Pixels, Point};

pub fn top_left_y(frame_bottom: f64, frame_height: f64, primary_height: f64) -> f64 {
    primary_height - frame_bottom - frame_height
}

#[cfg(target_os = "macos")]
pub fn global_origin(window: &mut gpui::Window) -> Point<Pixels> {
    use gpui::px;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_core_foundation::CGRect;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let fallback = window.bounds().origin;
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return fallback;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return fallback;
    };
    let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if ns_window.is_null() {
            return fallback;
        }
        let frame: CGRect = msg_send![ns_window, frame];
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let Some(screens) = Retained::retain(screens) else {
            return fallback;
        };
        let primary: *mut AnyObject = msg_send![&*screens, objectAtIndex: 0usize];
        if primary.is_null() {
            return fallback;
        }
        let primary_frame: CGRect = msg_send![primary, frame];
        let top = top_left_y(frame.origin.y, frame.size.height, primary_frame.size.height);
        Point::new(px(frame.origin.x as f32), px(top as f32))
    }
}

#[cfg(not(target_os = "macos"))]
pub fn global_origin(window: &mut gpui::Window) -> Point<Pixels> {
    window.bounds().origin
}

#[cfg(test)]
mod tests {
    use super::top_left_y;

    const PRIMARY: f64 = 1080.0;

    #[test]
    fn a_window_on_the_primary_display_keeps_its_top_edge() {
        assert_eq!(top_left_y(200.0, 600.0, PRIMARY), 280.0);
    }

    #[test]
    fn a_window_on_a_display_beside_the_primary_is_measured_from_the_primary_top() {
        assert_eq!(top_left_y(300.0, 600.0, PRIMARY), 180.0);
    }

    #[test]
    fn a_window_on_a_display_above_the_primary_gets_a_negative_top_edge() {
        assert_eq!(top_left_y(1200.0, 600.0, PRIMARY), -720.0);
    }
}
