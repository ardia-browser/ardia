use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ardia_app::report::{RecorderBackend, StopDone};
use ardia_app::{AppCoordinator, CoordinatorConfig};
use ardia_engine::mock::MockCall;
use ardia_engine::{BrowserEngine, MockBrowserEngine};
use ardia_state::actions::{Action, NewTab};
use ardia_state::ids::IdGen;
use ardia_state::persistence::session::{LoadOptions, SessionData};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, BrowserStore, TabId, WindowId};
use ardia_ui::UiHost;
use ardia_ui::host_data::{HostSubscription, HostTopics};
use ardia_ui::report::state::{RecordingState, ReportCommand, ReportSource};
use base64::Engine as _;
use serde_json::json;

const CAPTURE: &str = "Page.captureScreenshot";

struct Harness {
    engine: Arc<MockBrowserEngine>,
    app: Arc<AppCoordinator>,
    _data: tempfile::TempDir,
}

fn page_jpeg() -> String {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        64,
        40,
        image::Rgba([220, 40, 40, 255]),
    ))
    .to_rgb8()
    .write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Jpeg,
    )
    .expect("a jpeg");
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

impl Harness {
    fn new(launch: &str) -> Self {
        let data = tempfile::tempdir().expect("a data dir");
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(
                SessionData::fresh(LoadOptions::default()),
                1_795_000_000_000,
            ),
            IdGen::with_launch(launch),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        let jpeg = page_jpeg();
        engine.set_devtools_handler(CAPTURE, move |_, _| Ok(json!({ "data": jpeg })));
        let shared: Arc<dyn BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(
            store,
            shared,
            CoordinatorConfig {
                data_dir: Some(data.path().to_path_buf()),
                ..CoordinatorConfig::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        let harness = Harness {
            engine,
            app,
            _data: data,
        };
        harness.pump();
        harness
    }

    fn pump(&self) {
        for _ in 0..12 {
            self.app.poll_parked();
            if self.app.pump().rounds == 0 && self.app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn window(&self) -> WindowId {
        let state = self.app.store().snapshot();
        state
            .window_order
            .iter()
            .find(|id| {
                state
                    .window(id.as_str())
                    .is_some_and(|w| w.kind == WindowKind::Main)
            })
            .cloned()
            .expect("a main window")
    }

    fn open(&self, url: &str) -> TabId {
        let tab = self
            .app
            .dispatch_action(Action::NewTab {
                window: self.window(),
                tab: NewTab {
                    url: Some(url.into()),
                    ..NewTab::default()
                },
            })
            .expect("a new tab")
            .tab
            .expect("a tab id");
        self.pump();
        tab
    }

    fn captures(&self) -> usize {
        self.engine
            .calls()
            .into_iter()
            .filter(|call| matches!(call, MockCall::DevTools(_, method, _) if method == CAPTURE))
            .count()
    }

    fn pictured(&self, tab: &TabId) -> bool {
        self.app.remember_tab_picture(tab);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.pump();
            if self.app.tab_picture(tab).is_some() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pictures_signalled(&self) -> (Arc<Mutex<Vec<HostTopics>>>, HostSubscription) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let subscription = self.app.host_signal().expect("the app signals").subscribe(
            HostTopics::PICTURES,
            move |topics| {
                record.lock().expect("signals").push(topics);
            },
        );
        (seen, subscription)
    }

    fn refused_capture(&self, tab: &TabId) -> bool {
        let before = self.captures();
        self.app.remember_tab_picture(tab);
        self.pump();
        self.captures() == before
    }
}

struct Discarding;

impl RecorderBackend for Discarding {
    fn stop(&self, done: StopDone) {
        done(None);
    }

    fn cancel(&self) {}
}

#[test]
fn a_recording_that_leaves_pages_out_neither_takes_nor_shows_tab_pictures() {
    let h = Harness::new("record");
    let tab = h.open("https://pictured.example/");
    assert!(h.pictured(&tab), "a loaded page is pictured");

    let hub = h.app.start_report();
    hub.command(ReportCommand::Open {
        window: h.window(),
        source: ReportSource::Menu,
    });
    let plan = hub.plan_recording().expect("a recording plan");
    assert!(
        !plan.include_pages,
        "a recording leaves pages out by default"
    );
    let (signalled, _subscription) = h.pictures_signalled();
    hub.recording_started(plan.include_pages, Arc::new(Discarding));
    {
        let mut seen = signalled.lock().expect("signals");
        assert!(
            !seen.is_empty(),
            "an open switcher is redrawn when the recording starts"
        );
        assert!(
            seen.iter().all(|topics| *topics == HostTopics::PICTURES),
            "pictures are signalled on their own, so windows without an open switcher don't redraw: {seen:?}"
        );
        seen.clear();
    }
    assert!(matches!(
        hub.view().recording,
        RecordingState::Recording {
            include_pages: false,
            ..
        }
    ));
    h.pump();
    assert!(
        h.app.tab_picture(&tab).is_none(),
        "no page picture is shown while a recording leaves pages out"
    );
    assert!(
        h.refused_capture(&tab),
        "no page picture is taken while a recording leaves pages out"
    );

    hub.command(ReportCommand::StopRecording);
    h.pump();
    assert!(!matches!(
        hub.view().recording,
        RecordingState::Recording { .. } | RecordingState::Saving { .. }
    ));
    assert!(
        signalled
            .lock()
            .expect("signals")
            .contains(&HostTopics::PICTURES),
        "an open switcher is redrawn when the recording ends"
    );
    assert!(
        h.app.tab_picture(&tab).is_some(),
        "the picture shows again once the recording ends"
    );
    assert!(
        !h.refused_capture(&tab),
        "pictures are taken again once the recording ends"
    );

    hub.command(ReportCommand::SetIncludePages(true));
    let plan = hub.plan_recording().expect("a second recording plan");
    assert!(plan.include_pages);
    hub.recording_started(plan.include_pages, Arc::new(Discarding));
    h.pump();
    assert!(
        h.app.tab_picture(&tab).is_some(),
        "a recording that includes pages keeps pictures"
    );
    assert!(
        !h.refused_capture(&tab),
        "a recording that includes pages keeps taking pictures"
    );
    hub.command(ReportCommand::StopRecording);
    h.pump();
}
