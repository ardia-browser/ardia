use crate::primitives::tokens::typography::TextRole;
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*,
};

use crate::look::Palette;
use crate::primitives::controls::Toggle;
use crate::primitives::list::{Row, group};
use crate::primitives::tokens::space;
use crate::primitives::tokens::type_size;
use crate::scale::px;

pub const MAX_DETAILS_SHOWN: usize = 6;
pub const CODE_FREE_NOTE: &str = "Changes how Ardia looks. Runs no code.";
pub const CODE_FREE_ENABLED: &str =
    "Uses its look. Turning it off puts back the theme and settings you had before.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Blast {
    Subprocesses,
    Filesystem,
    Network,
    BrowserTabs,
    Engine,
    Cdp,
    ChromeOverrides,
    WebViewOrigins,
    SecretsClipboard,
    PageScripts,
    Appearance,
}

impl Blast {
    pub const ALL: [Blast; 11] = [
        Blast::Subprocesses,
        Blast::Filesystem,
        Blast::Network,
        Blast::Cdp,
        Blast::Engine,
        Blast::BrowserTabs,
        Blast::ChromeOverrides,
        Blast::PageScripts,
        Blast::WebViewOrigins,
        Blast::SecretsClipboard,
        Blast::Appearance,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Blast::Subprocesses => "Subprocesses",
            Blast::Filesystem => "Filesystem",
            Blast::Network => "Network",
            Blast::BrowserTabs => "Browser & Tabs",
            Blast::Engine => "Engine & Browser State",
            Blast::Cdp => "CDP DevTools",
            Blast::ChromeOverrides => "Chrome & Window Overrides",
            Blast::WebViewOrigins => "WebView Origins",
            Blast::SecretsClipboard => "Secrets & Clipboard",
            Blast::PageScripts => "Extensions & Page Scripts",
            Blast::Appearance => "Appearance",
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Blast::Subprocesses => "terminal",
            Blast::Filesystem => "folder",
            Blast::Network => "network",
            Blast::BrowserTabs => "macwindow",
            Blast::Engine => "cpu",
            Blast::Cdp => "wrench.and.screwdriver",
            Blast::ChromeOverrides => "rectangle.3.group",
            Blast::WebViewOrigins => "globe",
            Blast::SecretsClipboard => "key",
            Blast::PageScripts => "puzzlepiece.extension",
            Blast::Appearance => "paintpalette",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Blast::Subprocesses => "Runs programs on this computer with your account's access.",
            Blast::Filesystem => "Reads and writes files your account can reach.",
            Blast::Network => "Connects to any server, including ones on your network.",
            Blast::BrowserTabs => {
                "Reads and changes windows, tabs, groups, splits, bookmarks, history and settings."
            }
            Blast::Engine => {
                "Reads full browser state and calls Chromium and WebKit engine services directly."
            }
            Blast::Cdp => "Drives pages through Chrome DevTools: it can read and change them.",
            Blast::ChromeOverrides => "Adds or replaces parts of Ardia's window.",
            Blast::WebViewOrigins => "Shows web pages from these sites inside its panels.",
            Blast::SecretsClipboard => "Keeps its own secrets and reads or writes the clipboard.",
            Blast::PageScripts => {
                "Installs its own Chrome extensions and runs scripts and styles on the sites it lists."
            }
            Blast::Appearance => "Changes Ardia's colors, sizes and layout.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AccessToggle {
    Enabled,
    PrivateWindows,
    Subprocesses,
    ArdiaData,
    Engine,
    UiOverrides,
    WindowRoot,
    TabViewport,
    WebViewOrigins,
    Extensions,
    Scripts,
}

impl AccessToggle {
    pub const ALL: [AccessToggle; 11] = [
        AccessToggle::Enabled,
        AccessToggle::PrivateWindows,
        AccessToggle::Subprocesses,
        AccessToggle::ArdiaData,
        AccessToggle::Engine,
        AccessToggle::UiOverrides,
        AccessToggle::WindowRoot,
        AccessToggle::TabViewport,
        AccessToggle::WebViewOrigins,
        AccessToggle::Extensions,
        AccessToggle::Scripts,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            AccessToggle::Enabled => "enabled",
            AccessToggle::PrivateWindows => "privateWindows",
            AccessToggle::Subprocesses => "subprocesses",
            AccessToggle::ArdiaData => "ardiaData",
            AccessToggle::Engine => "engine",
            AccessToggle::UiOverrides => "uiOverrides",
            AccessToggle::WindowRoot => "windowRoot",
            AccessToggle::TabViewport => "tabViewport",
            AccessToggle::WebViewOrigins => "webviewOrigins",
            AccessToggle::Extensions => "extensions",
            AccessToggle::Scripts => "scripts",
        }
    }

