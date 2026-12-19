use super::*;

fn entry_field(
    item: &Map<String, Value>,
    key: &str,
    where_: &str,
    problems: &mut Vec<String>,
) -> String {
    match item.get(key).and_then(Value::as_str) {
        Some(path) if valid_entry(path) => path.to_owned(),
        _ => {
            problems.push(format!(
                "{where_}.{key} must be a relative .ts, .tsx, .js or .jsx path inside the plugin"
            ));
            String::new()
        }
    }
}

fn export_field(item: &Map<String, Value>, where_: &str, problems: &mut Vec<String>) -> String {
    match item.get("export") {
        None => "default".into(),
        Some(Value::String(name))
            if ardia_shell::host_module::is_identifier(name) || name == "default" =>
        {
            name.clone()
        }
        Some(_) => {
            problems.push(format!("{where_}.export must be a JavaScript export name"));
            "default".into()
        }
    }
}

pub(super) fn read_docks(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<DockDecl> {
    object_list(contributes, "docks", MAX_DOCKS, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let at = format!("contributes.docks[{index}]");
            let before = problems.len();
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            if !valid_panel_id(id) {
                problems.push(format!("{at}.id must be 1 to 128 bytes with no spaces"));
            }
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if title.is_empty() || !clean_text(title, MAX_PANEL_TITLE_BYTES) {
                problems.push(format!("{at}.title must be 1 to 256 bytes"));
            }
            let edge = item
                .get("edge")
                .and_then(Value::as_str)
                .and_then(DockEdge::parse);
            if edge.is_none() {
                problems.push(format!("{at}.edge must be left, right, top or bottom"));
            }
            let view = entry_field(item, "view", &at, problems);
            let export = export_field(item, &at, problems);
            (problems.len() == before).then(|| DockDecl {
                id: id.to_owned(),
                title: title.to_owned(),
                edge: edge.unwrap_or(DockEdge::Right),
                view,
                export,
            })
        })
        .collect()
}

pub(super) fn read_slots(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<SlotDecl> {
    object_list(contributes, "slots", MAX_SLOTS, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let at = format!("contributes.slots[{index}]");
            let before = problems.len();
            let slot = item
                .get("slot")
                .and_then(Value::as_str)
                .and_then(SlotId::parse);
            if slot.is_none() {
                problems.push(format!(
                    "{at}.slot must name a chrome slot like sidebar.footer"
                ));
            }
            let key = match slot_key(slot, item.get("key")) {
                Ok(key) => key,
                Err(error) => {
                    problems.push(format!("{at}.{error}"));
                    None
                }
            };
            let mode = match item.get("mode") {
                None => Some(Composition::Append),
                Some(value) => value.as_str().and_then(Composition::parse),
            };
            if mode.is_none() {
                problems.push(format!(
                    "{at}.mode must be prepend, append, wrap or replace"
                ));
            }
            let priority = match item.get("priority") {
                None => Some(0),
                Some(value) => value
                    .as_i64()
                    .filter(|n| (-1000..=1000).contains(n))
                    .map(|n| n as i32),
            };
            if priority.is_none() {
                problems.push(format!(
                    "{at}.priority must be a whole number from -1000 to 1000"
                ));
            }
            let view = entry_field(item, "view", &at, problems);
            let export = export_field(item, &at, problems);
            (problems.len() == before).then(|| SlotDecl {
                key,
                slot: slot.unwrap_or(SlotId::SidebarFooter),
                mode: mode.unwrap_or(Composition::Append),
                view,
                export,
                priority: priority.unwrap_or(0),
            })
        })
        .collect()
}

pub(super) fn read_shortcuts(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<ShortcutDecl> {
    object_list(contributes, "shortcuts", MAX_SHORTCUTS, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let at = format!("contributes.shortcuts[{index}]");
            let command = item.get("command").and_then(Value::as_str).unwrap_or_default();
            let keys = item.get("keys").and_then(Value::as_str).unwrap_or_default();
            if !valid_command(command) {
                problems.push(format!("{at}.command must be a command id"));
                return None;
            }
            match ardia_ui::keybindings::plugins::parse_sequence(keys) {
                Ok(strokes) if ardia_ui::keybindings::plugins::chord_starts_with_modifier(&strokes) => {}
                _ => {
                    problems.push(format!(
                        "{at}.keys must be a key chord starting with Cmd, Ctrl, Alt or a function key"
                    ));
                    return None;
                }
            }
            let when = match item.get("when") {
                None => None,
                Some(Value::String(when)) if clean_text(when, 1024) => Some(when.clone()),
                Some(_) => {
                    problems.push(format!("{at}.when must be a when-clause"));
                    return None;
                }
            };
            Some(ShortcutDecl {
                command: command.to_owned(),
                keys: keys.to_owned(),
                when,
            })
        })
        .collect()
}

