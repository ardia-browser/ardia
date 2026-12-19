use super::*;

fn is_family(text: &str) -> bool {
    let n = text.chars().count();
    (1..=64).contains(&n)
        && !text.starts_with(char::is_whitespace)
        && !text.ends_with(char::is_whitespace)
}

fn is_symbol(text: &str) -> bool {
    !text.is_empty()
        && text.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn number(value: &Value, min: f32, max: f32) -> Option<f32> {
    value
        .as_f64()
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && *v >= min && *v <= max)
}

fn size_range(size: f32) -> (f32, f32) {
    ((size * 0.75).round(), (size * 1.6).round())
}

fn number_rule(min: f32, max: f32) -> String {
    format!("must be a number from {min} to {max}")
}

fn unknown(path: &str, key: &str, noun: &str, keys: &[&str]) -> String {
    format!("{path}.{key} isn't a {noun} key ({})", keys.join(", "))
}

fn quoted(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn parse_type(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = ["family", "mono", "scale", "sizes", "weights"];
    let mut scale = 1.0;
    let mut sizes = look.sizes;
    for (key, value) in block {
        let at = format!("{path}.{key}");
        match key.as_str() {
            "family" | "mono" => match value.as_str().filter(|t| is_family(t)) {
                Some(family) if key == "family" => look.family = Some(family.to_owned()),
                Some(family) => look.mono = family.to_owned(),
                None => report(format!(
                    "{at} must be a font family name (1 to 64 characters, no space at either end)"
                )),
            },
            "scale" => match number(value, 0.85, 1.3) {
                Some(v) => scale = v,
                None => report(format!("{at} {}", number_rule(0.85, 1.3))),
            },
            "sizes" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = TYPE_SIZES.iter().map(|(n, _)| *n).collect();
                for (name, v) in given {
                    match TYPE_SIZES.iter().position(|(n, _)| n == name) {
                        None => report(unknown(&at, name, "text size", &names)),
                        Some(index) => {
                            let (min, max) = size_range(TYPE_SIZES[index].1.base_points());
                            match number(v, min, max) {
                                Some(v) => sizes[index] = v,
                                None => report(format!("{at}.{name} {}", number_rule(min, max))),
                            }
                        }
                    }
                }
            }
            "weights" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = WEIGHTS.iter().map(|(n, _)| *n).collect();
                for (name, v) in given {
                    match WEIGHTS.iter().position(|(n, _)| n == name) {
                        None => report(unknown(&at, name, "weight", &names)),
                        Some(index) => {
                            let weight = match v {
                                Value::Number(n) => n.to_string(),
                                Value::String(s) => s.clone(),
                                _ => String::new(),
                            };
                            if FONT_WEIGHTS.contains(&weight.as_str()) {
                                look.weights[index] = weight;
                            } else {
                                report(format!(
                                    "{at}.{name} must be a weight from \"100\" to \"900\" in steps of 100"
                                ));
                            }
                        }
                    }
                }
            }
            _ => report(unknown(path, key, "type", &keys)),
        }
    }
    look.sizes = sizes.map(|size| (size * scale * 100.0).round() / 100.0);
}

