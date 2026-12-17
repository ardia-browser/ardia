use crate::motion::Spring;
use crate::theme_look::LookMetrics;
use crate::tokens::ColorRoles;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum TokenSlot {
    SpaceXxs,
    SpaceXs,
    SpaceS,
    SpaceM,
    SpaceMl,
    SpaceL,
    SpaceXl,
    SpaceXxl,
    SpaceXxxl,
    SpaceHuge,
    RadiusHair,
    RadiusBadge,
    RadiusControl,
    RadiusCard,
    RadiusPanel,
    RadiusSheet,
    RadiusToolbar,
    RadiusChrome,
    RadiusPinned,
    RadiusHero,
    TypeBadge,
    TypeTiny,
    TypeCaption,
    TypeSmall,
    TypeBody,
    TypeTitle,
    TypeLarge,
    TypeDisplay,
    TypeHero,
    GlassProfileShare,
    GlassTintLift,
    GlassControlFillShare,
    GlassControlStrength,
    GlassPanelTintShare,
    GlassPanelStrength,
    GlassShadowControlScale,
    GlassShadowPanelScale,
    DurationFastMs,
    DurationBaseMs,
    DurationSlowMs,
    DurationLongMs,
    HoverInMs,
    HoverOutMs,
    PeekInMs,
    ArcDockMs,
    SpringSidebarResponse,
    SpringSidebarDamping,
    SpringSnappyResponse,
    SpringSnappyDamping,
    SpringSmoothResponse,
    SpringSmoothDamping,
    SpringPillResponse,
    SpringPillDamping,
    CardInset,
    WindowCornerRadius,
    ToolbarRegularHeight,
    ToolbarCompactHeight,
    PanelInset,
    PanelRadius,
    PanelRowHeight,
    TabStripCardTop,
    TabStripItemHeight,
    MetricsRowHeight,
    MetricsRowGap,
    MetricsPinnedHeight,
    MetricsSidebarWidth,
    Count,
}

pub const SLOT_COUNT: usize = TokenSlot::Count as usize;

const PX: (f32, f32) = (0.0, 1024.0);
const RADIUS: (f32, f32) = (0.0, 256.0);
const POINTS: (f32, f32) = (4.0, 128.0);
const SHARE: (f32, f32) = (0.0, 1.0);
const SCALE: (f32, f32) = (0.0, 8.0);
const MILLIS: (f32, f32) = (0.0, 10_000.0);
const RESPONSE: (f32, f32) = (0.01, 5.0);
const DAMPING: (f32, f32) = (0.05, 4.0);

