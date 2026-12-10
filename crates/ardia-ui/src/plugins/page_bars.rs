use std::collections::BTreeMap;
use std::sync::Arc;

use ardia_state::BrowserState;
use parking_lot::RwLock;

use crate::content::developer_bar::developer_host;
use crate::msg::Msg;

pub const DIVIDER: &str = "|";
pub const SETTING: &str = "pluginSiteSwitches";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarAction {
    SiteControls,
    Address,
    CopyLink,
    Console,
    Network,
    Inspect,
    Extensions,
    Split,
}

impl BarAction {
    pub const ALL: [BarAction; 8] = [
        BarAction::SiteControls,
        BarAction::Address,
        BarAction::CopyLink,
        BarAction::Console,
        BarAction::Network,
        BarAction::Inspect,
        BarAction::Extensions,
        BarAction::Split,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BarAction::SiteControls => "siteControls",
            BarAction::Address => "address",
            BarAction::CopyLink => "copyLink",
            BarAction::Console => "console",
            BarAction::Network => "network",
            BarAction::Inspect => "inspect",
            BarAction::Extensions => "extensions",
            BarAction::Split => "split",
        }
    }

    pub fn parse(name: &str) -> Option<BarAction> {
        BarAction::ALL
            .into_iter()
            .find(|action| action.name() == name)
    }

    pub fn is_tool(self) -> bool {
        matches!(
            self,
            BarAction::Console | BarAction::Network | BarAction::Inspect
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarButton {
    Divider,
    Action(BarAction),
}

impl BarButton {
    pub fn parse(text: &str) -> Option<BarButton> {
        if text == DIVIDER {
            Some(BarButton::Divider)
        } else {
            BarAction::parse(text).map(BarButton::Action)
        }
    }
}

pub const DEVELOPER_BUTTONS: [BarButton; 10] = [
    BarButton::Action(BarAction::SiteControls),
    BarButton::Action(BarAction::Address),
    BarButton::Action(BarAction::CopyLink),
    BarButton::Divider,
    BarButton::Action(BarAction::Console),
    BarButton::Action(BarAction::Network),
    BarButton::Action(BarAction::Inspect),
    BarButton::Divider,
    BarButton::Action(BarAction::Extensions),
    BarButton::Action(BarAction::Split),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteSwitch {
    pub key: String,
    pub title: String,
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageBar {
    pub switch: String,
    pub buttons: Vec<BarButton>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSiteControls {
    pub plugin: String,
    pub switches: Vec<SiteSwitch>,
    pub page_bar: Option<PageBar>,
    pub private_windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchRow {
    pub plugin: String,
    pub switch: SiteSwitch,
    pub on: bool,
}

#[derive(Clone, Default)]
pub struct SiteControlsBook(Arc<RwLock<BTreeMap<String, Arc<PluginSiteControls>>>>);

impl SiteControlsBook {
    pub fn register(&self, controls: PluginSiteControls) {
        self.0
            .write()
            .insert(controls.plugin.clone(), Arc::new(controls));
    }

    pub fn release(&self, plugin: &str) -> bool {
        self.0.write().remove(plugin).is_some()
    }

    pub fn all(&self) -> Vec<Arc<PluginSiteControls>> {
        self.0.read().values().cloned().collect()
    }
}

pub fn switch_id(plugin: &str, key: &str) -> String {
    format!("{plugin}/{key}")
}

pub fn switch_on(state: &BrowserState, plugin: &str, key: &str, url: &str) -> bool {
    developer_host(url).is_some_and(|host| {
        state
            .settings
            .plugin_site_switches
            .get(&switch_id(plugin, key))
            .is_some_and(|hosts| hosts.contains(&host))
    })
}

pub fn set_switch(state: &BrowserState, plugin: &str, key: &str, url: &str, on: bool) -> Vec<Msg> {
    let Some(host) = developer_host(url) else {
        return Vec::new();
    };
    if switch_on(state, plugin, key, url) == on {
        return Vec::new();
    }
    let id = switch_id(plugin, key);
    let mut switches = state.settings.plugin_site_switches.clone();
    let hosts = switches.entry(id.clone()).or_default();
    if on {
        hosts.push(host);
    } else {
        hosts.retain(|kept| *kept != host);
        if hosts.is_empty() {
            switches.shift_remove(&id);
        }
    }
    vec![
        Msg::Store(ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set(SETTING, switches),
            from_sync: false,
        }),
        Msg::Count(if on {
            "plugin_site_switch_on"
        } else {
            "plugin_site_switch_off"
        }),
    ]
}

pub fn switch_rows(
    plugins: &[Arc<PluginSiteControls>],
    state: &BrowserState,
    url: &str,
) -> Vec<SwitchRow> {
    if developer_host(url).is_none() {
        return Vec::new();
    }
    plugins
        .iter()
        .flat_map(|controls| {
            controls.switches.iter().map(|switch| SwitchRow {
                plugin: controls.plugin.clone(),
                switch: switch.clone(),
                on: switch_on(state, &controls.plugin, &switch.key, url),
            })
        })
        .collect()
}

pub fn page_bar(
    plugins: &[Arc<PluginSiteControls>],
    state: &BrowserState,
    url: &str,
    private: bool,
) -> Option<Vec<BarButton>> {
    plugins.iter().find_map(|controls| {
        if private && !controls.private_windows {
            return None;
        }
        let bar = controls.page_bar.as_ref()?;
        switch_on(state, &controls.plugin, &bar.switch, url).then(|| bar.buttons.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn developer_mode() -> Arc<PluginSiteControls> {
        Arc::new(PluginSiteControls {
            plugin: "developer-mode".into(),
            switches: vec![SiteSwitch {
                key: "on".into(),
                title: "Developer Mode".into(),
                icon: "hammer".into(),
            }],
            page_bar: Some(PageBar {
                switch: "on".into(),
                buttons: DEVELOPER_BUTTONS.to_vec(),
            }),
            private_windows: false,
        })
    }

    fn after(state: &BrowserState, msgs: &[Msg]) -> BrowserState {
        let mut next = state.clone();
        for msg in msgs {
            if let Msg::Store(ardia_state::Action::UpdateSettings { patch, .. }) = msg {
                let value = patch.get(SETTING).expect("patch saves the switches");
                Arc::make_mut(&mut next.settings)
                    .set(SETTING, value)
                    .expect("valid switches");
            }
        }
        next
    }

    #[test]
    fn every_button_name_round_trips() {
        for action in BarAction::ALL {
            assert_eq!(BarAction::parse(action.name()), Some(action));
        }
        assert_eq!(BarButton::parse("|"), Some(BarButton::Divider));
        assert_eq!(BarButton::parse("bogus"), None);
    }

    #[test]
    fn a_page_bar_shows_only_on_hosts_whose_switch_is_on() {
        let plugins = [developer_mode()];
        let off = BrowserState::default();
        assert_eq!(
            page_bar(&plugins, &off, "http://localhost:3000/", false),
            None
        );
        let msgs = set_switch(
            &off,
            "developer-mode",
            "on",
            "http://localhost:3000/app",
            true,
        );
        assert!(msgs.contains(&Msg::Count("plugin_site_switch_on")));
        let on = after(&off, &msgs);
        assert_eq!(
            on.settings.plugin_site_switches.get("developer-mode/on"),
            Some(&vec!["localhost".to_owned()])
        );
        assert_eq!(
            page_bar(&plugins, &on, "http://localhost:5173/", false),
            Some(DEVELOPER_BUTTONS.to_vec())
        );
        assert_eq!(
            page_bar(&plugins, &on, "http://localhost:5173/", true),
            None
        );
        assert_eq!(page_bar(&plugins, &on, "https://example.com/", false), None);
        assert_eq!(page_bar(&[], &on, "http://localhost:3000/", false), None);
        let rows = switch_rows(&plugins, &on, "http://localhost:3000/");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].on);
        assert!(switch_rows(&plugins, &on, "file:///tmp/x").is_empty());
        assert!(set_switch(&on, "developer-mode", "on", "http://localhost/", true).is_empty());
        let off_again = after(
            &on,
            &set_switch(&on, "developer-mode", "on", "http://localhost/", false),
        );
        assert!(off_again.settings.plugin_site_switches.is_empty());
    }

    #[test]
    fn one_bar_shows_per_page_and_the_lowest_plugin_id_wins() {
        let bar = |plugin: &str, action: BarAction, private_windows: bool| PluginSiteControls {
            plugin: plugin.into(),
            switches: vec![SiteSwitch {
                key: "on".into(),
                title: plugin.into(),
                icon: "hammer".into(),
            }],
            page_bar: Some(PageBar {
                switch: "on".into(),
                buttons: vec![BarButton::Action(action)],
            }),
            private_windows,
        };
        let book = SiteControlsBook::default();
        for controls in [
            bar("z-tools", BarAction::Network, true),
            bar("a-tools", BarAction::Console, false),
        ] {
            book.register(controls);
        }
        let plugins = book.all();
        let url = "http://localhost:3000/";
        let mut state = BrowserState::default();
        for plugin in ["z-tools", "a-tools"] {
            state = after(&state, &set_switch(&state, plugin, "on", url, true));
        }
        assert_eq!(
            page_bar(&plugins, &state, url, false),
            Some(vec![BarButton::Action(BarAction::Console)])
        );
        assert_eq!(
            page_bar(&plugins, &state, url, true),
            Some(vec![BarButton::Action(BarAction::Network)])
        );
        state = after(&state, &set_switch(&state, "a-tools", "on", url, false));
        assert_eq!(
            page_bar(&plugins, &state, url, false),
            Some(vec![BarButton::Action(BarAction::Network)])
        );
        assert_eq!(switch_rows(&plugins, &state, url).len(), 2);
    }
}
