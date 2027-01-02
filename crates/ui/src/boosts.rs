mod dock;
mod trays;

use gpui::{AnyElement, App, AppContext, Context, Entity, SharedString, Subscription, Window};
use state::boosts::{
    BoostCase, BoostFont, MAX_SIZE_PCT, MIN_SIZE_PCT, SiteBoost, canonical_origin,
};
use state::{ProfileId, TabId};
use theme::{ProfileColor, ProfileTheme, ThemeMode, ThemeTexture};

use crate::primitives::text_editing::Substitutions;
use crate::primitives::text_input::TextInput;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoostTray {
    #[default]
    None,
    Theme,
    Type,
    Zap,
    Code,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoostCodeTab {
    #[default]
    Css,
    Js,
}

impl BoostCodeTab {
    pub(crate) fn code_of(self, boost: &SiteBoost) -> &str {
        match self {
            Self::Css => &boost.css,
            Self::Js => &boost.js,
        }
    }
}

pub struct BoostUiState {
    pub(crate) open_tab: Option<TabId>,
    pub(crate) tray: BoostTray,
    pub(crate) code_tab: BoostCodeTab,
    pub(crate) selected_stop: usize,
    pub(crate) refused: bool,
    pub(crate) code_input: Entity<TextInput>,
    _typing: Subscription,
    pub(crate) synced_key: Option<(ProfileId, String, BoostCodeTab)>,
    pub(crate) synced_code: String,
}

impl BoostUiState {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<crate::BrowserWindowView>) -> Self {
        let code_input = cx.new(|cx| {
            let mut input = TextInput::exact("Custom CSS for this site…", cx).multiline();
            input.set_substitutions(
                Substitutions {
                    quotes: false,
                    dashes: false,
                    replacement: false,
                    smart_insert: false,
                    links: false,
                    data: false,
                },
                cx,
            );
            input
        });
        Self {
            open_tab: None,
            tray: BoostTray::None,
            code_tab: BoostCodeTab::Css,
            selected_stop: 0,
            refused: false,
            _typing: cx.subscribe_in(
                &code_input,
                window,
                crate::BrowserWindowView::on_boost_code_input,
            ),
            code_input,
            synced_key: None,
            synced_code: String::new(),
        }
    }

    pub(crate) fn is_open_for(&self, tab: &TabId) -> bool {
        self.open_tab.as_ref() == Some(tab)
    }

    pub(crate) fn is_zap_open_for(&self, tab: &TabId) -> bool {
        self.is_open_for(tab) && self.tray == BoostTray::Zap
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoostMsg {
    Open(TabId),
    Close,
    SetTray(BoostTray),
    SetEnabled(bool),
    SetTheme(SharedString, ProfileTheme),
    ChoosePreset(ProfileColor),
    SetThemeMode(ThemeMode),
    SelectStop(usize),
    SetTexture(SharedString, ThemeTexture),
    SetFont(BoostFont),
    SetSizePct(u16),
    StepSizePct(i16),
    SetTextCase(BoostCase),
    SetZapIntensity(u8),
    StepZapIntensity(i8),
    UndoZap,
    RestoreZap(String),
    ClearZaps,
    GhostPreview(Vec<String>),
    ClearGhostPreview,
    SetCodeTab(BoostCodeTab),
    SetCodeEnabled(bool),
    InsertSnippet(usize),
    RunJs,
    ResetAll,
}

pub(crate) const ZAP_SCOPES: [&str; 4] = ["Element", "Block", "Similar", "Section"];

pub(crate) fn clamp_zap_intensity(level: i32) -> u8 {
    level.clamp(1, 4) as u8
}

pub(crate) fn step_size_pct(current: u16, delta: i16) -> u16 {
    (i32::from(current) + i32::from(delta)).clamp(i32::from(MIN_SIZE_PCT), i32::from(MAX_SIZE_PCT))
        as u16
}

pub(crate) fn snippet_for(tab: BoostCodeTab, index: usize) -> Option<(&'static str, &'static str)> {
    match (tab, index) {
        (BoostCodeTab::Css, 0) => Some((
            "Reader width",
            "article, main { max-width: 68ch !important; margin-inline: auto !important; }",
        )),
        (BoostCodeTab::Css, 1) => Some((
            "Hide nav",
            "header, nav, [role=\"banner\"] { display: none !important; }",
        )),
        (BoostCodeTab::Js, 0) => Some(("Page title", "return document.title;")),
        (BoostCodeTab::Js, 1) => Some((
            "Count links",
            "return document.querySelectorAll('a[href]').length + ' links';",
        )),
        _ => None,
    }
}

pub(crate) fn theme_subject(engine_profile: &str, origin: &str) -> SharedString {
    format!("boost:{engine_profile}\n{origin}").into()
}

pub(crate) struct BoostRender<'a> {
    pub(crate) chrome: &'a Chrome<'a>,
    pub(crate) ui: &'a BoostUiState,
    pub(crate) tab: &'a state::tabs::Tab,
    pub(crate) engine_profile: &'a str,
    pub(crate) origin: &'a str,
    pub(crate) boost: &'a SiteBoost,
    pub(crate) session: &'a crate::host::boost::BoostSessionView,
    pub(crate) page: Rect,
}

pub(crate) fn render_overlay(
    chrome: &Chrome,
    ui: &BoostUiState,
    tab: &state::tabs::Tab,
    page: Rect,
    _window: &mut Window,
    _cx: &mut App,
) -> Option<AnyElement> {
    if !ui.is_open_for(&tab.id) || !state::boosts::offered(chrome.state, tab) {
        return None;
    }
    let origin = canonical_origin(&tab.url)?;
    let engine_profile = chrome.state.engine_profile(&tab.profile_id);
    let boost = chrome
        .state
        .boosts
        .get(&engine_profile, &origin)
        .cloned()
        .unwrap_or_default();
    let session = chrome.host.boost_session(&tab.id);
    Some(dock::render(BoostRender {
        chrome,
        ui,
        tab,
        engine_profile: &engine_profile,
        origin: &origin,
        boost: &boost,
        session: &session,
        page,
    }))
}

pub(crate) fn active_theme_or_default(boost: &SiteBoost) -> ProfileTheme {
    boost.theme.clone().unwrap_or_else(|| {
        crate::theme_editor::preset_starting_theme(ProfileColor::Blue.spec().swatch)
    })
}

#[cfg(test)]
mod tests;
