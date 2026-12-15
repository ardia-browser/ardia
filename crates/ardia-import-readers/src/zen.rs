use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::firefox::{decompress_mozlz4, session_file};
use super::sqlite::Snapshot;
use super::{ImportedTab, PinNode, SpaceSuggestion, hex};

#[derive(Clone, Debug, PartialEq)]
pub struct ZenSidebar {
    pub spaces: Vec<SpaceSuggestion>,
    pub essentials: Vec<ImportedTab>,
    pub separate_essentials: bool,
    pub favicons: Vec<super::favicons::ImportedFavicon>,
}

impl Default for ZenSidebar {
    fn default() -> Self {
        ZenSidebar {
            spaces: Vec::new(),
            essentials: Vec::new(),
            separate_essentials: true,
            favicons: Vec::new(),
        }
    }
}

pub fn session_files(profile: &Path) -> Vec<PathBuf> {
    let backups = profile.join("zen-sessions-backup");
    let mut dated: Vec<String> = std::fs::read_dir(&backups)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("zen-sessions-") && n.ends_with(".jsonlz4"))
        .collect();
    dated.sort_by(|a, b| b.cmp(a));
    let mut files = vec![
        profile.join("zen-sessions.jsonlz4"),
        backups.join("clean.jsonlz4"),
        backups.join("recovery.baklz4"),
    ];
    files.extend(dated.iter().map(|n| backups.join(n)));
    files.extend(session_file(profile));
    files
        .into_iter()
        .filter(|f| !super::confirmed_absent(f))
        .collect()
}

pub const NO_SESSION: &str = "No Zen session in this profile";

pub fn load(profile: &Path, profile_id: &str) -> Result<ZenSidebar, String> {
    let files = session_files(profile);
    if files.is_empty() {
        return Err(NO_SESSION.into());
    }
    let separate = separate_essentials(profile);
    let mut failure = None;
    let mut parsed = false;
    let mut stored: Vec<Value> = Vec::new();
    for pass in 0..2 {
        for file in &files {
            let read = crate::read_regular(file, crate::PROFILE_FILE_BYTES)
                .map_err(|e| e.to_string())
                .and_then(|data| decompress_mozlz4(&data))
                .and_then(|json| parse(&json, profile_id, &stored));
            match read {
                Ok(mut sidebar) => {
                    parsed = true;
                    sidebar.separate_essentials = separate;
                    if !sidebar.spaces.is_empty() {
                        return Ok(sidebar);
                    }
                }
                Err(problem) => {
                    failure.get_or_insert(problem);
                }
            }
        }
        if pass != 0 {
            break;
        }
        stored = places_workspaces(profile);
        if stored.is_empty() {
            break;
        }
    }
    if !parsed && let Some(failure) = failure {
        return Err(failure);
    }
    Ok(ZenSidebar {
        separate_essentials: separate,
        ..ZenSidebar::default()
    })
}

pub fn separate_essentials(profile: &Path) -> bool {
    let Ok(bytes) = super::read_regular(&profile.join("prefs.js"), super::PROFILE_FILE_BYTES)
    else {
        return true;
    };
    let prefs = String::from_utf8_lossy(&bytes);
    let key = "\"zen.workspaces.separate-essentials\"";
    for line in prefs.lines() {
        if line.starts_with("user_pref(") && line.contains(key) {
            return !line.replace(' ', "").contains(&format!("{key},false)"));
        }
    }
    true
}

fn default_container_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "user-context-personal" => "Personal",
        "user-context-work" => "Work",
        "user-context-banking" => "Banking",
        "user-context-shopping" => "Shopping",
        _ => return None,
    })
}

fn default_container_icon(icon: &str) -> Option<&'static str> {
    Some(match icon {
        "fingerprint" => "Personal",
        "briefcase" => "Work",
        "dollar" => "Banking",
        "cart" => "Shopping",
        _ => return None,
    })
}

fn default_container_id(id: i64) -> Option<&'static str> {
    Some(match id {
        1 => "Personal",
        2 => "Work",
        3 => "Banking",
        4 => "Shopping",
        _ => return None,
    })
}