pub(super) fn split_theme_files(
    contributes: &Map<String, Value>,
) -> (Map<String, Value>, Map<String, Value>) {
    let mut contributed = contributes.clone();
    let mut files = Map::new();
    if let Some(Value::Array(items)) = contributes.get("themes") {
        let (theme_files, overlays): (Vec<Value>, Vec<Value>) = items
            .iter()
            .cloned()
            .partition(|item| item.get("path").is_some());
        if !theme_files.is_empty() {
            files.insert("themes".into(), Value::Array(theme_files));
            if overlays.is_empty() {
                contributed.remove("themes");
            } else {
                contributed.insert("themes".into(), Value::Array(overlays));
            }
        }
    }
    (contributed, files)
}

fn valid_theme_id(id: &str) -> bool {
    id.len() <= MAX_THEME_ID_BYTES && valid_id(id)
}

pub(super) fn read_themes(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<ThemeDecl> {
    let themes: Vec<ThemeDecl> = object_list(contributes, "themes", MAX_THEMES, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let at = format!("contributes.themes[{index}]");
            let before = problems.len();
            for key in item.keys() {
                if !["id", "title", "path", "default"].contains(&key.as_str()) {
                    problems.push(format!("{at}.{key} isn't a theme field"));
                }
            }
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            if !valid_theme_id(id) {
                problems.push(format!(
                    "{at}.id must be 1 to {MAX_THEME_ID_BYTES} lowercase letters, digits and dashes"
                ));
            }
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if title.is_empty() || !clean_text(title, MAX_THEME_TITLE_BYTES) {
                problems.push(format!(
                    "{at}.title must be 1 to {MAX_THEME_TITLE_BYTES} bytes"
                ));
            }
            let path = item.get("path").and_then(Value::as_str).unwrap_or_default();
            if !valid_theme_path(path) {
                problems.push(format!(
                    "{at}.path must be a relative .json path inside the plugin, like themes/dusk.json"
                ));
            }
            let default = match item.get("default") {
                None | Some(Value::Bool(false)) => false,
                Some(Value::Bool(true)) => true,
                Some(_) => {
                    problems.push(format!("{at}.default must be true or false"));
                    false
                }
            };
            (problems.len() == before).then(|| ThemeDecl {
                id: id.to_owned(),
                title: title.to_owned(),
                path: path.to_owned(),
                default,
            })
        })
        .collect();
    if themes.iter().filter(|theme| theme.default).count() > 1 {
        problems.push("only one of contributes.themes may be the default".into());
    }
    let mut ids: Vec<&str> = themes.iter().map(|theme| theme.id.as_str()).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        problems.push("contributes.themes ids must be different".into());
    }
    themes
}

