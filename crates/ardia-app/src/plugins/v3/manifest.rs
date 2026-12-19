use serde_json::{Map, Value};

use ardia_state::docks::{DockEdge, valid_panel_id};
use ardia_ui::chrome_slots::{Composition, MAX_PANEL_TITLE_BYTES, SlotId};

use super::capabilities::read_capabilities;
pub use super::capabilities::{Capabilities, Capability, CapabilitySet};
use super::contributions::{self, Contributions};
use super::program_decls::{self, TelemetryDisclosure};
pub use decls::valid_option_id;
use decls::{
    read_commands, read_docks, read_options, read_settings, read_shortcuts, read_slots,
    read_themes, split_theme_files,
};

#[path = "manifest_decls.rs"]
mod decls;

pub const MANIFEST_VERSION: i64 = 3;
pub const HOST_API_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "plugin.json";
pub const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
pub const MAX_ID_BYTES: usize = 64;
pub const MAX_ENTRY_BYTES: usize = 256;
pub const MAX_DETAILS: usize = 32;
pub const MAX_DETAIL_BYTES: usize = 256;
pub const MAX_DOCKS: usize = 8;
pub const MAX_SLOTS: usize = SlotId::ALL.len();
pub const MAX_SHORTCUTS: usize = 64;
pub const MAX_COMMANDS: usize = 64;
pub const ENTRY_EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs"];
pub const THEME_EXTENSIONS: &[&str] = &["json"];
pub const MAX_THEMES: usize = 8;
pub const MAX_THEME_ID_BYTES: usize = 40;
pub const MAX_THEME_TITLE_BYTES: usize = 80;
pub const MAX_SETTINGS: usize = 16;
pub const MAX_SETTING_VALUE_BYTES: usize = 4096;
pub const MAX_OPTIONS: usize = 24;
pub const MAX_OPTION_ID_BYTES: usize = 40;
pub const MAX_OPTION_TITLE_BYTES: usize = 80;
pub const MAX_OPTION_DESCRIPTION_BYTES: usize = 160;
pub const SETTING_KEYS: &[&str] = &[
    "tabLayout",
    "addressBar",
    "sidebarWidth",
    "pageFrame",
    "elementOutlines",
    "interfaceStyle",
    "selectedTopApp",
    "newTabOpens",
    "commandBarPlacement",
    "sidebarLibrary",
    "chromeMotion",
    "showTabHoverMenu",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockDecl {
    pub id: String,
    pub title: String,
    pub edge: DockEdge,
    pub view: String,
    pub export: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotDecl {
    pub key: Option<String>,
    pub slot: SlotId,
    pub mode: Composition,
    pub view: String,
    pub export: String,
    pub priority: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutDecl {
    pub command: String,
    pub keys: String,
    pub when: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDecl {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeDecl {
    pub id: String,
    pub title: String,
    pub path: String,
    pub default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingDecl {
    pub key: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionDecl {
    pub id: String,
    pub title: String,
    pub description: String,
    pub default: bool,
    pub theme: Option<String>,
    pub settings: Vec<SettingDecl>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestV3 {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub description: String,
    pub main: Option<String>,
    pub capabilities: Capabilities,
    pub docks: Vec<DockDecl>,
    pub slots: Vec<SlotDecl>,
    pub shortcuts: Vec<ShortcutDecl>,
    pub commands: Vec<CommandDecl>,
    pub contributions: Contributions,
    pub official: bool,
    pub always_on: bool,
    pub telemetry: Option<TelemetryDisclosure>,
    pub themes: Vec<ThemeDecl>,
    pub settings: Vec<SettingDecl>,
    pub options: Vec<OptionDecl>,
}

impl ManifestV3 {
    pub fn capability_hash(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        let feed = |hasher: &mut Sha256, text: &str| {
            hasher.update((text.len() as u64).to_le_bytes());
            hasher.update(text.as_bytes());
        };
        for identity in [&self.id, &self.name, &self.description] {
            feed(&mut hasher, identity);
        }
        hasher.update(serde_json::to_vec(&self.capabilities).unwrap_or_default());
        hasher.update((self.docks.len() as u64).to_le_bytes());
        for dock in &self.docks {
            feed(&mut hasher, &dock.id);
            feed(&mut hasher, &dock.title);
            feed(&mut hasher, dock.edge.as_str());
            feed(&mut hasher, &dock.view);
            feed(&mut hasher, &dock.export);
        }
        hasher.update((self.slots.len() as u64).to_le_bytes());
        for slot in &self.slots {
            feed(&mut hasher, slot.slot.as_str());
            hasher.update([slot.mode as u8]);
            feed(&mut hasher, &slot.view);
            feed(&mut hasher, &slot.export);
            hasher.update(slot.priority.to_le_bytes());
            if let Some(key) = &slot.key {
                feed(&mut hasher, key);
            }
        }
        hasher.update((self.shortcuts.len() as u64).to_le_bytes());
        for shortcut in &self.shortcuts {
            feed(&mut hasher, &shortcut.command);
            feed(&mut hasher, &shortcut.keys);
            match &shortcut.when {
                Some(when) => {
                    hasher.update([1]);
                    feed(&mut hasher, when);
                }
                None => hasher.update([0]),
            }
        }
        hasher.update((self.commands.len() as u64).to_le_bytes());
        for command in &self.commands {
            feed(&mut hasher, &command.id);
            feed(&mut hasher, &command.title);
        }
        if self.contributions != Contributions::default() {
            let contributed = serde_json::to_string(&self.contributions).unwrap_or_default();
            feed(&mut hasher, &contributed);
        }
        if self.official || self.always_on || self.telemetry.is_some() {
            hasher.update([u8::from(self.official), u8::from(self.always_on)]);
            let telemetry = serde_json::to_string(&self.telemetry).unwrap_or_default();
            feed(&mut hasher, &telemetry);
        }
        if !self.themes.is_empty() {
            feed(&mut hasher, "themes");
            hasher.update((self.themes.len() as u64).to_le_bytes());
            for theme in &self.themes {
                feed(&mut hasher, &theme.id);
                feed(&mut hasher, &theme.title);
                feed(&mut hasher, &theme.path);
                hasher.update([u8::from(theme.default)]);
            }
        }
        if !self.settings.is_empty() {
            feed(&mut hasher, "settings");
            hasher.update((self.settings.len() as u64).to_le_bytes());
            for setting in &self.settings {
                feed(&mut hasher, &setting.key);
                feed(&mut hasher, &setting.value.to_string());
            }
        }
        if !self.options.is_empty() {
            feed(&mut hasher, "options");
            hasher.update((self.options.len() as u64).to_le_bytes());
            for option in &self.options {
                feed(&mut hasher, &option.id);
                feed(&mut hasher, &option.title);
                feed(&mut hasher, &option.description);
                hasher.update([u8::from(option.default)]);
                match &option.theme {
                    Some(path) => {
                        hasher.update([1]);
                        feed(&mut hasher, path);
                    }
                    None => hasher.update([0]),
                }
                hasher.update((option.settings.len() as u64).to_le_bytes());
                for setting in &option.settings {
                    feed(&mut hasher, &setting.key);
                    feed(&mut hasher, &setting.value.to_string());
                }
            }
        }
        let digest = hasher.finalize();
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub fn runs_code(&self) -> bool {
        self.main.is_some()
            || !self.docks.is_empty()
            || !self.slots.is_empty()
            || self.contributions != Contributions::default()
    }

    pub fn default_theme(&self) -> Option<&ThemeDecl> {
        self.themes.iter().find(|theme| theme.default)
    }

    pub fn option(&self, id: &str) -> Option<&OptionDecl> {
        self.options.iter().find(|option| option.id == id)
    }

    pub fn declares_settings(&self) -> bool {
        !self.settings.is_empty()
            || self
                .options
                .iter()
                .any(|option| !option.settings.is_empty())
    }

    pub fn needs_ui_overrides(&self) -> bool {
        self.capabilities.has(Capability::UiOverrides)
            || !self.contributions.themes.is_empty()
            || self
                .slots
                .iter()
                .any(|slot| matches!(slot.mode, Composition::Wrap | Composition::Replace))
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn valid_entry(path: &str) -> bool {
    valid_relative(path, ENTRY_EXTENSIONS)
}

pub fn valid_theme_path(path: &str) -> bool {
    valid_relative(path, THEME_EXTENSIONS)
}

fn valid_relative(path: &str, extensions: &[&str]) -> bool {
    let extension_ok = path
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extensions.contains(&extension));
    !path.is_empty()
        && path.len() <= MAX_ENTRY_BYTES
        && extension_ok
        && !path.starts_with('/')
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.starts_with('~')
                && !part.contains(['\\', ':', '\0', '?'])
                && !part.chars().any(char::is_control)
        })
}

pub fn valid_command(command: &str) -> bool {
    !command.is_empty()
        && command.len() <= 128
        && command
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

pub fn declared_version(text: &str) -> Option<i64> {
    let doc: Value = serde_json::from_str(text).ok()?;
    doc.get("manifest")?.as_i64()
}

pub fn declares_v3(text: &str) -> bool {
    declared_version(text) == Some(MANIFEST_VERSION)
}

struct Reader<'a> {
    doc: &'a Map<String, Value>,
    problems: Vec<String>,
}

pub(super) fn clean_text(text: &str, max: usize) -> bool {
    text.len() <= max && !text.chars().any(char::is_control)
}

impl Reader<'_> {
    fn text(&mut self, key: &str, max: usize, required: bool) -> String {
        match self.doc.get(key) {
            None if !required => String::new(),
            Some(Value::String(text))
                if clean_text(text, max) && (!required || !text.is_empty()) =>
            {
                text.clone()
            }
            _ => {
                self.problems.push(format!(
                    "{key} must be text of at most {max} bytes with no control characters"
                ));
                String::new()
            }
        }
    }
}

pub(super) fn object_list<'a>(
    doc: &'a Map<String, Value>,
    key: &str,
    max: usize,
    problems: &mut Vec<String>,
) -> Vec<&'a Map<String, Value>> {
    match doc.get(key) {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= max => {
            let found: Vec<&Map<String, Value>> =
                items.iter().filter_map(Value::as_object).collect();
            if found.len() != items.len() {
                problems.push(format!("contributes.{key} must hold objects"));
            }
            found
        }
        Some(_) => {
            problems.push(format!("contributes.{key} must be a list of at most {max}"));
            Vec::new()
        }
    }
}

pub fn parse(text: &str) -> Result<ManifestV3, Vec<String>> {
    if text.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(vec![format!(
            "{MANIFEST_FILE} is over {} KB",
            MAX_MANIFEST_BYTES / 1024
        )]);
    }
    let doc: Value = serde_json::from_str(text)
        .map_err(|error| vec![format!("{MANIFEST_FILE} isn't valid JSON ({error})")])?;
    let Value::Object(doc) = doc else {
        return Err(vec![format!("{MANIFEST_FILE} must be an object")]);
    };
    if doc.get("manifest").and_then(Value::as_i64) != Some(MANIFEST_VERSION) {
        return Err(vec![format!("manifest must be {MANIFEST_VERSION}")]);
    }
    let mut reader = Reader {
        doc: &doc,
        problems: Vec::new(),
    };
    let id = reader.text("id", MAX_ID_BYTES, true);
    if !id.is_empty() && !valid_id(&id) {
        reader
            .problems
            .push("id must be lowercase letters, digits and dashes".into());
    }
    let name = reader.text("name", 80, true);
    let version = reader.text("version", 32, false);
    let api_version = match doc.get("apiVersion") {
        None => HOST_API_VERSION,
        Some(Value::Number(num)) if num.as_u64() == Some(u64::from(HOST_API_VERSION)) => {
            HOST_API_VERSION
        }
        Some(_) => {
            reader
                .problems
                .push(format!("apiVersion must be {HOST_API_VERSION}"));
            HOST_API_VERSION
        }
    };
    let description = reader.text("description", 300, false);
    let main = match doc.get("main") {
        None => None,
        Some(Value::String(path)) if valid_entry(path) => Some(path.clone()),
        Some(_) => {
            reader.problems.push(
                "main must be a relative .ts, .tsx, .js or .jsx path inside the plugin".into(),
            );
            None
        }
    };
    let mut problems = reader.problems;
    let metadata = program_decls::read_metadata(&doc, &mut problems);
    let capabilities = read_capabilities(doc.get("capabilities"), &mut problems);
    let empty = Map::new();
    let contributes = match doc.get("contributes") {
        None => &empty,
        Some(Value::Object(contributes)) => contributes,
        Some(_) => {
            problems.push("contributes must be an object".into());
            &empty
        }
    };
    let docks = read_docks(contributes, &mut problems);
    let slots = read_slots(contributes, &mut problems);
    for slot in &slots {
        if let Err(error) = check_page(&id, slot.slot, slot.mode, slot.key.as_deref()) {
            problems.push(error.into());
        }
    }
    let shortcuts = read_shortcuts(contributes, &mut problems);
    let commands = read_commands(contributes, &mut problems);
    let (contributed, theme_files) = split_theme_files(contributes);
    let contributions = contributions::read(&contributed, &mut problems);
    let themes = read_themes(&theme_files, &mut problems);
    let settings = read_settings(contributes, &mut problems);
    let options = read_options(contributes, &themes, &settings, &mut problems);
    program_decls::check(
        &id,
        &metadata,
        &contributions.programs,
        capabilities.has(Capability::Programs),
        &mut problems,
    );
    if !contributions.extensions.is_empty() && !capabilities.has(Capability::Extensions) {
        problems.push("contributes.extensions needs capabilities.extensions".into());
    }
    if (!contributions.scripts.is_empty() || !contributions.styles.is_empty())
        && capabilities.scripts.is_none()
    {
        problems
            .push("contributes.scripts and contributes.styles need capabilities.scripts".into());
    }
    if !contributions.themes.is_empty() && !capabilities.has(Capability::UiOverrides) {
        problems.push("contributes.themes needs capabilities.uiOverrides".into());
    }
    if (!docks.is_empty() || !slots.is_empty()) && !capabilities.has(Capability::Chrome) {
        problems.push("contributes.docks and contributes.slots need capabilities.chrome".into());
    }
    if !shortcuts.is_empty() && !capabilities.has(Capability::Shortcuts) {
        problems.push("contributes.shortcuts needs capabilities.shortcuts".into());
    }
    if slots.iter().any(|slot| slot.slot == SlotId::WindowRoot)
        && !capabilities.has(Capability::WindowRoot)
    {
        problems.push("a window.root slot needs capabilities.windowRoot".into());
    }
    if slots
        .iter()
        .any(|slot| matches!(slot.mode, Composition::Wrap | Composition::Replace))
        && !capabilities.has(Capability::UiOverrides)
    {
        problems.push("wrap and replace slots need capabilities.uiOverrides".into());
    }
    let runs_code = main.is_some()
        || !docks.is_empty()
        || !slots.is_empty()
        || contributions != Contributions::default();
    if !runs_code && themes.is_empty() && settings.is_empty() && options.is_empty() {
        problems.push(
            "a plugin needs main, a dock, a slot, a theme, settings, options or a contribution"
                .into(),
        );
    }
    let asks_for_access =
        capabilities != Capabilities::default() || !shortcuts.is_empty() || !commands.is_empty();
    if !runs_code && asks_for_access {
        problems.push(
            "a plugin with no main, dock, slot or contribution runs no code, so it can't ask for capabilities, shortcuts or commands"
                .into(),
        );
    }
    if !problems.is_empty() {
        return Err(problems
            .into_iter()
            .map(|problem| format!("{MANIFEST_FILE}: {problem}"))
            .collect());
    }
    Ok(ManifestV3 {
        id,
        name,
        version,
        api_version,
        description,
        main,
        capabilities,
        docks,
        slots,
        shortcuts,
        commands,
        contributions,
        official: metadata.official,
        always_on: metadata.always_on,
        telemetry: metadata.telemetry,
        themes,
        settings,
        options,
    })
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;

pub(super) fn slot_key(
    slot: Option<SlotId>,
    value: Option<&Value>,
) -> Result<Option<String>, &'static str> {
    match value {
        None => Ok(None),
        Some(Value::String(key))
            if slot.is_some_and(SlotId::accepts_key) && !key.is_empty() && key.len() <= 256 =>
        {
            Ok(Some(key.clone()))
        }
        Some(_) => Err("key requires an item slot and a 1 to 256 byte identifier"),
    }
}

pub(super) fn check_page(
    id: &str,
    slot: SlotId,
    mode: Composition,
    key: Option<&str>,
) -> Result<(), &'static str> {
    if slot == SlotId::PageRoot
        && (mode != Composition::Replace
            || !key.is_some_and(|key| {
                ardia_state::plugin_pages::valid_key(key)
                    && key.split_once('/').is_some_and(|(owner, _)| owner == id)
            }))
    {
        return Err(
            "page.root requires replace mode and a key of the form own-plugin-id/page-name",
        );
    }
    Ok(())
}
