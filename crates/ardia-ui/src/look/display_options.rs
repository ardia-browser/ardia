thread_local! {
    pub(super) static DISPLAY_OPTIONS: std::cell::Cell<DisplayOptions> = const { std::cell::Cell::new(DisplayOptions {increase_contrast: false, reduce_transparency: false}) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayOptions {
    pub increase_contrast: bool,
    pub reduce_transparency: bool,
}

impl gpui::Global for DisplayOptions {}

impl DisplayOptions {
    pub fn apply(self, cx: &mut gpui::App) {
        crate::omnibox::view::set_reduce_transparency(self.reduce_transparency);
        if DISPLAY_OPTIONS.replace(self) != self || !cx.has_global::<Self>() {
            cx.set_global(self);
            cx.refresh_windows();
        }
    }
}

pub fn system_increase_contrast() -> bool {
    DISPLAY_OPTIONS.get().increase_contrast
}

pub fn glass_permitted() -> bool {
    let options = DISPLAY_OPTIONS.get();
    !options.increase_contrast && !options.reduce_transparency
}
