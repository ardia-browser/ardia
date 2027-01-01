use state::downloads::{Download, DownloadState};
use state::windows::WindowKind;
use state::{Action, BrowserState, DownloadId};
use ui::pages::downloads::{newest_draggable_download, shown_downloads};

fn row(id: &str, state: DownloadState, start_time: f64) -> Download {
    Download {
        id: DownloadId::new(id),
        url: format!("https://files.example/{id}.zip"),
        filename: format!("{id}.zip"),
        path: std::env::temp_dir()
            .join(format!("{id}.zip"))
            .to_string_lossy()
            .into_owned(),
        state,
        failure_reason: None,
        paused: false,
        dangerous: None,
        received: 0.0,
        total: 100.0,
        speed: 0.0,
        mime_type: String::new(),
        profile: None,
        off_the_record: None,
        staging: None,
        start_time: Some(start_time),
        file: None,
        tab: None,
        extra: Default::default(),
    }
}

#[test]
fn a_progress_tick_shows_the_stores_own_rows_instead_of_copies() {
    let store = state::BrowserStore::in_memory(
        BrowserState::from_session(
            state::persistence::session::SessionData::fresh(Default::default()),
            0,
        ),
        state::ids::IdGen::with_launch("downloads-shared"),
    );
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("window opens")
        .window
        .expect("window id");
    let upsert = |row: Download| {
        store
            .dispatch(Action::UpsertDownload {
                download: Box::new(row),
            })
            .expect("the download is listed");
    };
    upsert(row("old", DownloadState::Finished, 1_000.0));
    upsert(row("new", DownloadState::Finished, 3_000.0));
    let mut active = row("active", DownloadState::Downloading, 2_000.0);
    upsert(active.clone());
    for received in [10.0, 20.0] {
        active.received = received;
        upsert(active.clone());
        let state = store.snapshot();
        let shown = shown_downloads(&state, &window);
        assert_eq!(shown.items.len(), 3);
        assert_eq!(shown.items[1].received, received);
        for (ours, stored) in shown.items.iter().zip(state.downloads.items()) {
            let ours: &Download = ours;
            assert!(std::ptr::eq(ours, stored), "{} was copied", stored.id);
        }
        let newest = newest_draggable_download(&state, &window).expect("a finished download");
        let newest: &Download = &newest;
        assert!(std::ptr::eq(newest, &state.downloads.items()[0]));
    }
}
