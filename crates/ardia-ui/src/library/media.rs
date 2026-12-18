use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::downloads::{Download, DownloadState};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::host::{FolderListing, UiHost};
use crate::library::folder::{Fix, media_folder, problem};
use crate::library::format::{byte_size, file_kind};
use crate::library::items::{
    MediaInputs, MediaItem, MediaSource, SearchIndex, media_items, refined_search, searched,
};
use crate::library::model::{LibraryUi, MediaKind, Section};
use crate::library::panel::{
    Body, GRID_COLUMNS, GRID_GAP, Listed, MISSING_OPACITY, Opener, Slot, THUMB_RADIUS, day_header,
    empty_state, empty_title, listed, scrolled_list, slot_key, tile_side, today,
};
use crate::library::thumb_fit::{crops_to_show, fit_in_box};
use crate::msg::Msg;
use crate::pages::downloads::file_exists;
use crate::primitives::controls::PillButton;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::virtual_list::{self, Columns, VirtualItem, virtual_list};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const TILE_INSET: f32 = 6.0;
pub const TILE_RADIUS: f32 = 10.0;
pub const AUDIO_GLYPH: f32 = 34.0;

pub fn tile_radius() -> f32 {
    ardia_theme::theme_look::themed_radius("pinned").unwrap_or(TILE_RADIUS)
}
pub const TILE_FILE_ICON: f32 = 64.0;

struct Inputs {
    downloads: Rc<[Download]>,
    listing: Option<Arc<FolderListing>>,
    filter: Option<MediaKind>,
    query: String,
    day: i64,
}

impl Inputs {
    fn same(&self, other: &Inputs) -> bool {
        Rc::ptr_eq(&self.downloads, &other.downloads)
            && match (&self.listing, &other.listing) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && self.filter == other.filter
            && self.query == other.query
            && self.day == other.day
    }
}

struct Memo {
    inputs: Inputs,
    listed: Listed<MediaItem>,
}

thread_local! {
    static MEMOS: RefCell<HashMap<String, Memo>> = RefCell::new(HashMap::new());
}

fn time_of(item: &MediaItem) -> Option<i64> {
    item.at
}

fn key_of(item: &MediaItem) -> crate::library::model::ItemKey {
    item.key.clone()
}

pub fn shown_media(
    window: &str,
    downloads: &Rc<[Download]>,
    listing: Option<&Arc<FolderListing>>,
    missing_folder: Option<&std::path::Path>,
    filter: Option<MediaKind>,
    query: &str,
    now: i64,
) -> Listed<MediaItem> {
    let inputs = Inputs {
        downloads: Rc::clone(downloads),
        listing: listing.cloned(),
        filter,
        query: query.to_owned(),
        day: today(now),
    };
    MEMOS.with(|cell| {
        let mut memos = cell.borrow_mut();
        if let Some(memo) = memos.get(window).filter(|memo| memo.inputs.same(&inputs)) {
            return memo.listed.clone();
        }
        let files = listing
            .filter(|listing| listing.status == crate::host::FolderStatus::Ok)
            .map_or(&[][..], |listing| listing.files.as_slice());
        let items = media_items(MediaInputs {
            downloads,
            files,
            kind: filter,
            missing_folder,
        });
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
                inputs,
                listed: listed.clone(),
            },
        );
        listed
    })
}

pub fn forget_window(window: &str) {
    MEMOS.with(|cell| cell.borrow_mut().remove(window));
    CARDS.with(|cell| cell.borrow_mut().remove(window));
}

pub fn exists(item: &MediaItem) -> bool {
    match &item.source {
        MediaSource::Download(download) => file_exists(download),
        MediaSource::File(_) => true,
    }
}

pub fn subtitle(item: &MediaItem) -> String {
    let kind = file_kind(item.name(), item.mime_type());
    let size = item.size();
    if size > 0.0 {
        format!("{kind} \u{b7} {}", byte_size(size))
    } else {
        kind
    }
}

fn open_item(
    item: &MediaItem,
    host: &dyn UiHost,
    emit: &crate::msg::Emit,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    match &item.source {
        MediaSource::Download(download) => {
            if download.state == DownloadState::Finished && file_exists(download) {
                emit.send(Msg::OpenDownload(download.path.clone()), window, cx);
            }
        }
        MediaSource::File(file) => host.open_folder_file(&file.path),
    }
}