pub fn container_names(profile: &Path) -> HashMap<i64, String> {
    let Some(top) =
        crate::read_regular(&profile.join("containers.json"), crate::PROFILE_FILE_BYTES)
            .ok()
            .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
    else {
        return HashMap::new();
    };
    objects(top.get("identities"))
        .into_iter()
        .filter(|identity| identity.get("public").and_then(Value::as_bool) != Some(false))
        .filter_map(|identity| {
            let id = identity.get("userContextId").and_then(Value::as_i64)?;
            let name = text(identity.get("name"))
                .or_else(|| {
                    text(identity.get("l10nId"))
                        .or_else(|| text(identity.get("l10nID")))
                        .and_then(|l| default_container_name(&l).map(str::to_owned))
                })
                .or_else(|| {
                    text(identity.get("icon"))
                        .and_then(|i| default_container_icon(&i).map(str::to_owned))
                })
                .or_else(|| default_container_id(id).map(str::to_owned))?;
            Some((id, name))
        })
        .collect()
}

fn places_workspaces(profile: &Path) -> Vec<Value> {
    let places = profile.join("places.sqlite");
    if !places.exists() {
        return Vec::new();
    }
    let Ok(db) = Snapshot::copying(&places) else {
        return Vec::new();
    };
    if !db.table_exists("zen_workspaces") {
        return Vec::new();
    }
    let mut rows: Vec<(i64, i64, Value)> = Vec::new();
    let _ = db.query("SELECT * FROM zen_workspaces", |r| {
        let Some(uuid) = r.text("uuid") else {
            return true;
        };
        let mut space = Map::new();
        space.insert("uuid".into(), json!(uuid));
        space.insert(
            "containerTabId".into(),
            json!(r.int("container_id").unwrap_or(0)),
        );
        if let Some(name) = r.text("name") {
            space.insert("name".into(), json!(name));
        }
        if let Some(icon) = r.text("icon") {
            space.insert("icon".into(), json!(icon));
        }
        if let Some(colors) = r
            .text("theme_colors")
            .and_then(|c| serde_json::from_str::<Value>(&c).ok())
        {
            space.insert("theme".into(), json!({ "gradientColors": colors }));
        }
        rows.push((
            r.int("position").unwrap_or(i64::MAX),
            r.int("created_at").unwrap_or(0),
            Value::Object(space),
        ));
        true
    });
    rows.sort_by_key(|(position, created, _)| (*position, *created));
    rows.into_iter().map(|(_, _, space)| space).collect()
}

struct Folder {
    name: String,
    parent: Option<String>,
    space: Option<String>,
    previous: Option<Option<String>>,
    live: bool,
    split: bool,
}

type Entry = (Option<String>, PinNode);

fn link(title: String, url: String) -> PinNode {
    PinNode {
        title,
        url: Some(url),
        ..PinNode::default()
    }
}

struct Tree<'a> {
    folders: &'a HashMap<String, Folder>,
    order: &'a [String],
    pins: &'a HashMap<String, Vec<Entry>>,
    placed: HashSet<String>,
}

impl Tree<'_> {
    fn insert(&self, entries: Vec<Entry>, after: &str, list: &mut Vec<Entry>) {
        match self.folders.get(after).map(|f| &f.previous) {
            Some(Some(Some(previous))) => {
                let at = list
                    .iter()
                    .rposition(|(key, _)| key.as_deref() == Some(previous))
                    .map_or(list.len(), |i| i + 1);
                list.splice(at..at, entries);
            }
            Some(Some(None)) => {
                list.splice(0..0, entries);
            }
            _ => list.extend(entries),
        }
    }

    fn contents(&mut self, id: &str, depth: usize) -> Vec<Entry> {
        let mut list = self.pins.get(id).cloned().unwrap_or_default();
        if depth >= 32 {
            return list;
        }
        let (order, folders) = (self.order, self.folders);
        for child in order {
            if folders.get(child).and_then(|f| f.parent.as_deref()) == Some(id)
                && !self.placed.contains(child)
            {
                let built = self.build(child, depth + 1);
                self.insert(built, child, &mut list);
            }
        }
        list
    }

    fn build(&mut self, id: &str, depth: usize) -> Vec<Entry> {
        let folders = self.folders;
        let Some(folder) = folders.get(id) else {
            return Vec::new();
        };
        if folder.live || !self.placed.insert(id.to_owned()) {
            return Vec::new();
        }
        let inside = self.contents(id, depth);
        if folder.split {
            if inside.len() < 2 {
                return inside;
            }
            return vec![(
                Some(id.to_owned()),
                PinNode {
                    title: folder.name.clone(),
                    role: Some(super::SPLIT_ROLE.to_owned()),
                    children: inside.into_iter().map(|(_, n)| n).collect(),
                    ..PinNode::default()
                },
            )];
        }
        vec![(
            Some(id.to_owned()),
            PinNode {
                title: folder.name.clone(),
                children: inside.into_iter().map(|(_, n)| n).collect(),
                ..PinNode::default()
            },
        )]
    }
}