const SLOTS: [(TokenSlot, &str, (f32, f32)); SLOT_COUNT] = [
    (TokenSlot::SpaceXxs, "space.xxs", PX),
    (TokenSlot::SpaceXs, "space.xs", PX),
    (TokenSlot::SpaceS, "space.s", PX),
    (TokenSlot::SpaceM, "space.m", PX),
    (TokenSlot::SpaceMl, "space.ml", PX),
    (TokenSlot::SpaceL, "space.l", PX),
    (TokenSlot::SpaceXl, "space.xl", PX),
    (TokenSlot::SpaceXxl, "space.xxl", PX),
    (TokenSlot::SpaceXxxl, "space.xxxl", PX),
    (TokenSlot::SpaceHuge, "space.huge", PX),
    (TokenSlot::RadiusHair, "radius.hair", RADIUS),
    (TokenSlot::RadiusBadge, "radius.badge", RADIUS),
    (TokenSlot::RadiusControl, "radius.control", RADIUS),
    (TokenSlot::RadiusCard, "radius.card", RADIUS),
    (TokenSlot::RadiusPanel, "radius.panel", RADIUS),
    (TokenSlot::RadiusSheet, "radius.sheet", RADIUS),
    (TokenSlot::RadiusToolbar, "radius.toolbar", RADIUS),
    (TokenSlot::RadiusChrome, "radius.chrome", RADIUS),
    (TokenSlot::RadiusPinned, "radius.pinned", RADIUS),
    (TokenSlot::RadiusHero, "radius.hero", RADIUS),
    (TokenSlot::TypeBadge, "type_size.badge", POINTS),
    (TokenSlot::TypeTiny, "type_size.tiny", POINTS),
    (TokenSlot::TypeCaption, "type_size.caption", POINTS),
    (TokenSlot::TypeSmall, "type_size.small", POINTS),
    (TokenSlot::TypeBody, "type_size.body", POINTS),
    (TokenSlot::TypeTitle, "type_size.title", POINTS),
    (TokenSlot::TypeLarge, "type_size.large", POINTS),
    (TokenSlot::TypeDisplay, "type_size.display", POINTS),
    (TokenSlot::TypeHero, "type_size.hero", POINTS),
    (TokenSlot::GlassProfileShare, "glass.profile_share", SHARE),
    (TokenSlot::GlassTintLift, "glass.tint_lift", SHARE),
    (
        TokenSlot::GlassControlFillShare,
        "glass.control_fill_share",
        SHARE,
    ),
    (
        TokenSlot::GlassControlStrength,
        "glass.control_strength",
        SHARE,
    ),
    (
        TokenSlot::GlassPanelTintShare,
        "glass.panel_tint_share",
        SHARE,
    ),
    (TokenSlot::GlassPanelStrength, "glass.panel_strength", SHARE),
    (
        TokenSlot::GlassShadowControlScale,
        "glass.shadow_control_scale",
        SCALE,
    ),
    (
        TokenSlot::GlassShadowPanelScale,
        "glass.shadow_panel_scale",
        SCALE,
    ),
    (TokenSlot::DurationFastMs, "motion.fast_ms", MILLIS),
    (TokenSlot::DurationBaseMs, "motion.base_ms", MILLIS),
    (TokenSlot::DurationSlowMs, "motion.slow_ms", MILLIS),
    (TokenSlot::DurationLongMs, "motion.long_ms", MILLIS),
    (TokenSlot::HoverInMs, "motion.hover_in_ms", MILLIS),
    (TokenSlot::HoverOutMs, "motion.hover_out_ms", MILLIS),
    (TokenSlot::PeekInMs, "motion.peek_in_ms", MILLIS),
    (TokenSlot::ArcDockMs, "motion.arc_dock_ms", MILLIS),
    (
        TokenSlot::SpringSidebarResponse,
        "spring.sidebar_response",
        RESPONSE,
    ),
    (
        TokenSlot::SpringSidebarDamping,
        "spring.sidebar_damping",
        DAMPING,
    ),
    (
        TokenSlot::SpringSnappyResponse,
        "spring.snappy_response",
        RESPONSE,
    ),
    (
        TokenSlot::SpringSnappyDamping,
        "spring.snappy_damping",
        DAMPING,
    ),
    (
        TokenSlot::SpringSmoothResponse,
        "spring.smooth_response",
        RESPONSE,
    ),
    (
        TokenSlot::SpringSmoothDamping,
        "spring.smooth_damping",
        DAMPING,
    ),
    (
        TokenSlot::SpringPillResponse,
        "spring.pill_response",
        RESPONSE,
    ),
    (TokenSlot::SpringPillDamping, "spring.pill_damping", DAMPING),
    (TokenSlot::CardInset, "layout.card_inset", PX),
    (
        TokenSlot::WindowCornerRadius,
        "layout.window_corner_radius",
        RADIUS,
    ),
    (
        TokenSlot::ToolbarRegularHeight,
        "layout.toolbar_regular_height",
        PX,
    ),
    (
        TokenSlot::ToolbarCompactHeight,
        "layout.toolbar_compact_height",
        PX,
    ),
    (TokenSlot::PanelInset, "layout.panel_inset", PX),
    (TokenSlot::PanelRadius, "layout.panel_radius", RADIUS),
    (TokenSlot::PanelRowHeight, "layout.panel_row_height", PX),
    (TokenSlot::TabStripCardTop, "layout.tab_strip_card_top", PX),
    (
        TokenSlot::TabStripItemHeight,
        "layout.tab_strip_item_height",
        PX,
    ),
    (
        TokenSlot::MetricsRowHeight,
        "metrics.row_height",
        (24.0, 56.0),
    ),
    (TokenSlot::MetricsRowGap, "metrics.row_gap", (0.0, 12.0)),
    (
        TokenSlot::MetricsPinnedHeight,
        "metrics.pinned_height",
        (28.0, 72.0),
    ),
    (
        TokenSlot::MetricsSidebarWidth,
        "metrics.sidebar_width",
        (160.0, 400.0),
    ),
];