fn tile_face(c: &Chrome, item: &MediaItem, side: f32, present: bool) -> AnyElement {
    let p = c.p;
    let inner = (side - 2.0 * TILE_INSET).max(1.0);
    if !present {
        return file_icon_face(c, item, MISSING_OPACITY);
    }
    if item.media == MediaKind::Audio {
        return crate::library::glyph::glyph(
            inner,
            crate::library::glyph::Shown::new(
                crate::library::glyph::WAVEFORM,
                AUDIO_GLYPH,
                p.text_secondary,
            ),
        );
    }
    let picture = match item.media {
        MediaKind::Image | MediaKind::Video => {
            crate::library::thumbs::thumbnail(c, item.path(), inner, item.private)
        }
        MediaKind::Audio => None,
    };
    let Some(picture) = picture else {
        return file_icon_face(c, item, 1.0);
    };
    let size = picture.size(0);
    let aspect = if size.height.0 > 0 {
        size.width.0 as f32 / size.height.0 as f32
    } else {
        1.0
    };
    let fit = fit_in_box(inner, aspect);
    gpui::img(picture)
        .w(px(fit.width))
        .h(px(fit.height))
        .rounded(px(THUMB_RADIUS))
        .object_fit(if crops_to_show(aspect) {
            gpui::ObjectFit::Cover
        } else {
            gpui::ObjectFit::Contain
        })
        .into_any_element()
}

fn file_icon_face(c: &Chrome, item: &MediaItem, opacity: f32) -> AnyElement {
    file_icon_sized(c, item, TILE_FILE_ICON, opacity)
}

fn file_icon_sized(c: &Chrome, item: &MediaItem, side: f32, opacity: f32) -> AnyElement {
    let path = item.path().to_string_lossy().into_owned();
    let lookup = if path.is_empty() {
        item.name().to_owned()
    } else {
        path
    };
    div()
        .opacity(opacity)
        .child(
            match crate::library::icon_cache::file_icon(c.host.as_ref(), &lookup, side) {
                Some(image) => gpui::img(image)
                    .size(px(side))
                    .object_fit(gpui::ObjectFit::Contain)
                    .into_any_element(),
                None => icon(Icon::Doc, side * 0.5, c.p.icon).into_any_element(),
            },
        )
        .into_any_element()
}

fn media_owner(c: &Chrome, item: &MediaItem) -> Option<ardia_state::ProfileId> {
    match &item.source {
        MediaSource::Download(download) => crate::library::views::shown_download_owner(c, download),
        MediaSource::File(_) => None,
    }
}

fn with_item_menu(
    row: gpui::Stateful<gpui::Div>,
    c: &Chrome,
    item: &MediaItem,
) -> gpui::Stateful<gpui::Div> {
    let open = match &item.source {
        MediaSource::Download(download) => {
            crate::library::item_menu::download_menu(c, download.id.as_str(), &download.path)
        }
        MediaSource::File(file) => crate::library::item_menu::file_menu(
            c,
            file.path.clone(),
            crate::library::downloads::reveal_title(),
        ),
    };
    crate::library::item_menu::with_menu(
        row,
        crate::library::item_menu::quieting(c, &item.key, open),
    )
}

fn tile(c: &Chrome, item: &MediaItem, side: f32, lit: bool) -> AnyElement {
    let present = exists(item);
    let host = Arc::clone(c.host);
    let emit = c.emit.clone();
    let opened = item.clone();
    let owner = media_owner(c, item);
    let label = SharedString::from(crate::library::views::owned_label(
        c.state,
        format!("{}, {}", item.name(), subtitle(item)),
        owner.as_ref(),
    ));
    let row = crate::library::cards::card(
        c,
        SharedString::from(format!("library-media:{}", slot_key(&item.key))),
        label,
        (side, side),
        lit,
        tile_face(c, item, side, present),
        None,
    )
    .debug_selector(|| "library-media-tile".into())
    .on_click(move |_, window, cx| open_item(&opened, host.as_ref(), &emit, window, cx))
    .map(|this| with_item_menu(this, c, item))
    .children(owner.as_ref().and_then(|owner| {
        crate::library::views::profile_badge(c, owner, crate::library::views::BadgePlace::Card)
    }));
    crate::library::details::attach(row, c, &item.key, {
        let item = item.clone();
        move || crate::library::details::media_card(c, &item)
    })
    .into_any_element()
}

