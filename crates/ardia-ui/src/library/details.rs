use ardia_state::TabId;
use ardia_state::downloads::{Download, DownloadState};
use ardia_state::history::HistoryEntry;
use gpui::{
    AnyElement, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};

use crate::library::format::{
    byte_size, download_line, file_kind, folder_label, visit_count, when_long,
};
use crate::library::items::{MediaItem, MediaSource, shown_filename};
use crate::library::model::ItemKey;
use crate::library::thumb_fit::fit_in_box;
use crate::primitives::fade_label::fade_label;
use crate::primitives::tokens::{line_height, type_size};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const WIDTH: f32 = 264.0;
pub const PAD: f32 = 10.0;
pub const PREVIEW_MAX: f32 = 160.0;
pub const LABEL_WIDTH: f32 = 72.0;
pub const HEADER: f32 = 18.0;
pub const HEADER_GAP: f32 = 6.0;
pub const FACTS_ABOVE: f32 = 6.0;
pub const FACT_GAP: f32 = 2.0;
pub const PREVIEW_RADIUS: f32 = 6.0;
pub const ICON: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    pub warn: bool,
}

fn fact(label: &'static str, value: String) -> Fact {
    Fact {
        label,
        value,
        warn: false,
    }
}

pub fn hover_key(key: &ItemKey) -> TabId {
    TabId::new(format!("library:{}", crate::library::panel::slot_key(key)).as_str())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quiet {
    pub key: TabId,
    pub left: bool,
}

thread_local! {
    static QUIET: std::cell::RefCell<std::collections::HashMap<String, Quiet>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn forget_window(window: &str) {
    QUIET.with(|cell| cell.borrow_mut().remove(window));
}

pub fn quiet_of(window: &str) -> Option<Quiet> {
    QUIET.with(|cell| cell.borrow().get(window).cloned())
}

pub fn menu_open(c: &Chrome) -> bool {
    c.ui.menu.is_some() || crate::window::hover_hold::native_menu_shown()
}

pub fn quiet_for_menu(
    window_key: &str,
    key: &ItemKey,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    QUIET.with(|cell| {
        cell.borrow_mut().insert(
            window_key.to_owned(),
            Quiet {
                key: hover_key(key),
                left: false,
            },
        )
    });
    let shown = crate::sidebar::hover_card::shown_tab(window_key);
    crate::sidebar::hover_card::dismiss(window_key, window, cx);
    crate::sidebar::hover_card::clear_tab(window_key, &hover_key(key), window, cx);
    if let Some(shown) = shown {
        crate::sidebar::hover_card::clear_tab(window_key, &shown, window, cx);
    }
}

pub fn hover_allowed(window: &str, key: &TabId, hovered: bool, menu_open: bool) -> bool {
    QUIET.with(|cell| {
        let mut quiet = cell.borrow_mut();
        let Some(held) = quiet.get_mut(window) else {
            return true;
        };
        if !hovered {
            if &held.key == key && !menu_open {
                held.left = true;
            }
            return true;
        }
        if menu_open {
            return false;
        }
        if &held.key != key || held.left {
            quiet.remove(window);
            return true;
        }
        false
    })
}

pub fn mark_left(window: &str, key: &TabId) {
    QUIET.with(|cell| {
        if let Some(held) = cell.borrow_mut().get_mut(window)
            && &held.key == key
        {
            held.left = true;
        }
    });
}

pub fn left_probe(menu_shown: bool, on_outside: impl Fn() + 'static) -> AnyElement {
    gpui::canvas(
        move |bounds, window, _| {
            let open = menu_shown || crate::window::hover_hold::native_menu_shown();
            if !open && !bounds.contains(&window.mouse_position()) {
                on_outside();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub fn attach(
    row: gpui::Stateful<gpui::Div>,
    c: &Chrome,
    key: &ItemKey,
    body: impl FnOnce() -> AnyElement,
) -> gpui::Stateful<gpui::Div> {
    let window_key = c.window.id.as_str().to_owned();
    let id = hover_key(key);
    let menu_shown = c.ui.menu.is_some();
    let probe = quiet_of(&window_key)
        .filter(|quiet| quiet.key == id && !quiet.left)
        .map(|_| {
            let window_key = window_key.clone();
            let id = id.clone();
            left_probe(menu_shown, move || mark_left(&window_key, &id))
        });
    let row = row.children(probe);
    crate::sidebar::hover_card::attach_panel(
        row,
        c,
        &id,
        WIDTH,
        {
            let id = id.clone();
            move |hovered, _, _| {
                let open = menu_shown || crate::window::hover_hold::native_menu_shown();
                if !hover_allowed(&window_key, &id, *hovered, open) {
                    crate::window::hover_hold::set(&window_key, true);
                }
            }
        },
        None,
        body,
    )
}

pub fn host_of(url: &str) -> Option<String> {
    (!url.is_empty() && !url.starts_with("file:"))
        .then(|| crate::pages::history_model::host_label(url))
        .filter(|host| !host.is_empty())
}

pub fn download_facts(download: &Download, exists: bool, now: i64) -> Vec<Fact> {
    let name = shown_filename(download);
    let finished = download.state == DownloadState::Finished;
    let mut facts = vec![fact("Kind", file_kind(name, &download.mime_type))];
    if finished && exists {
        let bytes = if download.total > 0.0 {
            download.total
        } else {
            download.received
        };
        facts.push(fact("Size", byte_size(bytes)));
    } else {
        let line = download_line(download, exists);
        facts.push(Fact {
            label: "Status",
            value: line.text,
            warn: line.tone == crate::library::format::Tone::Destructive,
        });
    }
    if let Some(at) = download.start_time.filter(|at| *at > 0.0) {
        facts.push(fact(
            if finished { "Downloaded" } else { "Started" },
            when_long(at as i64, now),
        ));
    }
    if let Some(host) = host_of(&download.url) {
        facts.push(fact("From", host));
    }
    if exists && !download.path.is_empty() {
        facts.push(fact("Where", folder_label(&download.path)));
    }
    facts
}

pub fn file_facts(file: &crate::host::FolderFile, now: i64) -> Vec<Fact> {
    let path = file.path.to_string_lossy();
    let mut facts = vec![
        fact("Kind", file_kind(&file.name, "")),
        fact("Size", byte_size(file.size as f64)),
    ];
    if file.added_ms > 0 {
        facts.push(fact("Downloaded", when_long(file.added_ms, now)));
    }
    facts.push(fact("Where", folder_label(&path)));
    facts
}

pub fn visit_facts(entry: &HistoryEntry, now: i64) -> Vec<Fact> {
    let visits = entry.visits.max(entry.visit_times.len() as u32);
    let first = entry.visit_times.iter().copied().min();
    let mut facts = vec![fact("Last Visit", when_long(entry.last_visit, now))];
    if let Some(first) = first.filter(|first| visits > 1 && *first < entry.last_visit) {
        facts.push(fact("First Visit", when_long(first, now)));
    }
    if visits > 0 {
        facts.push(fact("Visited", visit_count(visits)));
    }
    facts
}

fn facts_list(c: &Chrome, facts: Vec<Fact>) -> AnyElement {
    let p = c.p;
    div()
        .mt(px(FACTS_ABOVE))
        .flex()
        .flex_col()
        .gap(px(FACT_GAP))
        .children(facts.into_iter().map(|fact| {
            div()
                .flex()
                .gap(px(6.))
                .text_size(px(type_size::caption()))
                .line_height(px(line_height::caption()))
                .child(
                    div()
                        .flex_none()
                        .w(px(LABEL_WIDTH))
                        .text_color(p.text_tertiary)
                        .child(fact.label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_clamp(2)
                        .text_color(if fact.warn {
                            p.destructive
                        } else {
                            p.text_secondary
                        })
                        .child(fact.value),
                )
        }))
        .into_any_element()
}

fn header(icon: AnyElement, title: String, color: Hsla) -> AnyElement {
    div()
        .h(px(HEADER))
        .flex()
        .items_center()
        .gap(px(HEADER_GAP))
        .child(div().flex_none().size(px(ICON)).child(icon))
        .child(
            fade_label(SharedString::from(title), color, type_size::body())
                .weight(FontWeight::MEDIUM)
                .line_height(HEADER)
                .into_any_element(),
        )
        .into_any_element()
}

fn frame(c: &Chrome) -> gpui::Div {
    crate::primitives::controls::hover_card(c.p)
        .w(px(WIDTH))
        .p(px(PAD))
        .flex()
        .flex_col()
}

pub fn preview_size(box_side: f32, aspect: f32) -> (f32, f32) {
    let fit = fit_in_box(box_side, aspect);
    if fit.height > PREVIEW_MAX {
        (fit.width * PREVIEW_MAX / fit.height, PREVIEW_MAX)
    } else {
        (fit.width, fit.height)
    }
}

fn preview(c: &Chrome, item: &MediaItem) -> Option<AnyElement> {
    let box_side = WIDTH - 2.0 * PAD;
    let picture = crate::library::thumbs::thumbnail(c, item.path(), box_side, item.private)?;
    let size = picture.size(0);
    let aspect = if size.height.0 > 0 {
        size.width.0 as f32 / size.height.0 as f32
    } else {
        1.0
    };
    let (w, h) = preview_size(box_side, aspect);
    Some(
        div()
            .mt(px(6.))
            .flex()
            .justify_center()
            .child(
                gpui::img(picture)
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(PREVIEW_RADIUS))
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element(),
    )
}

pub fn media_card(c: &Chrome, item: &MediaItem) -> AnyElement {
    let now = crate::sidebar::motion_clock::now_ms();
    let present = crate::library::media::exists(item);
    let facts = match &item.source {
        MediaSource::Download(download) => download_facts(download, present, now),
        MediaSource::File(file) => file_facts(file, now),
    };
    let icon = crate::library::downloads::file_icon_at(
        c,
        &item.path().to_string_lossy(),
        item.name(),
        ICON,
        present,
    );
    frame(c)
        .child(header(
            icon,
            item.name().to_owned(),
            if present {
                c.p.text
            } else {
                c.p.text_secondary
            },
        ))
        .children(present.then(|| preview(c, item)).flatten())
        .child(facts_list(c, facts))
        .into_any_element()
}

pub fn download_card(c: &Chrome, download: &Download) -> AnyElement {
    let now = crate::sidebar::motion_clock::now_ms();
    let exists = crate::pages::downloads::file_exists(download);
    let name = shown_filename(download);
    let name = if name.is_empty() { "Download" } else { name };
    let icon = crate::library::downloads::file_icon_at(
        c,
        &download.path,
        &download.filename,
        ICON,
        exists,
    );
    frame(c)
        .child(header(
            icon,
            name.to_owned(),
            if exists { c.p.text } else { c.p.text_secondary },
        ))
        .child(facts_list(c, download_facts(download, exists, now)))
        .into_any_element()
}

pub fn visit_card(c: &Chrome, entry: &HistoryEntry, favicon: AnyElement) -> AnyElement {
    let now = crate::sidebar::motion_clock::now_ms();
    let url = ardia_state::omnibox::url::display_url(&entry.url);
    let title = if entry.title.trim().is_empty() {
        url.clone()
    } else {
        entry.title.clone()
    };
    frame(c)
        .child(header(favicon, title, c.p.text))
        .child(
            div()
                .mt(px(2.))
                .text_size(px(type_size::caption()))
                .line_height(px(line_height::caption()))
                .text_color(c.p.text_secondary)
                .line_clamp(2)
                .child(url),
        )
        .child(facts_list(c, visit_facts(entry, now)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_download_lists_kind_size_when_from_and_where() {
        let mut download = crate::library::items::sample_download("a");
        download.state = DownloadState::Finished;
        download.filename = "cat.png".into();
        download.path = "/tmp/dl/cat.png".into();
        download.mime_type = "image/png".into();
        download.total = 2_000.0;
        download.url = "https://pics.example.com/cat.png".into();
        download.start_time = Some(1_000.0);
        let labels: Vec<&str> = download_facts(&download, true, 2_000)
            .iter()
            .map(|fact| fact.label)
            .collect();
        assert_eq!(labels, ["Kind", "Size", "Downloaded", "From", "Where"]);
        let gone: Vec<&str> = download_facts(&download, false, 2_000)
            .iter()
            .map(|fact| fact.label)
            .collect();
        assert_eq!(gone, ["Kind", "Status", "Downloaded", "From"]);
    }

    #[test]
    fn a_page_visited_once_shows_no_first_visit() {
        let entry = HistoryEntry {
            url: "https://a.example".into(),
            title: "A".into(),
            favicon: None,
            visits: 1,
            last_visit: 5_000,
            visit_times: vec![5_000],
        };
        let labels: Vec<&str> = visit_facts(&entry, 6_000).iter().map(|f| f.label).collect();
        assert_eq!(labels, ["Last Visit", "Visited"]);
        let again = HistoryEntry {
            visits: 3,
            visit_times: vec![1_000, 3_000, 5_000],
            ..entry
        };
        let labels: Vec<&str> = visit_facts(&again, 6_000).iter().map(|f| f.label).collect();
        assert_eq!(labels, ["Last Visit", "First Visit", "Visited"]);
    }

    #[test]
    fn previews_stay_inside_the_card_and_no_taller_than_the_cap() {
        let (w, h) = preview_size(244.0, 0.5);
        assert!(h <= PREVIEW_MAX && w < 244.0);
        let (w, h) = preview_size(244.0, 2.0);
        assert!((w - 244.0).abs() < 1.0 && h <= PREVIEW_MAX);
    }

    #[test]
    fn after_a_menu_an_item_stays_quiet_until_the_pointer_really_leaves() {
        let window = "details-quiet";
        let key = hover_key(&ItemKey::Download("a.pdf".into()));
        let other = hover_key(&ItemKey::Download("b.pdf".into()));
        QUIET.with(|cell| {
            cell.borrow_mut().insert(
                window.to_owned(),
                Quiet {
                    key: key.clone(),
                    left: false,
                },
            )
        });
        assert!(!hover_allowed(window, &key, true, true));
        assert!(hover_allowed(window, &key, false, true));
        assert!(
            !hover_allowed(window, &key, true, false),
            "a leave under the menu does not count"
        );
        assert!(hover_allowed(window, &key, false, false));
        assert!(hover_allowed(window, &key, true, false));
        assert!(quiet_of(window).is_none());

        QUIET.with(|cell| {
            cell.borrow_mut().insert(
                window.to_owned(),
                Quiet {
                    key: key.clone(),
                    left: false,
                },
            )
        });
        assert!(
            !hover_allowed(window, &other, true, true),
            "nothing shows while a menu is up"
        );
        assert!(hover_allowed(window, &other, true, false));
        assert!(quiet_of(window).is_none());
        forget_window(window);
    }

    #[test]
    fn hover_keys_never_collide_with_real_tabs() {
        let key = hover_key(&ItemKey::Download("t1".into()));
        assert!(key.as_str().starts_with("library:"));
    }
}
