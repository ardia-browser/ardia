use gpui::TestAppContext;
use gpui::accesskit::Role;

use super::a11y_scenes::{self as scenes, Node};
use super::a11y_scenes_browser as browser;
use super::a11y_scenes_onboarding as onboarding;
use super::a11y_scenes_settings as settings;
use crate::settings::rows::Pane;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Scene {
    Sidebar,
    Away,
    Peek,
    TileLetters,
    Strip,
    Engine,
    Ntp,
    NtpPersonalize,
    General,
    Tabs,
    Appearance,
    Profiles,
    Shortcuts,
    Advanced,
    Sites,
    WebkitLimits,
    RecoveryKit,
    LiveFolders,
    SharedFolder,
    HoverCard,
    Player,
    PlayerLive,
    SharePicker,
    SiteControls,
    Bookmarks,
    BookmarksFolder,
    Report,
    IconPicker,
    NtpExtras,
    ControlPill,
    NewTabNotice,
    DeveloperBar,
    OnboardingIntro,
    OnboardingSetupCode,
    OnboardingChecks,
    OnboardingChoices,
    OnboardingButtons,
    SharePermission,
    ReleaseNotes,
    ProfileDots,
    ShortcutsHovered,
    AutomationsFull,
    AppearanceFull,
    ToolbarSettings,
    SearchSettings,
    GeneralFull,
    PluginsFull,
    PluginDetail,
    ProfilesFull,
    SelectedPill,
    Frozen,
    LoadingPill,
    TelemetryAsk,
}

