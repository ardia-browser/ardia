use ardia_ui::host::PluginLine;
use ardia_ui::plugins::disclosure::{AccessItem, Blast};

use super::super::capabilities::Capability;
use super::super::manifest::ManifestV3;

fn detail_items(blast: Blast, details: Option<&Vec<String>>, fallback: &str) -> Vec<AccessItem> {
    match details {
        None => Vec::new(),
        Some(list) if list.is_empty() => vec![AccessItem {
            blast,
            detail: fallback.to_owned(),
        }],
        Some(list) => vec![AccessItem {
            blast,
            detail: format!(
                "Plugin says it uses: {} (granting allows {fallback})",
                list.join(", ")
            ),
        }],
    }
}

pub fn access_items(manifest: &ManifestV3) -> Vec<AccessItem> {
    let caps = &manifest.capabilities;
    let mut items = Vec::new();
    items.extend(detail_items(
        Blast::Subprocesses,
        caps.process.as_ref(),
        "any program",
    ));
    items.extend(detail_items(
        Blast::Filesystem,
        caps.fs.as_ref(),
        "any file",
    ));
    items.extend(detail_items(
        Blast::Network,
        caps.net.as_ref(),
        "any server",
    ));
    if let Some(detail) =
        super::super::capabilities::programs_disclosure(&manifest.contributions.programs)
    {
        items.push(AccessItem {
            blast: Blast::Subprocesses,
            detail,
        });
    }
    let mut flagged = |on: bool, blast: Blast, detail: &str| {
        if on {
            items.push(AccessItem {
                blast,
                detail: detail.to_owned(),
            });
        }
    };
    flagged(
        caps.has(Capability::ArdiaData),
        Blast::Filesystem,
        "Ardia's internal data and config folders (profiles, sessions, history, favicons)",
    );
    flagged(
        caps.has(Capability::FullAccess),
        Blast::Engine,
        "full browser access across state, engine, tabs, files, network and processes",
    );
    flagged(
        caps.has(Capability::State) && !caps.has(Capability::FullAccess),
        Blast::Engine,
        "full browser state snapshots, layouts, groups, splits and change events",
    );
    flagged(
        caps.has(Capability::Engine) && !caps.has(Capability::FullAccess),
        Blast::Engine,
        "direct Chromium and WebKit engine service calls",
    );
    flagged(
        caps.has(Capability::Cdp),
        Blast::Cdp,
        "DevTools sessions: page contents, scripts, cookies and site storage on tabs",
    );
    flagged(
        caps.has(Capability::Tabs),
        Blast::BrowserTabs,
        "tabs, layouts and live tab events",
    );
    flagged(
        caps.has(Capability::Browser),
        Blast::BrowserTabs,
        "windows, tabs, groups, splits, bookmarks, history, settings and all control methods",
    );
    flagged(
        caps.has(Capability::State)
            || caps.has(Capability::Browser)
            || caps.has(Capability::Tabs)
            || caps.has(Capability::FullAccess),
        Blast::BrowserTabs,
        "may keep its own local copy of browser data it reads; clearing history notifies the plugin (per-profile plugin storage is wiped when a profile is deleted)",
    );
    flagged(
        caps.has(Capability::Chrome),
        Blast::ChromeOverrides,
        "panels and toolbar items",
    );
    flagged(
        manifest.needs_ui_overrides(),
        Blast::ChromeOverrides,
        "wraps or replaces parts of the window",
    );
    flagged(
        caps.has(Capability::WindowRoot),
        Blast::ChromeOverrides,
        "the whole window",
    );
    flagged(
        caps.has(Capability::TabViewport),
        Blast::ChromeOverrides,
        "live tabs in its panels",
    );
    flagged(
        caps.has(Capability::Shortcuts),
        Blast::ChromeOverrides,
        "keyboard shortcuts",
    );
    flagged(
        caps.has(Capability::Secrets),
        Blast::SecretsClipboard,
        "its own secrets",
    );
    flagged(
        caps.has(Capability::Clipboard),
        Blast::SecretsClipboard,
        "the clipboard",
    );
    for origin in &caps.webview {
        items.push(AccessItem {
            blast: Blast::WebViewOrigins,
            detail: origin.clone(),
        });
    }
    items.extend(page_items(manifest));
    items.extend(appearance_items(manifest));
    items
}

