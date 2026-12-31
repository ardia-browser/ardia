use super::{Control, Pane, Row, When, row};

pub(super) const PAGE_PREVIEW: Row = row(
    "tabs.showPagePreviewInTabHoverMenu",
    Pane::Tabs,
    "Tabs and Top Apps",
    "Show page preview in tab hover menu",
    Control::Toggle("showPagePreviewInTabHoverMenu"),
)
.says("A small picture of the page from when you last had it open.")
.keys("hover hover card popup preview picture thumbnail screenshot image")
.when(
    When::TabHoverMenu,
    "Turn on Show tab hover menu to use this",
);