fn row_face(c: &Chrome, item: &MediaItem, present: bool) -> AnyElement {
    let side = crate::library::panel::FILE_ICON;
    if !present {
        return file_icon_sized(c, item, side, MISSING_OPACITY);
    }
    if item.media == MediaKind::Audio {
        return crate::library::glyph::glyph(
            side,
            crate::library::glyph::Shown::new(
                crate::library::glyph::WAVEFORM,
                (side * 0.7).round(),
                c.p.text_secondary,
            ),
        );
    }
    let picture = match item.media {
        MediaKind::Image | MediaKind::Video => {
            crate::library::thumbs::thumbnail(c, item.path(), side, item.private)
        }
        MediaKind::Audio => None,
    };
    match picture {
        Some(picture) => gpui::img(picture)
            .size(px(side))
            .rounded(px(crate::library::panel::THUMB_RADIUS))
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => file_icon_sized(c, item, side, 1.0),
    }
}

fn list_row(c: &Chrome, item: &MediaItem, lit: bool) -> AnyElement {
    let present = exists(item);
    let host = Arc::clone(c.host);
    let emit = c.emit.clone();
    let opened = item.clone();
    let line = subtitle(item);
    let owner = media_owner(c, item);
    let label = SharedString::from(crate::library::views::owned_label(
        c.state,
        format!("{}, {line}", item.name()),
        owner.as_ref(),
    ));
    let row = crate::library::panel::row_shell(
        c,
        SharedString::from(format!("library-media-row:{}", slot_key(&item.key))),
        label,
        lit,
    )
    .debug_selector(|| "library-media-row".into())
    .on_click(move |_, window, cx| open_item(&opened, host.as_ref(), &emit, window, cx))
    .map(|this| with_item_menu(this, c, item))
    .child(
        div()
            .flex_none()
            .relative()
            .w(px(crate::library::panel::FILE_ICON))
            .flex()
            .items_center()
            .justify_center()
            .child(row_face(c, item, present))
            .children(owner.as_ref().and_then(|owner| {
                crate::library::views::profile_badge(
                    c,
                    owner,
                    crate::library::views::BadgePlace::Row,
                )
            })),
    )
    .child(crate::library::panel::two_lines(
        c,
        SharedString::from(item.name().to_owned()),
        SharedString::from(line),
        c.p.text_secondary,
        !present,
        None,
    ));
    crate::library::details::attach(row, c, &item.key, {
        let item = item.clone();
        move || crate::library::details::media_card(c, &item)
    })
    .into_any_element()
}

pub fn ungrouped<T>(listed: &Listed<T>) -> Listed<T> {
    let slots: Rc<[Slot]> = (0..listed.items.len()).map(Slot::Item).collect();
    let slot_keys = crate::library::panel::slot_keys_of(&slots, &listed.keys);
    Listed {
        items: Rc::clone(&listed.items),
        slots,
        keys: Rc::clone(&listed.keys),
        slot_keys,
        revision: listed.revision,
    }
}

thread_local! {
    static CARDS: RefCell<HashMap<String, Listed<MediaItem>>> = RefCell::new(HashMap::new());
}

fn as_cards(window: &str, listed: Listed<MediaItem>) -> Listed<MediaItem> {
    CARDS.with(|cell| {
        let mut cards = cell.borrow_mut();
        if let Some(kept) = cards
            .get(window)
            .filter(|kept| kept.revision == listed.revision)
        {
            return kept.clone();
        }
        let flat = ungrouped(&listed);
        cards.insert(window.to_owned(), flat.clone());
        flat
    })
}

pub fn shows_cards(c: &Chrome) -> bool {
    crate::library::views::shown_view(c.state, Section::Media)
        == ardia_state::settings::LibraryView::Cards
}

fn problem_state(c: &Chrome, status: crate::host::FolderStatus) -> Option<AnyElement> {
    let problem = problem(status)?;
    let action = problem.action.map(|(title, fix)| {
        let emit = c.emit.clone();
        div()
            .debug_selector(|| "library-folder-fix".into())
            .child(PillButton::new("library-folder-fix", title, c.p).on_click(
                move |_, window, cx| match fix {
                    Fix::Url(url) => cx.open_url(url),
                    Fix::Command(command) => emit.send(Msg::command(command), window, cx),
                },
            ))
            .into_any_element()
    });
    Some(empty_state(c, problem.title, action))
}

