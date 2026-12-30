use std::sync::Arc;
use std::time::{Duration, Instant};

use app::net::{NetError, Reply, Transport};
use app::report::ReportHub;
use app::report_draft::SAVED_DRAFT_DOC;
use serde_json::{Value, json};
use state::ids::IdGen;
use state::persistence::session::{LoadOptions, SessionData};
use state::windows::WindowKind;
use state::{Action, BrowserState, BrowserStore, NewTab};
use ui::report::state::{AttachmentKey, ReportCommand, ReportSource};

struct LastStepFails;

impl Transport for LastStepFails {
    fn send(
        &self,
        _method: &str,
        url: &str,
        _headers: &[(&str, String)],
        _body: Option<Vec<u8>>,
    ) -> Result<Reply, NetError> {
        Ok(Reply {
            status: if url.ends_with("/complete") { 429 } else { 201 },
            body: json!({"id": "FB-1", "upload_token": "tok"})
                .to_string()
                .into_bytes(),
            ..Reply::default()
        })
    }
}

#[test]
fn the_saved_report_draft_keeps_neither_the_page_address_nor_a_digest_of_it() {
    let store = Arc::new(BrowserStore::in_memory(
        BrowserState::from_session(
            SessionData::fresh(LoadOptions::default()),
            1_795_000_000_000,
        ),
        IdGen::with_launch("report-saved-page"),
    ));
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("window")
        .window
        .expect("id");
    store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some("https://example.com/account".into()),
                ..NewTab::default()
            },
        })
        .expect("tab");
    let dir = tempfile::tempdir().expect("dir");
    let hub = ReportHub::new(
        Some(Arc::new(LastStepFails)),
        Some(store),
        Some(dir.path().to_path_buf()),
        None,
    );
    hub.command(ReportCommand::Open {
        window,
        source: ReportSource::Menu,
    });
    hub.command(ReportCommand::SetTitle("Black picture".into()));
    hub.command(ReportCommand::SetDescription("Sound only.".into()));
    hub.command(ReportCommand::SetAttach {
        key: AttachmentKey::Page,
        on: true,
    });
    hub.command(ReportCommand::Send);
    let saved = dir.path().join(SAVED_DRAFT_DOC);
    let deadline = Instant::now() + Duration::from_secs(60);
    let (text, asked) = loop {
        let text = std::fs::read_to_string(&saved).unwrap_or_default();
        let asked = serde_json::from_str::<Value>(&text)
            .map(|doc| doc["pending"]["created"]["asked"].clone())
            .unwrap_or_default();
        if asked.is_object() {
            break (text, asked);
        }
        assert!(Instant::now() < deadline, "no failed send saved: {text}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(!text.contains("example.com"), "{text}");
    assert_eq!(
        asked["page_address"], true,
        "a digest of the page address was saved"
    );
}

#[test]
fn a_report_carries_system_info_and_settings_only_while_their_switches_are_on() {
    let store = Arc::new(BrowserStore::in_memory(
        BrowserState::from_session(
            SessionData::fresh(LoadOptions::default()),
            1_795_000_000_000,
        ),
        IdGen::with_launch("report-details"),
    ));
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("window")
        .window
        .expect("id");
    let hub = ReportHub::new(None, Some(store), None, None);
    hub.command(ReportCommand::Open {
        window,
        source: ReportSource::Menu,
    });
    let previewed = || {
        hub.command(ReportCommand::SetPreview(true));
        let text = hub.view().payload_preview.clone().expect("preview");
        serde_json::from_str::<Value>(&text).expect("json")["diagnostics"].clone()
    };
    let both = previewed();
    assert!(both["system"].is_object(), "no system info in {both}");
    assert!(both["settings"].is_object(), "no settings in {both}");
    assert!(
        both["system"]["app"]
            .as_str()
            .is_some_and(|app| app.starts_with("Ardia ")),
        "{both}"
    );
    assert_eq!(both["system"]["arch"], std::env::consts::ARCH);
    assert_eq!(both["system"]["windows"], 1);
    assert_eq!(both["system"]["private_windows"], 0);
    assert!(
        both["system"]
            .as_object()
            .is_some_and(|system| system.values().all(|value| !value.is_null())),
        "a value this system can't read was guessed in {both}"
    );
    assert_eq!(both["settings"]["setting_tabLayout"], "sidebar");
    for (key, on, system, settings) in [
        (AttachmentKey::System, false, false, true),
        (AttachmentKey::Settings, false, false, false),
        (AttachmentKey::System, true, true, false),
    ] {
        hub.command(ReportCommand::SetAttach { key, on });
        let shown = previewed();
        assert_eq!(shown.get("system").is_some(), system, "{shown}");
        assert_eq!(shown.get("settings").is_some(), settings, "{shown}");
    }
}
