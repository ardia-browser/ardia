use std::sync::Arc;

use gpui::{TestAppContext, WindowHandle};

use super::support::open_settings;
use crate::host::AppIconChoice;
use crate::settings::SettingsWindowView;
use crate::settings::rows::{self, Pane};

const TINTED_GREEN: u64 = 0x1_3eb4_8900;
const NEUTRAL: u64 = 0;

fn winter_drawn_as(pixels: u8) -> AppIconChoice {
    AppIconChoice {
        id: "default".into(),
        name: "Winter".into(),
        flat: false,
        preview: Some(Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            vec![pixels],
        ))),
    }
}

fn shown_winter(handle: &WindowHandle<SettingsWindowView>, cx: &mut TestAppContext) -> Vec<u8> {
    handle
        .update(cx, |view, _, _| {
            view.app_icons
                .from_host(view.host.as_ref())
                .iter()
                .find(|choice| choice.id == "default")
                .and_then(|choice| choice.preview.as_ref())
                .map(|preview| preview.bytes.clone())
                .expect("a Winter preview")
        })
        .expect("settings window")
}

#[gpui::test]
fn the_winter_preview_follows_the_tint_both_ways_without_reopening_settings(
    cx: &mut TestAppContext,
) {
    let (host, handle) = open_settings(cx);
    host.stage(|staged| {
        staged.app_icons = vec![winter_drawn_as(1)];
        staged.app_icon_preview_stamp = TINTED_GREEN;
    });
    assert_eq!(
        rows::find("appearance.appIcon")
            .expect("the App Icon row")
            .pane,
        Pane::Appearance
    );
    handle
        .update(cx, |view, _, cx| view.go_to(Pane::Appearance, cx))
        .expect("settings window");
    cx.run_until_parked();
    assert_eq!(shown_winter(&handle, cx), vec![1]);

    host.stage(|staged| {
        staged.app_icons = vec![winter_drawn_as(2)];
        staged.app_icon_preview_stamp = NEUTRAL;
    });
    cx.run_until_parked();
    assert_eq!(
        shown_winter(&handle, cx),
        vec![2],
        "turning the tint off shows the neutral Winter preview"
    );

    host.stage(|staged| {
        staged.app_icons = vec![winter_drawn_as(3)];
        staged.app_icon_preview_stamp = TINTED_GREEN;
    });
    cx.run_until_parked();
    assert_eq!(
        shown_winter(&handle, cx),
        vec![3],
        "turning it back on shows the tinted preview again"
    );

    host.stage(|staged| staged.app_icons = vec![winter_drawn_as(9)]);
    assert_eq!(
        shown_winter(&handle, cx),
        vec![3],
        "the picker keeps its previews while the tint stays the same"
    );
}
