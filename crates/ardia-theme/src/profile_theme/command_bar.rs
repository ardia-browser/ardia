use super::{
    MIN_SELECTION_LIGHTNESS, RgbaColor, Theme, ink_on, selection_lightness_delta, tokens,
    visible_selection,
};

pub(super) fn ink_contrast(ink: RgbaColor, fill: RgbaColor) -> f32 {
    ink.over(fill).contrast_ratio(fill)
}

fn readable_ink_on(fill: RgbaColor) -> RgbaColor {
    let dark = tokens::COMMAND_BAR_SELECTED_DARK_INK;
    if ink_contrast(RgbaColor::WHITE, fill) >= ink_contrast(dark, fill) {
        RgbaColor::WHITE
    } else {
        dark
    }
}

impl Theme {
    pub fn command_bar_selection(&self) -> (RgbaColor, RgbaColor) {
        let panel = self.roles.ntp_bar_solid;
        let given = self.roles.command_bar_selected;
        if given != tokens::roles(self.roles.dark).command_bar_selected {
            return (given, readable_ink_on(given.over(panel).opaque()));
        }
        let accent = self.power_up_color.unwrap_or(self.roles.accent);
        let backdrop = [panel];
        let fill = visible_selection(
            accent.over(panel).opaque(),
            ink_on(&backdrop, self.roles.dark),
            &backdrop,
        )
        .over(panel)
        .opaque();
        let white_contrast = |fill| ink_contrast(RgbaColor::WHITE, fill);
        if white_contrast(fill) < tokens::COMMAND_BAR_LIGHT_SELECTION_CONTRAST {
            return (fill, tokens::COMMAND_BAR_SELECTED_DARK_INK);
        }
        let deepened = (0..25)
            .map(|step| step as f32 * tokens::COMMAND_BAR_SELECTION_DEEPEN_STEP)
            .map(|step| fill.mix(RgbaColor::BLACK, step).opaque())
            .filter(|c| white_contrast(*c) >= tokens::COMMAND_BAR_SELECTED_TEXT_CONTRAST)
            .find(|c| selection_lightness_delta(*c, &backdrop) >= MIN_SELECTION_LIGHTNESS)
            .unwrap_or(RgbaColor::BLACK);
        (deepened, RgbaColor::WHITE)
    }
}