const ALIASES: [(&str, TokenSlot); 2] = [
    ("window_corner_radius", TokenSlot::WindowCornerRadius),
    ("radius.window_corner_radius", TokenSlot::WindowCornerRadius),
];

impl TokenSlot {
    pub fn all() -> impl Iterator<Item = TokenSlot> {
        SLOTS.iter().map(|(slot, _, _)| *slot)
    }

    pub const fn name(self) -> &'static str {
        SLOTS[self as usize].1
    }

    pub const fn range(self) -> (f32, f32) {
        SLOTS[self as usize].2
    }

    pub fn from_name(name: &str) -> Option<TokenSlot> {
        SLOTS
            .iter()
            .find(|(_, given, _)| *given == name)
            .map(|(slot, _, _)| *slot)
            .or_else(|| {
                ALIASES
                    .iter()
                    .find(|(given, _)| *given == name)
                    .map(|(_, slot)| *slot)
            })
    }
}

#[cfg(debug_assertions)]
mod live {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, RwLock};

    use serde_json::{Map, Number, Value};

    use super::{SLOT_COUNT, TokenSlot};
    use crate::theme_file::{RoleValue, ThemeRoles};
    use crate::tokens::{self, ColorRoles};

    const UNSET: u32 = u32::MAX;

    pub(super) struct Store {
        active: AtomicBool,
        slots: [AtomicU32; SLOT_COUNT],
        colors: RwLock<Option<Arc<ThemeRoles>>>,
    }

    impl Store {
        const fn new() -> Self {
            Store {
                active: AtomicBool::new(false),
                slots: [const { AtomicU32::new(UNSET) }; SLOT_COUNT],
                colors: RwLock::new(None),
            }
        }

        #[inline(always)]
        pub(super) fn value(&self, slot: TokenSlot) -> Option<f32> {
            if !self.active.load(Ordering::Acquire) {
                return None;
            }
            let bits = self.slots[slot as usize].load(Ordering::Relaxed);
            (bits != UNSET).then(|| f32::from_bits(bits))
        }

        fn colors(&self) -> Option<Arc<ThemeRoles>> {
            if !self.active.load(Ordering::Acquire) {
                return None;
            }
            self.colors
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn any_slot(&self) -> bool {
            self.slots
                .iter()
                .any(|slot| slot.load(Ordering::Relaxed) != UNSET)
        }
    }

    #[cfg(not(test))]
    static STORE: Store = Store::new();

    #[cfg(not(test))]
    #[inline(always)]
    pub(super) fn with<R>(read: impl FnOnce(&Store) -> R) -> R {
        read(&STORE)
    }

    #[cfg(test)]
    thread_local! {
        static STORE: Store = const { Store::new() };
    }

    #[cfg(test)]
    pub(super) fn with<R>(read: impl FnOnce(&Store) -> R) -> R {
        STORE.with(read)
    }

    type RoleEdit = (String, Option<RoleValue>);

    #[derive(Default)]
    struct Patch {
        reset: bool,
        roles: usize,
        slots: Vec<(TokenSlot, Option<f32>)>,
        dark: Vec<RoleEdit>,
        light: Vec<RoleEdit>,
    }

    impl Patch {
        fn len(&self) -> usize {
            self.slots.len() + self.roles
        }
    }

    fn camel(name: &str) -> String {
        let mut out = String::with_capacity(name.len());
        let mut upper = false;
        for c in name.chars() {
            if c == '_' {
                upper = true;
            } else if upper {
                out.push(c.to_ascii_uppercase());
                upper = false;
            } else {
                out.push(c);
            }
        }
        out
    }

    fn slot_value(name: &str, value: &Value) -> Result<(TokenSlot, Option<f32>), String> {
        let slot = TokenSlot::from_name(name).ok_or_else(|| format!("{name} isn't a dev token"))?;
        if value.is_null() {
            return Ok((slot, None));
        }
        let (min, max) = slot.range();
        value
            .as_f64()
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v >= min && *v <= max)
            .map(|v| (slot, Some(v)))
            .ok_or_else(|| format!("{name} must be a number from {min} to {max}"))
    }

    fn role_edits(
        at: &str,
        value: &Value,
        modes: &[bool],
        patch: &mut Patch,
    ) -> Result<(), String> {
        let given = value
            .as_object()
            .ok_or_else(|| format!("{at} must be an object of colour roles"))?;
        for (role, value) in given {
            patch.roles += 1;
            let name = camel(role);
            for dark in modes {
                let checked = if value.is_null() {
                    if crate::theme_file::ROLE_NAMES.contains(&name.as_str()) {
                        Ok(None)
                    } else {
                        Err("isn't a colour role".to_owned())
                    }
                } else {
                    let mut scratch = *tokens::roles(*dark);
                    crate::theme_file::checked(&mut scratch, &name, value).map(Some)
                };
                let edit = (
                    name.clone(),
                    checked.map_err(|rule| format!("{at}.{role} {rule}"))?,
                );
                if *dark {
                    patch.dark.push(edit);
                } else {
                    patch.light.push(edit);
                }
            }
        }
        Ok(())
    }

    fn patch_of(doc: &Map<String, Value>) -> Result<Patch, String> {
        let mut patch = Patch::default();
        for (key, value) in doc {
            match key.as_str() {
                "$schema" => {}
                "reset" => {
                    patch.reset = value
                        .as_bool()
                        .ok_or_else(|| "reset must be true or false".to_owned())?;
                }
                "colors" => role_edits(key, value, &[true, false], &mut patch)?,
                "dark" => role_edits(key, value, &[true], &mut patch)?,
                "light" => role_edits(key, value, &[false], &mut patch)?,
                _ => match value.as_object() {
                    Some(group) => {
                        for (leaf, value) in group {
                            patch
                                .slots
                                .push(slot_value(&format!("{key}.{leaf}"), value)?);
                        }
                    }
                    None => patch.slots.push(slot_value(key, value)?),
                },
            }
        }
        Ok(patch)
    }

    fn merged(list: &mut Vec<(String, RoleValue)>, edits: Vec<RoleEdit>) {
        for (name, value) in edits {
            list.retain(|(given, _)| *given != name);
            if let Some(value) = value {
                list.push((name, value));
            }
        }
    }

    pub(super) fn apply_json(text: &str) -> Result<usize, String> {
        let doc: Value =
            serde_json::from_str(text).map_err(|error| format!("isn't valid JSON ({error})"))?;
        let doc = doc
            .as_object()
            .ok_or_else(|| "dev tokens must be a JSON object".to_owned())?;
        let patch = patch_of(doc)?;
        let applied = patch.len();
        let changed = with(|store| {
            let mut colors = store
                .colors
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut changed = false;
            if patch.reset {
                for slot in &store.slots {
                    changed |= slot.swap(UNSET, Ordering::Relaxed) != UNSET;
                }
            }
            for (slot, value) in &patch.slots {
                let bits = value.map_or(UNSET, f32::to_bits);
                changed |= store.slots[*slot as usize].swap(bits, Ordering::Relaxed) != bits;
            }
            let mut roles = match (&*colors, patch.reset) {
                (Some(roles), false) => ThemeRoles::clone(roles),
                _ => ThemeRoles::default(),
            };
            merged(&mut roles.dark, patch.dark);
            merged(&mut roles.light, patch.light);
            let roles =
                (!roles.dark.is_empty() || !roles.light.is_empty()).then(|| Arc::new(roles));
            changed |= colors.as_deref() != roles.as_deref();
            *colors = roles;
            let active = colors.is_some() || store.any_slot();
            changed |= store.active.swap(active, Ordering::AcqRel) != active;
            changed
        });
        if changed {
            crate::theme_file::bump_revision();
        }
        Ok(applied)
    }

    pub(super) fn reset() {
        let was_active = with(|store| {
            let mut colors = store
                .colors
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for slot in &store.slots {
                slot.store(UNSET, Ordering::Relaxed);
            }
            *colors = None;
            store.active.swap(false, Ordering::AcqRel)
        });
        if was_active {
            crate::theme_file::bump_revision();
        }
    }

    fn number(value: f32) -> Value {
        if value.fract() == 0.0 && value.abs() < 1e9 {
            return Value::from(value as i64);
        }
        value
            .to_string()
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map_or(Value::Null, Value::Number)
    }

    fn role_json(value: &RoleValue) -> Value {
        match value {
            RoleValue::Color(color) => Value::String(crate::theme_file::css_color(*color)),
            RoleValue::Pair(pair) => Value::Array(
                pair.iter()
                    .map(|color| Value::String(crate::theme_file::css_color(*color)))
                    .collect(),
            ),
            RoleValue::Number(n) => number(*n),
        }
    }

    pub(super) fn snapshot_json() -> String {
        let mut out = Map::new();
        with(|store| {
            for slot in TokenSlot::all() {
                if let Some(value) = store.value(slot) {
                    out.insert(slot.name().to_owned(), number(value));
                }
            }
            if let Some(roles) = store.colors() {
                for (mode, list) in [("dark", &roles.dark), ("light", &roles.light)] {
                    if !list.is_empty() {
                        let map = list
                            .iter()
                            .map(|(name, value)| (name.clone(), role_json(value)))
                            .collect();
                        out.insert(mode.to_owned(), Value::Object(map));
                    }
                }
            }
        });
        Value::Object(out).to_string()
    }

    pub(super) fn overlay_roles(roles: ColorRoles) -> ColorRoles {
        match with(Store::colors) {
            Some(theme) => crate::theme_file::layered_over(
                roles,
                roles.dark,
                &theme,
                crate::theme_file::base_chooses_bar(roles.dark),
            ),
            None => roles,
        }
    }
}

