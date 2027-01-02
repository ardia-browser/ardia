use super::*;

const PAGES: [(&str, &str, [u8; 3]); 12] = [
    (
        "GitHub · ardia-browser/ardia",
        "https://github.com/ardia-browser/ardia",
        [36, 41, 47],
    ),
    (
        "The Hay Wain - Wikipedia",
        "https://en.wikipedia.org/wiki/The_Hay_Wain",
        [246, 246, 244],
    ),
    (
        "MDN Web Docs",
        "https://developer.mozilla.org/",
        [27, 27, 27],
    ),
    (
        "Hacker News",
        "https://news.ycombinator.com/",
        [246, 246, 239],
    ),
    (
        "Rust Programming Language",
        "https://www.rust-lang.org/",
        [255, 200, 50],
    ),
    (
        "Weather in Berlin",
        "https://weather.example/berlin",
        [96, 165, 230],
    ),
    ("Inbox (4)", "https://mail.example/inbox", [240, 244, 250]),
    (
        "Arc release notes",
        "https://resources.arc.net/",
        [120, 90, 230],
    ),
    ("Train tickets", "https://trains.example/", [230, 60, 60]),
    ("GPUI", "https://www.gpui.rs/", [20, 24, 36]),
    (
        "Recipes: Mercimek",
        "https://recipes.example/mercimek",
        [236, 140, 60],
    ),
    ("Calendar", "https://calendar.example/", [250, 250, 252]),
];

fn page([r, g, b]: [u8; 3], lines: u32) -> Arc<gpui::RenderImage> {
    let light = u32::from(r) + u32::from(g) + u32::from(b) > 380;
    let mut picture = image::RgbaImage::from_pixel(480, 300, image::Rgba([b, g, r, 255]));
    let ink = if light { 40 } else { 225 };
    for line in 0..lines {
        let (top, width) = (
            if line == 0 { 40 } else { 74 + line * 22 },
            if line == 0 {
                210
            } else {
                400 - (line * 67) % 150
            },
        );
        for y in top..top + if line == 0 { 20 } else { 8 } {
            for x in 36..36 + width {
                let old = picture.get_pixel(x, y).0;
                let mix = |c: u8| ((u32::from(c) + ink) / 2) as u8;
                picture.put_pixel(
                    x,
                    y,
                    image::Rgba([mix(old[0]), mix(old[1]), mix(old[2]), 255]),
                );
            }
        }
    }
    Arc::new(gpui::RenderImage::new(vec![image::Frame::new(picture)]))
}

pub(super) fn shoot_the_tab_overview() {
    let mut tabs: Vec<TabId> = Vec::new();
    let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, PAGES.len()));
    for (index, (tab, (title, url, color))) in tabs.iter().zip(PAGES).enumerate() {
        shot.act(Action::UpdatePage {
            tab: tab.clone(),
            update: state::actions::PageUpdate {
                title: Some(title.into()),
                url: Some(url.into()),
                ..Default::default()
            },
        });
        if index != 8 {
            shot.host
                .set_tab_picture(tab, page(color, 4 + index as u32 % 6));
        }
    }
    shot.act(Action::ActivateTab {
        tab: tabs[1].clone(),
    });
    shot.act(Action::SetShortcut {
        id: "tabOverview".into(),
        shortcut: state::shortcuts::Shortcut::parse_glyphs("⇧⌘E"),
    });
    let mac = state::platform::Platform::current().is_mac();
    press_key(&mut shot, if mac { "cmd-shift-e" } else { "ctrl-shift-e" });
    assert!(ui::sidebar::tab_overview::is_open(shot.window.as_str()));
    shot.save("tab-overview", 0, 4000);
    press_key(&mut shot, "right");
    press_key(&mut shot, "down");
    shot.save("tab-overview-moved", 0, 4000);
    for letter in ["r", "u", "s", "t"] {
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse(letter).expect("a letter"), cx);
            })
            .expect("the window is open");
        shot.settle();
    }
    shot.save("tab-overview-search", 0, 4000);
    press_key(&mut shot, "enter");
    assert!(!ui::sidebar::tab_overview::is_open(shot.window.as_str()));
    let state = shot.host.store().snapshot();
    let active = state
        .active_tab(shot.window.as_str())
        .map(|tab| tab.id.clone());
    assert_eq!(active.as_ref(), Some(&tabs[4]));
}