fn space_of(
    folders: &HashMap<String, Folder>,
    folder_space: &HashMap<String, String>,
    id: &str,
    depth: usize,
) -> Option<String> {
    let folder = folders.get(id).filter(|_| depth < 32)?;
    folder
        .space
        .clone()
        .or_else(|| folder_space.get(id).cloned())
        .or_else(|| {
            folder
                .parent
                .as_deref()
                .and_then(|p| space_of(folders, folder_space, p, depth + 1))
        })
}

pub fn parse(json: &[u8], profile_id: &str, stored: &[Value]) -> Result<ZenSidebar, String> {
    let top: Value =
        serde_json::from_slice(json).map_err(|_| "Zen's session store is malformed".to_owned())?;
    if !top.is_object() {
        return Err("Zen's session store is malformed".into());
    }
    let windows: Vec<&Value> = if top.get("windows").is_none() {
        vec![&top]
    } else {
        objects(top.get("windows"))
            .into_iter()
            .filter(|w| {
                ["isPopup", "isTaskbarTab", "isPrivate"]
                    .iter()
                    .all(|k| w.get(*k).and_then(Value::as_bool) != Some(true))
            })
            .collect()
    };
    let mut out = ZenSidebar::default();
    let declared: Vec<&Value> = windows
        .iter()
        .flat_map(|w| objects(w.get("spaces")))
        .collect();
    let sources: Vec<&Value> = if declared.is_empty() {
        stored.iter().collect()
    } else {
        declared
    };
    for space in sources {
        let Some(id) = text(space.get("uuid")) else {
            continue;
        };
        if out.spaces.iter().any(|s| s.id == id) {
            continue;
        }
        let colors = gradient(space.get("theme"));
        let name =
            text(space.get("name")).unwrap_or_else(|| format!("Space {}", out.spaces.len() + 1));
        out.spaces.push(SpaceSuggestion {
            id,
            name,
            color: colors.first().cloned(),
            emoji: emoji(space.get("icon")),
            profile_id: profile_id.to_owned(),
            container: container(space.get("containerTabId")),
            ..SpaceSuggestion::default()
        });
    }
    if out.spaces.is_empty() {
        return Ok(out);
    }
    let mut folders: HashMap<String, Folder> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for window in &windows {
        for f in objects(window.get("folders")) {
            let Some(id) = text(f.get("id")) else {
                continue;
            };
            if folders.contains_key(&id) {
                continue;
            }
            let previous = f
                .get("prevSiblingInfo")
                .filter(|v| v.is_object())
                .map(|info| text(info.get("id")));
            let split = f.get("splitViewGroup").and_then(Value::as_bool) == Some(true);
            folders.insert(
                id.clone(),
                Folder {
                    name: text(f.get("name")).unwrap_or_else(|| {
                        if split {
                            String::new()
                        } else {
                            "Folder".into()
                        }
                    }),
                    parent: text(f.get("parentId")),
                    space: text(f.get("workspaceId")),
                    previous,
                    live: f.get("isLiveFolder").and_then(Value::as_bool) == Some(true),
                    split,
                },
            );
            order.push(id);
        }
    }
    let mut split_groups = HashSet::new();
    let mut split_tabs: HashMap<String, String> = HashMap::new();
    for window in &windows {
        for split in objects(window.get("splitViewData")) {
            let Some(group) = text(split.get("groupId")) else {
                continue;
            };
            split_groups.insert(group.clone());
            for tab in split
                .get("tabs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(tab) = text(Some(tab)) {
                    split_tabs.entry(tab).or_insert_with(|| group.clone());
                }
            }
        }
    }
    let space_index = |spaces: &[SpaceSuggestion], id: Option<&str>, tab_container: Option<i64>| {
        id.and_then(|id| spaces.iter().position(|s| s.id == id))
            .or_else(|| {
                tab_container.and_then(|c| spaces.iter().position(|s| s.container == Some(c)))
            })
            .unwrap_or(0)
    };
    let mut seen_tabs = HashSet::new();
    let mut essential_pages = HashSet::new();
    let mut icon_pages: HashSet<String> = HashSet::new();
    let mut root_pins: HashMap<usize, Vec<Entry>> = HashMap::new();
    let mut folder_pins: HashMap<String, Vec<Entry>> = HashMap::new();
    let mut folder_space: HashMap<String, String> = HashMap::new();
    for window in &windows {
        for tab in objects(window.get("tabs")) {
            if tab.get("zenIsEmpty").and_then(Value::as_bool) == Some(true)
                || tab.get("zenIsGlance").and_then(Value::as_bool) == Some(true)
                || text(tab.get("zenLiveFolderItemId")).is_some()
            {
                continue;
            }
            let sync_id = text(tab.get("zenSyncId")).or_else(|| text(tab.get("zenPinnedId")));
            if let Some(sync) = &sync_id
                && !seen_tabs.insert(sync.clone())
            {
                continue;
            }
            let essential = flag(tab.get("zenEssential"));
            let pinned = essential || tab.get("pinned").and_then(Value::as_bool) == Some(true);
            let Some(page) = page(tab, pinned) else {
                continue;
            };
            let Some(url) = text(page.get("url")) else {
                continue;
            };
            let title = page
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let label = text(tab.get("zenStaticLabel"));
            let workspace = text(tab.get("zenWorkspace"));
            let tab_container = container(tab.get("userContextId"));
            let image = if pinned {
                tab.get("_zenPinnedInitialState")
                    .and_then(|s| s.get("image"))
                    .or_else(|| tab.get("image"))
            } else {
                tab.get("image")
            };
            if !icon_pages.contains(&url)
                && super::is_web_url(&url)
                && let Some(png) = png(image)
                && let Some(origin) = super::favicons::origin(&url)
            {
                icon_pages.insert(url.clone());
                out.favicons.push(super::favicons::ImportedFavicon {
                    page: url.clone(),
                    icon: format!("{origin}/favicon.ico"),
                    png,
                });
            }
            if essential {
                if essential_pages.insert(format!("{} {url}", tab_container.unwrap_or(0))) {
                    out.essentials.push(ImportedTab {
                        url,
                        title,
                        pinned: true,
                        custom_title: label,
                        container: tab_container,
                        ..ImportedTab::default()
                    });
                }
            } else if pinned {
                let mut node = link(label.clone().unwrap_or_else(|| title.clone()), url);
                if label.is_some() {
                    node.page_title = Some(title);
                }
                match text(tab.get("groupId")).filter(|g| folders.contains_key(g)) {
                    Some(group) => {
                        if let Some(workspace) = &workspace {
                            folder_space
                                .entry(group.clone())
                                .or_insert_with(|| workspace.clone());
                        }
                        folder_pins.entry(group).or_default().push((sync_id, node));
                    }
                    None => {
                        let at = space_index(&out.spaces, workspace.as_deref(), tab_container);
                        root_pins.entry(at).or_default().push((sync_id, node));
                    }
                }
            } else {
                let at = space_index(&out.spaces, workspace.as_deref(), tab_container);
                let split_id = text(tab.get("groupId"))
                    .filter(|g| split_groups.contains(g))
                    .or_else(|| sync_id.as_ref().and_then(|s| split_tabs.get(s)).cloned());
                out.spaces[at].tabs.push(ImportedTab {
                    url,
                    title,
                    custom_title: label,
                    split_id,
                    last_active: tab.get("lastAccessed").and_then(Value::as_f64),
                    ..ImportedTab::default()
                });
            }
        }
    }
    let roots: Vec<String> = order
        .iter()
        .filter(|id| {
            folders
                .get(*id)
                .and_then(|f| f.parent.as_ref())
                .is_none_or(|p| !folders.contains_key(p))
        })
        .cloned()
        .collect();
    let mut tree = Tree {
        folders: &folders,
        order: &order,
        pins: &folder_pins,
        placed: HashSet::new(),
    };
    for id in roots.iter().chain(order.iter()) {
        if tree.placed.contains(id) {
            continue;
        }
        let at = space_index(
            &out.spaces,
            space_of(&folders, &folder_space, id, 0).as_deref(),
            None,
        );
        let mut list = root_pins.remove(&at).unwrap_or_default();
        let built = tree.build(id, 0);
        tree.insert(built, id, &mut list);
        root_pins.insert(at, list);
    }
    for (at, list) in root_pins {
        out.spaces[at].pinned = list.into_iter().map(|(_, n)| n).collect();
    }
    Ok(out)
}

