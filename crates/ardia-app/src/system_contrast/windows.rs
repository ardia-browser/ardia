use std::sync::Weak;

use ardia_ui::look::DisplayOptions;
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{AccessibilitySettings, UISettings};

use crate::coordinator::{AppCoordinator, ShellEffect};

fn options(high_contrast: bool, advanced_effects: bool) -> DisplayOptions {
    DisplayOptions {
        increase_contrast: high_contrast,
        reduce_transparency: !advanced_effects,
    }
}

pub(crate) fn display_options() -> DisplayOptions {
    options(
        AccessibilitySettings::new()
            .and_then(|settings| settings.HighContrast())
            .unwrap_or(false),
        UISettings::new()
            .and_then(|settings| settings.AdvancedEffectsEnabled())
            .unwrap_or(false),
    )
}

struct Observers {
    contrast: Option<(AccessibilitySettings, i64)>,
    effects: Option<(UISettings, i64)>,
}

impl gpui::Global for Observers {}

impl Drop for Observers {
    fn drop(&mut self) {
        if let Some((settings, token)) = self.contrast.take() {
            let _ = settings.RemoveHighContrastChanged(token);
        }
        if let Some((settings, token)) = self.effects.take() {
            let _ = settings.RemoveAdvancedEffectsEnabledChanged(token);
        }
    }
}

fn changed(weak: &Weak<AppCoordinator>) -> windows::core::Result<()> {
    if let Some(coordinator) = weak.upgrade() {
        coordinator.effect(ShellEffect::DisplayOptions(display_options()));
    }
    Ok(())
}

pub(crate) fn observe(cx: &mut gpui::App, weak: Weak<AppCoordinator>) {
    let contrast_watch = weak.clone();
    let contrast = AccessibilitySettings::new().and_then(|settings| {
        let token = settings.HighContrastChanged(&TypedEventHandler::new(move |_, _| {
            changed(&contrast_watch)
        }))?;
        Ok((settings, token))
    });
    let effects = UISettings::new().and_then(|settings| {
        let token = settings
            .AdvancedEffectsEnabledChanged(&TypedEventHandler::new(move |_, _| changed(&weak)))?;
        Ok((settings, token))
    });
    for error in [contrast.as_ref().err(), effects.as_ref().err()]
        .into_iter()
        .flatten()
    {
        log::warn!("Could not observe Windows display settings: {error}");
    }
    cx.set_global(Observers {
        contrast: contrast.ok(),
        effects: effects.ok(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn windows_display_options_follow_contrast_and_transparency_independently(
        cx: &mut gpui::TestAppContext,
    ) {
        for contrast in [true, false] {
            for effects in [false, true] {
                let display = options(contrast, effects);
                cx.update(|cx| display.apply(cx));
                assert_eq!(ardia_ui::look::system_increase_contrast(), contrast);
                assert_eq!(ardia_ui::look::glass_permitted(), !contrast && effects);
            }
        }
    }
}
