pub fn is_middle_button(button_number: isize) -> bool {
    button_number == 4
}

#[cfg(target_os = "macos")]
pub fn middle_pressed(action: &objc2_web_kit::WKNavigationAction) -> bool {
    is_middle_button(unsafe { action.buttonNumber() })
}
