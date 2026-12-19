use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ardia_engine::DownloadCommand;
use ardia_state::downloads::{Download, DownloadState};
use ardia_state::settings::LibraryView;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::library::format::{Tone, download_line, middle_truncated};
use crate::library::items::{
    DownloadItem, SearchIndex, download_items, refined_search, searched, shown_filename,
};
use crate::library::model::{LibraryMsg, LibraryUi, Section};
use crate::library::panel::{
    Body, Effects, FILE_ICON, ICON_GAP, Listed, MISSING_OPACITY, Opener, PAD, ROW_BUTTON, ROW_PAD,
    Slot, day_header, empty_state, empty_title, listed, row_shell, scrolled_list, today, two_lines,
    virtual_items,
};
use crate::msg::Msg;
use crate::pages::downloads::{awaits_keep, file_exists, shown_downloads};
use crate::primitives::controls::{IconButton, progress_bar};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::{opacity, type_size};
use crate::primitives::virtual_list::{self, virtual_list};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const PROGRESS_MIN: f32 = 0.03;
pub const CHAR_WIDTH: f32 = 0.55;

struct Memo {
    shown: Rc<[Download]>,
    query: String,
    day: i64,
    listed: Listed<DownloadItem>,
}

thread_local! {
    static MEMOS: RefCell<HashMap<String, Memo>> = RefCell::new(HashMap::new());
    static REVIEWS: RefCell<HashMap<String, Review>> = RefCell::new(HashMap::new());
}

fn time_of(item: &DownloadItem) -> Option<i64> {
    item.at
}

fn key_of(item: &DownloadItem) -> crate::library::model::ItemKey {
    item.key.clone()
}

pub fn shown_items(
    window: &str,
    shown: &Rc<[Download]>,
    query: &str,
    now: i64,
) -> Listed<DownloadItem> {
    let day = today(now);
    MEMOS.with(|cell| {
        let mut memos = cell.borrow_mut();
        if let Some(memo) = memos.get(window)
            && Rc::ptr_eq(&memo.shown, shown)
            && memo.query == query
            && memo.day == day
        {
            return memo.listed.clone();
        }
        let items = download_items(shown);
        let found = if query.trim().is_empty() {
            items
        } else {
            let index = SearchIndex::of(&items);
            searched(&items, &refined_search(None, &index, query))
        };
        let listed = listed(found, now, time_of, key_of);
        memos.insert(
            window.to_owned(),
            Memo {
                shown: Rc::clone(shown),
                query: query.to_owned(),
                day,
                listed: listed.clone(),
            },
        );
        listed
    })
}

pub fn forget_window(window: &str) {
    MEMOS.with(|cell| cell.borrow_mut().remove(window));
    REVIEWS.with(|cell| cell.borrow_mut().remove(window));
}

#[derive(Default)]
pub struct Review {
    revision: Option<u64>,
    awaiting: HashSet<String>,
}

pub fn review(review: &mut Review, revision: u64, downloads: &[Download]) -> bool {
    if review.revision == Some(revision) {
        return false;
    }
    review.revision = Some(revision);
    let (now, fresh) = newly_awaiting(&review.awaiting, downloads);
    review.awaiting = now;
    fresh
}

pub fn newly_awaiting(seen: &HashSet<String>, downloads: &[Download]) -> (HashSet<String>, bool) {
    let now: HashSet<String> = downloads
        .iter()
        .filter(|download| awaits_keep(download))
        .map(|download| download.id.as_str().to_owned())
        .collect();
    let fresh = now.iter().any(|id| !seen.contains(id));
    (now, fresh)
}

pub fn switch_on_review(c: &Chrome, ui: &LibraryUi) -> AnyElement {
    let window = c.window.id.as_str();
    let shown = shown_downloads(c.state, &c.window.id);
    let fresh = REVIEWS.with(|cell| {
        crate::primitives::keyed::with_slot(&mut cell.borrow_mut(), window, |seen| {
            review(seen, shown.revision, &shown.items)
        })
    });
    let switch = fresh && crate::library::open(window) && ui.section != Section::Downloads;
    let msgs = if switch {
        vec![Msg::Library(LibraryMsg::Section(Section::Downloads))]
    } else {
        Vec::new()
    };
    Effects::new(c.emit, msgs, false).into_any_element()
}

