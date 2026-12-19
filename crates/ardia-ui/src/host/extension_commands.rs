use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionCommand {
    ExecuteAction {
        tab: TabId,
        extension_id: String,
    },
    SetPinned {
        window: WindowId,
        extension_id: String,
        pinned: bool,
    },
    ClosePopup(WindowId),
    Remove {
        window: WindowId,
        extension_id: String,
    },
    Move {
        window: WindowId,
        extension_id: String,
        to: usize,
    },
    ToggleSidePanel {
        window: WindowId,
        extension_id: String,
    },
    CloseSidePanel(WindowId),
    ResolveInstall {
        request_id: String,
        accepted: bool,
    },
    SetPinDialog {
        window: WindowId,
        open: bool,
    },
    InstallCrx {
        window: WindowId,
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenShareCommand {
    AnswerRequest {
        tab: TabId,
        request: String,
        source: Option<String>,
        audio: bool,
    },
    ShareTabWith {
        tab: TabId,
        request: String,
        shared: TabId,
        audio: bool,
    },
    RequestRecording,
    StopSharing {
        capturer: TabId,
        share: crate::media::share::TabShare,
    },
    ShareInstead {
        capturer: TabId,
        share: crate::media::share::TabShare,
        tab: TabId,
    },
    DismissBar {
        capturer: TabId,
        share: crate::media::share::TabShare,
        tab: TabId,
    },
}
