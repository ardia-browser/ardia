pub mod code;
pub mod colors;
pub mod describe;
pub mod editor;
pub mod import;
pub mod layer;
pub mod panel;
pub mod settings;
pub mod site;
pub mod text;
pub mod zap;

use ardia_state::boosts::{EVERY_SITE, boostable_domain};
use ardia_state::model::PageEngine;
use ardia_state::tabs::Tab;
use gpui::{AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Window, div};

pub const BOOSTS_POPOVER: &str = "boosts";

pub mod tokens {
    pub const WIDTH: f32 = 304.0;
    pub const PAD: f32 = 14.0;
    pub const SECTION_GAP: f32 = 18.0;
    pub const HEADER_HEIGHT: f32 = 44.0;
    pub const WHEEL: f32 = 164.0;
    pub const DOT: f32 = 22.0;
    pub const EDGE_DOT: f32 = 16.0;
    pub const FONT_TILE: f32 = 40.0;
    pub const FONT_GAP: f32 = 6.0;
    pub const GOOGLE_RESULTS: usize = 5;
    pub const CODE_HEIGHT: f32 = 150.0;
    pub const IMPORT_CODE_HEIGHT: f32 = 96.0;
    pub const CHIP_HEIGHT: f32 = 28.0;
    pub const TOOL_HEIGHT: f32 = 32.0;
    pub const SCROLL_MAX: f32 = 520.0;
    pub const COPIED_MS: u64 = 1800;
    pub const CODE_FONT: &str = "Menlo";
}

pub fn boost_host(tab: &Tab) -> Option<String> {
    if tab.profile_id.is_incognito() || tab.engine == Some(PageEngine::Webkit) {
        return None;
    }
    crate::site::model::site_origin(&tab.url)?;
    let host = ardia_state::omnibox::url::host_of(&tab.url).to_ascii_lowercase();
    (host != EVERY_SITE && boostable_domain(&host)).then_some(host)
}

pub fn selectable(id: &'static str, element: impl IntoElement) -> AnyElement {
    div()
        .debug_selector(move || id.to_owned())
        .child(element)
        .into_any_element()
}

pub fn bind<V: 'static, A: 'static>(
    cx: &Context<V>,
    run: impl Fn(&mut V, A, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(A, &mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |arg, window, cx| {
        view.update(cx, |this, cx| run(this, arg, window, cx)).ok();
    }
}
