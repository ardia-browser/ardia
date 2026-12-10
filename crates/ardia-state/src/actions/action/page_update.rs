use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageUpdate {
    pub url: Option<String>,
    pub title: Option<String>,
    pub favicon: Option<Option<String>>,
    pub loading: Option<bool>,
    pub progress: Option<f32>,
    pub can_go_back: Option<bool>,
    pub can_go_forward: Option<bool>,
    pub audible: Option<bool>,
    pub discarded: Option<bool>,
    pub theme_color: Option<Option<RgbaColor>>,
    pub icon_theme: Option<Option<IconTheme>>,
    pub security: Option<SecurityState>,
    pub unread_count: Option<u32>,
    pub blocked_requests: Option<u32>,
    pub engine_tab_id: Option<Option<String>>,
    pub fullscreen: Option<bool>,
    pub requested: Option<String>,
    pub opened_by_page: Option<bool>,
}