#[derive(Clone, Copy, Debug)]
enum Said {
    Exactly(&'static str),
    Starting(&'static str),
    Ending(&'static str),
}

impl Said {
    fn matches(self, label: &str) -> bool {
        match self {
            Said::Exactly(text) => label == text,
            Said::Starting(text) => label.starts_with(text),
            Said::Ending(text) => label.ends_with(text),
        }
    }
}

struct Old {
    file: &'static str,
    expr: &'static str,
    scene: Scene,
    role: Role,
    said: Said,
}

const fn old(file: &'static str, expr: &'static str, scene: Scene, role: Role, said: Said) -> Old {
    Old {
        file,
        expr,
        scene,
        role,
        said,
    }
}

use Said::{Ending, Exactly, Starting};
use Scene as S;

macro_rules! old_rows {
    ($($file:literal, $expr:literal, $scene:ident, $role:ident, $said:expr;)+) => {
        const OLD: &[Old] = &[$(old($file, $expr, S::$scene, Role::$role, $said)),+];
    };
}

old_rows! {
    "bookmarks/BarItem.tsx", "{title || tooltip}", Bookmarks, Button, Exactly("Alpha");
    "bookmarks/FolderMenu.tsx", "{node.title || (node.kind === \"url\" ? node.url : \"\")}", BookmarksFolder, MenuItem, Exactly("Inside");
    "iconPicker/IconGrid.tsx", "{label}", IconPicker, Button, Exactly("grinning face");
    "littleArdia/SmallChrome.tsx", "{label}", Peek, Group, Exactly("Peek: peek.example");
    "media/SharePicker.tsx", "{card.title}", SharePicker, RadioButton, Exactly("Entire Screen");
    "media/SidebarPlayer.tsx", "\"Live\"", PlayerLive, Group, Exactly("Live");
    "media/SidebarPlayer.tsx", "{`${left} left`}", Player, Button, Ending(" left");
    "ntp/CheckInBanner.tsx", "{`${CHECK_IN_COPY.title} ${CHECK_IN_COPY.action}`}", NtpExtras, Button, Exactly("How are you liking Ardia? Leave us feedback");
    "ntp/Personalize.tsx", "\"Close Personalize\"", NtpPersonalize, Button, Exactly("Close Personalize");
    "ntp/Personalize.tsx", "\"Personalize\"", Ntp, Button, Exactly("Personalize");
    "ntp/Postcard.tsx", "\"What's new in Ardia\"", NtpExtras, Button, Exactly("What's new in Ardia");
    "ntp/Postcard.tsx", "{text}", NtpExtras, Button, Exactly("Latest Release Notes");
    "omnibox/GoButton.tsx", "{label}", Ntp, Button, Exactly("Go");
    "onboarding/Personalize.tsx", "\"Tab layout\"", NtpPersonalize, RadioGroup, Exactly("Tab layout");
    "peek/PeekMark.tsx", "\"Has a Peek open\"", Peek, Group, Exactly("Has a Peek open");
    "peek/PeekOverlay.tsx", "\"Close Peek\"", Peek, Button, Exactly("Close Peek");
    "report/AttachedRow.tsx", "{`Attached: ${summary}. Preview`}", Report, Button, Starting("Attached: ");
    "report/ReportSheet.tsx", "{`${counter.count} of ${counter.max} characters`}", Report, Label, Exactly("0 of 67 characters");
    "settings/Form.tsx", "{setting(anchor).title}", ToolbarSettings, Switch, Exactly("Show full address");
    "settings/PictureChoice.tsx", "{accessibilityLabel ?? title}", Tabs, RadioButton, Exactly("Vertical sidebar");
    "settings/ShortcutField.tsx", "{text ? `Shortcut ${text}` : \"No shortcut\"}", Shortcuts, Button, Exactly("New Tab, Shortcut ⌘T");
    "settings/ThemeControls.tsx", "\"Direction\"", Profiles, Slider, Exactly("Direction");
    "settings/ThemeEditor.tsx", "\"Theme color\"", Profiles, RadioGroup, Exactly("Theme color");
    "settings/ThemeEditor.tsx", "{name}", Profiles, RadioButton, Exactly("Plum");
    "settings/panes/Advanced.tsx", "\"Let programs control Ardia\"", Advanced, Switch, Exactly("Let programs control Ardia");
    "settings/panes/Appearance.tsx", "\"Higher contrast sidebar text\"", Appearance, Switch, Exactly("Higher contrast sidebar text");
    "settings/panes/General.tsx", "\"Separate folder for each profile\"", General, Switch, Exactly("Separate folder for each profile");
    "settings/panes/InterfaceSize.tsx", "\"Interface size\"", Appearance, Button, Exactly("Interface size");
    "settings/panes/PreloadPagesRow.tsx", "{setting(\"profiles.preloadPages\").title}", Profiles, Switch, Exactly("Preload pages");
    "settings/panes/ProfileSearch.tsx", "{setting(\"profiles.searchEngine\").title}", SearchSettings, Button, Exactly("Search engine");
    "settings/panes/ProfileSwitcher.tsx", "{profile.name}", Profiles, Tab, Exactly("Personal");
    "settings/panes/Profiles.tsx", "{setting(\"profiles.defaultProfile\").title}", Profiles, Button, Exactly("Default profile");
    "settings/panes/ShareDiagnostics.tsx", "{SHARING_COPY.toggle}", General, Switch, Exactly(crate::settings::data::SHARING_TOGGLE);
    "settings/panes/SiteSettings.tsx", "\"Block autoplay on every site\"", Sites, Switch, Exactly("Block autoplay on every site");
    "settings/panes/SiteSettings.tsx", "\"Block requests to send notifications\"", Sites, Switch, Exactly("Block requests to send notifications");
    "settings/panes/SyncSheets.tsx", "\"Recovery kit preview\"", RecoveryKit, Group, Exactly("Recovery kit preview");
    "settings/panes/Tabs.tsx", "\"Badges\"", Tabs, Switch, Exactly("Unread badges");
    "settings/panes/WebKitLimitsSheet.tsx", "{`${limit.label}. ${limit.detail}.`}", WebkitLimits, Group, Exactly("Passkeys. No passkeys or security keys.");
    "sidebar/AwayTitle.tsx", "{away.renamed ? `${away.page}, away from its pinned page` : `${away.pinned ?? \"Pinned tab\"}, now on ${away.page}`}", Away, Group, Exactly("Home Page, away from its pinned page");
    "sidebar/ClearDivider.tsx", "{label}", Away, Button, Exactly("Collapse Pinned Tabs");
    "sidebar/ClearDivider.tsx", "{label}", Sidebar, Button, Exactly("Clear unpinned tabs");
    "sidebar/LiveFolderBlock.tsx", "{errorText(status.error.kind, status.error.source)}", LiveFolders, Button, Exactly("Sign back in to GitHub");
    "sidebar/LiveFolderRows.tsx", "{collapsed ? \"Expand pull request stack\" : \"Collapse pull request stack\"}", LiveFolders, Button, Exactly("Collapse pull request stack");
    "sidebar/LiveItemRow.tsx", "\"Back to Pinned URL\"", LiveFolders, Button, Exactly("Back to Pinned URL");
    "sidebar/RowCloseButton.tsx", "{label}", HoverCard, Button, Starting("Close Tab");
    "sidebar/SharedFolderMark.tsx", "{SPOKEN[mark]}", SharedFolder, Image, Exactly("Shared folder");
    "sidebar/TabCardSummary.tsx", "\"Web content has been discarded\"", HoverCard, Group, Exactly("Web content has been discarded");
    "sidebar/TabIcon.tsx", "{`Opens in ${ENGINE_NAMES[mark]}`}", Engine, Group, Exactly("Opens in WebKit");
    "sidebar/TabRow.tsx", "\"Back to Pinned URL\"", Away, Button, Exactly("Back to Pinned URL");
    "sidebar/TabRow.tsx", "{tooltip}", Sidebar, Button, Exactly("Mute Tab");
    "sidebar/TileFace.tsx", "{title}", Sidebar, Tab, Exactly("Tile Page");
    "sidebar/TileLetters.tsx", "\"Cancel\"", TileLetters, Button, Exactly("Cancel");
    "site/SiteControlsParts.tsx", "{`${title}: ${value}`}", SiteControls, Button, Exactly("Camera: Allowed");
    "site/SiteControlsParts.tsx", "{label ?? title}", SiteControls, Button, Exactly("Local Page");
    "site/SiteControlsParts.tsx", "{label}", SiteControls, Button, Exactly("Copy Clean Link");
    "site/SiteControlsParts.tsx", "{label}", SiteControls, Button, Exactly("Find on Page");
    "site/SiteControlsParts.tsx", "{label}", SiteControls, Button, Exactly("More Site Controls");
    "site/SiteControlsParts.tsx", "{name}", SiteControls, Button, Exactly("Add Extension");
    "tabstrip/StripOverflow.tsx", "{`${hidden} tabs out of view`}", Strip, Button, Ending(" tabs out of view");
    "toolbar/DeveloperBar.tsx", "\"Edit Address\"", DeveloperBar, Button, Exactly("Edit Address");
    "ui/Button.tsx", "{tooltip}", Sidebar, Button, Exactly("Hide Tabs (⌘S)");
    "ui/Button.tsx", "{tooltip}", Sidebar, Button, Exactly("Open and recently closed tabs");
    "ui/ButtonKinds.tsx", "{label ?? tooltip}", NtpPersonalize, Button, Exactly("Dictate");
    "ui/ButtonKinds.tsx", "{label ?? tooltip}", Peek, Button, Exactly("Open as Tab (⌘O)");
    "ui/ButtonKinds.tsx", "{title}", General, Button, Exactly("Turn On");
    "ui/ButtonKinds.tsx", "{title}", General, Button, Exactly("Redo Setup…");
    "ui/Switch.tsx", "{accessibilityLabel}", General, Switch, Exactly("Ask where to save each file");
    "ui/Switch.tsx", "{accessibilityLabel}", Tabs, Switch, Exactly("Show tab hover menu");
    "ui/Switch.tsx", "{accessibilityLabel}", Advanced, Switch, Exactly("Zoom pages with ⌘-scroll");
    "window/ControlPill.tsx", "{controlLineText(line)}", ControlPill, Alert, Exactly("A program is controlling Ardia");
    "window/NewTabNotice.tsx", "\"New tab opened. Go to the new tab.\"", NewTabNotice, Button, Exactly("New tab opened. Go to the new tab.");
    "ui/Field.tsx", "{ accessibilityLabel, accessibilityValue", Appearance, Button, Exactly("Sidebar text size");
    "ui/Button.tsx", "accessibilityLabel: label", Advanced, Button, Exactly("Open Chromium Settings");
    "onboarding/Buttons.tsx", "{title}", OnboardingButtons, Button, Exactly("Continue");
    "onboarding/Intro.tsx", "{WORDMARK}", OnboardingIntro, Group, Exactly("Ardia");
    "onboarding/OptionCard.tsx", "{title}", OnboardingChecks, CheckBox, Exactly("⌘Z reopens closed tabs");
    "onboarding/OptionCard.tsx", "{title}", OnboardingChoices, RadioButton, Exactly("Light");
    "onboarding/OptionCard.tsx", "{title}", OnboardingChoices, RadioButton, Exactly("Framed");
    "onboarding/Parts.tsx", "{title}", OnboardingChoices, RadioGroup, Exactly("Peek a link with");
    "onboarding/Parts.tsx", "{title}", OnboardingChoices, RadioButton, Exactly("⌥-click");
    "onboarding/Parts.tsx", "{title}", OnboardingChoices, CheckBox, Exactly("Gmail");
    "onboarding/PrivacyStep.tsx", "\"Search engine\"", OnboardingChoices, RadioGroup, Exactly("Search engine");
    "onboarding/SetupCodeStep.tsx", "\"Setup code\"", OnboardingSetupCode, TextInput, Exactly("Setup code");
    "media/SharePicker.tsx", "\"Open System Settings\"", SharePermission, Button, Exactly("Open System Settings");
    "ntp/Postcard.tsx", "\"Close release notes\"", ReleaseNotes, Button, Exactly("Close release notes");
    "profiles/ProfileDots.tsx", "{name}", ProfileDots, Button, Exactly("Work");
    "settings/ShortcutField.tsx", "{label}", ShortcutsHovered, Button, Exactly("Remove Shortcut");
    "settings/panes/AirTrafficSheet.tsx", "\"Tab group\"", AutomationsFull, Button, Exactly("Tab group");
    "settings/panes/Appearance.tsx", "{label}", AppearanceFull, RadioButton, Exactly("Midnight, painted");
    "settings/panes/Appearance.tsx", "{setting(\"appearance.commandBarOnClick\").title}", ToolbarSettings, Switch, Exactly("Also center when clicking the address");
    "settings/panes/CalendarSection.tsx", "\"Show calendar preview\"", AutomationsFull, Switch, Exactly("Show calendar preview");
    "settings/panes/CalendarSection.tsx", "\"Countdown to next meeting\"", AutomationsFull, Button, Exactly("Countdown to next meeting");
    "settings/panes/CalendarSection.tsx", "\"Group tabs for meetings\"", AutomationsFull, Switch, Exactly("Group tabs for meetings");
    "settings/panes/General.tsx", "{`Open ${APP} at login`}", GeneralFull, Switch, Exactly("Open Ardia at login");
    "settings/panes/LinkRoutingSection.tsx", "\"Use this rule\"", AutomationsFull, Switch, Exactly("Use this rule");
    "settings/panes/LiveFoldersSection.tsx", "{title}", AutomationsFull, Switch, Exactly("Group stacked pull requests");
    "settings/panes/Plugins.tsx", "{`Turn on ${m?.title ?? name}`}", PluginsFull, Switch, Exactly("Demo");
    "settings/panes/Plugins.tsx", "{`Turn on ${m?.title ?? name}`}", PluginDetail, Switch, Exactly("Demo");
    "settings/panes/Profiles.tsx", "\"Sync All Open Tabs\"", ProfilesFull, Switch, Exactly("Sync All Open Tabs");
    "settings/panes/Profiles.tsx", "{`Share Top Apps in ${profile.name}`}", ProfilesFull, Switch, Exactly("Share Top Apps in Personal");
    "settings/panes/Profiles.tsx", "{setting(\"profiles.syncThisProfile\").title}", ProfilesFull, Switch, Exactly("Sync this profile");
    "settings/panes/UpdatesSection.tsx", "{setting(\"general.autoUpdate\").title}", GeneralFull, Switch, Exactly(crate::settings::rows::AUTO_UPDATE_TITLE);
    "sidebar/SelectedRowPill.tsx", "{side === \"below\" ? \"Scroll down to the selected tab\" : \"Scroll up to the selected tab\"}", SelectedPill, Button, Starting("Scroll ");
    "ui/Segmented.tsx", "{option.title}", GeneralFull, RadioButton, Exactly("Stable");
    "window/FrozenPage.tsx", "\"Bring this tab to this window\"", Frozen, Button, Exactly("Bring this tab to this window");
    "window/LoadingPill.tsx", "\"Loading page\"", LoadingPill, ProgressIndicator, Exactly("Loading page");
}

const EXTRA: &[(Scene, Role, &str)] = &[
    (S::TelemetryAsk, Role::Link, "What's Sent"),
    (S::TelemetryAsk, Role::Button, "Dismiss"),
    (S::Appearance, Role::Switch, "Adaptive Dark Mode"),
    (
        S::SiteControls,
        Role::Button,
        "Customize address bar: Quick action: Copy Link",
    ),
];

fn render(scene: Scene, cx: &mut TestAppContext) -> Vec<Node> {
    match scene {
        S::Sidebar => scenes::sidebar(cx),
        S::Away => scenes::away(cx),
        S::Peek => scenes::peek(cx),
        S::TileLetters => scenes::tile_letters(cx),
        S::Strip => scenes::strip(cx),
        S::Engine => scenes::engine(cx),
        S::Ntp => scenes::new_tab_page(cx, false),
        S::NtpPersonalize => scenes::new_tab_page(cx, true),
        S::General => scenes::pane(cx, Pane::General, |_| {}),
        S::Tabs => scenes::pane(cx, Pane::Tabs, |_| {}),
        S::Appearance => scenes::pane(cx, Pane::Appearance, |_| {}),
        S::Profiles => {
            let (_, handle) = scenes::settings_window(cx, |_| {});
            let window = handle.into();
            gpui::VisualTestContext::from_window(window, cx)
                .simulate_resize(gpui::size(gpui::px(900.), gpui::px(1000.)));
            scenes::click(cx, window, "settings-pane:Profiles");
            let mut nodes = scenes::tree(cx, window);
            let mut visual = gpui::VisualTestContext::from_window(window, cx);
            super::settings_profiles::open_color_controls(&mut visual);
            scenes::click(cx, window, "theme-finish");
            nodes.extend(scenes::tree(cx, window));
            nodes
        }
        S::Shortcuts => scenes::pane(cx, Pane::Shortcuts, |_| {}),
        S::Advanced => scenes::pane(cx, Pane::Advanced, |_| {}),
        S::Sites => scenes::subpage(cx, "settings:sub:open:sites"),
        S::WebkitLimits => scenes::webkit_limits(cx),
        S::RecoveryKit => scenes::recovery_kit(cx),
        S::LiveFolders => scenes::live_folders(cx),
        S::SharedFolder => scenes::shared_folder(cx),
        S::HoverCard => scenes::hover_card(cx),
        S::Player => scenes::player(cx, false),
        S::PlayerLive => scenes::player(cx, true),
        S::SharePicker => scenes::share_picker(cx),
        S::SiteControls => scenes::site_controls(cx),
        S::Bookmarks => scenes::bookmarks(cx, false),
        S::BookmarksFolder => scenes::bookmarks(cx, true),
        S::Report => scenes::report(cx),
        S::IconPicker => scenes::icon_picker(cx),
        S::NtpExtras => scenes::ntp_extras(cx, false),
        S::ControlPill => scenes::control_pill(cx),
        S::NewTabNotice => scenes::new_tab_notice(cx),
        S::DeveloperBar => scenes::developer_bar(cx),
        S::OnboardingIntro => onboarding::intro(cx),
        S::OnboardingSetupCode => onboarding::setup_code_entry(cx),
        S::OnboardingChecks => onboarding::option_checks(cx),
        S::OnboardingChoices => onboarding::option_radios_and_segments(cx),
        S::OnboardingButtons => onboarding::primary_and_back(cx),
        S::SharePermission => browser::share_permission(cx),
        S::ReleaseNotes => browser::release_notes_open(cx),
        S::ProfileDots => browser::profile_dots(cx),
        S::ShortcutsHovered => settings::shortcuts_hovered(cx),
        S::AutomationsFull => settings::automations_full(cx),
        S::AppearanceFull => settings::appearance_full(cx),
        S::ToolbarSettings => settings::toolbar(cx),
        S::SearchSettings => scenes::subpage(cx, "settings:reveal:general.searchEngine"),
        S::GeneralFull => settings::general_full(cx),
        S::PluginsFull => settings::plugins_full(cx),
        S::PluginDetail => settings::plugin_detail(cx),
        S::ProfilesFull => settings::profiles_full(cx),
        S::SelectedPill => browser::selected_pill(cx),
        S::Frozen => browser::frozen_page(cx),
        S::LoadingPill => browser::loading_pill(cx),
        S::TelemetryAsk => browser::telemetry_ask(cx),
    }
}

fn names_mac_keys(said: &Said) -> bool {
    format!("{said:?}").contains(['⌘', '⌥', '⌃'])
}

const DISABLED: &[(Scene, &str)] = &[
    (S::General, "Turn On"),
    (S::General, "Ask where to save each file"),
    (S::Ntp, "Go"),
];

fn check(scene: Scene, cx: &mut TestAppContext) {
    let nodes = render(scene, cx);
    let stuck: Vec<_> = nodes
        .iter()
        .filter(|node| node.role == Role::Slider && !node.disabled && !node.adjusts)
        .map(|node| &node.label)
        .collect();
    assert!(
        stuck.is_empty(),
        "sliders in {scene:?} without a number that can be set and stepped: {stuck:?}"
    );
    let gone: Vec<String> = OLD
        .iter()
        .filter(|row| row.scene == scene)
        .filter(|row| cfg!(target_os = "macos") || !names_mac_keys(&row.said))
        .filter(|row| {
            !nodes.iter().any(|node| {
                node.role == row.role
                    && row.said.matches(&node.label)
                    && (!crate::primitives::a11y::pressable(row.role) || {
                        let off = DISABLED.contains(&(scene, node.label.as_str()));
                        (node.disabled, node.presses) == (off, !off)
                    })
            })
        })
        .map(|row| format!("{} {} -> {:?} {:?}", row.file, row.expr, row.role, row.said))
        .chain(
            EXTRA
                .iter()
                .filter(|(at, _, _)| *at == scene)
                .filter(|(_, role, label)| {
                    !nodes
                        .iter()
                        .any(|node| node.role == *role && node.label == *label)
                })
                .map(|(_, role, label)| format!("{role:?} {label:?}")),
        )
        .collect();
    assert!(
        gone.is_empty(),
        "old labels missing from {scene:?}: {gone:#?}\nshown: {:#?}",
        nodes
            .iter()
            .filter(|node| !node.label.is_empty())
            .map(|node| format!("{:?} {:?}", node.role, node.label))
            .collect::<Vec<_>>()
    );
}

macro_rules! scene_tests {
    ($($name:ident => $scene:expr,)+) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                check($scene, cx);
            }
        )+

        #[test]
        fn every_scene_has_a_test() {
            let tested = [$($scene),+];
            for row in OLD {
                assert!(tested.contains(&row.scene), "{:?} has no test", row.scene);
            }
        }
    };
}