fn parse_metrics(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = [
        "rowHeight",
        "rowGap",
        "pinnedHeight",
        "sidebarWidth",
        "windowControlsX",
        "radius",
        "sidebarInset",
        "rowFavicon",
        "rowTitleGap",
        "fieldHeight",
        "pinnedGap",
        "pinnedFavicon",
        "pinnedMinWidth",
        "fieldTextLeft",
        "fieldGap",
        "commandBar",
        "headerButtons",
        "profileDock",
        "peek",
        "splitView",
        "tooltip",
        "findBar",
        "smallWindow",
        "hoverCard",
        "tabSwitcher",
        "sidebarText",
    ];
    for (key, value) in block {
        let at = format!("{path}.{key}");
        let set = |min: f32, max: f32, report: &mut dyn FnMut(String)| -> Option<f32> {
            let got = number(value, min, max);
            if got.is_none() {
                report(format!("{at} {}", number_rule(min, max)));
            }
            got
        };
        match key.as_str() {
            "rowHeight" => {
                if let Some(v) = set(24.0, 56.0, report) {
                    look.metrics.row_height = v;
                }
            }
            "rowGap" => {
                if let Some(v) = set(0.0, 12.0, report) {
                    look.metrics.row_gap = v;
                }
            }
            "pinnedHeight" => {
                if let Some(v) = set(28.0, 72.0, report) {
                    look.metrics.pinned_height = v;
                }
            }
            "sidebarWidth" => {
                if let Some(v) = set(160.0, 400.0, report) {
                    look.sidebar_width = Some(v);
                }
            }
            "windowControlsX" => {
                let (min, max) = WINDOW_CONTROLS_X_RANGE;
                if let Some(v) = set(min, max, report) {
                    look.window_controls_x = Some(v);
                }
            }
            named if METRIC_BLOCKS.contains(&named) => {
                parse_metric_block(&at, named, value, look, report);
            }
            "radius" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = RADII
                    .iter()
                    .map(|(n, _, _)| *n)
                    .chain([PAGE_CARD, FLOATING])
                    .collect();
                for (name, v) in given {
                    if name == FLOATING {
                        tune(&format!("{at}.{name}"), RADIUS, name, v, look, report);
                        continue;
                    }
                    if name == PAGE_CARD {
                        match number(v, 0.0, PAGE_CARD_RADIUS_MAX) {
                            Some(v) => look.page_card_radius = Some(v),
                            None => report(format!(
                                "{at}.{name} {}",
                                number_rule(0.0, PAGE_CARD_RADIUS_MAX)
                            )),
                        }
                        continue;
                    }
                    match RADII.iter().find(|(n, _, _)| n == name) {
                        None => report(unknown(&at, name, "radius", &names)),
                        Some((_, _, max)) => match number(v, 0.0, *max) {
                            Some(v) => {
                                look.radii.insert(name.clone(), v);
                            }
                            None => report(format!("{at}.{name} {}", number_rule(0.0, *max))),
                        },
                    }
                }
            }
            single if find_rule(None, single).is_some() => {
                tune(&at, None, single, value, look, report);
            }
            _ => report(unknown(path, key, "metrics", &keys)),
        }
    }
}

fn find_rule(block: Option<&str>, key: &str) -> Option<&'static MetricRule> {
    METRIC_RULES
        .iter()
        .find(|rule| rule.block == block && rule.key == key)
}

fn tune(
    at: &str,
    block: Option<&str>,
    key: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(rule) = find_rule(block, key) else {
        return;
    };
    match number(value, rule.min, rule.max) {
        Some(v) => look.tuned[rule.metric as usize] = Some(v),
        None => report(format!("{at} {}", number_rule(rule.min, rule.max))),
    }
}

fn parse_metric_block(
    at: &str,
    block: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(given) = value.as_object() else {
        report(format!("{at} must be an object"));
        return;
    };
    let names: Vec<&str> = METRIC_RULES
        .iter()
        .filter(|rule| rule.block == Some(block))
        .map(|rule| rule.key)
        .collect();
    for (key, v) in given {
        if find_rule(Some(block), key).is_some() {
            tune(&format!("{at}.{key}"), Some(block), key, v, look, report);
        } else {
            report(unknown(at, key, block, &names));
        }
    }
}

