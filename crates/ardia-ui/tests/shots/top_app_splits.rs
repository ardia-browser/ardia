use super::*;

pub(super) const APPS: [(&str, &str, [u8; 3]); 5] = [
    ("https://mail.example/", "Mail", [234, 67, 53]),
    ("https://docs.example/", "Docs", [66, 133, 244]),
    ("https://chat.example/", "Chat", [52, 168, 83]),
    ("https://music.example/", "Music", [251, 140, 0]),
    ("https://notes.example/", "Notes", [142, 68, 173]),
];

pub(super) struct Stage {
    pub shot: Shot,
    pub apps: Vec<TabId>,
    pub loose: Vec<TabId>,
}

fn logo([r, g, b]: [u8; 3]) -> image::RgbaImage {
    let side = 32;
    image::RgbaImage::from_fn(side, side, |x, y| {
        let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
        let radius = (dx * dx + dy * dy).sqrt();
        if radius > 15.0 {
            image::Rgba([0, 0, 0, 0])
        } else if radius < 6.5 {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([r, g, b, 255])
        }
    })
}

fn page(host: &MockUiHost, window: &WindowId, url: &str, title: &str) -> TabId {
    let tab = host
        .store()
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some(url.into()),
                ..NewTab::default()
            },
        })
        .expect("a new tab")
        .tab
        .expect("a tab id");
    host.dispatch(Action::UpdatePage {
        tab: tab.clone(),
        update: ardia_state::actions::PageUpdate {
            title: Some(title.into()),
            ..Default::default()
        },
    });
    tab
}

pub(super) fn stage(appearance: &str) -> Stage {
    stage_with(appearance, &[0, 1, 2, 3, 4], 2..APPS.len())
}

fn stage_on_one_row(appearance: &str) -> Stage {
    stage_with(appearance, &[2, 3, 4, 0, 1], 2..APPS.len())
}

fn stage_with(appearance: &str, pinned: &[usize], split: std::ops::Range<usize>) -> Stage {
    let mut apps = Vec::new();
    let mut loose = Vec::new();
    let mut shot = Shot::open(|host, window| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("appearance", appearance)
                .set("newTabPosition", "end"),
            from_sync: false,
        });
        for (url, title, colour) in APPS {
            let tab = page(host, window, url, title);
            let raster = logo(colour);
            let theme = ardia_theme::classify_icon(ardia_theme::icon_theme::IconPixels {
                width: raster.width() as usize,
                height: raster.height() as usize,
                rgba: raster.as_raw(),
            });
            let icon = format!("https://icons.example/{title}.png");
            host.set_favicon_image(
                &icon,
                ardia_ui::primitives::favicon::favicon_from_rgba(raster),
            );
            host.set_icon_theme(tab.clone(), theme);
            host.dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: ardia_state::actions::PageUpdate {
                    favicon: Some(Some(icon)),
                    ..Default::default()
                },
            });
            apps.push(tab);
        }
        for title in ["Reading list", "Recipes", "Flights"] {
            let url = format!(
                "https://{}.example/",
                title.to_lowercase().replace(' ', "-")
            );
            loose.push(page(host, window, &url, title));
        }
    });
    for tab in pinned.iter().map(|&index| &apps[index]) {
        shot.act(Action::SetPin {
            tab: tab.clone(),
            pin: Some(ardia_state::model::TabPin::TILE),
        });
    }
    shot.act(Action::SplitTabs {
        tabs: apps[split].to_vec(),
        orientation: ardia_state::model::Orientation::Horizontal,
    });
    Stage { shot, apps, loose }
}

pub(super) fn sidebar_width(shot: &mut Shot) -> u32 {
    let sidebar = bounds_of(shot, "sidebar");
    f32::from(sidebar.origin.x + sidebar.size.width).ceil() as u32 + 8
}

pub(super) const SIDEBAR_SHOT_HEIGHT: u32 = 330;

pub(super) const WHOLE: u32 = u32::MAX;

pub(super) fn save_sidebar(shot: &mut Shot, name: &str) {
    let width = sidebar_width(shot);
    shot.redraw();
    let (image, scale) = shot.capture();
    let w = ((width as f32 * scale) as u32).min(image.width());
    let h = ((SIDEBAR_SHOT_HEIGHT as f32 * scale) as u32).min(image.height());
    let crop = image::imageops::crop_imm(&image, 0, 0, w, h).to_image();
    let path = shots_dir().join(format!("{name}-{}.png", shot_label()));
    crop.save(&path).expect("the png is written");
    eprintln!("wrote {}", path.display());
}

