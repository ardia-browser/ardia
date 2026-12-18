use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use serde_json::Value;

use crate::color::RgbaColor;
use crate::tokens::{self, ColorRoles};

pub const THEME_KEYS: [&str; 8] = [
    "dark",
    "light",
    "type",
    "metrics",
    "layout",
    "icons",
    "spacePresets",
    "spaceDefaults",
];
pub const COLOR_RULE: &str = "a colour (#RGB, #RRGGBB, #RRGGBBAA, or rgb or rgba with r, g, b from 0 to 255 and a from 0 to 1)";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RoleValue {
    Color(RgbaColor),
    Pair([RgbaColor; 2]),
    Number(f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeRoles {
    pub dark: Vec<(String, RoleValue)>,
    pub light: Vec<(String, RoleValue)>,
    pub look: Option<crate::theme_look::ThemeLook>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedTheme {
    pub roles: Option<ThemeRoles>,
    pub look: Option<crate::theme_look::ThemeLook>,
    pub problems: Vec<String>,
}

enum Slot<'a> {
    Color(&'a mut RgbaColor),
    Pair(&'a mut [RgbaColor; 2]),
    Number(&'a mut f32, f32, f32),
}

fn slot<'a>(roles: &'a mut ColorRoles, name: &str) -> Option<Slot<'a>> {
    Some(match name {
        "grain" => Slot::Number(&mut roles.grain, 0.0, 1.0),
        "panelShadowOpacity" => Slot::Number(&mut roles.panel_shadow_opacity, 0.0, 1.0),
        "tabSelectedShadowRadius" => {
            Slot::Number(&mut roles.tab_selected_shadow_radius, 0.0, 100.0)
        }
        "tabSelectedBorder" => Slot::Pair(&mut roles.tab_selected_border),
        "card" => Slot::Color(&mut roles.card),
        "cardEdge" => Slot::Color(&mut roles.card_edge),
        "divider" => Slot::Color(&mut roles.divider),
        "textPrimary" => Slot::Color(&mut roles.text_primary),
        "textTab" => Slot::Color(&mut roles.text_tab),
        "textSecondary" => Slot::Color(&mut roles.text_secondary),
        "textTertiary" => Slot::Color(&mut roles.text_tertiary),
        "icon" => Slot::Color(&mut roles.icon),
        "iconDisabled" => Slot::Color(&mut roles.icon_disabled),
        "mark" => Slot::Color(&mut roles.mark),
        "tabHover" => Slot::Color(&mut roles.tab_hover),
        "tabPressed" => Slot::Color(&mut roles.tab_pressed),
        "tabSelected" => Slot::Color(&mut roles.tab_selected),
        "tabSelectedText" => Slot::Color(&mut roles.tab_selected_text),
        "tabSelectedShadow" => Slot::Color(&mut roles.tab_selected_shadow),
        "pinnedResting" => Slot::Color(&mut roles.pinned_resting),
        "pinnedRestingStroke" => Slot::Color(&mut roles.pinned_resting_stroke),
        "pinnedSelectedFill" => Slot::Color(&mut roles.pinned_selected_fill),
        "pinnedSelectedRim" => Slot::Color(&mut roles.pinned_selected_rim),
        "pinnedSelectedOutline" => Slot::Color(&mut roles.pinned_selected_outline),
        "toolbarHover" => Slot::Color(&mut roles.toolbar_hover),
        "toolbarPressed" => Slot::Color(&mut roles.toolbar_pressed),
        "urlPill" => Slot::Color(&mut roles.url_pill),
        "panel" => Slot::Color(&mut roles.panel),
        "panelBorder" => Slot::Color(&mut roles.panel_border),
        "scrim" => Slot::Color(&mut roles.scrim),
        "rowSelected" => Slot::Color(&mut roles.row_selected),
        "rowHover" => Slot::Color(&mut roles.row_hover),
        "commandBarSelected" => Slot::Color(&mut roles.command_bar_selected),
        "commandBarHover" => Slot::Color(&mut roles.command_bar_hover),
        "selection" => Slot::Color(&mut roles.selection),
        "placeholder" => Slot::Color(&mut roles.placeholder),
        "chipBorder" => Slot::Color(&mut roles.chip_border),
        "chipText" => Slot::Color(&mut roles.chip_text),
        "goButton" => Slot::Color(&mut roles.go_button),
        "goButtonHover" => Slot::Color(&mut roles.go_button_hover),
        "goButtonPressed" => Slot::Color(&mut roles.go_button_pressed),
        "goButtonIdle" => Slot::Color(&mut roles.go_button_idle),
        "ntpBarSolid" => Slot::Color(&mut roles.ntp_bar_solid),
        "ntpBarBorder" => Slot::Color(&mut roles.ntp_bar_border),
        "accent" => Slot::Color(&mut roles.accent),
        "faviconTile" => Slot::Color(&mut roles.favicon_tile),
        "dropZoneFill" => Slot::Color(&mut roles.drop_zone_fill),
        "popoverFill" => Slot::Color(&mut roles.popover_fill),
        "popoverTint" => Slot::Color(&mut roles.popover_tint),
        "popoverBorder" => Slot::Color(&mut roles.popover_border),
        "popoverRowPressed" => Slot::Color(&mut roles.popover_row_pressed),
        "promptFill" => Slot::Color(&mut roles.prompt_fill),
        "promptFillHover" => Slot::Color(&mut roles.prompt_fill_hover),
        "promptFillPressed" => Slot::Color(&mut roles.prompt_fill_pressed),
        "toggleOff" => Slot::Color(&mut roles.toggle_off),
        "tooltipFill" => Slot::Color(&mut roles.tooltip_fill),
        "tooltipRing" => Slot::Color(&mut roles.tooltip_ring),
        "tooltipText" => Slot::Color(&mut roles.tooltip_text),
        "onPrimary" => Slot::Color(&mut roles.on_primary),
        "ringRadioFill" => Slot::Color(&mut roles.ring_radio_fill),
        "ringRadioBorder" => Slot::Color(&mut roles.ring_radio_border),
        "ringRadioOn" => Slot::Color(&mut roles.ring_radio_on),
        "hudCloseFill" => Slot::Color(&mut roles.hud_close_fill),
        "hudCloseHover" => Slot::Color(&mut roles.hud_close_hover),
        "hudCloseBorder" => Slot::Color(&mut roles.hud_close_border),
        "hudCloseGlyph" => Slot::Color(&mut roles.hud_close_glyph),
        "groupFill" => Slot::Color(&mut roles.group_fill),
        "groupBorder" => Slot::Color(&mut roles.group_border),
        "control" => Slot::Color(&mut roles.control),
        "controlHover" => Slot::Color(&mut roles.control_hover),
        "controlPressed" => Slot::Color(&mut roles.control_pressed),
        "controlBorder" => Slot::Color(&mut roles.control_border),
        "field" => Slot::Color(&mut roles.field),
        "fieldBorder" => Slot::Color(&mut roles.field_border),
        "switchOff" => Slot::Color(&mut roles.switch_off),
        "knobBorder" => Slot::Color(&mut roles.knob_border),
        "formAccent" => Slot::Color(&mut roles.form_accent),
        "formAccentPressed" => Slot::Color(&mut roles.form_accent_pressed),
        "onAccent" => Slot::Color(&mut roles.on_accent),
        "destructive" => Slot::Color(&mut roles.destructive),
        "warning" => Slot::Color(&mut roles.warning),
        "success" => Slot::Color(&mut roles.success),
        "done" => Slot::Color(&mut roles.done),
        "searchFlash" => Slot::Color(&mut roles.search_flash),
        "badgeFill" => Slot::Color(&mut roles.badge_fill),
        "chipFill" => Slot::Color(&mut roles.chip_fill),
        "progressTrack" => Slot::Color(&mut roles.progress_track),
        "toastFill" => Slot::Color(&mut roles.toast_fill),
        "pageCardShadow" => Slot::Color(&mut roles.page_card_shadow),
        "pageCardShadowBlur" => Slot::Number(&mut roles.page_card_shadow_blur, 0.0, 24.0),
        "pageCardShadowY" => Slot::Number(&mut roles.page_card_shadow_y, -8.0, 8.0),
        "commandBarPanel" => Slot::Color(&mut roles.command_bar_panel),
        "commandBarBorder" => Slot::Color(&mut roles.command_bar_border),
        "commandBarDivider" => Slot::Color(&mut roles.command_bar_divider),
        "commandBarText" => Slot::Color(&mut roles.command_bar_text),
        "commandBarSecondaryText" => Slot::Color(&mut roles.command_bar_secondary_text),
        "commandBarPlaceholder" => Slot::Color(&mut roles.command_bar_placeholder),
        "commandBarShadowBlur" => Slot::Number(&mut roles.command_bar_shadow_blur, 0.0, 64.0),
        "commandBarShadowY" => Slot::Number(&mut roles.command_bar_shadow_y, -8.0, 32.0),
        "commandBarSelectedOpacity" => {
            Slot::Number(&mut roles.command_bar_selected_opacity, 0.0, 1.0)
        }
        "commandBarSelectedText" => Slot::Color(&mut roles.command_bar_selected_text),
        "commandBarSelectedSecondaryText" => {
            Slot::Color(&mut roles.command_bar_selected_secondary_text)
        }
        "commandBarIconTile" => Slot::Color(&mut roles.command_bar_icon_tile),
        "commandBarMaterialTint" => Slot::Color(&mut roles.command_bar_material_tint),
        "commandBarHintKey" => Slot::Color(&mut roles.command_bar_hint_key),
        "pinnedSelectedShadow" => Slot::Color(&mut roles.pinned_selected_shadow),
        "pinnedSelectedShadowBlur" => {
            Slot::Number(&mut roles.pinned_selected_shadow_blur, 0.0, 24.0)
        }
        "pinnedSelectedShadowY" => Slot::Number(&mut roles.pinned_selected_shadow_y, -8.0, 8.0),
        "tabSelectedInactive" => Slot::Color(&mut roles.tab_selected_inactive),
        "pinnedSelectedFillInactive" => Slot::Color(&mut roles.pinned_selected_fill_inactive),
        "windowControlsDimmed" => Slot::Color(&mut roles.window_controls_dimmed),
        "newTabText" => Slot::Color(&mut roles.new_tab_text),
        "spaceTitle" => Slot::Color(&mut roles.space_title),
        "rowChild" => Slot::Color(&mut roles.row_child),
        "groupTitle" => Slot::Color(&mut roles.group_title),
        "popoverShadow" => Slot::Color(&mut roles.popover_shadow),
        "tooltipPlainFill" => Slot::Color(&mut roles.tooltip_plain_fill),
        "tooltipPlainText" => Slot::Color(&mut roles.tooltip_plain_text),
        "loadingIndicator" => Slot::Color(&mut roles.loading_indicator),
        "hoverCardTile" => Slot::Color(&mut roles.hover_card_tile),
        "dragShadow" => Slot::Color(&mut roles.drag_shadow),
        "dragShadowBlur" => Slot::Number(&mut roles.drag_shadow_blur, 0.0, 32.0),
        "peekScrim" => Slot::Color(&mut roles.peek_scrim),
        "peekScrimBorder" => Slot::Color(&mut roles.peek_scrim_border),
        "smallWindowField" => Slot::Color(&mut roles.small_window_field),
        "smallWindowFieldHover" => Slot::Color(&mut roles.small_window_field_hover),
        "splitEmptyFill" => Slot::Color(&mut roles.split_empty_fill),
        "switcherFill" => Slot::Color(&mut roles.switcher_fill),
        "switcherText" => Slot::Color(&mut roles.switcher_text),
        "switcherCard" => Slot::Color(&mut roles.switcher_card),
        "downloadRowHover" => Slot::Color(&mut roles.download_row_hover),
        "focusRing" => Slot::Color(&mut roles.focus_ring),
        "mediaControl" => Slot::Color(&mut roles.media_control),
        "ntpCard" => Slot::Color(&mut roles.ntp_card),
        "ntpCardBorder" => Slot::Color(&mut roles.ntp_card_border),
        "ntpText" => Slot::Color(&mut roles.ntp_text),
        "ntpSecondaryText" => Slot::Color(&mut roles.ntp_secondary_text),
        "selectedPillFill" => Slot::Color(&mut roles.selected_pill_fill),
        "selectedPillStroke" => Slot::Color(&mut roles.selected_pill_stroke),
        "reportPill" => Slot::Color(&mut roles.report_pill),
        "extensionPopupBorder" => Slot::Color(&mut roles.extension_popup_border),
        "libraryItem" => Slot::Color(&mut roles.library_item),
        "libraryItemHover" => Slot::Color(&mut roles.library_item_hover),
        "libraryItemOutline" => Slot::Color(&mut roles.library_item_outline),
        _ => return None,
    })
}

fn channel(text: &str) -> Option<u8> {
    let text = text.trim();
    let canonical = text == "0" || (!text.starts_with('0') && text.len() <= 3);
    if !canonical || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u16>()
        .ok()
        .filter(|v| *v <= 255)
        .map(|v| v as u8)
}

fn alpha(text: &str) -> Option<f32> {
    let text = text.trim();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let valid = match text {
        "0" | "1" => true,
        _ => match text.split_once('.') {
            Some(("" | "0", fraction)) => digits(fraction),
            Some(("1", zeros)) => !zeros.is_empty() && zeros.bytes().all(|b| b == b'0'),
            _ => false,
        },
    };
    valid.then(|| text.parse::<f32>().ok()).flatten()
}

fn hex_digits(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect()
}

pub fn theme_color(value: &Value) -> Option<RgbaColor> {
    let text = value.as_str()?;
    if let Some(hex) = text.strip_prefix('#') {
        let d = hex_digits(hex)?;
        let pair = |i: usize| d[i] * 16 + d[i + 1];
        return match d.len() {
            3 => Some(RgbaColor::rgba8(d[0] * 17, d[1] * 17, d[2] * 17, 1.0)),
            6 => Some(RgbaColor::rgba8(pair(0), pair(2), pair(4), 1.0)),
            8 => Some(RgbaColor::rgba8(
                pair(0),
                pair(2),
                pair(4),
                f32::from(pair(6)) / 255.0,
            )),
            _ => None,
        };
    }
    let (open, parts) = if let Some(rest) = text.strip_prefix("rgba(") {
        (4, rest.strip_suffix(')')?)
    } else {
        (3, text.strip_prefix("rgb(")?.strip_suffix(')')?)
    };
    let parts: Vec<&str> = parts.split(',').collect();
    if parts.len() != open {
        return None;
    }
    let [r, g, b] = [channel(parts[0])?, channel(parts[1])?, channel(parts[2])?];
    let a = match parts.get(3) {
        Some(a) => (alpha(a)? * 255.0).round() / 255.0,
        None => 1.0,
    };
    Some(RgbaColor::rgba8(r, g, b, a))
}

pub(crate) fn checked(
    roles: &mut ColorRoles,
    name: &str,
    value: &Value,
) -> Result<RoleValue, String> {
    match slot(roles, name) {
        None => Err("isn't a colour role".into()),
        Some(Slot::Color(_)) => theme_color(value)
            .map(RoleValue::Color)
            .ok_or_else(|| format!("must be {COLOR_RULE}")),
        Some(Slot::Pair(_)) => value
            .as_array()
            .filter(|pair| pair.len() == 2)
            .and_then(|pair| Some([theme_color(&pair[0])?, theme_color(&pair[1])?]))
            .map(RoleValue::Pair)
            .ok_or_else(|| format!("must be two colours, each {COLOR_RULE}")),
        Some(Slot::Number(_, min, max)) => value
            .as_f64()
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v >= min && *v <= max)
            .map(RoleValue::Number)
            .ok_or_else(|| format!("must be a number from {min} to {max}")),
    }
}

pub fn parse_theme_file(file: &str, text: &str) -> ParsedTheme {
    let doc: Value = match serde_json::from_str(text) {
        Ok(doc) => doc,
        Err(error) => {
            return ParsedTheme {
                roles: None,
                look: None,
                problems: vec![format!("{file}: isn't valid JSON ({error})")],
            };
        }
    };
    let Some(fields) = doc.as_object() else {
        return ParsedTheme {
            roles: None,
            look: None,
            problems: vec![format!("{file}: must be an object")],
        };
    };
    let mut problems = Vec::new();
    for key in fields.keys() {
        if key != "$schema" && !THEME_KEYS.contains(&key.as_str()) {
            problems.push(format!(
                "{file}: {key} isn't a theme key ({})",
                THEME_KEYS.join(", ")
            ));
        }
    }
    let mut roles = ThemeRoles::default();
    for (mode, dark) in [("dark", true), ("light", false)] {
        let Some(given) = fields.get(mode) else {
            continue;
        };
        let Some(given) = given.as_object() else {
            problems.push(format!("{file}: {mode} must be an object of colour roles"));
            continue;
        };
        let mut scratch = *tokens::roles(dark);
        for (role, value) in given {
            match checked(&mut scratch, role, value) {
                Ok(value) => {
                    let list = if dark {
                        &mut roles.dark
                    } else {
                        &mut roles.light
                    };
                    list.push((role.clone(), value));
                }
                Err(rule) => problems.push(format!("{file}: {mode}.{role} {rule}")),
            }
        }
    }
    let look = crate::theme_look::parse_look(file, fields, &mut problems);
    roles.look = look.clone();
    ParsedTheme {
        roles: Some(roles),
        look,
        problems,
    }
}

pub const INHERITED_ROLES: &[(&str, &str, f32)] = &[
    ("tabSelectedInactive", "tabSelected", 1.0),
    ("pinnedSelectedFillInactive", "pinnedSelectedFill", 1.0),
    ("smallWindowFieldHover", "toolbarHover", 1.0),
    ("focusRing", "formAccent", 0.5),
];

fn color_of(roles: &mut ColorRoles, name: &str) -> Option<RgbaColor> {
    match slot(roles, name)? {
        Slot::Color(color) => Some(*color),
        _ => None,
    }
}

fn inherit_unset_roles(roles: &mut ColorRoles, given: &[(String, RoleValue)]) {
    let named = |name: &str| given.iter().any(|(given, _)| given == name);
    for (role, source, alpha) in INHERITED_ROLES {
        if named(role) || !named(source) {
            continue;
        }
        let Some(color) = color_of(roles, source) else {
            continue;
        };
        if let Some(Slot::Color(at)) = slot(roles, role) {
            *at = color.with_alpha(color.a * alpha);
        }
    }
}

pub fn themed_roles(dark: bool, theme: &ThemeRoles) -> ColorRoles {
    layered(*tokens::roles(dark), dark, theme)
}

pub fn layered(roles: ColorRoles, dark: bool, theme: &ThemeRoles) -> ColorRoles {
    layered_over(roles, dark, theme, false)
}

pub fn layered_over(
    mut roles: ColorRoles,
    dark: bool,
    theme: &ThemeRoles,
    bar_chosen_below: bool,
) -> ColorRoles {
    let below = roles;
    let given = if dark { &theme.dark } else { &theme.light };
    for (name, value) in given {
        match (slot(&mut roles, name), value) {
            (Some(Slot::Color(at)), RoleValue::Color(color)) => *at = *color,
            (Some(Slot::Pair(at)), RoleValue::Pair(pair)) => *at = *pair,
            (Some(Slot::Number(at, _, _)), RoleValue::Number(n)) => *at = *n,
            _ => {}
        }
    }
    inherit_unset_roles(&mut roles, given);
    if !bar_chosen_below && !theme.chooses_bar(dark) && roles.panel != below.panel {
        roles.ntp_bar_solid = roles.panel.over(tokens::roles(dark).ntp_bar_solid);
    }
    roles
}

const ROLE_WORDS: usize = 4;
type RoleBits = [u64; ROLE_WORDS];

impl ThemeRoles {
    pub fn chooses_bar(&self, dark: bool) -> bool {
        let given = if dark { &self.dark } else { &self.light };
        let stock = RoleValue::Color(tokens::roles(dark).ntp_bar_solid);
        given
            .iter()
            .any(|(name, value)| name == "ntpBarSolid" && *value != stock)
    }
}

struct Base {
    theme: ThemeRoles,
    palettes: [ColorRoles; 2],
    set: [RoleBits; 2],
}

static BASE: RwLock<Option<Arc<Base>>> = RwLock::new(None);
static REVISION: AtomicU64 = AtomicU64::new(0);
static PANEL_SHADOW_OPACITY: [AtomicU32; 2] = [
    AtomicU32::new(tokens::LIGHT.panel_shadow_opacity.to_bits()),
    AtomicU32::new(tokens::DARK.panel_shadow_opacity.to_bits()),
];

fn usable_theme(theme: Option<ThemeRoles>) -> Option<ThemeRoles> {
    theme
        .map(|t| ThemeRoles { look: None, ..t })
        .filter(|t| !t.dark.is_empty() || !t.light.is_empty())
}

fn role_index(name: &str) -> Option<usize> {
    ROLE_NAMES.iter().position(|role| *role == name)
}

fn has_role(bits: &RoleBits, index: usize) -> bool {
    bits[index / 64] & (1u64 << (index % 64)) != 0
}

fn set_roles(given: &[(String, RoleValue)]) -> RoleBits {
    let mut bits = [0u64; ROLE_WORDS];
    for index in given.iter().filter_map(|(name, _)| role_index(name)) {
        bits[index / 64] |= 1u64 << (index % 64);
    }
    bits
}

fn based_on(theme: ThemeRoles) -> Arc<Base> {
    Arc::new(Base {
        palettes: [themed_roles(false, &theme), themed_roles(true, &theme)],
        set: [set_roles(&theme.light), set_roles(&theme.dark)],
        theme,
    })
}

pub fn set_base_theme(theme: Option<ThemeRoles>) -> bool {
    let theme = usable_theme(theme);
    let mut base = BASE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if base.as_ref().map(|b| &b.theme) == theme.as_ref() {
        return false;
    }
    *base = theme.map(based_on);
    publish_panel_shadow(base.as_deref());
    REVISION.fetch_add(1, Ordering::SeqCst);
    true
}

fn publish_panel_shadow(base: Option<&Base>) {
    for dark in [false, true] {
        let opacity = base.map_or(tokens::roles(dark).panel_shadow_opacity, |base| {
            base.palettes[usize::from(dark)].panel_shadow_opacity
        });
        PANEL_SHADOW_OPACITY[usize::from(dark)].store(opacity.to_bits(), Ordering::Relaxed);
    }
}

pub fn panel_shadow_opacity(dark: bool) -> f32 {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(here) = BASE_HERE.with(|here| here.borrow().last().cloned()) {
        return here.map_or(tokens::roles(dark).panel_shadow_opacity, |base| {
            base.palettes[usize::from(dark)].panel_shadow_opacity
        });
    }
    f32::from_bits(PANEL_SHADOW_OPACITY[usize::from(dark)].load(Ordering::Relaxed))
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static BASE_HERE: std::cell::RefCell<Vec<Option<Arc<Base>>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static REVISION_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
fn bump_revision_here() {
    let _ = REVISION_HERE.try_with(|here| here.set(here.get().wrapping_add(1)));
}

#[cfg(any(test, feature = "test-hooks"))]
#[must_use = "this thread's base theme returns to the shared one when this guard drops"]
pub struct BaseThemeHere {
    depth: usize,
}

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for BaseThemeHere {
    fn drop(&mut self) {
        let _ = BASE_HERE.try_with(|here| here.borrow_mut().truncate(self.depth));
        bump_revision_here();
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn base_theme_here(theme: Option<ThemeRoles>) -> BaseThemeHere {
    let base = usable_theme(theme).map(based_on);
    let depth = BASE_HERE.with(|here| {
        let mut here = here.borrow_mut();
        here.push(base);
        here.len() - 1
    });
    bump_revision_here();
    BaseThemeHere { depth }
}

pub fn bump_revision() {
    REVISION.fetch_add(1, Ordering::SeqCst);
}

#[cfg(any(test, feature = "test-hooks"))]
fn revision_here() -> u64 {
    REVISION_HERE.try_with(std::cell::Cell::get).unwrap_or(0)
}

#[cfg(not(any(test, feature = "test-hooks")))]
fn revision_here() -> u64 {
    0
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static REVISION_PINNED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "test-hooks"))]
#[must_use = "this thread reads the shared revision again when this guard drops"]
pub struct RevisionPinned {
    was: Option<u64>,
}

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for RevisionPinned {
    fn drop(&mut self) {
        let _ = REVISION_PINNED.try_with(|here| here.set(self.was));
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn pin_revision_here() -> RevisionPinned {
    let pinned = REVISION.load(Ordering::SeqCst);
    RevisionPinned {
        was: REVISION_PINNED.with(|here| here.replace(Some(pinned))),
    }
}

fn shared_revision() -> u64 {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(pinned) = REVISION_PINNED.with(std::cell::Cell::get) {
        return pinned;
    }
    REVISION.load(Ordering::SeqCst)
}

pub fn revision() -> u64 {
    shared_revision().wrapping_add(revision_here())
}

pub fn base_roles(dark: bool) -> ColorRoles {
    crate::dev_tokens::overlay_roles(crate::plugin_overlay::over(dark, unlayered_roles(dark)))
}

fn current_base() -> Option<Arc<Base>> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(here) = BASE_HERE.with(|here| here.borrow().last().cloned()) {
        return here;
    }
    BASE.read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn unlayered_roles(dark: bool) -> ColorRoles {
    match current_base() {
        Some(base) => base.palettes[usize::from(dark)],
        None => *tokens::roles(dark),
    }
}

pub fn base_chooses_bar(dark: bool) -> bool {
    current_base().is_some_and(|base| base.theme.chooses_bar(dark))
}

const _: () = assert!(ROLE_NAMES.len() <= ROLE_WORDS * 64);

pub fn themed_role(name: &str) -> bool {
    themed_bits(name, |set, index| {
        has_role(&set[0], index) || has_role(&set[1], index)
    })
}

pub fn themed_role_for(name: &str, dark: bool) -> bool {
    themed_bits(name, |set, index| has_role(&set[usize::from(dark)], index))
}

pub fn themed_color(name: &str, dark: bool) -> Option<RgbaColor> {
    if !themed_role_for(name, dark) {
        return None;
    }
    color_of(&mut base_roles(dark), name)
}

fn themed_bits(name: &str, seen: impl Fn(&[RoleBits; 2], usize) -> bool) -> bool {
    let Some(index) = role_index(name) else {
        return false;
    };
    current_base().is_some_and(|base| seen(&base.set, index))
}

pub const ROLE_NAMES: &[&str] = &[
    "grain",
    "card",
    "cardEdge",
    "divider",
    "textPrimary",
    "textTab",
    "textSecondary",
    "textTertiary",
    "icon",
    "iconDisabled",
    "mark",
    "tabHover",
    "tabPressed",
    "tabSelected",
    "tabSelectedText",
    "tabSelectedBorder",
    "tabSelectedShadow",
    "tabSelectedShadowRadius",
    "pinnedResting",
    "pinnedRestingStroke",
    "pinnedSelectedFill",
    "pinnedSelectedRim",
    "pinnedSelectedOutline",
    "toolbarHover",
    "toolbarPressed",
    "urlPill",
    "panel",
    "panelBorder",
    "panelShadowOpacity",
    "scrim",
    "rowSelected",
    "rowHover",
    "commandBarSelected",
    "commandBarHover",
    "selection",
    "placeholder",
    "chipBorder",
    "chipText",
    "goButton",
    "goButtonHover",
    "goButtonPressed",
    "goButtonIdle",
    "ntpBarSolid",
    "ntpBarBorder",
    "accent",
    "faviconTile",
    "dropZoneFill",
    "popoverFill",
    "popoverTint",
    "popoverBorder",
    "popoverRowPressed",
    "promptFill",
    "promptFillHover",
    "promptFillPressed",
    "toggleOff",
    "tooltipFill",
    "tooltipRing",
    "tooltipText",
    "onPrimary",
    "ringRadioFill",
    "ringRadioBorder",
    "ringRadioOn",
    "hudCloseFill",
    "hudCloseHover",
    "hudCloseBorder",
    "hudCloseGlyph",
    "groupFill",
    "groupBorder",
    "control",
    "controlHover",
    "controlPressed",
    "controlBorder",
    "field",
    "fieldBorder",
    "switchOff",
    "knobBorder",
    "formAccent",
    "formAccentPressed",
    "onAccent",
    "destructive",
    "warning",
    "success",
    "done",
    "searchFlash",
    "badgeFill",
    "chipFill",
    "progressTrack",
    "toastFill",
    "pageCardShadow",
    "pageCardShadowBlur",
    "pageCardShadowY",
    "commandBarPanel",
    "commandBarBorder",
    "commandBarDivider",
    "commandBarText",
    "commandBarSecondaryText",
    "commandBarPlaceholder",
    "commandBarShadowBlur",
    "commandBarShadowY",
    "commandBarSelectedOpacity",
    "commandBarSelectedText",
    "commandBarSelectedSecondaryText",
    "commandBarIconTile",
    "commandBarMaterialTint",
    "commandBarHintKey",
    "pinnedSelectedShadow",
    "pinnedSelectedShadowBlur",
    "pinnedSelectedShadowY",
    "tabSelectedInactive",
    "pinnedSelectedFillInactive",
    "windowControlsDimmed",
    "newTabText",
    "rowChild",
    "groupTitle",
    "popoverShadow",
    "tooltipPlainFill",
    "tooltipPlainText",
    "loadingIndicator",
    "hoverCardTile",
    "dragShadow",
    "dragShadowBlur",
    "peekScrim",
    "peekScrimBorder",
    "smallWindowField",
    "smallWindowFieldHover",
    "splitEmptyFill",
    "switcherFill",
    "switcherText",
    "switcherCard",
    "downloadRowHover",
    "focusRing",
    "mediaControl",
    "ntpCard",
    "ntpCardBorder",
    "ntpText",
    "ntpSecondaryText",
    "selectedPillFill",
    "selectedPillStroke",
    "reportPill",
    "extensionPopupBorder",
    "libraryItem",
    "libraryItemHover",
    "libraryItemOutline",
    "spaceTitle",
];

pub(crate) fn css_color(color: RgbaColor) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let alpha = byte(color.a);
    let rgb = format!(
        "#{:02X}{:02X}{:02X}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    );
    if alpha == 255 {
        rgb
    } else {
        format!("{rgb}{alpha:02X}")
    }
}

fn css_name(role: &str) -> String {
    let mut out = String::from("--ardia-");
    for c in role.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c);
        }
    }
    out
}

pub fn css_roles(roles: &ColorRoles) -> Vec<(String, String)> {
    let mut scratch = *roles;
    let mut out: Vec<(String, String)> = Vec::new();
    for name in ROLE_NAMES {
        let value = match slot(&mut scratch, name) {
            Some(Slot::Color(color)) => css_color(*color),
            Some(Slot::Number(number, _, _)) if number.is_finite() => number.to_string(),
            _ => continue,
        };
        out.push((css_name(name), value));
    }
    out.push((css_name("background"), css_color(roles.card)));
    out.push((css_name("text"), css_color(roles.text_primary)));
    out
}

pub fn plugin_page_css(roles: &ColorRoles) -> String {
    let scheme = if roles.dark { "dark" } else { "light" };
    let fallback = |role: &str, system: &str| format!("var({}, {system})", css_name(role));
    let mut lines = vec![":root {".to_owned(), format!("  color-scheme: {scheme};")];
    lines.extend(
        css_roles(roles)
            .into_iter()
            .map(|(name, value)| format!("  {name}: {value};")),
    );
    lines.push("}".to_owned());
    lines.push("*, *::before, *::after { box-sizing: border-box; }".to_owned());
    lines.push(format!(
        "html, body {{ margin: 0; padding: 0; background: {}; color: {}; }}",
        fallback("background", "Canvas"),
        fallback("text", "CanvasText")
    ));
    lines.push(
        "body { font: 13px/1.4 -apple-system, BlinkMacSystemFont, system-ui, sans-serif; -webkit-font-smoothing: antialiased; }"
            .to_owned(),
    );
    lines.push(format!(
        "a {{ color: {}; }}",
        fallback("accent", "LinkText")
    ));
    lines.push(format!(
        "::selection {{ background: {}; }}",
        fallback("selection", "Highlight")
    ));
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
#[path = "theme_file_tests.rs"]
mod tests;

#[cfg(test)]
mod role_tests {
    use super::*;

    #[test]
    fn a_pinned_revision_holds_on_this_thread_and_lets_go_when_dropped() {
        let pin = pin_revision_here();
        let pinned = revision();
        bump_revision();
        assert_eq!(revision(), pinned);
        drop(pin);
        assert!(revision() > pinned);
    }

    #[test]
    fn the_page_card_and_command_bar_roles_read_from_a_theme_file() {
        let parsed = parse_theme_file(
            "t.json",
            r##"{"dark":{"pageCardShadow":"#00000026","pageCardShadowBlur":8,"pageCardShadowY":1,"commandBarPanel":"#161616","commandBarBorder":"#FFFFFF14"}}"##,
        );
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        let roles = themed_roles(true, &parsed.roles.expect("roles"));
        assert_eq!(
            roles.page_card_shadow,
            RgbaColor::rgba8(0, 0, 0, 38.0 / 255.0)
        );
        assert_eq!(roles.page_card_shadow_blur, 8.0);
        assert_eq!(roles.page_card_shadow_y, 1.0);
        assert_eq!(roles.command_bar_panel, RgbaColor::hex(0x161616));
        assert_eq!(
            roles.command_bar_border,
            RgbaColor::rgba8(255, 255, 255, 20.0 / 255.0)
        );
    }

    #[test]
    fn the_page_card_shadow_numbers_keep_to_their_bounds() {
        let parsed = parse_theme_file(
            "t.json",
            r##"{"light":{"pageCardShadowBlur":24,"pageCardShadowY":-8},"dark":{"pageCardShadowBlur":25,"pageCardShadowY":8.5,"pageCardShadow":3}}"##,
        );
        let roles = parsed.roles.expect("roles");
        assert_eq!(
            roles.light,
            vec![
                ("pageCardShadowBlur".into(), RoleValue::Number(24.0)),
                ("pageCardShadowY".into(), RoleValue::Number(-8.0)),
            ]
        );
        assert!(roles.dark.is_empty());
        assert_eq!(
            parsed.problems,
            vec![
                "t.json: dark.pageCardShadowBlur must be a number from 0 to 24".to_owned(),
                "t.json: dark.pageCardShadowY must be a number from -8 to 8".to_owned(),
                format!("t.json: dark.pageCardShadow must be {COLOR_RULE}"),
            ]
        );
    }

    #[test]
    fn without_a_theme_the_new_roles_are_todays_values() {
        let empty = ThemeRoles::default();
        assert_eq!(themed_roles(true, &empty), tokens::DARK);
        assert_eq!(themed_roles(false, &empty), tokens::LIGHT);
        let _none = base_theme_here(None);
        assert_eq!(
            base_roles(true).command_bar_panel,
            tokens::dia(true).command_bar_panel_background
        );
        assert_eq!(base_roles(false).page_card_shadow, RgbaColor::TRANSPARENT);
    }

    #[test]
    fn plugin_pages_get_the_new_roles_as_css_tokens() {
        let css = plugin_page_css(&tokens::LIGHT);
        assert!(css.contains("  --ardia-page-card-shadow: #00000000;\n"));
        assert!(css.contains("  --ardia-page-card-shadow-blur: 0;\n"));
        assert!(
            css.contains("  --ardia-command-bar-panel: #FEFFFF;\n"),
            "{css}"
        );
    }

    #[test]
    fn themed_role_names_only_what_the_active_theme_sets() {
        let _none = base_theme_here(None);
        assert!(ROLE_NAMES.iter().all(|name| !themed_role(name)));
        let theme = parse_theme_file(
            "t.json",
            r##"{"dark":{"tabSelected":"#FFFFFFD9"},"light":{"pinnedSelectedFill":"#FFFFFF"}}"##,
        )
        .roles;
        let _themed = base_theme_here(theme);
        assert!(themed_role("tabSelected"));
        assert!(themed_role("pinnedSelectedFill"));
        assert!(!themed_role("tabHover"));
        assert!(!themed_role("notARole"));
        assert!(themed_role_for("tabSelected", true));
        assert!(!themed_role_for("tabSelected", false));
        assert!(themed_role_for("pinnedSelectedFill", false));
        assert!(!themed_role_for("pinnedSelectedFill", true));
        assert!(!themed_role_for("notARole", true));
    }

    #[test]
    fn the_space_title_keeps_the_secondary_text_until_a_theme_sets_it() {
        for dark in [false, true] {
            assert_eq!(
                tokens::roles(dark).space_title,
                tokens::roles(dark).text_secondary
            );
        }
        let _none = base_theme_here(None);
        assert_eq!(themed_color("spaceTitle", false), None);
        let theme = parse_theme_file("t.json", r##"{"light":{"spaceTitle":"#00000075"}}"##);
        assert!(theme.problems.is_empty(), "{:?}", theme.problems);
        let _themed = base_theme_here(theme.roles);
        assert_eq!(
            themed_color("spaceTitle", false),
            Some(RgbaColor::hexa(0x00000075))
        );
        assert_eq!(themed_color("spaceTitle", true), None);
    }

    #[test]
    fn library_colours_are_read_only_where_the_theme_sets_them() {
        let names = ["libraryItem", "libraryItemHover", "libraryItemOutline"];
        let _none = base_theme_here(None);
        for name in names {
            assert_eq!(themed_color(name, true), None);
            assert_eq!(themed_color(name, false), None);
        }
        let theme = parse_theme_file(
            "t.json",
            r##"{"light":{"libraryItem":"#00001712","libraryItemHover":"#0000171F","libraryItemOutline":"#00000008","pinnedResting":"#FF0000"}}"##,
        );
        assert!(theme.problems.is_empty(), "{:?}", theme.problems);
        let _themed = base_theme_here(theme.roles);
        assert_eq!(
            themed_color("libraryItem", false),
            Some(RgbaColor::hexa(0x00001712))
        );
        assert_eq!(
            themed_color("libraryItemHover", false),
            Some(RgbaColor::hexa(0x0000171F))
        );
        assert_eq!(
            themed_color("libraryItemOutline", false),
            Some(RgbaColor::hexa(0x00000008))
        );
        for name in names {
            assert_eq!(themed_color(name, true), None, "{name}");
        }
    }

    #[test]
    fn an_inherited_library_colour_is_not_read_as_themed() {
        let theme = parse_theme_file(
            "t.json",
            r##"{"dark":{"pinnedResting":"#FF0000","tabHover":"#00FF00"}}"##,
        );
        let _themed = base_theme_here(theme.roles);
        assert_eq!(themed_color("libraryItem", true), None);
        assert_eq!(themed_color("libraryItemHover", true), None);
        assert_eq!(themed_color("notARole", true), None);
        assert_eq!(themed_color("dragShadowBlur", true), None);
    }

    #[test]
    fn unset_inheriting_roles_follow_the_role_they_come_from() {
        let parsed = parse_theme_file(
            "t.json",
            r##"{"dark":{"tabSelected":"#336699","formAccent":"#FF0000","toolbarHover":"#00FF00","smallWindowFieldHover":"#0000FF"}}"##,
        );
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        let roles = themed_roles(true, &parsed.roles.expect("roles"));
        assert_eq!(roles.tab_selected_inactive, RgbaColor::hex(0x336699));
        assert_eq!(roles.focus_ring, RgbaColor::hex(0xFF0000).with_alpha(0.5));
        assert_eq!(roles.small_window_field_hover, RgbaColor::hex(0x0000FF));
        assert_eq!(
            roles.pinned_selected_fill_inactive,
            tokens::DARK.pinned_selected_fill_inactive
        );
        assert_eq!(roles.library_item, tokens::DARK.library_item);
    }

    #[test]
    fn every_inherited_role_names_two_colour_roles() {
        let mut roles = tokens::DARK;
        for (role, source, alpha) in INHERITED_ROLES {
            assert!(color_of(&mut roles, role).is_some(), "{role}");
            assert!(color_of(&mut roles, source).is_some(), "{source}");
            assert!((0.0..=1.0).contains(alpha));
        }
    }

    #[test]
    fn the_new_shadow_numbers_keep_to_their_bounds() {
        let parsed = parse_theme_file(
            "t.json",
            r##"{"light":{"commandBarShadowBlur":64,"commandBarShadowY":-8,"dragShadowBlur":32},"dark":{"commandBarShadowBlur":65,"commandBarShadowY":33,"dragShadowBlur":-1}}"##,
        );
        let roles = parsed.roles.expect("roles");
        assert_eq!(roles.light.len(), 3);
        assert!(roles.dark.is_empty());
        assert_eq!(
            parsed.problems,
            vec![
                "t.json: dark.commandBarShadowBlur must be a number from 0 to 64".to_owned(),
                "t.json: dark.commandBarShadowY must be a number from -8 to 32".to_owned(),
                "t.json: dark.dragShadowBlur must be a number from 0 to 32".to_owned(),
            ]
        );
        let light = themed_roles(false, &roles);
        assert_eq!(light.command_bar_shadow_blur, 64.0);
        assert_eq!(light.command_bar_shadow_y, -8.0);
        assert_eq!(light.drag_shadow_blur, 32.0);
    }

    #[test]
    fn the_command_bar_selection_and_material_roles_read_from_a_theme_file() {
        let parsed = parse_theme_file(
            "t.json",
            r##"{"dark":{"commandBarSelectedOpacity":0.8,"commandBarSelectedText":"#FFFFFF","commandBarSelectedSecondaryText":"#FFFFFF4D","commandBarIconTile":"#FFFFFF","commandBarMaterialTint":"#161616D9","commandBarHintKey":"#FFFFFF14"},"light":{"commandBarSelectedOpacity":1.5}}"##,
        );
        assert_eq!(
            parsed.problems,
            vec!["t.json: light.commandBarSelectedOpacity must be a number from 0 to 1".to_owned()]
        );
        let roles = parsed.roles.expect("roles");
        let dark = themed_roles(true, &roles);
        assert_eq!(dark.command_bar_selected_opacity, 0.8);
        assert_eq!(dark.command_bar_selected_text, RgbaColor::WHITE);
        assert_eq!(
            dark.command_bar_selected_secondary_text,
            RgbaColor::WHITE.with_alpha(0x4D as f32 / 255.0)
        );
        assert_eq!(dark.command_bar_icon_tile, RgbaColor::WHITE);
        assert!((dark.command_bar_material_tint.a - 0xD9 as f32 / 255.0).abs() < 1e-6);
        assert!((dark.command_bar_hint_key.a - 0x14 as f32 / 255.0).abs() < 1e-6);
        let light = themed_roles(false, &roles);
        assert_eq!(
            light.command_bar_selected_opacity,
            tokens::LIGHT.command_bar_selected_opacity
        );
        assert_eq!(tokens::DARK.command_bar_selected_opacity, 0.56);
        assert_eq!(tokens::LIGHT.command_bar_selected_opacity, 0.3);
    }

    #[test]
    fn the_selected_favourite_shadow_roles_read_from_a_theme_file_within_bounds() {
        for dark in [false, true] {
            let stock = base_roles_for_test(dark);
            assert_eq!(stock.0, RgbaColor::TRANSPARENT);
            assert_eq!((stock.1, stock.2), (0.0, 0.0));
        }
        let parsed = parse_theme_file(
            "t.json",
            r##"{"light":{"pinnedSelectedShadow":"#00000026","pinnedSelectedShadowBlur":4,"pinnedSelectedShadowY":2},"dark":{"pinnedSelectedShadowBlur":25,"pinnedSelectedShadowY":-9}}"##,
        );
        assert_eq!(
            parsed.problems,
            vec![
                "t.json: dark.pinnedSelectedShadowBlur must be a number from 0 to 24".to_owned(),
                "t.json: dark.pinnedSelectedShadowY must be a number from -8 to 8".to_owned(),
            ]
        );
        let roles = parsed.roles.expect("roles");
        let light = themed_roles(false, &roles);
        assert!((light.pinned_selected_shadow.a - 0x26 as f32 / 255.0).abs() < 1e-6);
        assert_eq!(light.pinned_selected_shadow_blur, 4.0);
        assert_eq!(light.pinned_selected_shadow_y, 2.0);
        let dark = themed_roles(true, &roles);
        assert_eq!(dark.pinned_selected_shadow_blur, 0.0);
        assert_eq!(dark.pinned_selected_shadow_y, 0.0);
    }

    fn base_roles_for_test(dark: bool) -> (RgbaColor, f32, f32) {
        let roles = if dark { tokens::DARK } else { tokens::LIGHT };
        (
            roles.pinned_selected_shadow,
            roles.pinned_selected_shadow_blur,
            roles.pinned_selected_shadow_y,
        )
    }

    #[test]
    fn roles_past_the_first_hundred_and_twenty_eight_are_tracked() {
        let last = ROLE_NAMES.len() - 1;
        assert!(last >= 128);
        let name = ROLE_NAMES[last];
        let text = format!(r##"{{"dark":{{"{name}":"#123456"}}}}"##);
        let theme = parse_theme_file("t.json", &text).roles;
        let _themed = base_theme_here(theme);
        assert!(themed_role(name));
        assert!(themed_role_for(name, true));
        assert!(!themed_role_for(name, false));
        assert!(!themed_role(ROLE_NAMES[last - 1]));
    }

    #[test]
    fn panel_shadow_opacity_is_todays_without_a_theme_and_follows_one() {
        {
            let _none = base_theme_here(None);
            assert_eq!(
                panel_shadow_opacity(true),
                tokens::DARK.panel_shadow_opacity
            );
            assert_eq!(
                panel_shadow_opacity(false),
                tokens::LIGHT.panel_shadow_opacity
            );
        }
        let theme = parse_theme_file("t.json", r#"{"dark":{"panelShadowOpacity":0.3}}"#).roles;
        let _themed = base_theme_here(theme);
        assert_eq!(panel_shadow_opacity(true), 0.3);
        assert_eq!(
            panel_shadow_opacity(false),
            tokens::LIGHT.panel_shadow_opacity
        );
    }

    #[test]
    fn every_role_name_has_a_slot_and_fits_the_themed_bits() {
        let mut roles = tokens::DARK;
        assert!(
            ROLE_NAMES
                .iter()
                .all(|name| slot(&mut roles, name).is_some())
        );
        assert!(ROLE_NAMES.len() <= ROLE_WORDS * 64);
    }
}