fn page(tab: &Value, pinned: bool) -> Option<&Value> {
    if pinned
        && let Some(initial) = tab
            .get("_zenPinnedInitialState")
            .and_then(|s| s.get("entry"))
        && text(initial.get("url")).is_some()
    {
        return Some(initial);
    }
    let entries = tab.get("entries").and_then(Value::as_array)?;
    if entries.is_empty() {
        return None;
    }
    let count = entries.len() as i64;
    let index = tab
        .get("index")
        .and_then(Value::as_i64)
        .unwrap_or(count)
        .clamp(1, count);
    entries.get(index as usize - 1)
}

const MAXIMUM_IMAGE_SOURCE_BYTES: usize = 512 * 1024;

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decoded(encoded: &str) -> Option<Vec<u8>> {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let high = hex_value(*bytes.get(at + 1)?)?;
            let low = hex_value(*bytes.get(at + 2)?)?;
            out.push((high << 4) | low);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    Some(out)
}

fn remote_image(image: &str) -> Option<String> {
    let rest = image.strip_prefix("moz-remote-image:")?;
    let query = rest.split_once('?')?.1;
    let encoded = query
        .split('&')
        .find_map(|part| part.strip_prefix("url="))?;
    String::from_utf8(percent_decoded(encoded)?).ok()
}