pub fn name_room(panel: f32, trailing: f32) -> f32 {
    panel - 2.0 * PAD - 2.0 * ROW_PAD - FILE_ICON - ICON_GAP - trailing
}

pub fn chars_that_fit(room: f32) -> usize {
    let width = type_size::body() * CHAR_WIDTH;
    if width <= 0.0 || room <= 0.0 {
        return 8;
    }
    ((room / width).floor() as usize).max(8)
}

pub fn reveal_title() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show in File Explorer"
    }
}

fn row_button(
    c: &Chrome,
    id: String,
    glyph: Icon,
    symbol: &'static str,
    title: &'static str,
    tint: gpui::Hsla,
    msg: Msg,
) -> AnyElement {
    IconButton::new(SharedString::from(id), glyph, c.p)
        .symbol_name(symbol)
        .square(ROW_BUTTON, 6.0)
        .glyph(14.0)
        .color(tint)
        .tooltip(title, c.p)
        .label(title)
        .on_click(c.emit.click(msg))
        .into_any_element()
}

pub fn file_icon(c: &Chrome, download: &Download, side: f32, exists: bool) -> AnyElement {
    file_icon_at(c, &download.path, &download.filename, side, exists)
}

pub fn file_icon_at(c: &Chrome, path: &str, filename: &str, side: f32, exists: bool) -> AnyElement {
    let path = if !path.is_empty() {
        path
    } else if !filename.is_empty() {
        filename
    } else {
        "file.bin"
    };
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if exists { 1.0 } else { MISSING_OPACITY })
        .child(
            match crate::library::icon_cache::file_icon(c.host.as_ref(), path, side) {
                Some(image) => gpui::img(image)
                    .size(px(side))
                    .object_fit(gpui::ObjectFit::Contain)
                    .into_any_element(),
                None => icon(Icon::Doc, side * 0.7, c.p.icon).into_any_element(),
            },
        )
        .into_any_element()
}