scene_tests! {
    old_labels_in_the_sidebar => S::Sidebar,
    old_labels_away_from_a_pin => S::Away,
    old_labels_in_peek => S::Peek,
    old_labels_in_tile_letters => S::TileLetters,
    old_labels_in_the_tab_strip => S::Strip,
    old_labels_for_an_engine_mark => S::Engine,
    old_labels_on_the_new_tab_page => S::Ntp,
    old_labels_in_personalize => S::NtpPersonalize,
    old_labels_in_general_settings => S::General,
    old_labels_in_tabs_settings => S::Tabs,
    old_labels_in_appearance_settings => S::Appearance,
    old_labels_in_profiles_settings => S::Profiles,
    old_labels_in_shortcuts_settings => S::Shortcuts,
    old_labels_in_advanced_settings => S::Advanced,
    old_labels_in_site_settings => S::Sites,
    old_labels_in_the_webkit_limits_sheet => S::WebkitLimits,
    old_labels_in_the_recovery_kit => S::RecoveryKit,
    old_labels_in_live_folders => S::LiveFolders,
    old_labels_for_a_shared_folder => S::SharedFolder,
    old_labels_in_the_hover_card => S::HoverCard,
    old_labels_in_the_player => S::Player,
    old_labels_in_the_live_player => S::PlayerLive,
    old_labels_in_the_share_picker => S::SharePicker,
    old_labels_in_site_controls => S::SiteControls,
    old_labels_in_the_bookmarks_bar => S::Bookmarks,
    old_labels_in_a_bookmarks_folder => S::BookmarksFolder,
    old_labels_in_the_report_sheet => S::Report,
    old_labels_in_the_icon_picker => S::IconPicker,
    old_labels_in_new_tab_cards => S::NtpExtras,
    old_labels_in_the_control_pill => S::ControlPill,
    old_labels_in_the_new_tab_notice => S::NewTabNotice,
    old_labels_in_the_developer_bar => S::DeveloperBar,
    old_labels_in_the_onboarding_intro => S::OnboardingIntro,
    old_labels_in_the_setup_code_entry => S::OnboardingSetupCode,
    old_labels_in_onboarding_checkboxes => S::OnboardingChecks,
    old_labels_in_onboarding_choices => S::OnboardingChoices,
    old_labels_on_onboarding_buttons => S::OnboardingButtons,
    old_labels_for_screen_recording_permission => S::SharePermission,
    old_labels_in_release_notes => S::ReleaseNotes,
    old_labels_on_profile_dots => S::ProfileDots,
    old_labels_on_a_hovered_shortcut => S::ShortcutsHovered,
    old_labels_in_automations => S::AutomationsFull,
    old_labels_with_app_icons => S::AppearanceFull,
    old_labels_in_toolbar_settings => S::ToolbarSettings,
    old_labels_in_search_settings => S::SearchSettings,
    old_labels_with_updates_and_login => S::GeneralFull,
    old_labels_in_the_plugins_pane => S::PluginsFull,
    old_labels_on_a_plugin_page => S::PluginDetail,
    old_labels_with_two_synced_profiles => S::ProfilesFull,
    old_labels_on_the_selected_row_pill => S::SelectedPill,
    old_labels_on_a_frozen_page => S::Frozen,
    old_labels_on_the_loading_pill => S::LoadingPill,
    new_labels_on_the_telemetry_ask => S::TelemetryAsk,
}