    pub fn parse(key: &str) -> Option<AccessToggle> {
        AccessToggle::ALL
            .into_iter()
            .find(|toggle| toggle.key() == key)
    }

    pub const fn title(self) -> &'static str {
        match self {
            AccessToggle::Enabled => "Enabled",
            AccessToggle::PrivateWindows => "Private Windows",
            AccessToggle::Subprocesses => "Subprocesses",
            AccessToggle::ArdiaData => "Ardia Data & Config",
            AccessToggle::Engine => "Engine Services",
            AccessToggle::UiOverrides => "UI Overrides",
            AccessToggle::WindowRoot => "Replace the Whole Window",
            AccessToggle::TabViewport => "Show Tabs in Its Panels",
            AccessToggle::WebViewOrigins => "Show Its Web Pages",
            AccessToggle::Extensions => "Chrome Extensions",
            AccessToggle::Scripts => "Page Scripts and Styles",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            AccessToggle::Enabled => {
                "Runs the plugin. Turning it off stops every process it started."
            }
            AccessToggle::PrivateWindows => "Lets its chrome and tab events reach private windows.",
            AccessToggle::Subprocesses => "Lets it start programs on this computer.",
            AccessToggle::ArdiaData => {
                "Lets it read and write Ardia's internal data and config folders (profiles, sessions, history, favicons)."
            }
            AccessToggle::Engine => {
                "Lets it call Ardia's Chromium and WebKit engine services directly."
            }
            AccessToggle::UiOverrides => {
                "Lets it wrap or replace parts of the window, not just add to them."
            }
            AccessToggle::WindowRoot => "Lets it lay out the entire window (window.root).",
            AccessToggle::TabViewport => {
                "Lets it show cached previews and live tabs. Live tabs stay awake while visible."
            }
            AccessToggle::WebViewOrigins => "Lets it show pages from the sites listed above.",
            AccessToggle::Extensions => "Lets it install its bundled Chrome extensions.",
            AccessToggle::Scripts => "Lets it run scripts and styles on the sites listed above.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessItem {
    pub blast: Blast,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleState {
    pub toggle: AccessToggle,
    pub on: bool,
    pub available: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionSwitch {
    pub id: String,
    pub title: String,
    pub description: String,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessDisclosure {
    pub id: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub items: Vec<AccessItem>,
    pub toggles: Vec<ToggleState>,
    pub running: bool,
    pub needs_review: bool,
    pub problems: Vec<String>,
    pub capability_hash: String,
    pub code_free: bool,
    pub options: Vec<OptionSwitch>,
}

impl AccessDisclosure {
    pub fn groups(&self) -> Vec<(Blast, Vec<&AccessItem>)> {
        Blast::ALL
            .into_iter()
            .filter_map(|blast| {
                let items: Vec<&AccessItem> = self
                    .items
                    .iter()
                    .filter(|item| item.blast == blast)
                    .collect();
                (!items.is_empty()).then_some((blast, items))
            })
            .collect()
    }

    pub fn toggle(&self, toggle: AccessToggle) -> Option<&ToggleState> {
        self.toggles.iter().find(|state| state.toggle == toggle)
    }

    pub fn is_on(&self, toggle: AccessToggle) -> bool {
        self.toggle(toggle).is_some_and(|state| state.on)
    }

    pub fn status(&self) -> String {
        if !self.problems.is_empty() {
            self.problems
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        } else if self.needs_review {
            "It asks for new access. Review it, then turn it on.".to_owned()
        } else if self.running && self.code_free {
            "On".to_owned()
        } else if self.running {
            "Running".to_owned()
        } else {
            "Off".to_owned()
        }
    }

    pub fn toggle_description(&self, toggle: AccessToggle) -> &'static str {
        if self.code_free && toggle == AccessToggle::Enabled {
            CODE_FREE_ENABLED
        } else {
            toggle.description()
        }
    }
}

pub const MAX_REVIEWED_HASH_LEN: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessChange {
    pub plugin: String,
    pub toggle: AccessToggle,
    pub on: bool,
    pub reviewed: String,
}

pub fn toggle_command(change: &AccessChange) -> String {
    format!(
        "{}:{}:{}:{}",
        change.toggle.key(),
        if change.on { "on" } else { "off" },
        change.reviewed,
        change.plugin
    )
}

pub fn parse_toggle_command(argument: &str) -> Option<AccessChange> {
    let mut parts = argument.splitn(4, ':');
    let toggle = AccessToggle::parse(parts.next()?)?;
    let on = match parts.next()? {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    let reviewed = parts.next().filter(|hash| {
        hash.len() <= MAX_REVIEWED_HASH_LEN && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    })?;
    let plugin = parts.next().filter(|plugin| {
        !plugin.is_empty() && plugin.len() <= 64 && !plugin.chars().any(char::is_control)
    })?;
    Some(AccessChange {
        plugin: plugin.to_owned(),
        toggle,
        on,
        reviewed: reviewed.to_owned(),
    })
}

pub const MAX_OPTION_ID_LEN: usize = 40;
pub const OPTIONS_HEADING: &str = "Options";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionChange {
    pub plugin: String,
    pub option: String,
    pub on: bool,
}

fn plain_id(id: &str, max: usize) -> bool {
    !id.is_empty()
        && id.len() <= max
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn option_command(change: &OptionChange) -> String {
    format!(
        "{}:{}:{}",
        if change.on { "on" } else { "off" },
        change.option,
        change.plugin
    )
}

pub fn parse_option_command(argument: &str) -> Option<OptionChange> {
    let mut parts = argument.splitn(3, ':');
    let on = match parts.next()? {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    let option = parts.next().filter(|id| plain_id(id, MAX_OPTION_ID_LEN))?;
    let plugin = parts.next().filter(|id| plain_id(id, 64))?;
    Some(OptionChange {
        plugin: plugin.to_owned(),
        option: option.to_owned(),
        on,
    })
}

pub type OnToggle = Rc<dyn Fn(AccessChange, &mut Window, &mut App)>;
pub type OnOption = Rc<dyn Fn(OptionChange, &mut Window, &mut App)>;

fn group_row(id: &str, blast: Blast, items: &[&AccessItem], p: &Palette) -> AnyElement {
    let mut details: Vec<&str> = items
        .iter()
        .map(|item| item.detail.as_str())
        .filter(|detail| !detail.is_empty())
        .collect();
    let limit = if blast == Blast::PageScripts {
        details.len()
    } else {
        MAX_DETAILS_SHOWN
    };
    let hidden = details.len().saturating_sub(limit);
    details.truncate(limit);
    let mut description = blast.summary().to_owned();
    if !details.is_empty() {
        description.push('\n');
        description.push_str(&details.join(" · "));
        if hidden > 0 {
            let _ = write!(description, " · {hidden} more");
        }
    }
    let selector = format!("access:{id}:{blast:?}");
    div()
        .debug_selector(move || selector)
        .child(
            Row::new(
                SharedString::from(format!("access-group:{id}:{blast:?}")),
                p,
            )
            .native(true)
            .title(blast.title())
            .description(description),
        )
        .into_any_element()
}

fn toggle_row(
    disclosure: &AccessDisclosure,
    state: ToggleState,
    p: &Palette,
    on_toggle: &OnToggle,
) -> AnyElement {
    let id = disclosure.id.clone();
    let reviewed = disclosure.capability_hash.clone();
    let selector = format!("access-toggle:{}:{}", id, state.toggle.key());
    let handler = on_toggle.clone();
    let toggle = state.toggle;
    let blocked = !state.available;
    div()
        .debug_selector(move || selector)
        .child(
            Row::new(
                SharedString::from(format!("access-row:{}:{}", id, toggle.key())),
                p,
            )
            .native(true)
            .title(toggle.title())
            .description(disclosure.toggle_description(toggle))
            .child(
                Toggle::new(
                    SharedString::from(format!("access:{}:{}", id, toggle.key())),
                    state.on,
                    p,
                )
                .native(true)
                .label(format!("{} for {}", toggle.title(), disclosure.title))
                .disabled(blocked)
                .asks_first(toggle == AccessToggle::Enabled && !state.on)
                .on_toggle(move |on, window, cx| {
                    handler(
                        AccessChange {
                            plugin: id.clone(),
                            toggle,
                            on,
                            reviewed: reviewed.clone(),
                        },
                        window,
                        cx,
                    )
                }),
            ),
        )
        .into_any_element()
}

fn option_row(
    disclosure: &AccessDisclosure,
    switch: &OptionSwitch,
    p: &Palette,
    on_option: &OnOption,
) -> AnyElement {
    let plugin = disclosure.id.clone();
    let option = switch.id.clone();
    let selector = format!("access-option:{plugin}:{option}");
    let handler = on_option.clone();
    let mut row = Row::new(
        SharedString::from(format!("option-row:{plugin}:{option}")),
        p,
    )
    .native(true)
    .title(switch.title.clone());
    if !switch.description.is_empty() {
        row = row.description(switch.description.clone());
    }
    div()
        .debug_selector(move || selector)
        .child(
            row.child(
                Toggle::new(
                    SharedString::from(format!("option:{plugin}:{option}")),
                    switch.on,
                    p,
                )
                .native(true)
                .label(format!("{} for {}", switch.title, disclosure.title))
                .on_toggle(move |on, window, cx| {
                    handler(
                        OptionChange {
                            plugin: plugin.clone(),
                            option: option.clone(),
                            on,
                        },
                        window,
                        cx,
                    )
                }),
            ),
        )
        .into_any_element()
}

pub fn card(
    disclosure: &AccessDisclosure,
    p: &Palette,
    on_toggle: OnToggle,
    on_option: OnOption,
) -> AnyElement {
    let id = disclosure.id.clone();
    let heading = if disclosure.version.is_empty() {
        disclosure.title.clone()
    } else {
        format!("{} {}", disclosure.title, disclosure.version)
    };
    let status = disclosure.status();
    let groups: Vec<AnyElement> = disclosure
        .groups()
        .into_iter()
        .map(|(blast, items)| group_row(&id, blast, &items, p))
        .collect();
    let toggles: Vec<AnyElement> = disclosure
        .toggles
        .iter()
        .copied()
        .filter(|state| state.available)
        .map(|state| toggle_row(disclosure, state, p, &on_toggle))
        .collect();
    let options: Vec<AnyElement> = disclosure
        .options
        .iter()
        .map(|switch| option_row(disclosure, switch, p, &on_option))
        .collect();
    let selector = format!("access-card:{id}");
    div()
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .gap(px(space::M))
        .mt(px(space::L))
        .child(
            div()
                .px(px(space::S))
                .flex()
                .flex_col()
                .gap(px(space::XXS))
                .child(
                    TextRole::Label
                        .apply(div())
                        .text_color(p.text)
                        .child(heading),
                )
                .when(!disclosure.description.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(type_size::small()))
                            .text_color(p.text_secondary)
                            .child(disclosure.description.clone()),
                    )
                })
                .when(disclosure.code_free, |this| {
                    this.child(
                        div()
                            .text_size(px(type_size::small()))
                            .text_color(p.text_secondary)
                            .child(CODE_FREE_NOTE),
                    )
                })
                .child(
                    div()
                        .text_size(px(type_size::small()))
                        .text_color(p.text_tertiary)
                        .child(status),
                ),
        )
        .when(!groups.is_empty(), |this| this.child(group(p, groups)))
        .when(!toggles.is_empty(), |this| this.child(group(p, toggles)))
        .when(!options.is_empty(), |this| {
            this.child(
                div()
                    .px(px(6.))
                    .mt(px(4.))
                    .text_size(px(type_size::small()))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_secondary)
                    .child(OPTIONS_HEADING),
            )
            .child(group(p, options))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disclosure() -> AccessDisclosure {
        AccessDisclosure {
            id: "chat".into(),
            title: "Chat".into(),
            items: vec![
                AccessItem {
                    blast: Blast::SecretsClipboard,
                    detail: "secrets".into(),
                },
                AccessItem {
                    blast: Blast::Subprocesses,
                    detail: "opencode".into(),
                },
                AccessItem {
                    blast: Blast::Subprocesses,
                    detail: "git".into(),
                },
            ],
            toggles: vec![ToggleState {
                toggle: AccessToggle::Enabled,
                on: true,
                available: true,
            }],
            ..AccessDisclosure::default()
        }
    }

    #[test]
    fn groups_follow_blast_radius_and_skip_empty_groups() {
        let found = disclosure();
        let groups = found.groups();
        assert_eq!(
            groups.iter().map(|(blast, _)| *blast).collect::<Vec<_>>(),
            vec![Blast::Subprocesses, Blast::SecretsClipboard]
        );
        assert_eq!(groups[0].1.len(), 2);
        assert!(found.is_on(AccessToggle::Enabled));
        assert!(!found.is_on(AccessToggle::WindowRoot));
    }

    #[test]
    fn a_code_free_card_says_so_plainly_and_lists_its_look_last() {
        let mut card = AccessDisclosure {
            id: "skin".into(),
            title: "Skin".into(),
            items: vec![
                AccessItem {
                    blast: Blast::Appearance,
                    detail: "Theme Skin".into(),
                },
                AccessItem {
                    blast: Blast::Network,
                    detail: "api.example.com".into(),
                },
            ],
            code_free: true,
            ..AccessDisclosure::default()
        };
        assert_eq!(
            card.groups()
                .iter()
                .map(|(blast, _)| *blast)
                .collect::<Vec<_>>(),
            vec![Blast::Network, Blast::Appearance]
        );
        assert_eq!(card.status(), "Off");
        card.running = true;
        assert_eq!(card.status(), "On");
        assert_eq!(
            card.toggle_description(AccessToggle::Enabled),
            CODE_FREE_ENABLED
        );
        card.code_free = false;
        assert_eq!(card.status(), "Running");
        assert_eq!(
            card.toggle_description(AccessToggle::Enabled),
            AccessToggle::Enabled.description()
        );
        card.problems = vec!["broken".into()];
        assert_eq!(card.status(), "broken");
    }

    #[test]
    fn toggle_commands_round_trip_the_reviewed_hash_and_refuse_garbage() {
        for toggle in AccessToggle::ALL {
            for on in [true, false] {
                for reviewed in ["", "0a1b2c"] {
                    let change = AccessChange {
                        plugin: "open-chat".into(),
                        toggle,
                        on,
                        reviewed: reviewed.into(),
                    };
                    assert_eq!(parse_toggle_command(&toggle_command(&change)), Some(change));
                }
            }
        }
        assert_eq!(parse_toggle_command("enabled:maybe:ab:x"), None);
        assert_eq!(parse_toggle_command("nope:on:ab:x"), None);
        assert_eq!(parse_toggle_command("enabled:on:ab:"), None);
        assert_eq!(parse_toggle_command("enabled:on:ab:a\nb"), None);
        assert_eq!(parse_toggle_command("enabled:on:x"), None);
        assert_eq!(parse_toggle_command("enabled:on:zz:x"), None);
    }

    #[test]
    fn option_commands_round_trip_and_refuse_garbage() {
        for on in [true, false] {
            let change = OptionChange {
                plugin: "compact-sidebar".into(),
                option: "command-bar".into(),
                on,
            };
            assert_eq!(parse_option_command(&option_command(&change)), Some(change));
        }
        let long = "a".repeat(MAX_OPTION_ID_LEN + 1);
        for garbage in [
            "maybe:x:p",
            "on::p",
            "on:x:",
            "on:x",
            "on:X:p",
            "on:x:p:q",
            "on:x y:p",
            "on:x:a\nb",
            &format!("on:{long}:p"),
        ] {
            assert_eq!(parse_option_command(garbage), None, "{garbage}");
        }
    }

    fn options_card() -> AccessDisclosure {
        AccessDisclosure {
            id: "skin".into(),
            title: "Skin".into(),
            code_free: true,
            toggles: vec![ToggleState {
                toggle: AccessToggle::Enabled,
                on: true,
                available: true,
            }],
            options: vec![
                OptionSwitch {
                    id: "compact".into(),
                    title: "Compact rows".into(),
                    description: "Shorter tab rows.".into(),
                    on: true,
                },
                OptionSwitch {
                    id: "motion".into(),
                    title: "Sidebar motion".into(),
                    description: String::new(),
                    on: false,
                },
            ],
            ..AccessDisclosure::default()
        }
    }

    struct CardFrame {
        card: AccessDisclosure,
        changes: Rc<std::cell::RefCell<Vec<OptionChange>>>,
    }

    impl gpui::Render for CardFrame {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let state = crate::mock::fresh_state();
            let p = crate::look::Look::new(&state, "w", gpui::WindowAppearance::Light).p;
            let changes = self.changes.clone();
            let on_option: OnOption =
                Rc::new(move |change, _, _| changes.borrow_mut().push(change));
            div()
                .size_full()
                .child(card(&self.card, &p, Rc::new(|_, _, _| {}), on_option))
        }
    }

    #[gpui::test]
    fn option_switches_render_on_the_card_and_report_each_toggle(cx: &mut gpui::TestAppContext) {
        let changes = Rc::new(std::cell::RefCell::new(Vec::new()));
        let frame_changes = changes.clone();
        let (_, cx) = cx.add_window_view(|_, _| CardFrame {
            card: options_card(),
            changes: frame_changes,
        });
        cx.simulate_resize(gpui::size(gpui::px(640.0), gpui::px(800.0)));
        cx.run_until_parked();
        let toggles = cx
            .debug_bounds("access-toggle:skin:enabled")
            .expect("the Enabled switch shows");
        let compact = cx
            .debug_bounds("access-option:skin:compact")
            .expect("the first option shows");
        let motion = cx
            .debug_bounds("access-option:skin:motion")
            .expect("the second option shows");
        assert!(
            toggles.bottom() <= compact.top(),
            "options follow the access switches"
        );
        assert!(
            compact.bottom() <= motion.top(),
            "options keep their declared order"
        );
        for (bounds, option, on) in [(compact, "compact", false), (motion, "motion", true)] {
            cx.executor()
                .advance_clock(crate::tests::support::CLICK_REACH);
            let switch = gpui::point(
                bounds.right() - gpui::px(30.0),
                bounds.top() + bounds.size.height / 2.0,
            );
            cx.simulate_click(switch, gpui::Modifiers::none());
            cx.run_until_parked();
            assert_eq!(
                changes.borrow().last(),
                Some(&OptionChange {
                    plugin: "skin".into(),
                    option: option.into(),
                    on,
                }),
                "{option}"
            );
        }
        assert_eq!(changes.borrow().len(), 2);
    }
}
