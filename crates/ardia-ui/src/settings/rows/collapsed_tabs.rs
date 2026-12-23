use super::{Control, Options, Pane, Row, When, row};

pub const COLLAPSED_TABS: Options = &[("hidden", "Hide them"), ("icons", "Show icons")];

pub(super) const HIDDEN_TABS: Row = row("tabs.collapsedTabs", Pane::Tabs, "Layout", "Hidden tabs", Control::Segmented("collapsedTabs", COLLAPSED_TABS))
.says("Slide away completely, or keep a narrow strip of tab icons beside the page.")
.keys("collapsed sidebar compact sidebar icon rail icons only favicons narrow sidebar mini sidebar vertical tabs collapse edge helium chrome")
.when(When::Sidebar, "");