#[cfg(debug_assertions)]
#[inline(always)]
pub fn value(slot: TokenSlot) -> Option<f32> {
    live::with(|store| store.value(slot))
}

#[cfg(not(debug_assertions))]
#[inline(always)]
pub const fn value(_: TokenSlot) -> Option<f32> {
    None
}

#[inline(always)]
pub fn f32_or(slot: TokenSlot, default: f32) -> f32 {
    match value(slot) {
        Some(value) => value,
        None => default,
    }
}

#[inline(always)]
pub fn duration_ms_or(slot: TokenSlot, default_ms: u64) -> u64 {
    match value(slot) {
        Some(value) => value.round() as u64,
        None => default_ms,
    }
}

#[inline(always)]
pub fn spring_or(response_slot: TokenSlot, damping_slot: TokenSlot, default: Spring) -> Spring {
    match (value(response_slot), value(damping_slot)) {
        (None, None) => default,
        (response, damping) => Spring::new(
            response.map_or(default.response, f64::from),
            damping.map_or(default.damping_ratio, f64::from),
        ),
    }
}

#[inline(always)]
pub fn metrics_over(themed: Option<LookMetrics>) -> Option<LookMetrics> {
    let given = [
        value(TokenSlot::MetricsRowHeight),
        value(TokenSlot::MetricsRowGap),
        value(TokenSlot::MetricsPinnedHeight),
    ];
    if given.iter().all(Option::is_none) {
        return themed;
    }
    let base = themed.unwrap_or(LookMetrics {
        row_height: crate::theme_look::ROW_HEIGHT,
        row_gap: crate::theme_look::ROW_GAP,
        pinned_height: crate::theme_look::PINNED_HEIGHT,
    });
    Some(LookMetrics {
        row_height: given[0].unwrap_or(base.row_height),
        row_gap: given[1].unwrap_or(base.row_gap),
        pinned_height: given[2].unwrap_or(base.pinned_height),
    })
}

#[cfg(debug_assertions)]
pub fn apply_json(text: &str) -> Result<usize, String> {
    live::apply_json(text)
}

#[cfg(not(debug_assertions))]
pub fn apply_json(_: &str) -> Result<usize, String> {
    Err("dev tokens are only available in debug builds".to_owned())
}

#[cfg(debug_assertions)]
pub fn reset() {
    live::reset();
}

#[cfg(not(debug_assertions))]
#[inline(always)]
pub fn reset() {}

#[cfg(debug_assertions)]
pub fn snapshot_json() -> String {
    live::snapshot_json()
}

#[cfg(not(debug_assertions))]
pub fn snapshot_json() -> String {
    "{}".to_owned()
}

#[cfg(debug_assertions)]
#[inline(always)]
pub fn overlay_roles(roles: ColorRoles) -> ColorRoles {
    live::overlay_roles(roles)
}

#[cfg(not(debug_assertions))]
#[inline(always)]
pub fn overlay_roles(roles: ColorRoles) -> ColorRoles {
    roles
}

#[cfg(test)]
#[path = "dev_tokens_tests.rs"]
mod tests;
