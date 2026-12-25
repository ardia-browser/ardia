use ardia_state::TabId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostSessionView {
    pub zap_active: bool,
    pub zap_intensity: u8,
    pub js_status: Option<String>,
}

impl Default for BoostSessionView {
    fn default() -> Self {
        Self {
            zap_active: false,
            zap_intensity: 1,
            js_status: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoostCommand {
    Sync(TabId),
    RunJs { tab: TabId, code: String },
    StartZap { tab: TabId, intensity: u8 },
    SetZapIntensity { tab: TabId, intensity: u8 },
    StopZap(TabId),
    GhostPreview { tab: TabId, selectors: Vec<String> },
    ClearGhostPreview(TabId),
}
