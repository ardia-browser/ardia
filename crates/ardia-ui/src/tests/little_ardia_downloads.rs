use ardia_state::Action;
use ardia_state::downloads::{Download, DownloadState};
use ardia_state::windows::Popover;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::little_ardia_counts::little_ardia;
use crate::host::UiHost;
use crate::mock::MockUiHost;

fn sample_download(id: &str, filename: &str, state: DownloadState) -> Download {
    Download {
        id: id.into(),
        url: format!("https://files.example/{filename}"),
        filename: filename.to_owned(),
        path: format!("/tmp/{filename}"),
        state,
        paused: false,
        dangerous: None,
        received: if state == DownloadState::Downloading {
            512.0
        } else {
            1024.0
        },
        total: 1024.0,
        speed: 0.0,
        mime_type: "application/pdf".to_owned(),
        profile: None,
        off_the_record: None,
        staging: None,
        start_time: Some(1_000.0),
        file: None,
        extra: Default::default(),
    }
}

#[gpui::test]
fn existing_downloads_before_little_ardia_opens_do_not_show_the_button_until_a_new_download_starts(
    cx: &mut TestAppContext,
) {
    let host = MockUiHost::fresh();
    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download(
            "old",
            "earlier.pdf",
            DownloadState::Finished,
        )),
    });
    let (handle, _) = little_ardia(cx, &host, false);
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("downloads-button").is_none(),
        "Little Ardia stays uncluttered when downloads already existed before it opened"
    );

    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download(
            "fresh",
            "invoice.pdf",
            DownloadState::Downloading,
        )),
    });
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("downloads-button").is_some(),
        "starting a new download reveals Little Ardia's downloads button"
    );
    assert!(
        vcx.debug_bounds("download-flight").is_some(),
        "starting a new download plays the flight animation"
    );

    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download(
            "fresh",
            "invoice.pdf",
            DownloadState::Finished,
        )),
    });
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("downloads-button").is_some(),
        "the downloads button remains visible once the started download finishes"
    );
}

#[gpui::test]
fn a_download_in_little_ardia_shows_the_downloads_button_and_flight_animation(
    cx: &mut TestAppContext,
) {
    let host = MockUiHost::fresh();
    let (handle, _) = little_ardia(cx, &host, false);
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("downloads-button").is_none(),
        "no downloads button before any download exists"
    );

    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download(
            "d1",
            "invoice.pdf",
            DownloadState::Downloading,
        )),
    });
    vcx.run_until_parked();

    assert!(
        vcx.debug_bounds("downloads-button").is_some(),
        "Little Ardia shows the downloads button once a download starts"
    );
    assert!(
        vcx.debug_bounds("download-flight").is_some(),
        "a new download starts the flight animation into Little Ardia's downloads button"
    );
}

#[gpui::test]
fn clicking_the_little_ardia_downloads_button_toggles_the_popover_and_escape_keeps_the_window_open(
    cx: &mut TestAppContext,
) {
    let host = MockUiHost::fresh();
    let (handle, _) = little_ardia(cx, &host, false);
    let window_id = handle
        .read_with(cx, |view, _| view.window_id().clone())
        .expect("window id");
    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download("d1", "report.pdf", DownloadState::Finished)),
    });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();

    let button = vcx
        .debug_bounds("downloads-button")
        .expect("downloads button");
    vcx.simulate_click(button.center(), Modifiers::none());
    vcx.run_until_parked();

    assert_eq!(
        host.store()
            .snapshot()
            .window(window_id.as_str())
            .and_then(|w| w.chrome.popover.clone()),
        Some(Popover::Downloads)
    );
    let popover = vcx
        .debug_bounds("downloads-popover")
        .expect("downloads popover");
    assert!(
        popover.origin.y > button.origin.y,
        "popover opens beneath Little Ardia's downloads button"
    );

    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();

    assert_eq!(
        host.store()
            .snapshot()
            .window(window_id.as_str())
            .and_then(|w| w.chrome.popover.clone()),
        None,
        "Escape dismisses the downloads popover"
    );
    assert!(
        host.store().snapshot().window(window_id.as_str()).is_some(),
        "Escape dismissing the popover must not close Little Ardia"
    );

    vcx.simulate_click(button.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        host.store()
            .snapshot()
            .window(window_id.as_str())
            .and_then(|w| w.chrome.popover.clone()),
        Some(Popover::Downloads)
    );

    vcx.simulate_mouse_down(button.center(), MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_up(button.center(), MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        host.store()
            .snapshot()
            .window(window_id.as_str())
            .and_then(|w| w.chrome.popover.clone()),
        None,
        "clicking the downloads button again closes the popover without reopening it"
    );
}

#[gpui::test]
fn view_all_downloads_from_little_ardia_navigates_the_active_tab(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let (handle, tab) = little_ardia(cx, &host, false);
    let window_id = handle
        .read_with(cx, |view, _| view.window_id().clone())
        .expect("window id");
    host.dispatch(Action::UpsertDownload {
        download: Box::new(sample_download("d1", "notes.txt", DownloadState::Finished)),
    });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();

    let button = vcx
        .debug_bounds("downloads-button")
        .expect("downloads button");
    vcx.simulate_click(button.center(), Modifiers::none());
    vcx.run_until_parked();

    let view_all = vcx
        .debug_bounds("downloads-view-all")
        .expect("view all downloads button");
    vcx.simulate_click(view_all.center(), Modifiers::none());
    vcx.run_until_parked();

    let snapshot = host.store().snapshot();
    assert_eq!(
        snapshot.tab(tab.as_str()).map(|t| t.url.as_str()),
        Some("ardia://downloads"),
        "View all downloads navigates Little Ardia's active tab to ardia://downloads"
    );
    assert_eq!(
        snapshot.window(window_id.as_str()).map(|w| w.tab_ids.len()),
        Some(1),
        "View all downloads does not create a hidden second tab in Little Ardia"
    );
}