fn decode_data_uri(image: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine;
    let (meta, payload) = image.strip_prefix("data:")?.split_once(',')?;
    let mut parts = meta.split(';');
    let mime = parts.next()?.to_ascii_lowercase();
    if !parts.any(|part| part.eq_ignore_ascii_case("base64")) {
        return None;
    }
    let max_encoded = MAXIMUM_IMAGE_SOURCE_BYTES.div_ceil(3) * 4 + 4;
    if payload.len() > max_encoded {
        return None;
    }
    let data = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()?;
    (data.len() <= MAXIMUM_IMAGE_SOURCE_BYTES).then_some((mime, data))
}

fn icon_png(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([data[0], data[1]]);
    let kind = u16::from_le_bytes([data[2], data[3]]);
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    if reserved != 0 || kind != 1 || count == 0 {
        return None;
    }
    let directory = 6usize.checked_add(count.checked_mul(16)?)?;
    if directory > data.len() {
        return None;
    }
    let limit = super::favicons::MAXIMUM_PNG_BYTES;
    let mut best: Option<(usize, usize, Vec<u8>)> = None;
    for index in 0..count {
        let entry = 6 + index * 16;
        let size = u32::from_le_bytes(data[entry + 8..entry + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(data[entry + 12..entry + 16].try_into().ok()?) as usize;
        if size < 24 || size > limit {
            continue;
        }
        let end = offset.checked_add(size)?;
        if offset < directory || end > data.len() {
            continue;
        }
        let candidate = &data[offset..end];
        if !candidate.starts_with(&super::favicons::PNG_SIGNATURE) {
            continue;
        }
        let Some((width, height)) = super::favicons::firefox::png_size(candidate) else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|(bw, bh, _)| width > *bw || (width == *bw && height > *bh))
        {
            best = Some((width, height, candidate.to_vec()));
        }
    }
    best.map(|(_, _, png)| png)
}

fn png(value: Option<&Value>) -> Option<String> {
    use base64::Engine;
    let image = text(value)?;
    let image = if image.starts_with("moz-remote-image:") {
        remote_image(&image)?
    } else {
        image
    };
    let (mime, data) = decode_data_uri(&image)?;
    let png = match mime.as_str() {
        "image/png" => data,
        "image/x-icon" | "image/vnd.microsoft.icon" | "image/ico" | "image/icon" => {
            icon_png(&data)?
        }
        _ => return None,
    };
    let valid = png.len() <= super::favicons::MAXIMUM_PNG_BYTES
        && super::favicons::firefox::png_size(&png).is_some();
    valid.then(|| base64::engine::general_purpose::STANDARD.encode(&png))
}

fn is_emoji_scalar(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x2300..=0x23FF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA)
}