pub fn body(c: &Chrome, ui: &LibraryUi, panel: f32, live: bool) -> Body {
    let window = c.window.id.as_str();
    let folder = media_folder(c.state, window, c.host.as_ref(), live);
    crate::library::thumbs::note_folder(window, folder.listing.as_ref(), c.host.as_ref());
    let downloads = crate::library::views::scoped_downloads(c, ui);
    let now = crate::sidebar::motion_clock::now_ms();
    let listed = shown_media(
        window,
        &downloads,
        folder.listing.as_ref(),
        folder.missing_folder(),
        ui.filter,
        &ui.query,
        now,
    );
    let cards = shows_cards(c);
    let listed = if cards {
        as_cards(window, listed)
    } else {
        listed
    };
    if listed.items.is_empty() {
        let searching = !ui.query.is_empty();
        let unfiltered = ui.filter.is_none();
        if !searching
            && unfiltered
            && let Some(status) = folder.status()
            && let Some(state) = problem_state(c, status)
        {
            return Body::still(state);
        }
        return Body::still(empty_state(c, empty_title(Section::Media, searching), None));
    }
    let side = tile_side(panel);
    let opener: Opener = {
        let items = Rc::clone(&listed.items);
        let host = Arc::clone(c.host);
        let emit = c.emit.clone();
        Rc::new(move |at, window, cx| {
            if let Some(item) = items.get(at) {
                open_item(item, host.as_ref(), &emit, window, cx);
            }
        })
    };
    let list = crate::library::panel::list_key(window, Section::Media);
    let handle = virtual_list::owned_scroll_handle(list.clone(), window);
    let cursor = ui.cursor.clone();
    if !cards {
        let rows = virtual_list(list, &handle)
            .items_with(
                listed.revision,
                listed.slots.len(),
                crate::library::panel::virtual_items(&listed),
            )
            .render(|at, _| match &listed.slots[at] {
                Slot::Day(title) => day_header(c, title),
                Slot::Item(index) => {
                    let lit = cursor.as_ref() == Some(&listed.keys[*index]);
                    list_row(c, &listed.items[*index], lit)
                }
            });
        return Body {
            element: scrolled_list(c, Section::Media, rows, &handle),
            keys: Rc::clone(&listed.keys),
            columns: 1,
            open: Some(opener),
            rename: None,
            delete: None,
        };
    }
    let slots = Rc::clone(&listed.slots);
    let slot_keys = Rc::clone(&listed.slot_keys);
    let rows = virtual_list(list, &handle)
        .items_with(
            crate::library::panel::card_revision(listed.revision),
            slots.len(),
            move |at| match &slots[at] {
                Slot::Day(_) => {
                    VirtualItem::header(slot_keys[at].clone(), crate::library::panel::DAY_HEADER)
                }
                Slot::Item(_) => VirtualItem::new(slot_keys[at].clone(), side),
            },
        )
        .grid(Columns::Fixed(GRID_COLUMNS), side, GRID_GAP, GRID_GAP)
        .render(|at, _| match &listed.slots[at] {
            Slot::Day(title) => day_header(c, title),
            Slot::Item(index) => {
                let lit = cursor.as_ref() == Some(&listed.keys[*index]);
                tile(c, &listed.items[*index], side, lit)
            }
        });
    Body {
        element: scrolled_list(c, Section::Media, rows, &handle),
        keys: Rc::clone(&listed.keys),
        columns: GRID_COLUMNS,
        open: Some(opener),
        rename: None,
        delete: None,
    }
}

