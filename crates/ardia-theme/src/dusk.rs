use crate::{CustomBackdrop, ProfileColor, RgbaColor, Theme, ThemeFamily, ThemeMode};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub const SIDEBAR_WIDTH: f32 = 356.0;

pub const PINNED_ICON: f32 = 20.0;

pub const CAPTION_BUTTON: f32 = 46.0;

pub const FLOATING_CAPTION_BUTTON: f32 = 40.0;

pub const TITLE_BAND: f32 = 40.0;

pub const SETTINGS_SYMBOL: f32 = 15.0;

pub const GROUND: [RgbaColor; 2] = [RgbaColor::hex(0x101013), RgbaColor::hex(0x1f1b2f)];

pub const CARET: RgbaColor = RgbaColor::hex(0xbbadff);

const CANVAS_SHADE: RgbaColor = RgbaColor::black(0.3);

pub fn pick<T>(dusk: T, stock: T) -> T {
    if enabled() { dusk } else { stock }
}

pub fn canvas_shade() -> RgbaColor {
    pick(CANVAS_SHADE, crate::tokens::DESIGN_CANVAS_SHADE)
}

pub fn surface_roles(dark: bool) -> crate::tokens::ColorRoles {
    if enabled() {
        crate::theme_file::base_roles(dark)
    } else {
        *crate::tokens::roles(dark)
    }
}

pub fn activate() {
    ACTIVE.store(true, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if TEST_ENABLED.get() {
        return true;
    }
    ACTIVE.load(Ordering::Relaxed)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static TEST_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn with_enabled<T>(run: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_ENABLED.set(self.0);
        }
    }
    let _restore = Restore(TEST_ENABLED.replace(true));
    run()
}

pub fn palette() -> crate::theme_file::ParsedTheme {
    crate::theme_file::parse_theme_file("dusk.json", include_str!("dusk.json"))
}

pub(crate) fn sidebar(color: ProfileColor) -> Theme {
    let mut theme = Theme::preset(ThemeFamily::Preset(color), true);
    let colors = [RgbaColor::hex(0x101013), RgbaColor::hex(0x191923)];
    theme.window_tint = colors;
    theme.backdrop.appearance = ThemeMode::Dark;
    theme.backdrop.custom = Some(CustomBackdrop {
        colors: vec![colors[0], colors[1], RgbaColor::hexa(0x43356a99)],
        opacity: 1.0,
        base_alpha: 1.0,
        grain: 0.0,
        texture: Default::default(),
        appearance: ThemeMode::Dark,
        angle: 180.0,
    });
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dusk_is_a_valid_theme_with_a_dark_opaque_frame() {
        let parsed = palette();
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        let _palette = crate::theme_file::base_theme_here(parsed.roles);
        let theme = sidebar(ProfileColor::Plum);
        assert!(theme.dark());
        assert_eq!(theme.roles.pinned_resting.a, 0.0);
        assert_eq!(theme.treatment().custom.unwrap().opacity, 1.0);
        assert_eq!(parsed.look.unwrap().family.as_deref(), Some("Inter"));
    }
}
