use serde::Serialize;
use serde_json::{Map, Value};

use ardia_ui::plugins::page_bars::{BarButton, PageBar, PluginSiteControls, SiteSwitch};

use super::contributions::valid_item_id;
use super::manifest::{clean_text, object_list};

pub const MAX_SITE_SWITCHES: usize = 4;
pub const MAX_PAGE_BAR_BUTTONS: usize = 16;
pub const MAX_SWITCH_TITLE_BYTES: usize = 64;
pub const MAX_ICON_BYTES: usize = 64;
pub const LOOKS: &[&str] = &["stripes"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SiteSwitchDecl {
    pub key: String,
    pub title: String,
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBarDecl {
    pub look: String,
    pub site_switch: String,
    pub buttons: Vec<String>,
}

pub fn valid_icon(icon: &str) -> bool {
    !icon.is_empty()
        && icon.len() <= MAX_ICON_BYTES
        && icon
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.')
        && !icon.starts_with('.')
        && !icon.ends_with('.')
        && !icon.contains("..")
}

fn only_keys(item: &Map<String, Value>, keys: &[&str], at: &str, problems: &mut Vec<String>) {
    for key in item.keys().filter(|key| !keys.contains(&key.as_str())) {
        problems.push(format!("{at}.{key} isn't a key of {at}"));
    }
}

pub fn read_site_switches(
    contributes: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Vec<SiteSwitchDecl> {
    let mut out: Vec<SiteSwitchDecl> = Vec::new();
    for (index, item) in object_list(contributes, "siteSwitches", MAX_SITE_SWITCHES, problems)
        .into_iter()
        .enumerate()
    {
        let at = format!("contributes.siteSwitches[{index}]");
        let before = problems.len();
        only_keys(item, &["key", "title", "icon"], &at, problems);
        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default();
        let (key, title, icon) = (text("key"), text("title"), text("icon"));
        if !valid_item_id(key) {
            problems.push(format!(
                "{at}.key must be 1 to 64 letters, digits, dashes or underscores"
            ));
        } else if out.iter().any(|kept| kept.key == key) {
            problems.push(format!("{at}.key {key} is already used"));
        }
        if title.is_empty() || !clean_text(title, MAX_SWITCH_TITLE_BYTES) {
            problems.push(format!(
                "{at}.title must be 1 to {MAX_SWITCH_TITLE_BYTES} bytes"
            ));
        }
        if !valid_icon(icon) {
            problems.push(format!(
                "{at}.icon must be a symbol name like hammer or wrench.and.screwdriver"
            ));
        }
        if problems.len() == before {
            out.push(SiteSwitchDecl {
                key: key.to_owned(),
                title: title.to_owned(),
                icon: icon.to_owned(),
            });
        }
    }
    out
}

pub fn read_page_bar(
    contributes: &Map<String, Value>,
    switches: &[SiteSwitchDecl],
    problems: &mut Vec<String>,
) -> Option<PageBarDecl> {
    let at = "contributes.pageBar";
    let bar = match contributes.get("pageBar")? {
        Value::Object(bar) => bar,
        _ => {
            problems.push(format!("{at} must be an object"));
            return None;
        }
    };
    let before = problems.len();
    only_keys(bar, &["look", "when", "buttons"], at, problems);
    let look = match bar.get("look") {
        None => LOOKS[0],
        Some(Value::String(look)) if LOOKS.contains(&look.as_str()) => look.as_str(),
        Some(_) => {
            problems.push(format!("{at}.look must be stripes"));
            LOOKS[0]
        }
    };
    let site_switch = match bar.get("when") {
        Some(Value::Object(when)) => {
            only_keys(when, &["siteSwitch"], &format!("{at}.when"), problems);
            when.get("siteSwitch").and_then(Value::as_str)
        }
        _ => None,
    };
    let site_switch = site_switch.filter(|key| switches.iter().any(|s| s.key == *key));
    if site_switch.is_none() {
        problems.push(format!(
            "{at}.when.siteSwitch must name one of this plugin's siteSwitches"
        ));
    }
    let buttons: Vec<String> = match bar.get("buttons") {
        Some(Value::Array(list)) if !list.is_empty() && list.len() <= MAX_PAGE_BAR_BUTTONS => list
            .iter()
            .enumerate()
            .filter_map(|(index, button)| {
                let name = button.as_str().filter(|name| BarButton::parse(name).is_some());
                if name.is_none() {
                    problems.push(format!(
                        "{at}.buttons[{index}] must be |, siteControls, address, copyLink, console, network, inspect, extensions or split"
                    ));
                }
                let repeated = name.filter(|name| {
                    *name != ardia_ui::plugins::page_bars::DIVIDER
                        && list[..index].iter().any(|earlier| earlier.as_str() == Some(name))
                });
                if let Some(name) = repeated {
                    problems.push(format!("{at}.buttons[{index}] repeats {name}"));
                }
                name.map(str::to_owned)
            })
            .collect(),
        _ => {
            problems.push(format!(
                "{at}.buttons must be a list of 1 to {MAX_PAGE_BAR_BUTTONS} buttons"
            ));
            Vec::new()
        }
    };
    (problems.len() == before).then(|| PageBarDecl {
        look: look.to_owned(),
        site_switch: site_switch.unwrap_or_default().to_owned(),
        buttons,
    })
}

pub fn site_controls(
    plugin: &str,
    switches: &[SiteSwitchDecl],
    page_bar: Option<&PageBarDecl>,
    private_windows: bool,
) -> Option<PluginSiteControls> {
    if switches.is_empty() {
        return None;
    }
    Some(PluginSiteControls {
        plugin: plugin.to_owned(),
        switches: switches
            .iter()
            .map(|decl| SiteSwitch {
                key: decl.key.clone(),
                title: decl.title.clone(),
                icon: decl.icon.clone(),
            })
            .collect(),
        page_bar: page_bar.map(|bar| PageBar {
            switch: bar.site_switch.clone(),
            buttons: bar
                .buttons
                .iter()
                .filter_map(|name| BarButton::parse(name))
                .collect(),
        }),
        private_windows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(contributes: Value) -> (Vec<SiteSwitchDecl>, Option<PageBarDecl>, Vec<String>) {
        let contributes = contributes.as_object().cloned().unwrap_or_default();
        let mut problems = Vec::new();
        let switches = read_site_switches(&contributes, &mut problems);
        let bar = read_page_bar(&contributes, &switches, &mut problems);
        (switches, bar, problems)
    }

    #[test]
    fn the_developer_mode_page_bar_reads_whole() {
        let (switches, bar, problems) = read(json!({
            "siteSwitches": [{ "key": "on", "title": "Developer Mode", "icon": "hammer" }],
            "pageBar": {
                "look": "stripes",
                "when": { "siteSwitch": "on" },
                "buttons": ["siteControls", "address", "copyLink", "|", "console", "network", "inspect", "|", "extensions", "split"]
            }
        }));
        assert!(problems.is_empty(), "{problems:?}");
        let controls =
            site_controls("developer-mode", &switches, bar.as_ref(), false).expect("controls");
        assert_eq!(controls.switches[0].title, "Developer Mode");
        assert_eq!(
            controls.page_bar.expect("page bar").buttons,
            ardia_ui::plugins::page_bars::DEVELOPER_BUTTONS.to_vec()
        );
    }

    #[test]
    fn broken_switches_and_bars_say_what_to_fix() {
        let (_, bar, problems) = read(json!({
            "siteSwitches": [
                { "key": "on", "title": "On", "icon": "hammer" },
                { "key": "on", "title": "", "icon": "Not An Icon", "extra": 1 }
            ],
            "pageBar": {
                "look": "glass",
                "when": { "siteSwitch": "missing", "localAddresses": "x" },
                "buttons": ["console", "bogus", "|", "|", "console"]
            }
        }));
        assert!(bar.is_none());
        for expected in [
            "contributes.siteSwitches[1].extra isn't a key of contributes.siteSwitches[1]",
            "contributes.siteSwitches[1].key on is already used",
            "contributes.siteSwitches[1].title must be 1 to 64 bytes",
            "contributes.siteSwitches[1].icon must be a symbol name like hammer or wrench.and.screwdriver",
            "contributes.pageBar.look must be stripes",
            "contributes.pageBar.when.localAddresses isn't a key of contributes.pageBar.when",
            "contributes.pageBar.when.siteSwitch must name one of this plugin's siteSwitches",
            "contributes.pageBar.buttons[1] must be |, siteControls, address, copyLink, console, network, inspect, extensions or split",
            "contributes.pageBar.buttons[4] repeats console",
        ] {
            assert!(
                problems.iter().any(|p| p == expected),
                "{expected}\n{problems:#?}"
            );
        }
        let (_, _, problems) = read(json!({ "pageBar": { "when": {}, "buttons": [] } }));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("must be a list of 1 to 16"))
        );
    }

    #[test]
    fn a_plugin_without_switches_adds_no_site_controls() {
        assert_eq!(site_controls("x", &[], None, true), None);
        assert!(valid_icon("wrench.and.screwdriver"));
        for bad in ["", ".hammer", "hammer.", "Hammer", "ham mer", "a..b"] {
            assert!(!valid_icon(bad), "{bad}");
        }
    }
}