fn row(c: &Chrome, item: &DownloadItem, panel: f32, lit: bool) -> AnyElement {
    let p = *c.p;
    let download = &item.download;
    let id = download.id.as_str().to_owned();
    let exists = file_exists(download);
    let done = download.state == DownloadState::Finished && exists;
    let blocked = awaits_keep(download);
    let running = download.state == DownloadState::Downloading && !blocked;
    let trailing = if blocked {
        2.0 * ROW_BUTTON
    } else if done {
        ROW_BUTTON
    } else {
        0.0
    };
    let name = shown_filename(download);
    let name = if name.is_empty() {
        "Preparing\u{2026}"
    } else {
        name
    };
    let fitted = middle_truncated(name, chars_that_fit(name_room(panel, trailing)));
    let line = download_line(download, exists);
    let tone = match line.tone {
        Tone::Secondary => p.text_secondary,
        Tone::Destructive => p.destructive,
    };
    let progress = if download.total > 0.0 {
        (download.received / download.total) as f32
    } else {
        0.0
    };
    let group = SharedString::from(format!("library-download-row:{id}"));
    let bar = running.then(|| {
        div()
            .my(px(crate::library::hover_preview::PROGRESS_GAP))
            .child(progress_bar(
                progress.max(PROGRESS_MIN),
                p.progress_track.opacity(opacity::DIMMED),
                if download.paused {
                    p.text_tertiary
                } else {
                    p.accent
                },
            ))
            .into_any_element()
    });
    let owner = crate::library::views::shown_download_owner(c, download);
    let label = SharedString::from(crate::library::views::owned_label(
        c.state,
        format!("{name}, {}", line.text),
        owner.as_ref(),
    ));
    let row = row_shell(
        c,
        SharedString::from(format!("library-download:{id}")),
        label,
        lit,
    )
    .group(group.clone())
    .when(done, |this| {
        this.on_click(c.emit.click(Msg::OpenDownload(download.path.clone())))
    })
    .map(|this| {
        crate::library::item_menu::with_menu(
            this,
            crate::library::item_menu::quieting(
                c,
                &item.key,
                crate::library::item_menu::download_menu(c, &id, &download.path),
            ),
        )
    })
    .child(
        div()
            .flex_none()
            .relative()
            .child(file_icon(c, download, FILE_ICON, exists))
            .children(owner.as_ref().and_then(|owner| {
                crate::library::views::profile_badge(
                    c,
                    owner,
                    crate::library::views::BadgePlace::Row,
                )
            })),
    )
    .child(two_lines(
        c,
        SharedString::from(fitted),
        SharedString::from(line.text),
        tone,
        !exists,
        bar,
    ))
    .when(blocked, |this| {
        this.child(
            div()
                .flex()
                .flex_none()
                .child(row_button(
                    c,
                    format!("library-download-keep:{id}"),
                    Icon::CheckCircleFill,
                    "checkmark.circle.fill",
                    "Keep",
                    p.text_secondary,
                    Msg::Download {
                        id: id.clone(),
                        command: DownloadCommand::Keep,
                    },
                ))
                .child(row_button(
                    c,
                    format!("library-download-discard:{id}"),
                    Icon::XMark,
                    "xmark.circle.fill",
                    "Discard",
                    p.text_secondary,
                    Msg::Download {
                        id: id.clone(),
                        command: DownloadCommand::Cancel,
                    },
                )),
        )
    })
    .when(done, |this| {
        this.child(
            div()
                .flex_none()
                .w(px(ROW_BUTTON))
                .opacity(0.0)
                .group_hover(group, |style| style.opacity(1.0))
                .child(row_button(
                    c,
                    format!("library-download-reveal:{id}"),
                    Icon::Search,
                    "magnifyingglass",
                    reveal_title(),
                    p.text_secondary,
                    Msg::Reveal(download.path.clone()),
                )),
        )
    });
    crate::library::details::attach(row, c, &item.key, || {
        crate::library::details::download_card(c, download)
    })
    .into_any_element()
}

fn card_face(c: &Chrome, download: &Download, box_side: f32, exists: bool) -> AnyElement {
    let media = crate::library::items::media_type_of(download);
    let wants = exists
        && download.state == DownloadState::Finished
        && matches!(
            media,
            Some(crate::library::MediaKind::Image | crate::library::MediaKind::Video)
        );
    let picture = wants
        .then(|| {
            crate::library::thumbs::thumbnail(
                c,
                std::path::Path::new(&download.path),
                box_side,
                download.is_private(),
            )
        })
        .flatten();
    match picture {
        Some(picture) => {
            let size = picture.size(0);
            let aspect = if size.height.0 > 0 {
                size.width.0 as f32 / size.height.0 as f32
            } else {
                1.0
            };
            let fit = crate::library::thumb_fit::fit_in_box(box_side, aspect);
            gpui::img(picture)
                .w(px(fit.width))
                .h(px(fit.height))
                .rounded(px(crate::library::panel::THUMB_RADIUS))
                .object_fit(if crate::library::thumb_fit::crops_to_show(aspect) {
                    gpui::ObjectFit::Cover
                } else {
                    gpui::ObjectFit::Contain
                })
                .into_any_element()
        }
        None => file_icon(
            c,
            download,
            crate::library::cards::FILE_ICON.min(box_side),
            exists,
        ),
    }
}

