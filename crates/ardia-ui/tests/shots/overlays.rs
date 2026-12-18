use super::*;

const PAGE_CARD_THEME: &str = r##"{
    "light": {"pageCardShadow": "#00000026", "pageCardShadowBlur": 3, "pageCardShadowY": 1},
    "dark": {"pageCardShadow": "#00000040", "pageCardShadowBlur": 3, "pageCardShadowY": 1},
    "metrics": {"windowControlsX": 20, "radius": {"pageCard": 6}}
}"##;

fn wear_page_card_theme(on: bool) {
    let parsed =
        on.then(|| ardia_theme::theme_file::parse_theme_file("page-card.json", PAGE_CARD_THEME));
    if let Some(parsed) = &parsed {
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    }
    let (roles, look) = parsed.map_or((None, None), |p| (p.roles, p.look));
    ardia_theme::theme_file::set_base_theme(roles);
    ardia_theme::theme_look::set_active_look(look);
}

fn page_card_capture(dark: bool, themed: bool) -> (image::RgbaImage, f32, f32) {
    wear_page_card_theme(themed);
    let mut shot = Shot::open(|host, _| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("addressBar", "sidebar")
                .set("pageFrame", 10)
                .set("appearance", if dark { "dark" } else { "light" }),
            from_sync: false,
        });
    });
    shot.settle();
    let (image, scale) = shot.capture();
    let height = shot
        .cx
        .update_window(shot.handle, |_, window, _| {
            f32::from(window.viewport_size().height)
        })
        .expect("the window is open");
    wear_page_card_theme(false);
    (image, scale, height)
}

fn write_png(name: &str, image: &image::RgbaImage) {
    let path = shots_dir().join(format!("{name}-{}.png", shot_label()));
    image.save(&path).expect("the png is written");
    eprintln!("wrote {}", path.display());
}

pub(super) fn shoot_the_page_card_shadow() {
    for dark in [false, true] {
        let mode = if dark { "dark" } else { "light" };
        let (plain, _, _) = page_card_capture(dark, false);
        let (themed, scale, height) = page_card_capture(dark, true);
        write_png(&format!("page-card-plain-{mode}"), &plain);
        write_png(&format!("page-card-shadow-{mode}"), &themed);
        let x = plain.width() * 3 / 5;
        let centre = (x, plain.height() / 2);
        assert_eq!(
            plain.get_pixel(centre.0, centre.1),
            themed.get_pixel(centre.0, centre.1),
            "{mode}: the shadow never tints the card"
        );
        let below = ((height - 10.0 + 2.0) * scale) as u32;
        eprintln!(
            "page-card {mode}: centre {:?}, 2pt below the card plain {:?} themed {:?}",
            themed.get_pixel(centre.0, centre.1),
            plain.get_pixel(x, below),
            themed.get_pixel(x, below)
        );
    }
}

fn wear_overlay_theme(on: bool) {
    let parsed = on
        .then(|| std::env::var("ARDIA_SHOT_THEME").ok())
        .flatten()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("the theme file");
            ardia_theme::theme_file::parse_theme_file(&path, &text)
        });
    let (roles, look) = parsed.map_or((None, None), |p| (p.roles, p.look));
    ardia_theme::theme_file::set_base_theme(roles);
    ardia_theme::theme_look::set_active_look(look);
}

fn overlay_shot(dark: bool, tabs: &mut Vec<TabId>) -> Shot {
    Shot::open(|host, window| {
        *tabs = titled_tabs(host, window, 3);
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", if dark { "dark" } else { "light" }),
            from_sync: false,
        });
    })
}

pub(super) fn shoot_the_overlays() {
    let looks: &[bool] = if std::env::var_os("ARDIA_SHOT_THEME").is_some() {
        &[false, true]
    } else {
        &[false]
    };
    for &themed in looks {
        wear_overlay_theme(themed);
        let tag = if themed { "themed" } else { "plain" };
        for dark in [false, true] {
            let mode = if dark { "dark" } else { "light" };
            let mut tabs = Vec::new();

            let mut shot = overlay_shot(dark, &mut tabs);
            let tab = shot
                .host
                .store()
                .read(|s| s.active_tab(shot.window.as_str()).map(|t| t.id.clone()))
                .expect("an active tab");
            shot.act(Action::SetFind {
                tab,
                find: ardia_state::tabs::FindState {
                    open: true,
                    query: "overlay".into(),
                    count: Some(3),
                    active: 1,
                    replace: false,
                },
            });
            shot.cx
                .update_window(shot.handle, |_, window, cx| {
                    window.dispatch_keystroke(
                        gpui::Keystroke::parse("cmd-f").expect("a keystroke"),
                        cx,
                    );
                })
                .expect("the window is open");
            shot.settle();
            shot.cx.advance_clock(std::time::Duration::from_secs(1));
            shot.settle();
            shot.save(&format!("overlay-find-{tag}-{mode}"), 0, 2000);
            drop(shot);

            let mut shot = overlay_shot(dark, &mut tabs);
            shot.act(Action::OpenPeek {
                window: shot.window.clone(),
                url: "https://example.com/peek".into(),
                source: None,
            });
            shot.save(&format!("overlay-peek-{tag}-{mode}"), 0, 2000);
            drop(shot);

            let mut shot = overlay_shot(dark, &mut tabs);
            shot.act(Action::PushToast {
                window: shot.window.clone(),
                toast: ardia_state::windows::Toast {
                    id: 1,
                    kind: ardia_state::windows::ToastKind::Info,
                    message: "Link copied".into(),
                    action: None,
                    icon: None,
                    created_at: 0,
                    expires_at: None,
                },
            });
            shot.save(&format!("overlay-toast-{tag}-{mode}"), 0, 2000);
            drop(shot);
        }
    }
    wear_overlay_theme(false);
}
