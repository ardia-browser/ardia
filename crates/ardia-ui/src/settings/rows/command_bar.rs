use super::{Cards, Control, Custom, Pane, Row, When, row};

const COMMAND_BAR_LAYOUTS: Cards = &[("expanded", "Expanded", ""), ("compact", "Compact", "")];

pub(super) const TABS_NEW_TAB_OPENS: Row = row(
    "tabs.newTabOpens",
    Pane::Tabs,
    "New tabs",
    "New tab opens",
    Control::Custom(Custom::NewTabOpens),
)
.says("Command Bar opens over the page when you press ⌘T, like Arc.")
.keys("new tab page command bar cmd t");

pub(super) const APPEARANCE_NEW_TAB_OPENS: Row = Row {
    id: "appearance.newTabOpens",
    pane: Pane::Appearance,
    ..TABS_NEW_TAB_OPENS
};

pub(super) const NEW_TAB_LAYOUT: Row = row(
    "appearance.newTabCommandBar",
    Pane::Appearance,
    "New tabs",
    "Command bar style",
    Control::Cards("newTabCommandBar", COMMAND_BAR_LAYOUTS),
)
.keys("new tab command bar compact expanded search suggestions privacy raycast cmd t")
.when(When::NewTabCommandBar, "Set New tab opens to Command bar");

pub(super) const SHOW_PINNED: Row = row(
    "appearance.commandBarShowPinned",
    Pane::Appearance,
    "New tabs",
    "Show pinned tab suggestions",
    Control::Toggle("commandBarShowPinned"),
)
.says("List pinned tabs before you type in the new tab command bar.")
.keys("command bar pinned tab suggestions before typing privacy compact")
.when(
    When::CompactNewTabCommandBar,
    "Set New tab opens to Command bar and choose Compact",
);