fn parse_layout(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = [
        "hide",
        "addressField",
        "newTab",
        "profileSwitcher",
        "footerNewButton",
        "profileTitle",
        "fieldControls",
        "closeButton",
        "searchGlyph",
        "navGlyph",
        "pinnedRows",
        "commandBarHint",
        "openTabLabel",
        "pointerCursor",
        "fieldHost",
        "spaceDivider",
        "spaceIcon",
        "darkChrome",
        "spacePalette",
        "windowMaterial",
        "spaceTint",
        "tabTooltip",
        "migrationBanner",
        "toolbarSwipe",
    ];
    let places = PLACES.join(", ");
    for (key, value) in block {
        let at = format!("{path}.{key}");
        match key.as_str() {
            "profileSwitcher" => match value.as_str() {
                Some("dots") => look.layout.profile_switcher = ProfileSwitcher::Dots,
                Some("icons") => look.layout.profile_switcher = ProfileSwitcher::Icons,
                _ => report(format!("{at} must be one of dots, icons")),
            },
            "footerNewButton" => match value.as_bool() {
                Some(on) => look.layout.footer_new_button = on,
                None => report(format!("{at} must be true or false")),
            },
            "profileTitle" => choose(&at, value, &mut look.layout.profile_title, report),
            "fieldControls" => choose(&at, value, &mut look.layout.field_controls, report),
            "closeButton" => choose(&at, value, &mut look.layout.tab_close_button, report),
            "searchGlyph" => match value.as_bool() {
                Some(on) => look.layout.search_glyph = on,
                None => report(format!("{at} must be true or false")),
            },
            "navGlyph" => choose(&at, value, &mut look.layout.nav_glyph, report),
            "pinnedRows" => choose(&at, value, &mut look.layout.pinned_rows, report),
            "commandBarHint" => choose(&at, value, &mut look.layout.command_bar_hint, report),
            "openTabLabel" => choose(&at, value, &mut look.layout.open_tab_label, report),
            "fieldHost" => choose(&at, value, &mut look.layout.field_host, report),
            "spaceDivider" => choose(&at, value, &mut look.layout.space_divider, report),
            "spaceIcon" => choose(&at, value, &mut look.layout.space_icon, report),
            "darkChrome" => choose(&at, value, &mut look.layout.dark_chrome, report),
            "spacePalette" => choose(&at, value, &mut look.layout.space_palette, report),
            "windowMaterial" => choose(&at, value, &mut look.layout.window_material, report),
            "spaceTint" => choose(&at, value, &mut look.layout.space_tint, report),
            "tabTooltip" => choose(&at, value, &mut look.layout.tab_tooltip, report),
            "toolbarSwipe" => choose(&at, value, &mut look.layout.toolbar_swipe, report),
            "migrationBanner" => match value {
                Value::Bool(false) => {
                    look.layout.migration_banner = false;
                    look.migration_banner = None;
                }
                Value::Object(fields) => match MigrationBanner::parse(fields) {
                    Ok(banner) => {
                        look.layout.migration_banner = true;
                        look.migration_banner = Some(banner);
                    }
                    Err(problem) => report(format!("{at}.{problem}")),
                },
                _ => report(format!("{at} must be false or an object")),
            },
            "pointerCursor" => match value.as_bool() {
                Some(true) => look.layout.cursor = ControlCursor::Pointer,
                Some(false) => look.layout.cursor = ControlCursor::Arrow,
                None => report(format!("{at} must be true or false")),
            },
            "hide" => {
                let Some(parts) = value.as_array() else {
                    report(format!(
                        "{at} must be a list of parts ({})",
                        CHROME_PARTS.join(", ")
                    ));
                    continue;
                };
                look.hidden.clear();
                for part in parts {
                    match part.as_str().filter(|p| CHROME_PARTS.contains(p)) {
                        Some(part) => {
                            if part == "scrollBar" {
                                look.layout.scroll_bar = ScrollBar::Hidden;
                            }
                            look.hidden.push(part.to_owned());
                        }
                        None => report(format!(
                            "{at} has {}, which isn't a part ({})",
                            quoted(part),
                            CHROME_PARTS.join(", ")
                        )),
                    }
                }
            }
            "addressField" | "newTab" => match value.as_str().filter(|p| PLACES.contains(p)) {
                Some(place) if key == "addressField" => {
                    look.address_field_bottom = place == "bottom"
                }
                Some(place) => look.new_tab = Some(place.to_owned()),
                None => report(format!("{at} must be one of {places}")),
            },
            _ => report(unknown(path, key, "layout", &keys)),
        }
    }
}

fn parse_icons(path: &str, value: &Value, look: &mut ThemeLook, report: &mut dyn FnMut(String)) {
    let Some(given) = value.as_object() else {
        report(format!("{path} must be an object of SF Symbol names"));
        return;
    };
    for (name, replacement) in given {
        if !is_symbol(name) {
            report(format!(
                "{path} has {}, which isn't an SF Symbol name (lowercase letters, digits and dots)",
                quoted(&Value::String(name.clone()))
            ));
        } else if let Some(replacement) = replacement.as_str().filter(|r| is_symbol(r)) {
            look.icons.insert(name.clone(), replacement.to_owned());
        } else {
            report(format!(
                "{path}.{name} must be an SF Symbol name (lowercase letters, digits and dots)"
            ));
        }
    }
}