fn card(c: &Chrome, item: &DownloadItem, tile: f32, lit: bool) -> AnyElement {
    let p = *c.p;
    let download = &item.download;
    let id = download.id.as_str().to_owned();
    let exists = file_exists(download);
    let done = download.state == DownloadState::Finished && exists;
    let blocked = awaits_keep(download);
    let running = download.state == DownloadState::Downloading && !blocked;
    let name = shown_filename(download);
    let name = if name.is_empty() { "Download" } else { name };
    let line = download_line(download, exists);
    let tone = match line.tone {
        Tone::Secondary => p.text_secondary,
        Tone::Destructive => p.destructive,
    };
    let face_h = crate::library::cards::face_height(tile);
    let progress = if download.total > 0.0 {
        (download.received / download.total) as f32
    } else {
        0.0
    };
    let face = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(card_face(
            c,
            download,
            face_h - 2.0 * crate::library::cards::TILE_INSET,
            exists,
        ))
        .when(running, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(crate::library::cards::PROGRESS_INSET))
                    .right(px(crate::library::cards::PROGRESS_INSET))
                    .bottom(px(crate::library::cards::PROGRESS_INSET))
                    .child(progress_bar(
                        progress.max(PROGRESS_MIN),
                        p.progress_track.opacity(opacity::DIMMED),
                        if download.paused {
                            p.text_tertiary
                        } else {
                            p.accent
                        },
                    )),
            )
        })
        .into_any_element();
    let owner = crate::library::views::shown_download_owner(c, download);
    let label = SharedString::from(crate::library::views::owned_label(
        c.state,
        format!("{name}, {}", line.text),
        owner.as_ref(),
    ));
    let shell = crate::library::cards::card(
        c,
        SharedString::from(format!("library-download-card:{id}")),
        label,
        (tile, face_h),
        lit,
        face,
        Some(crate::library::cards::CardText {
            title: SharedString::from(name.to_owned()),
            subtitle: SharedString::from(line.text),
            subtitle_color: tone,
            muted: !exists,
        }),
    )
    .when(done, |this| {
        this.on_click(c.emit.click(Msg::OpenDownload(download.path.clone())))
    })
    .map(|this| {
        crate::library::item_menu::with_menu(
            this,
            crate::library::item_menu::quieting(
                c,
                &item.key,
                crate::library::item_menu::download_menu(c, &id, &download.path),
            ),
        )
    });
    let shell = shell.children(owner.as_ref().and_then(|owner| {
        crate::library::views::profile_badge(c, owner, crate::library::views::BadgePlace::Card)
    }));
    crate::library::details::attach(shell, c, &item.key, || {
        crate::library::details::download_card(c, download)
    })
    .into_any_element()
}

