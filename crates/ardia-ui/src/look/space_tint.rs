use super::*;

pub(super) struct SpaceChrome {
    pub(super) ink: Theme,
    pub(super) shaded: bool,
}

impl SpaceChrome {
    pub(super) fn darkens(&self) -> bool {
        self.shaded
            && ardia_theme::theme_look::layout_options().space_tint
                == ardia_theme::theme_look::SpaceTint::Stock
    }
}

pub(super) fn tinted_chrome(key: &LookKey, theme: &Theme) -> Option<SpaceChrome> {
    if key.incognito
        || !key.browser
        || ardia_theme::theme_look::layout_options().dark_chrome
            == ardia_theme::theme_look::DarkChrome::Dark
    {
        return None;
    }
    let profile = key.profile.as_ref()?;
    let (source, mode) = if key.settings.spaces_follow_appearance {
        (ardia_theme::LookSource::App, ardia_theme::ThemeMode::Auto)
    } else {
        (
            ardia_theme::LookSource::Own,
            profile
                .theme
                .as_ref()
                .map_or(ardia_theme::ThemeMode::Auto, |t| t.mode),
        )
    };
    let contrast = key
        .settings
        .high_contrast_text(key.display.increase_contrast);
    let scoped = |dark: bool| {
        let theme = Theme::scoped(
            false,
            profile.color.preset(),
            profile.theme.as_ref(),
            dark,
            source,
            key.settings.adapt_text_to_color,
        );
        if contrast {
            theme.high_contrast()
        } else {
            theme
        }
    };
    let light = scoped(false);
    let dark = scoped(true);
    if light.dark() || !dark.dark() {
        return None;
    }
    let content_dark = ardia_theme::content_dark(
        mode,
        ardia_theme::profile_base_color(profile.look(), false),
        light.roles.text_primary,
        dark.roles.text_primary,
    );
    match (theme.dark(), content_dark) {
        (true, false) => Some(SpaceChrome {
            ink: light,
            shaded: true,
        }),
        (false, true) => Some(SpaceChrome {
            ink: dark,
            shaded: false,
        }),
        _ => None,
    }
}

fn derived_space_palette(key: &LookKey) -> Option<ardia_theme::SpacePalette> {
    if key.incognito
        || ardia_theme::theme_look::layout_options().space_palette
            == ardia_theme::theme_look::PaletteSource::Stock
    {
        return None;
    }
    let profile = key.profile.as_ref()?;
    let base = ardia_theme::profile_base_color(profile.look(), false);
    Some(ardia_theme::SpacePalette::derive(base).shown_as_display_p3())
}

pub fn space_tooltip_detail(inks: &ardia_theme::SpaceInks) -> RgbaColor {
    inks.title
        .with_alpha(crate::primitives::controls::TOOLTIP_DETAIL_OPACITY)
        .over(inks.background)
}

pub(super) fn space_tooltip(
    key: &LookKey,
    dark: bool,
) -> Option<crate::primitives::controls::PlainTooltipInks> {
    let palette = derived_space_palette(key)?;
    let inks = palette.inks(dark);
    Some(crate::primitives::controls::PlainTooltipInks {
        fill: hsla(inks.background),
        text: hsla(inks.title),
        detail: hsla(space_tooltip_detail(inks)),
    })
}

pub(super) fn with_space_palette(key: &LookKey, theme: Theme) -> Theme {
    let Some(palette) = derived_space_palette(key) else {
        return theme;
    };
    let inks = palette.inks(theme.dark());
    let mut theme = theme;
    theme.roles.command_bar_selected = inks.focus;
    theme.roles.command_bar_hover = inks.hover;
    theme.roles.tooltip_plain_fill = inks.background;
    theme.roles.tooltip_plain_text = inks.title;
    theme
}

pub const SELECTED_TAB_TEXT_SHADE: f32 = 0.35;

pub(super) fn with_space_text(key: &LookKey, theme: Theme) -> Theme {
    let Some(palette) = derived_space_palette(key) else {
        return theme;
    };
    let title = palette.inks(theme.dark()).title;
    let mut theme = theme;
    theme.roles.text_tab = title;
    theme.roles.tab_selected_text = if theme.dark() {
        title
    } else {
        RgbaColor::BLACK
            .with_alpha(SELECTED_TAB_TEXT_SHADE)
            .over(title)
    };
    theme.row_selected_text = theme.roles.tab_selected_text;
    theme
}
