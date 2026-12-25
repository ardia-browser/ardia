use super::super::platform_rows::BACKGROUND_LINKS;
use super::{Control, Pane, Row, row};

pub(super) const IN_BACKGROUND: Row = row("tabs.openLinksInBackground", Pane::Tabs, "Links", "Open links from other apps in the background", Control::Toggle("openLinksInBackground"))
.explains("When they open as tabs. Click the notification to go to the tab.")
.keys("background behind quietly silent stay steal focus external links links from other apps notification")
.when(BACKGROUND_LINKS, "");

pub(super) const FIRST: Row = row(
    "tabs.appLinksFirst",
    Pane::Tabs,
    "Links",
    "Put external links first when they open as tabs",
    Control::Toggle("appLinksFirst"),
)
.says("They go to the top, just below your pinned tabs.")
.keys("external links other apps default browser top first left position");