pub(crate) fn emoji(value: Option<&Value>) -> Option<String> {
    let icon = text(value)?;
    (icon.chars().count() <= 4
        && !icon.contains('/')
        && !icon.contains(':')
        && icon.chars().any(is_emoji_scalar))
    .then_some(icon)
}

fn gradient(theme: Option<&Value>) -> Vec<String> {
    let stops = objects(theme.and_then(|t| t.get("gradientColors")));
    let primary = |s: &Value| s.get("isPrimary").and_then(Value::as_bool) == Some(true);
    stops
        .iter()
        .filter(|s| primary(s))
        .chain(stops.iter().filter(|s| !primary(s)))
        .filter_map(|stop| {
            let c = stop.get("c")?;
            if let Some(parts) = c.as_array().filter(|a| a.len() >= 3) {
                let n = |i: usize| parts[i].as_f64().unwrap_or(0.0) / 255.0;
                return Some(hex(n(0), n(1), n(2)));
            }
            let css = c.as_str()?;
            (css.starts_with('#') && css.len() == 7 && u32::from_str_radix(&css[1..], 16).is_ok())
                .then(|| css.to_uppercase())
        })
        .collect()
}

fn flag(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool) == Some(true) || value.and_then(Value::as_str) == Some("true")
}

fn container(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|f| f as i64))
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .filter(|id| *id > 0)
}

fn objects(value: Option<&Value>) -> Vec<&Value> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter(|v| v.is_object()).collect())
        .unwrap_or_default()
}

