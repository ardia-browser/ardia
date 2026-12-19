pub fn file_icon_png(_: &str, _: f64) -> Option<Vec<u8>> {
    None
}

pub fn prepare_menu_art(_: &[ardia_ui::NativeMenuItem]) -> Option<Box<dyn FnOnce() + Send>> {
    None
}

pub fn haptic_alignment() {}

pub fn start_dictation() {}
