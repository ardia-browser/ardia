use super::{Control, Options, Pane, Row, row};

pub(super) const TAB_HOLD: Options =
    &[("group", "Group, then split view"), ("split", "Split view")];

pub(super) const GROUP_ICON: Row = row(
    "tabs.groupIcon",
    Pane::Tabs,
    "Tabs and Top Apps",
    "Groups without an icon show",
    Control::Segmented("groupIcon", &[("folder", "Folder"), ("site", "Site icon")]),
)
.says("A folder, or the site icon of the group's first tab.")
.keys("group folder favicon site icon website logo picture tab group header groups arc dia");
