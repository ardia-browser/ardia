use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

pub const CONFIG_FILE: &str = "config.json";

pub const CONFIG_SETTING_KEYS: &[&str] = &[
    "warnBeforeQuitting",
    "warnBeforeClosingWindow",
    "restoreSession",
    "restoreTabsUnloaded",
    "separateDownloadFolders",
    "searchEngine",
    "searchSuggestions",
    "commandBarHistory",
    "showSelectionSearch",
    "blockNotificationRequests",
    "tabLayout",
    "autoHideTabs",
    "sidebarSide",
    "sidebarLibrary",
    "sidebarLibraryViews",
    "sidebarLibraryAllProfiles",
    "hideToolbarWhileScrolling",
    "newTabPosition",
    "newTabButtonPosition",
    "tabStripMode",
    "showTabMenuButton",
    "appLinksFirst",
    "newTabOpens",
    "warnBeforeClosingLastTab",
    "afterClosingTab",
    "tabSwitcherOrder",
    "tabSwitcherProfiles",
    "tabSwitcherView",
    "undoReopensClosedTab",
    "warnBeforeMovingTabsToProfile",
    "shareTabsAcrossWindows",
    "tabReorderHaptics",
    "swipeBetweenTabs",
    "extendWebsiteColor",
    "cmdClickCreatesTabGroup",
    "optShiftClickOpensInGroup",
    "peekModifier",
    "peekLinksToOtherSites",
    "newTabLinksOpenIn",
    "popupsOpenAsTabs",
    "peekButtons",
    "splitLinkModifier",
    "autoGroupMeetingTabs",
    "cleanUpInactiveTabsAfterMinutes",
    "suggestCleanUp",
    "mutedSites",
    "showUnreadCounts",
    "showTopAppBadges",
    "showTabHoverMenu",
    "showFullUrlInTabHoverMenu",
    "closedTopAppTiles",
    "topAppFolders",
    "unreadHiddenSites",
    "neverTranslateSites",
    "developerModeSites",
    "pinnedTabsReopenAtPinnedUrl",
    "autoPictureInPicture",
    "playingNowAcrossProfiles",
    "sidebarMediaControls",
    "commandScrollZoom",
    "defaultPageZoom",
    "blockAutoplayEverywhere",
    "videoUpscaling",
    "sidebarWidth",
    "showSidebarButton",
    "showClearButton",
    "tidyTabs",
    "balancedTopApps",
    "selectedTabGlow",
    "interfaceScale",
    "language",
    "sidebarTextSize",
    "sidebarTextContrast",
    "selectedTopApp",
    "elementOutlines",
    "interfaceStyle",
    "windowButtons",
    "glassTintWithTheme",
    "glassTintAmount",
    "appIconTintWithTheme",
    "fadeUnloadedTabs",
    "strikeSleepingTabs",
    "warnBeforeClosingTabGroup",
    "batterySaverWhen",
    "memorySaver",
    "memorySaverMode",
    "sleepUnusedTabsAfter",
    "busyTabWarnings",
    "loadProfilesWhenOpened",
    "unloadProfilesAfter",
    "keepActiveSites",
    "extensionSidePanelWidth",
    "showFullUrl",
    "showBookmarks",
    "bookmarksBar",
    "bookmarksImportDismissed",
    "copyUrlHintsShown",
    "appearance",
    "adaptiveDarkMode",
    "adaptiveDarkModeSites",
    "pageScrollBars",
    "addressBar",
    "compactToolbar",
    "addressBarButtons",
    "addressBarAction",
    "borderlessMode",
    "tabCornerRadius",
    "minimalismMode",
    "minimalismPinnedIcons",
    "pageFrame",
    "pageFrameZeroInFullScreen",
    "pageFrameZeroWhenTabsHidden",
    "dragWindowFromAnySite",
    "slidingTabHighlight",
    "commandBarPlacement",
    "spacesFollowAppearance",
    "adaptTextToColor",
    "showProfileDots",
    "mouseButtonsSwitchProfiles",
    "shortcuts",
    "mouseShortcuts",
    "mouseGestures",
    "middleClickAutoscroll",
    "openLinksInLittleArdia",
    "openLinksInApps",
    "littleArdiaOpensNewTabLinks",
    "littleArdiaShortcutFromAnyApp",
    "littleArdiaSize",
    "omniboxProviders",
    "launchActions",
    "commandBarStart",
    "pressMotion",
    "chromeMotion",
    "dragEdgeSwitch",
    "sidebarSnap",
    "swipePastLastCreates",
    "folderStyle",
    "liveFolderIcon",
    "readerTextSize",
    "readerFont",
];

pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_value(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

pub fn file_keys(config_dir: &Path) -> BTreeSet<String> {
    let crate::config_theme::Read::Text(text) =
        crate::config_theme::read_regular(&config_dir.join(CONFIG_FILE))
    else {
        return BTreeSet::new();
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|doc| doc.get("settings").and_then(Value::as_object).cloned())
        .map(|settings| settings.keys().cloned().collect())
        .unwrap_or_default()
}

pub const CHROME_MOTION_CUSTOM: &str = "chrome_motion_custom";

pub fn sets_custom_motion(patch: &[(String, Value)]) -> bool {
    patch.iter().any(|(key, value)| {
        key == "chromeMotion"
            && serde_json::from_value::<ardia_state::chrome_motion::ChromeMotion>(value.clone())
                .is_ok_and(|motion| !motion.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ardia_state::settings::Settings;

    use super::*;

    #[test]
    fn the_allowlist_matches_the_old_config_keys() {
        let unique: BTreeSet<&str> = CONFIG_SETTING_KEYS.iter().copied().collect();
        assert_eq!(unique.len(), CONFIG_SETTING_KEYS.len());
        let settings = Settings::default();
        for key in CONFIG_SETTING_KEYS {
            assert!(settings.get(key).is_some(), "unknown config key {key}");
        }
    }

    #[test]
    fn the_new_keys_sit_where_the_old_allowlist_has_them() {
        let at = |key: &str| CONFIG_SETTING_KEYS.iter().position(|k| *k == key);
        assert_eq!(at("sidebarLibrary"), at("sidebarSide").map(|i| i + 1));
        assert_eq!(at("chromeMotion"), at("pressMotion").map(|i| i + 1));
        assert_eq!(
            at("sidebarLibraryViews"),
            at("sidebarLibrary").map(|i| i + 1)
        );
        assert_eq!(
            at("sidebarLibraryAllProfiles"),
            at("sidebarLibraryViews").map(|i| i + 1)
        );
        for (key, after) in [
            ("dragEdgeSwitch", "chromeMotion"),
            ("sidebarSnap", "dragEdgeSwitch"),
            ("swipePastLastCreates", "sidebarSnap"),
        ] {
            assert_eq!(at(key), at(after).map(|i| i + 1), "{key}");
        }
    }

    #[test]
    fn only_a_non_empty_chrome_motion_counts_as_custom() {
        use serde_json::json;
        let patch = |value: Value| vec![("chromeMotion".to_owned(), value)];
        assert!(sets_custom_motion(&patch(json!({"pageSettle": 0.4}))));
        assert!(!sets_custom_motion(&patch(json!({}))));
        assert!(!sets_custom_motion(&[("tidyTabs".to_owned(), json!(true))]));
    }
}