fn text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    fn profile(id: &str) -> PathBuf {
        fixture(&format!("home/Library/Application Support/zen/{id}"))
    }

    fn titles(nodes: &[PinNode]) -> Vec<String> {
        nodes
            .iter()
            .map(|n| {
                if n.url.is_some() {
                    n.title.clone()
                } else {
                    format!("{}[{}]", n.title, titles(&n.children).join(", "))
                }
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn a_prefs_file_that_never_ends_is_skipped_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let fifo =
            std::ffi::CString::new(dir.path().join("prefs.js").display().to_string()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let path = dir.path().to_path_buf();
        let (done, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(separate_essentials(&path));
        });
        assert!(
            answer
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the read gives up")
        );
    }

    #[test]
    fn workspaces_folders_and_essentials() {
        let main = "Profiles/zen12345.Default (release)";
        let sidebar = load(&profile(main), main).unwrap();
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Work", "Space 2"]
        );
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(SpaceSuggestion::pinned_count)
                .collect::<Vec<_>>(),
            vec![5, 2]
        );
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(|s| s.tabs.len())
                .collect::<Vec<_>>(),
            vec![2, 1]
        );
        let work = &sidebar.spaces[0];
        assert_eq!(work.emoji.as_deref(), Some("\u{1F4BC}"));
        assert_eq!(work.color.as_deref(), Some("#FF0080"));
        assert_eq!(sidebar.spaces[1].color.as_deref(), Some("#00FF00"));
        assert_eq!(
            titles(&work.pinned),
            vec![
                "Team chat",
                "Docs[Nested[Nested page], [Left, Right], Doc A]"
            ]
        );
        assert_eq!(work.pinned[0].page_title.as_deref(), Some("Chat"));
        let docs = &work.pinned[1];
        assert_eq!(docs.children[1].role.as_deref(), Some(crate::SPLIT_ROLE));
        assert_eq!(titles(&docs.children[1].children), vec!["Left", "Right"]);
    }

    #[test]
    fn containers_keep_their_pins_and_essentials_apart() {
        let dir = profile("Profiles/cnt00000.Containers");
        let sidebar = load(&dir, "boxes").unwrap();
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(|s| s.container)
                .collect::<Vec<_>>(),
            vec![None, Some(2), Some(3), None]
        );
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(|s| titles(&s.pinned))
                .collect::<Vec<_>>(),
            vec![
                vec!["Home pin".to_owned()],
                vec!["Work pin".to_owned(), "Projects[Project]".to_owned()],
                vec!["Bank pin".to_owned(), "Lost pin".to_owned()],
                vec!["Side pin".to_owned()],
            ]
        );
        assert_eq!(
            sidebar
                .essentials
                .iter()
                .map(|t| t.container)
                .collect::<Vec<_>>(),
            vec![None, Some(2), Some(2), Some(3)]
        );
        assert!(sidebar.separate_essentials);
        let names = container_names(&dir);
        assert_eq!(names.get(&1).map(String::as_str), Some("Personal"));
        assert_eq!(names.get(&3).map(String::as_str), Some("Bank"));
    }

    #[test]
    fn workspaces_come_from_places_before_zen_kept_them_in_its_session() {
        let sidebar = load(&profile("Profiles/plc00000.Places"), "places").unwrap();
        assert_eq!(
            sidebar
                .spaces
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Home", "Lab"]
        );
        assert_eq!(sidebar.spaces[0].emoji.as_deref(), Some("\u{1F3E0}"));
        assert_eq!(sidebar.spaces[0].color.as_deref(), Some("#0080FF"));
        assert_eq!(
            titles(&sidebar.spaces[0].pinned),
            vec!["Home pin", "Reading[Read]"]
        );
        assert!(!sidebar.separate_essentials);
    }

    #[test]
    fn recovery_backup_is_read_after_clean_and_before_dated_backups() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("zen-sessions-backup");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(dir.path().join("zen-sessions.jsonlz4"), b"corrupt").unwrap();
        let session = serde_json::json!({
            "spaces": [{"uuid": "{space}", "name": "Recovered"}],
            "folders": [],
            "tabs": [{
                "zenPinnedId": "p-1",
                "pinned": true,
                "entries": [{"url": "https://recovered.example/", "title": "Recovered pin"}]
            }]
        });
        let compressed = crate::firefox::mozlz4(session.to_string().as_bytes());
        std::fs::write(backups.join("recovery.baklz4"), &compressed).unwrap();
        std::fs::write(
            backups.join("zen-sessions-2026-01-01-00.jsonlz4"),
            &compressed,
        )
        .unwrap();
        let names: Vec<String> = session_files(dir.path())
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "zen-sessions.jsonlz4",
                "recovery.baklz4",
                "zen-sessions-2026-01-01-00.jsonlz4"
            ]
        );
        let sidebar = load(dir.path(), "p").unwrap();
        assert_eq!(sidebar.spaces[0].name, "Recovered");
        assert_eq!(titles(&sidebar.spaces[0].pinned), vec!["Recovered pin"]);
    }

    #[test]
    fn unnamed_default_container_identities_get_default_names() {
        let dir = tempfile::tempdir().unwrap();
        let containers = dir.path().join("containers.json");
        std::fs::write(
            &containers,
            r#"{"version":9,"lastUserContextId":5,"identities":[
                {"userContextId":1,"public":true,"icon":"fingerprint","color":"blue"},
                {"userContextId":2,"public":true,"icon":"briefcase","color":"orange"},
                {"userContextId":3,"public":true,"icon":"dollar","color":"green"},
                {"userContextId":4,"public":true,"icon":"cart","color":"pink"},
                {"userContextId":5,"public":false,"icon":"","color":"","name":"Internal"}
            ]}"#,
        )
        .unwrap();
        let names = container_names(dir.path());
        assert_eq!(names.get(&1).map(String::as_str), Some("Personal"));
        assert_eq!(names.get(&2).map(String::as_str), Some("Work"));
        assert_eq!(names.get(&3).map(String::as_str), Some("Banking"));
        assert_eq!(names.get(&4).map(String::as_str), Some("Shopping"));
        assert!(!names.contains_key(&5));
        std::fs::write(
            &containers,
            r#"{"identities":[{"userContextId":2,"public":true,"icon":"custom"}]}"#,
        )
        .unwrap();
        assert_eq!(
            container_names(dir.path()).get(&2).map(String::as_str),
            Some("Work")
        );
    }

    #[test]
    fn open_split_views_keep_their_panes_together() {
        let session = serde_json::json!({
            "spaces": [{"uuid": "{s}", "name": "Home"}],
            "folders": [],
            "groups": [],
            "splitViewData": [
                {
                    "groupId": "split-a",
                    "gridType": "vsep",
                    "layoutTree": {},
                    "tabs": ["a-1", "a-2"]
                },
                {
                    "groupId": "split-b",
                    "gridType": "hsep",
                    "layoutTree": {},
                    "tabs": ["b-1", "b-2"]
                }
            ],
            "tabs": [
                {
                    "zenSyncId": "first",
                    "entries": [{"url": "https://first.example/", "title": "First"}]
                },
                {
                    "zenSyncId": "a-1",
                    "groupId": "split-a",
                    "entries": [{"url": "https://a1.example/", "title": "A1"}]
                },
                {
                    "zenSyncId": "a-2",
                    "groupId": "split-a",
                    "entries": [{"url": "https://a2.example/", "title": "A2"}]
                },
                {
                    "zenSyncId": "middle",
                    "groupId": "regular-group",
                    "entries": [{"url": "https://middle.example/", "title": "Middle"}]
                },
                {
                    "zenSyncId": "b-1",
                    "entries": [{"url": "https://b1.example/", "title": "B1"}]
                },
                {
                    "zenSyncId": "b-2",
                    "entries": [{"url": "https://b2.example/", "title": "B2"}]
                }
            ]
        });
        let sidebar = parse(session.to_string().as_bytes(), "p", &[]).unwrap();
        let tabs = &sidebar.spaces[0].tabs;
        assert_eq!(
            tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            [
                "https://first.example/",
                "https://a1.example/",
                "https://a2.example/",
                "https://middle.example/",
                "https://b1.example/",
                "https://b2.example/"
            ]
        );
        assert_eq!(
            tabs.iter()
                .map(|t| t.split_id.as_deref())
                .collect::<Vec<_>>(),
            [
                None,
                Some("split-a"),
                Some("split-a"),
                None,
                Some("split-b"),
                Some("split-b")
            ]
        );
    }

    fn png_image(width: u32, height: u32, idat: usize) -> Vec<u8> {
        let mut bytes = crate::favicons::PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 13]);
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(&(idat as u32).to_be_bytes());
        bytes.extend_from_slice(b"IDAT");
        bytes.extend(std::iter::repeat_n(0u8, idat));
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(b"IEND");
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes
    }

    fn data_uri(mime: &str, data: &[u8]) -> Value {
        use base64::Engine;
        Value::String(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(data)
        ))
    }

    fn decoded_icon(value: &Value) -> Option<Vec<u8>> {
        use base64::Engine;
        png(Some(value)).map(|encoded| {
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap()
        })
    }

    #[test]
    fn session_icons_decode_pngs_icos_and_remote_images() {
        use base64::Engine;
        let icon = png_image(192, 192, 1);
        assert_eq!(
            decoded_icon(&data_uri("image/png", &icon)).as_deref(),
            Some(icon.as_slice())
        );
        let large = png_image(256, 256, 24_000);
        assert_eq!(
            decoded_icon(&data_uri("image/png", &large)).as_deref(),
            Some(large.as_slice())
        );
        assert!(decoded_icon(&data_uri("image/png", &png_image(512, 512, 1))).is_none());
        assert!(decoded_icon(&data_uri("image/png", &png_image(192, 192, 32 * 1024))).is_none());
        let svg = Value::String(format!(
            "data:image/svg+xml;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"<svg></svg>")
        ));
        assert!(decoded_icon(&svg).is_none());

        let embedded = png_image(256, 256, 1);
        let stub = vec![0u8; 40];
        let directory = 6 + 16 * 2;
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        ico.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(stub.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(directory as u32).to_le_bytes());
        ico.extend_from_slice(&[0, 0, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(embedded.len() as u32).to_le_bytes());
        ico.extend_from_slice(&((directory + stub.len()) as u32).to_le_bytes());
        ico.extend_from_slice(&stub);
        ico.extend_from_slice(&embedded);
        assert_eq!(
            decoded_icon(&data_uri("image/x-icon", &ico)).as_deref(),
            Some(embedded.as_slice())
        );
        let mut bmp_only = vec![0, 0, 1, 0, 1, 0];
        bmp_only.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
        bmp_only.extend_from_slice(&(stub.len() as u32).to_le_bytes());
        bmp_only.extend_from_slice(&(22u32).to_le_bytes());
        bmp_only.extend_from_slice(&stub);
        assert!(decoded_icon(&data_uri("image/x-icon", &bmp_only)).is_none());

        let base64 = base64::engine::general_purpose::STANDARD.encode(&icon);
        let encoded: String = format!("data:image/png;base64,{base64}")
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() {
                    (byte as char).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect();
        let remote = Value::String(format!("moz-remote-image://?url={encoded}"));
        assert_eq!(decoded_icon(&remote).as_deref(), Some(icon.as_slice()));
        assert_eq!(
            percent_decoded("a+b%2Bc").as_deref(),
            Some(b"a+b+c".as_slice())
        );
    }
}