pub fn body(c: &Chrome, ui: &LibraryUi, panel: f32) -> Body {
    let window = c.window.id.as_str();
    let shown = crate::library::views::scoped_downloads(c, ui);
    let now = crate::sidebar::motion_clock::now_ms();
    let listed = shown_items(window, &shown, &ui.query, now);
    if listed.items.is_empty() {
        return Body::still(empty_state(
            c,
            empty_title(Section::Downloads, !ui.query.is_empty()),
            None,
        ));
    }
    let opener: Opener = {
        let items = Rc::clone(&listed.items);
        let emit = c.emit.clone();
        Rc::new(move |at, window, cx| {
            let Some(item) = items.get(at) else {
                return;
            };
            let download = &item.download;
            if download.state == DownloadState::Finished && file_exists(download) {
                emit.send(Msg::OpenDownload(download.path.clone()), window, cx);
            }
        })
    };
    let list = crate::library::panel::list_key(window, Section::Downloads);
    let handle = virtual_list::owned_scroll_handle(list.clone(), window);
    let cursor = ui.cursor.clone();
    if crate::library::views::shown_view(c.state, Section::Downloads) == LibraryView::Cards {
        let tile = crate::library::panel::tile_side(panel);
        let height = crate::library::cards::text_card_height(tile);
        let rows =
            crate::library::panel::card_grid(list, &handle, &listed, height).render(|at, _| {
                match &listed.slots[at] {
                    Slot::Day(title) => day_header(c, title),
                    Slot::Item(index) => {
                        let lit = cursor.as_ref() == Some(&listed.keys[*index]);
                        card(c, &listed.items[*index], tile, lit)
                    }
                }
            });
        return Body {
            element: scrolled_list(c, Section::Downloads, rows, &handle),
            keys: Rc::clone(&listed.keys),
            columns: crate::library::panel::GRID_COLUMNS,
            open: Some(opener),
            rename: None,
            delete: None,
        };
    }
    let rows = virtual_list(list, &handle)
        .items_with(listed.revision, listed.slots.len(), virtual_items(&listed))
        .render(|at, _| match &listed.slots[at] {
            Slot::Day(title) => day_header(c, title),
            Slot::Item(index) => {
                let lit = cursor.as_ref() == Some(&listed.keys[*index]);
                row(c, &listed.items[*index], panel, lit)
            }
        });
    Body {
        element: scrolled_list(c, Section::Downloads, rows, &handle),
        keys: Rc::clone(&listed.keys),
        columns: 1,
        open: Some(opener),
        rename: None,
        delete: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::items::sample_download;

    fn at(id: &str, start: f64) -> Download {
        let mut download = sample_download(id);
        download.start_time = Some(start);
        download
    }

    #[test]
    fn cancelled_downloads_leave_and_the_rest_group_by_day() {
        let now = today(50 * 86_400_000) + 12 * 3_600_000;
        let mut cancelled = at("c", (now - 1_000) as f64);
        cancelled.state = DownloadState::Cancelled;
        let shown: Rc<[Download]> = Rc::from(vec![
            at("a", (now - 2_000) as f64),
            cancelled,
            at("b", (now - 86_400_000) as f64),
        ]);
        let listed = shown_items("dl-days", &shown, "", now);
        assert_eq!(listed.items.len(), 2);
        assert_eq!(listed.slots.len(), 4);
        assert_eq!(listed.items[0].download.id.as_str(), "a");
        forget_window("dl-days");
    }

    #[test]
    fn searching_downloads_matches_every_word() {
        let now = today(50 * 86_400_000) + 12 * 3_600_000;
        let mut report = at("r", now as f64);
        report.filename = "Quarterly Report.pdf".into();
        let mut photo = at("p", now as f64);
        photo.filename = "Beach Photo.jpg".into();
        let shown: Rc<[Download]> = Rc::from(vec![report, photo]);
        let found = shown_items("dl-search", &shown, "report quarterly", now);
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].download.id.as_str(), "r");
        assert!(
            shown_items("dl-search", &shown, "zebra", now)
                .items
                .is_empty()
        );
        forget_window("dl-search");
    }

    #[test]
    fn a_download_that_newly_needs_review_is_noticed_once() {
        let mut blocked = sample_download("x");
        blocked.state = DownloadState::Downloading;
        blocked.dangerous = Some(true);
        let (seen, fresh) = newly_awaiting(&HashSet::new(), std::slice::from_ref(&blocked));
        assert!(fresh);
        let (_, again) = newly_awaiting(&seen, std::slice::from_ref(&blocked));
        assert!(!again);
    }

    #[test]
    fn an_unchanged_download_list_is_not_reviewed_again() {
        let mut blocked = sample_download("review-same");
        blocked.state = DownloadState::Downloading;
        blocked.dangerous = Some(true);
        let mut seen = Review::default();
        assert!(review(&mut seen, 7, std::slice::from_ref(&blocked)));
        assert!(!review(&mut seen, 7, &[]));
        assert_eq!(seen.awaiting.len(), 1);
        assert!(!review(&mut seen, 8, std::slice::from_ref(&blocked)));
    }

    #[test]
    fn long_names_keep_their_extension_when_cut() {
        let room = name_room(264.0, ROW_BUTTON);
        let fits = chars_that_fit(room);
        let cut = middle_truncated(
            "a-very-long-download-name-that-goes-on-and-on-forever.dmg",
            fits,
        );
        assert!(cut.ends_with(".dmg"));
        assert!(cut.chars().count() <= fits);
        assert_eq!(chars_that_fit(-5.0), 8);
    }
}