pub const CONTROLS_ARDIA_LINE: &str = "Ardia control: the ardia command and programs you let in can use every tab and page, your signed-in sites, and uploads and downloads";
pub const FULL_ACCESS_LINE: &str = "Full access: enabled plugins can read and write files, run programs, and control tabs, private windows, and settings";
pub const PRIVATE_WINDOWS_LINE: &str =
    "Private Windows: its panels and tab events reach private windows";

fn sentence_start(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub fn what_it_gets(manifest: &ManifestV3, controls_ardia: bool) -> Vec<PluginLine> {
    let items = access_items(manifest);
    let mut lines = Vec::new();
    if controls_ardia {
        lines.push(PluginLine {
            icon: Blast::Subprocesses.symbol().to_owned(),
            text: CONTROLS_ARDIA_LINE.to_owned(),
        });
    }
    lines.push(PluginLine {
        icon: Blast::Engine.symbol().to_owned(),
        text: FULL_ACCESS_LINE.to_owned(),
    });
    for blast in Blast::ALL {
        let details: Vec<String> = items
            .iter()
            .filter(|item| item.blast == blast)
            .map(|item| sentence_start(&item.detail))
            .collect();
        if !details.is_empty() {
            lines.push(PluginLine {
                icon: blast.symbol().to_owned(),
                text: format!("{}: {}", blast.title(), details.join("; ")),
            });
        }
    }
    if manifest.capabilities.has(Capability::PrivateWindows) {
        lines.push(PluginLine {
            icon: Blast::BrowserTabs.symbol().to_owned(),
            text: PRIVATE_WINDOWS_LINE.to_owned(),
        });
    }
    lines
}

fn listed(items: &[String], limit: usize) -> String {
    let shown: Vec<&str> = items.iter().take(limit).map(String::as_str).collect();
    match items.len().saturating_sub(limit) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

pub fn page_items(manifest: &ManifestV3) -> Vec<AccessItem> {
    let contributions = &manifest.contributions;
    let mut items = Vec::new();
    if manifest.capabilities.has(Capability::Extensions) || !contributions.extensions.is_empty() {
        let names: Vec<String> = contributions
            .extensions
            .iter()
            .map(|decl| decl.name.clone())
            .collect();
        items.push(AccessItem {
            blast: Blast::PageScripts,
            detail: if names.is_empty() {
                "installs its own Chrome extensions in your profiles".to_owned()
            } else {
                format!(
                    "installs Chrome extensions in your profiles: {} (removed when turned off; your own extensions are never touched)",
                    listed(&names, 6)
                )
            },
        });
    }
    for extension in &contributions.extensions {
        for permission in &extension.permissions {
            items.push(AccessItem {
                blast: Blast::PageScripts,
                detail: format!("{}: {permission}", extension.name),
            });
        }
    }
    if let Some(declared) = manifest.capabilities.scripts.as_ref() {
        let mut sites = contributions.page_matches();
        sites.extend(declared.iter().cloned());
        sites.sort();
        sites.dedup();
        items.push(AccessItem {
            blast: Blast::PageScripts,
            detail: if declared.is_empty() {
                "runs scripts and styles on any http(s) site, and talks to them over a private local bridge".to_owned()
            } else {
                format!(
                    "runs scripts and styles on {}, and talks to them over a private local bridge",
                    listed(&sites, 6)
                )
            },
        });
    }
    if !contributions.themes.is_empty() || manifest.capabilities.has(Capability::UiOverrides) {
        let sites = contributions.theme_sites();
        items.push(AccessItem {
            blast: Blast::ChromeOverrides,
            detail: if sites.is_empty() {
                "restyles Ardia's colors, glass and corners".to_owned()
            } else {
                format!(
                    "restyles Ardia's colors, glass and corners, with its own look on {}",
                    listed(&sites, 6)
                )
            },
        });
    }
    items
}

pub fn appearance_items(manifest: &ManifestV3) -> Vec<AccessItem> {
    let mut items: Vec<AccessItem> = manifest
        .themes
        .iter()
        .map(|theme| AccessItem {
            blast: Blast::Appearance,
            detail: if theme.default {
                format!(
                    "Theme {}, used while config.json picks no theme",
                    theme.title
                )
            } else {
                format!("Theme {}", theme.title)
            },
        })
        .collect();
    if !manifest.settings.is_empty() {
        let keys: Vec<&str> = manifest
            .settings
            .iter()
            .map(|setting| setting.key.as_str())
            .collect();
        items.push(AccessItem {
            blast: Blast::Appearance,
            detail: format!(
                "Settings {}, put back when it's turned off",
                keys.join(", ")
            ),
        });
    }
    items
}
