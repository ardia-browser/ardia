use super::*;

impl Pane {
    pub const fn icon(self) -> Icon {
        match self {
            Pane::General => Icon::Gear,
            Pane::Profiles => Icon::PersonPair,
            Pane::Spaces => Icon::Layers,
            Pane::Tabs => Icon::Tabs,
            Pane::Appearance => Icon::HalfCircle,
            Pane::Automations => Icon::Wand,
            Pane::Plugins => Icon::Puzzle,
            Pane::Shortcuts => Icon::Keyboard,
            Pane::Advanced => Icon::Sliders,
        }
    }

    pub fn workspace(spaces: bool) -> Self {
        if spaces { Self::Spaces } else { Self::Profiles }
    }

    pub fn visible(spaces: bool) -> impl Iterator<Item = Pane> {
        let [general, rest @ ..] = Self::ALL;
        std::iter::once(general)
            .chain(spaces.then_some(Self::Spaces))
            .chain(rest)
    }
}

impl Row {
    pub fn title_for(&self, spaces: bool) -> &'static str {
        match (self.id, spaces) {
            ("profiles.spacesFollowAppearance", true) => "Space colors follow the theme",
            ("profiles.mouseButtonsSwitchProfiles", true) => {
                "Switch Spaces with the mouse’s back and forward buttons"
            }
            ("profiles.name", true) => "Space name",
            ("profiles.defaultProfile", true) => "Default Space",
            ("profiles.deleteProfile", true) => "Delete Space",
            ("profiles.syncThisProfile", true) => "Sync this Space",
            ("profiles.showProfileDots", true) => "Show the Space switcher in the sidebar",
            _ => self.title,
        }
    }

    pub fn pane_for(&self, settings: &Settings) -> Pane {
        if settings.spaces_enabled
            && self.pane == Pane::Profiles
            && (self.section == "All profiles"
                || matches!(
                    self.id,
                    "profiles.profiles"
                        | "profiles.name"
                        | "profiles.icon"
                        | "profiles.syncThisProfile"
                        | "profiles.themeColor"
                        | "profiles.deleteProfile"
                        | "profiles.profileDownloadsFolder"
                        | "profiles.preloadPages"
                ))
        {
            Pane::Spaces
        } else {
            self.pane
        }
    }
}

pub(super) const IDENTITIES: Row = row(
    "profiles.identities",
    Profiles,
    "Profiles",
    "Profiles",
    Control::Custom(C::ProfileBar),
)
.when(When::SpacesOn, "")
.keys("browsing identities logins");

pub(super) const LOCAL_NAME: Row = row("profiles.localName", Profiles, "This profile", "Profile name", Button("Rename…", Act::Command("settings:renameIdentity")))
        .explains("Spaces with this profile share logins, history and bookmarks. Its name syncs to linked devices with Spaces enabled.")
        .when(When::SpacesOn, "")
        .keys("spaces local profile name");

pub(super) const CONTAINERS_ENABLED: Row = row(
    "advanced.containersEnabled",
    Advanced,
    "Browsing",
    "Enable Containers",
    Toggle("containersEnabled"),
)
.explains("Keep separate sign-ins for selected tabs within a profile.")
.keys("containers cookies accounts");

pub(super) const SPACES_ENABLED: Row = row("advanced.spacesEnabled", Advanced, "Browsing", "Enable Spaces", Toggle("spacesEnabled"))
        .explains("Spaces are incompatible with older versions of Ardia. Update every device before enabling Spaces. Sync turns Spaces on automatically.")
        .keys("workspaces arc profiles spaces");
