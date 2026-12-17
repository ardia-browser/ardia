use super::Pane;

pub(super) const SECTION_ALIASES: [(&str, Pane); 19] = [
    ("people", Pane::Profiles),
    ("manageprofile", Pane::Profiles),
    ("syncsetup", Pane::General),
    ("sync", Pane::General),
    ("privacy", Pane::General),
    ("addresses", Pane::Profiles),
    ("payments", Pane::Profiles),
    ("cards", Pane::Profiles),
    ("autofill", Pane::Profiles),
    ("passwords", Pane::Profiles),
    ("extensions", Pane::Profiles),
    ("sites", Pane::Profiles),
    ("sitesettings", Pane::Profiles),
    ("search", Pane::General),
    ("searchengines", Pane::General),
    ("airtraffic", Pane::Automations),
    ("livefolders", Pane::Automations),
    ("calendar", Pane::Automations),
    ("engines", Pane::Advanced),
];
