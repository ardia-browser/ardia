use super::*;

const FRAMES: usize = 135;

pub(super) fn film() {
    for (name, rocks, appearance) in [
        ("rock-mode-off", false, "light"),
        ("rock-mode-on", true, "light"),
    ] {
        let cx = headless();
        let host = MockUiHost::fresh();
        let window = host
            .open_window(WindowKind::Incognito, Some("https://example.com/"))
            .expect("a window");
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("incognitoRockMode", rocks)
                .set("appearance", appearance),
            from_sync: false,
        });
        let mut shot = Shot::show(cx, host, window);
        shot.settle();
        let window = shot.window.clone();
        roll(
            &mut shot,
            Film {
                name,
                lead: None,
                act: Action::NewTab {
                    window,
                    tab: NewTab::default(),
                },
                frames: FRAMES,
                width: 4_000,
                height: 4_000,
            },
        );
    }
    let mut shot = Shot::settings(
        Pane::Appearance,
        SettingsPatch::new().set("appearance", "light"),
        |_| {},
    );
    shot.cx
        .update_window(shot.handle, |root, _, cx| {
            root.downcast::<ui::settings::SettingsWindowView>()
                .expect("settings")
                .update(cx, |view, cx| {
                    view.reveal("appearance.incognitoRockMode", cx)
                });
        })
        .expect("settings open");
    shot.settle();
    ui::sidebar::motion_clock::advance(std::time::Duration::from_secs(1));
    shot.settle();
    shot.save("rock-mode-settings", 0, 4_000);
}