fn parse_space_presets(
    path: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(list) = value.as_array() else {
        report(format!("{path} must be a list of {{name, color}} objects"));
        return;
    };
    if list.len() > MAX_SPACE_PRESETS {
        report(format!(
            "{path} has {} entries; the first {MAX_SPACE_PRESETS} are used",
            list.len()
        ));
    }
    let unit = |entry: &Map<String, Value>, key: &str, at: &str, report: &mut dyn FnMut(String)| {
        let value = entry.get(key)?;
        match value.as_f64().filter(|v| (0.0..=1.0).contains(v)) {
            Some(v) => Some(v),
            None => {
                report(format!("{at}.{key} must be a number from 0 to 1"));
                None
            }
        }
    };
    for (index, item) in list.iter().take(MAX_SPACE_PRESETS).enumerate() {
        let at = format!("{path}[{index}]");
        let Some(entry) = item.as_object() else {
            report(format!("{at} must be an object with name and color"));
            continue;
        };
        if let Some(extra) = entry
            .keys()
            .find(|k| !matches!(k.as_str(), "name" | "color" | "intensity" | "grain"))
        {
            report(format!("{at} has an unknown key {extra}"));
        }
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| SPACE_PRESET_NAME.contains(&n.chars().count()));
        let color = entry
            .get("color")
            .and_then(Value::as_str)
            .and_then(crate::color::RgbaColor::parse_hex_rgb);
        let intensity = unit(entry, "intensity", &at, report);
        let grain = unit(entry, "grain", &at, report);
        match (name, color) {
            (Some(name), Some(color)) => look.space_presets.push(SpacePreset {
                name: name.to_owned(),
                color,
                intensity,
                grain,
            }),
            (None, _) => report(format!("{at}.name must be 1 to 24 characters")),
            (_, None) => report(format!("{at}.color must be a #RRGGBB colour")),
        }
    }
}

fn parse_space_defaults(
    path: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(block) = value.as_object() else {
        report(format!("{path} must be an object with intensity and grain"));
        return;
    };
    let mut defaults = SpaceDefaults::default();
    for (key, value) in block {
        let slot = match key.as_str() {
            "intensity" => &mut defaults.intensity,
            "grain" => &mut defaults.grain,
            _ => {
                report(format!("{path} has an unknown key {key}"));
                continue;
            }
        };
        match value.as_f64().filter(|v| (0.0..=1.0).contains(v)) {
            Some(v) => *slot = Some(v),
            None => report(format!("{path}.{key} must be a number from 0 to 1")),
        }
    }
    if defaults != SpaceDefaults::default() {
        look.space_defaults = Some(defaults);
    }
}
pub fn parse_look(
    file: &str,
    doc: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Option<ThemeLook> {
    let mut look = ThemeLook::default();
    apply_look(&mut look, doc, |problem| {
        problems.push(format!("{file}: {problem}"))
    });
    (look != ThemeLook::default()).then_some(look)
}

pub(crate) fn apply_look(
    look: &mut ThemeLook,
    doc: &Map<String, Value>,
    mut report: impl FnMut(String),
) {
    for key in LOOK_KEYS {
        let Some(value) = doc.get(key) else {
            continue;
        };
        if key == "icons" {
            parse_icons(key, value, look, &mut report);
            continue;
        }
        if key == "spacePresets" {
            parse_space_presets(key, value, look, &mut report);
            continue;
        }
        if key == "spaceDefaults" {
            parse_space_defaults(key, value, look, &mut report);
            continue;
        }
        let Some(block) = value.as_object() else {
            report(format!("{key} must be an object"));
            continue;
        };
        match key {
            "type" => parse_type(key, block, look, &mut report),
            "metrics" => parse_metrics(key, block, look, &mut report),
            _ => parse_layout(key, block, look, &mut report),
        }
    }
}

fn choose<T: Choice>(at: &str, value: &Value, slot: &mut T, report: &mut dyn FnMut(String)) {
    let [(off, _), (on, _)] = T::NAMES;
    match T::NAMES
        .iter()
        .find(|(name, _)| value.as_str() == Some(*name))
    {
        Some((_, choice)) => *slot = *choice,
        None => report(format!("{at} must be one of {off}, {on}")),
    }
}