pub(super) fn shoot_split_top_app_halo() {
    for appearance in ["light", "dark"] {
        for (staged, layout) in [
            (stage(appearance), ""),
            (stage_on_one_row(appearance), "one-row-"),
        ] {
            let Stage {
                mut shot,
                apps,
                loose,
            } = staged;
            for (focus, label) in [
                (&apps[2], "chat-focused"),
                (&apps[4], "notes-focused"),
                (&loose[0], "other-page"),
            ] {
                shot.act(Action::ActivateTab { tab: focus.clone() });
                save_sidebar(
                    &mut shot,
                    &format!("split-top-app-halo-{layout}{appearance}-{label}"),
                );
            }
        }
    }
}

pub(super) fn film_a_split_top_app_dragged_out() {
    let Stage {
        mut shot,
        apps,
        loose,
    } = stage("light");
    shot.act(Action::ActivateTab {
        tab: apps[2].clone(),
    });
    let tile = bounds_of(&mut shot, &format!("tile:{}", apps[4].as_str())).center();
    let target = row_centre(&mut shot, loose[1].as_str());
    let lifted = nudge(tile, 0.0, 12.0);
    let mut steps = vec![Step::Wait(20), Step::Down(tile), Step::Move(lifted)];
    steps.extend(path(lifted, target, 24));
    steps.push(Step::Wait(12));
    steps.push(Step::Up(target));
    steps.push(Step::Wait(45));
    drive(&mut shot, "split-top-app-drag-out", steps, WHOLE, WHOLE);
}

pub(super) fn film_a_split_row_dragged_onto_top_apps() {
    let Stage { mut shot, apps, .. } = stage_with("light", &[0, 1], 2..4);
    shot.act(Action::ActivateTab {
        tab: apps[2].clone(),
    });
    let split = shot
        .host
        .store()
        .snapshot()
        .split_of(apps[2].as_str())
        .expect("a split")
        .id
        .clone();
    let row = bounds_of(&mut shot, &format!("split-row:{}", split.as_str())).center();
    let grid = apps[..2]
        .iter()
        .map(|tab| bounds_of(&mut shot, &format!("tile:{}", tab.as_str())))
        .reduce(|a, b| a.union(&b))
        .expect("the Top Apps");
    let target = gpui::point(grid.right() - gpui::px(3.0), grid.center().y);
    let lifted = nudge(row, 0.0, -12.0);
    let mut steps = vec![Step::Wait(20), Step::Down(row), Step::Move(lifted)];
    steps.extend(path(lifted, target, 24));
    steps.push(Step::Wait(16));
    steps.push(Step::Up(target));
    steps.push(Step::Wait(45));
    drive(&mut shot, "split-row-to-top-apps", steps, WHOLE, WHOLE);
}

fn hold(shot: &mut Shot, name: &str, n: &mut usize, frames: usize) {
    for _ in 0..frames {
        std::thread::sleep(FRAME);
        ardia_ui::sidebar::motion_clock::advance(FRAME);
        *n += 1;
        shot.film_frame(name, *n, MENU_FILM_WIDTH, WHOLE);
    }
}

const MENU_FILM_WIDTH: u32 = 620;

fn pick(shot: &mut Shot, name: &str, n: &mut usize, at: gpui::Point<gpui::Pixels>, item: &str) {
    shot.pointer(at);
    hold(shot, name, n, 12);
    right_click(shot, at);
    hold(shot, name, n, 30);
    match drawn(shot, item) {
        Some(bounds) => {
            shot.pointer(bounds.center());
            hold(shot, name, n, 18);
            press(shot, bounds.center());
        }
        None => {
            eprintln!("{name}: {item} is not in the menu");
            hold(shot, name, n, 20);
            key(shot, "escape");
        }
    }
    hold(shot, name, n, 36);
}

pub(super) fn film_a_split_top_app_compacted_from_its_menu() {
    let name = "split-top-app-compact-menu";
    let Stage { mut shot, apps, .. } = stage("light");
    shot.act(Action::ActivateTab {
        tab: apps[2].clone(),
    });
    let mut n = 0;
    shot.film_frame(name, n, MENU_FILM_WIDTH, WHOLE);
    hold(&mut shot, name, &mut n, 16);
    let tile = bounds_of(&mut shot, &format!("tile:{}", apps[2].as_str())).center();
    pick(&mut shot, name, &mut n, tile, "menu-compactSplit");
    let split = shot
        .host
        .store()
        .snapshot()
        .split_of(apps[2].as_str())
        .expect("a split")
        .id
        .clone();
    if let Some(card) = drawn(&mut shot, &format!("compact-split:{}", split.as_str())) {
        pick(&mut shot, name, &mut n, card.center(), "menu-expandSplit");
    }
}
