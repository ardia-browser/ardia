use super::{Control, Custom, Pane, Row, row};

pub(super) const PROFILES_CONTAINERS: Row = row(
    "profiles.containers",
    Pane::Profiles,
    "Containers",
    "Containers",
    Control::Custom(Custom::Containers),
)
.explains("Containers keep site data separate within this profile. Tabs in a container share its cookies and sign-ins.")
.keys("container containers isolated site data separate cookies sign-ins accounts banking shopping work personal");

pub(super) const PROFILES_DEFAULT_CONTAINER: Row = row(
    "profiles.defaultContainer",
    Pane::Profiles,
    "Containers",
    "Default container",
    Control::Custom(Custom::DefaultContainer),
)
.says("New tabs, typed addresses and links from other apps open in it. A link opened from a tab stays in that tab's container.")
.keys("default container new tabs open in container space work meet sign-ins");

pub(super) const PROFILES_CONTAINER_INDICATOR: Row = row(
    "profiles.containerIndicator",
    Pane::Profiles,
    "Containers",
    "Tab indicator",
    Control::Custom(Custom::TabIndicator),
)
.says("How a tab shows which container it belongs to.")
.keys("tab indicator container indicator tint lines glossy container color isolated site data");