pub(super) fn read_settings(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<SettingDecl> {
    read_setting_map(
        contributes.get("settings"),
        "contributes.settings",
        problems,
    )
}

fn read_setting_map(
    given: Option<&Value>,
    at: &str,
    problems: &mut Vec<String>,
) -> Vec<SettingDecl> {
    let given = match given {
        None => return Vec::new(),
        Some(Value::Object(given)) if given.len() <= MAX_SETTINGS => given,
        Some(_) => {
            problems.push(format!(
                "{at} must be an object of at most {MAX_SETTINGS} Ardia settings"
            ));
            return Vec::new();
        }
    };
    let mut probe = ardia_state::settings::Settings::default();
    given
        .iter()
        .filter_map(|(key, value)| {
            if !SETTING_KEYS.contains(&key.as_str()) {
                problems.push(format!(
                    "{at}.{key} isn't a setting a plugin may change ({})",
                    SETTING_KEYS.join(", ")
                ));
                return None;
            }
            let sized = value.to_string().len() <= MAX_SETTING_VALUE_BYTES;
            if !sized || probe.set(key, value).is_err() {
                problems.push(format!("{at}.{key} isn't a value Ardia accepts for it"));
                return None;
            }
            Some(SettingDecl {
                key: key.clone(),
                value: value.clone(),
            })
        })
        .collect()
}

pub fn valid_option_id(id: &str) -> bool {
    id.len() <= MAX_OPTION_ID_BYTES && valid_id(id)
}

const OPTION_FIELDS: [&str; 6] = ["id", "title", "description", "default", "theme", "settings"];

fn read_option(
    at: &str,
    item: &Map<String, Value>,
    has_themes: bool,
    problems: &mut Vec<String>,
) -> Option<OptionDecl> {
    let before = problems.len();
    for key in item.keys() {
        if !OPTION_FIELDS.contains(&key.as_str()) {
            problems.push(format!("{at}.{key} isn't an option field"));
        }
    }
    let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
    if !valid_option_id(id) {
        problems.push(format!(
            "{at}.id must be 1 to {MAX_OPTION_ID_BYTES} lowercase letters, digits and dashes"
        ));
    }
    let title = item
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if title.is_empty() || !clean_text(title, MAX_OPTION_TITLE_BYTES) {
        problems.push(format!(
            "{at}.title must be 1 to {MAX_OPTION_TITLE_BYTES} bytes"
        ));
    }
    let description = match item.get("description") {
        None => "",
        Some(Value::String(text)) if clean_text(text, MAX_OPTION_DESCRIPTION_BYTES) => text,
        Some(_) => {
            problems.push(format!(
                "{at}.description must be at most {MAX_OPTION_DESCRIPTION_BYTES} bytes on one line"
            ));
            ""
        }
    };
    let default = match item.get("default") {
        None | Some(Value::Bool(true)) => true,
        Some(Value::Bool(false)) => false,
        Some(_) => {
            problems.push(format!("{at}.default must be true or false"));
            true
        }
    };
    let theme = match item.get("theme") {
        None => None,
        Some(Value::String(path)) if valid_theme_path(path) => Some(path.clone()),
        Some(_) => {
            problems.push(format!(
                "{at}.theme must be a relative .json path inside the plugin, like themes/compact.json"
            ));
            None
        }
    };
    if theme.is_some() && !has_themes {
        problems.push(format!(
            "{at}.theme needs a theme in contributes.themes to change"
        ));
    }
    let settings = read_setting_map(item.get("settings"), &format!("{at}.settings"), problems);
    if !item.contains_key("theme") && !item.contains_key("settings") {
        problems.push(format!("{at} needs a theme or settings"));
    }
    (problems.len() == before).then(|| OptionDecl {
        id: id.to_owned(),
        title: title.to_owned(),
        description: description.to_owned(),
        default,
        theme,
        settings,
    })
}

pub(super) fn read_options(
    contributes: &Map<String, Value>,
    themes: &[ThemeDecl],
    settings: &[SettingDecl],
    problems: &mut Vec<String>,
) -> Vec<OptionDecl> {
    let options: Vec<OptionDecl> = object_list(contributes, "options", MAX_OPTIONS, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            read_option(
                &format!("contributes.options[{index}]"),
                item,
                !themes.is_empty(),
                problems,
            )
        })
        .collect();
    let mut ids: Vec<&str> = options.iter().map(|option| option.id.as_str()).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        problems.push("contributes.options ids must be different".into());
    }
    let mut keys: Vec<&str> = settings
        .iter()
        .chain(options.iter().flat_map(|option| option.settings.iter()))
        .map(|setting| setting.key.as_str())
        .collect();
    keys.sort_unstable();
    keys.dedup_by(|later, earlier| {
        if later == earlier {
            problems.push(format!(
                "contributes.settings and contributes.options may each set {earlier} only once"
            ));
        }
        later == earlier
    });
    options
}

pub(super) fn read_commands(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<CommandDecl> {
    object_list(contributes, "commands", MAX_COMMANDS, problems)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !valid_command(id) || title.is_empty() || !clean_text(title, 128) {
                problems.push(format!(
                    "contributes.commands[{index}] needs an id and a title of at most 128 bytes"
                ));
                return None;
            }
            Some(CommandDecl {
                id: id.to_owned(),
                title: title.to_owned(),
            })
        })
        .collect()
}
