use std::path::PathBuf;
use std::time::Instant;

use ardia_state::ProfileId;
use ardia_state::model::EffectiveLayout;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, TabId};
use gpui::SharedString;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Media,
    Downloads,
    Profiles,
    History,
}

impl Section {
    pub const ALL: [Section; 4] = [
        Section::Media,
        Section::Downloads,
        Section::Profiles,
        Section::History,
    ];
    pub const PRIVATE: [Section; 3] = [Section::Media, Section::Downloads, Section::History];

    pub fn title(self) -> &'static str {
        match self {
            Section::Media => "Media",
            Section::Downloads => "Downloads",
            Section::Profiles => "Profiles",
            Section::History => "History",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Section::Media => "photo.on.rectangle",
            Section::Downloads => "arrow.down.circle",
            Section::Profiles => "square.stack",
            Section::History => "clock.arrow.circlepath",
        }
    }

    pub fn order(self) -> usize {
        Section::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

pub fn sections_for(private: bool) -> &'static [Section] {
    if private {
        &Section::PRIVATE
    } else {
        &Section::ALL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ItemKey {
    Download(String),
    File(PathBuf),
    Profile(ProfileId),
    History(String),
    Tab(TabId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryFocus {
    #[default]
    Page,
    Search,
    Rail,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryCause {
    Swipe,
    Button,
    Command,
}

impl EntryCause {
    pub fn count_name(self) -> &'static str {
        match self {
            EntryCause::Swipe => "library_opens_swipe",
            EntryCause::Button => "library_opens_button",
            EntryCause::Command => "library_opens_command",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitCause {
    Back,
    Escape,
    Swipe,
    Command,
    Button,
    Pick,
    SettingOff,
    Layout,
    Quit,
    WindowClosed,
}

impl ExitCause {
    pub fn forced(self) -> bool {
        matches!(
            self,
            ExitCause::SettingOff | ExitCause::Layout | ExitCause::Quit | ExitCause::WindowClosed
        )
    }

    pub fn count_name(self) -> Option<&'static str> {
        Some(match self {
            ExitCause::Back => "library_closes_back",
            ExitCause::Escape => "library_closes_escape",
            ExitCause::Swipe => "library_closes_swipe",
            ExitCause::Command => "library_closes_command",
            ExitCause::Button => "library_closes_button",
            ExitCause::Pick => "library_closes_pick",
            ExitCause::SettingOff | ExitCause::Layout => "library_closes_forced",
            ExitCause::Quit | ExitCause::WindowClosed => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LibraryMsg {
    Open(EntryCause),
    OpenTo(EntryCause, Section),
    Toggle(EntryCause),
    Close(ExitCause),
    Pick(ProfileId),
    Section(Section),
    Query(SharedString),
    Filter(Option<MediaKind>),
    Profile(Option<ProfileId>),
    Cursor(Option<ItemKey>),
    Focus(LibraryFocus),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomFollow {
    pub from: f32,
    pub to: f32,
    pub start: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Morph {
    pub lead: f32,
    pub base: f32,
    pub room: f32,
    pub growth: f32,
    pub card: f32,
    pub page_hold: Option<f32>,
    pub section: Section,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WidthHold {
    Held(f32),
    Easing { width: f32, lead: f32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryUi {
    pub section: Section,
    pub query: SharedString,
    pub filter: Option<MediaKind>,
    pub profile: Option<ProfileId>,
    pub cursor: Option<ItemKey>,
    pub focus: LibraryFocus,
    pub opened_once: bool,
    pub room: Option<RoomFollow>,
    pub hold: Option<WidthHold>,
    pub morph: Morph,
}

impl LibraryUi {
    pub fn show_section(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.query = SharedString::default();
            self.cursor = None;
        }
    }

    pub fn shown_section(&self, private: bool) -> Section {
        if sections_for(private).contains(&self.section) {
            self.section
        } else {
            Section::Media
        }
    }
}

impl LibraryUi {
    pub fn apply(&mut self, msg: &LibraryMsg) -> bool {
        match msg {
            LibraryMsg::Section(section) => self.show_section(*section),
            LibraryMsg::OpenTo(_, section) => self.show_section(*section),
            LibraryMsg::Query(query) => self.query = query.clone(),
            LibraryMsg::Filter(filter) => self.filter = *filter,
            LibraryMsg::Profile(profile) => self.profile = profile.clone(),
            LibraryMsg::Cursor(cursor) => self.cursor = cursor.clone(),
            LibraryMsg::Focus(focus) => self.focus = *focus,
            LibraryMsg::Open(_)
            | LibraryMsg::Toggle(_)
            | LibraryMsg::Close(_)
            | LibraryMsg::Pick(_) => return false,
        }
        true
    }
}

pub fn available(state: &BrowserState, window: &str) -> bool {
    state.settings.sidebar_library
        && state.window(window).is_some_and(|w| w.kind.shows_sidebar())
        && state.effective_layout(window) != EffectiveLayout::TopStrip
        && state.sidebar_shown(window)
        && state.fullscreen_tab(window).is_none()
}

pub fn private(state: &BrowserState, window: &str) -> bool {
    state
        .window(window)
        .is_some_and(|w| w.kind == WindowKind::Incognito)
}

pub fn swipe_reachable(state: &BrowserState, window: &str) -> bool {
    available(state, window) && !private(state, window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_section_clears_the_query_but_keeps_the_filters() {
        let mut ui = LibraryUi {
            query: "cat".into(),
            filter: Some(MediaKind::Image),
            profile: Some(ProfileId::new("p")),
            ..LibraryUi::default()
        };
        ui.show_section(Section::Media);
        assert_eq!(ui.query.as_ref(), "cat");
        ui.show_section(Section::History);
        assert_eq!(ui.query.as_ref(), "");
        assert_eq!(ui.filter, Some(MediaKind::Image));
        assert_eq!(ui.profile, Some(ProfileId::new("p")));
    }

    #[test]
    fn private_windows_have_no_profiles_section() {
        assert!(!sections_for(true).contains(&Section::Profiles));
        assert_eq!(sections_for(false), &Section::ALL);
        let ui = LibraryUi {
            section: Section::Profiles,
            ..LibraryUi::default()
        };
        assert_eq!(ui.shown_section(true), Section::Media);
        assert_eq!(ui.shown_section(false), Section::Profiles);
    }

    #[test]
    fn the_library_is_off_by_default() {
        let state = BrowserState::default();
        assert!(!available(&state, "w"));
    }

    #[test]
    fn forced_exits_are_counted_together() {
        assert_eq!(
            ExitCause::SettingOff.count_name(),
            ExitCause::Layout.count_name()
        );
        assert!(ExitCause::Quit.forced());
        assert!(!ExitCause::Escape.forced());
        assert_eq!(ExitCause::WindowClosed.count_name(), None);
    }
}