pub fn paths_of(listed: &Listed<MediaItem>) -> Vec<PathBuf> {
    listed
        .items
        .iter()
        .map(|item| item.path().to_path_buf())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{FileMediaKind, FolderFile, FolderStatus};
    use crate::library::items::sample_download;

    fn image_download(id: &str, path: &str, start: f64) -> Download {
        let mut download = sample_download(id);
        download.path = path.to_owned();
        download.filename = path.rsplit('/').next().unwrap_or(path).to_owned();
        download.mime_type = "image/png".into();
        download.start_time = Some(start);
        download
    }

    fn file(path: &str, added: i64, kind: FileMediaKind) -> FolderFile {
        FolderFile {
            path: PathBuf::from(path),
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            size: 2_000,
            added_ms: added,
            modified_ms: added,
            kind,
        }
    }

    #[test]
    fn the_cards_view_drops_day_headers_and_keeps_every_item_in_order() {
        let now = today(60 * 86_400_000) + 12 * 3_600_000;
        let downloads: Rc<[Download]> = Rc::from(vec![
            image_download("a", "/tmp/dl/a.png", (now - 5_000) as f64),
            image_download("b", "/tmp/dl/b.png", (now - 3 * 86_400_000) as f64),
        ]);
        let grouped = shown_media("media-cards", &downloads, None, None, None, "", now);
        assert!(
            grouped
                .slots
                .iter()
                .any(|slot| matches!(slot, Slot::Day(_)))
        );
        let cards = as_cards("media-cards", grouped.clone());
        assert_eq!(&cards.slots[..], &[Slot::Item(0), Slot::Item(1)]);
        assert_eq!(cards.keys, grouped.keys);
        let again = as_cards("media-cards", grouped);
        assert!(Rc::ptr_eq(&again.slots, &cards.slots));
        forget_window("media-cards");
    }

    #[test]
    fn media_shows_as_cards_by_default() {
        assert_eq!(
            ardia_state::settings::SidebarLibraryViews::default().media,
            ardia_state::settings::LibraryView::Cards
        );
    }

    #[test]
    fn cards_rest_on_the_pinned_fill_with_its_hairline() {
        let theme = ardia_theme::Theme::preset(
            ardia_theme::ThemeFamily::Preset(ardia_theme::ProfileColor::Plum),
            false,
        );
        let p =
            crate::look::Palette::new(&theme, &theme.treatment(), ardia_theme::RgbaColor::WHITE);
        let colors = crate::library::cards::card_colors(&p);
        assert_eq!(colors.rest, p.pinned_resting);
        assert_eq!(colors.stroke, p.pinned_resting_stroke);
        assert_eq!(colors.hover, p.tab_hover);
        assert_eq!(TILE_INSET, 6.0);
        assert_eq!(TILE_RADIUS, 10.0);
    }

    #[test]
    fn downloads_and_folder_files_merge_once_newest_first() {
        let now = today(60 * 86_400_000) + 12 * 3_600_000;
        let downloads: Rc<[Download]> = Rc::from(vec![image_download(
            "a",
            "/tmp/dl/a.png",
            (now - 5_000) as f64,
        )]);
        let listing = Arc::new(FolderListing {
            status: FolderStatus::Ok,
            files: vec![
                file("/tmp/dl/a.png", now - 9_000, FileMediaKind::Image),
                file("/tmp/dl/b.mov", now - 1_000, FileMediaKind::Video),
                file("/tmp/dl/c.mp3", now - 3_000, FileMediaKind::Audio),
            ],
            truncated: false,
        });
        let all = shown_media(
            "media-merge",
            &downloads,
            Some(&listing),
            None,
            None,
            "",
            now,
        );
        assert_eq!(
            paths_of(&all),
            vec![
                PathBuf::from("/tmp/dl/b.mov"),
                PathBuf::from("/tmp/dl/c.mp3"),
                PathBuf::from("/tmp/dl/a.png"),
            ]
        );
        let videos = shown_media(
            "media-merge",
            &downloads,
            Some(&listing),
            None,
            Some(MediaKind::Video),
            "",
            now,
        );
        assert_eq!(paths_of(&videos), vec![PathBuf::from("/tmp/dl/b.mov")]);
        forget_window("media-merge");
    }

    #[test]
    fn a_folder_that_failed_to_list_adds_no_files() {
        let now = today(60 * 86_400_000) + 12 * 3_600_000;
        let downloads: Rc<[Download]> = Rc::from(Vec::new());
        let mut listing = FolderListing::with_status(FolderStatus::Denied);
        listing
            .files
            .push(file("/tmp/dl/x.png", now, FileMediaKind::Image));
        let shown = shown_media(
            "media-denied",
            &downloads,
            Some(&Arc::new(listing)),
            None,
            None,
            "",
            now,
        );
        assert!(shown.items.is_empty());
        forget_window("media-denied");
    }

    #[test]
    fn the_same_inputs_reuse_the_last_layout() {
        let now = today(60 * 86_400_000) + 12 * 3_600_000;
        let downloads: Rc<[Download]> =
            Rc::from(vec![image_download("a", "/tmp/dl/a.png", now as f64)]);
        let first = shown_media("media-memo", &downloads, None, None, None, "", now);
        let again = shown_media("media-memo", &downloads, None, None, None, "", now + 10);
        assert_eq!(first.revision, again.revision);
        let filtered = shown_media(
            "media-memo",
            &downloads,
            None,
            None,
            Some(MediaKind::Audio),
            "",
            now,
        );
        assert!(filtered.items.is_empty());
        forget_window("media-memo");
    }

    #[test]
    fn a_tile_says_its_kind_and_size() {
        let item = MediaItem {
            key: crate::library::model::ItemKey::File(PathBuf::from("/tmp/dl/b.mov")),
            media: MediaKind::Video,
            at: Some(1),
            source: MediaSource::File(file("/tmp/dl/b.mov", 1, FileMediaKind::Video)),
            private: false,
        };
        assert_eq!(subtitle(&item), "MOV Video \u{b7} 2 KB");
    }
}
