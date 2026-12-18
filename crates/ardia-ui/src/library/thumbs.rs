use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_state::BrowserState;
use ardia_state::downloads::{DownloadList, DownloadState};
use ardia_state::windows::WindowKind;
use gpui::RenderImage;

use crate::host::{FolderListing, FolderStatus, ThumbAsk, UiHost};
use crate::library::thumb_fit::thumbnail_pixels;
use crate::window::chrome::Chrome;

struct Seen {
    list: Arc<DownloadList>,
    paths: HashSet<PathBuf>,
    private_windows: bool,
}

struct SeenFolder {
    listing: Option<Arc<FolderListing>>,
    paths: HashSet<PathBuf>,
}

pub const SHOWN_KEPT: usize = 512;

thread_local! {
    static SHOWN: RefCell<HashMap<PathBuf, Arc<RenderImage>>> = RefCell::new(HashMap::new());
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
    static SEEN_FOLDERS: RefCell<HashMap<String, SeenFolder>> = RefCell::new(HashMap::new());
}

fn listed_paths(listing: Option<&Arc<FolderListing>>) -> HashSet<PathBuf> {
    listing
        .filter(|listing| listing.status == FolderStatus::Ok)
        .map(|listing| listing.files.iter().map(|file| file.path.clone()).collect())
        .unwrap_or_default()
}

fn same_listing(a: Option<&Arc<FolderListing>>, b: Option<&Arc<FolderListing>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn forget_shown(gone: &[PathBuf]) {
    SHOWN.with(|cell| {
        let mut shown = cell.borrow_mut();
        for path in gone {
            shown.remove(path);
        }
    });
}

pub fn shown_at_any_size(path: &Path) -> Option<Arc<RenderImage>> {
    SHOWN.with(|cell| cell.borrow().get(path).map(Arc::clone))
}

fn keep_shown(path: &Path, image: &Arc<RenderImage>) {
    SHOWN.with(|cell| {
        let mut shown = cell.borrow_mut();
        if shown.len() >= SHOWN_KEPT && !shown.contains_key(path) {
            shown.clear();
        }
        shown.insert(path.to_path_buf(), Arc::clone(image));
    });
}

pub fn note_folder(window: &str, listing: Option<&Arc<FolderListing>>, host: &dyn UiHost) {
    SEEN_FOLDERS.with(|cell| {
        let mut folders = cell.borrow_mut();
        if let Some(last) = folders.get(window)
            && same_listing(last.listing.as_ref(), listing)
        {
            return;
        }
        let paths = listed_paths(listing);
        if let Some(last) = folders.get(window) {
            let gone = gone_paths(&last.paths, &paths);
            if !gone.is_empty() {
                forget_shown(&gone);
                host.forget_thumbnails(Some(&gone));
            }
        }
        folders.insert(
            window.to_owned(),
            SeenFolder {
                listing: listing.cloned(),
                paths,
            },
        );
    });
}

pub fn forget_window(window: &str) {
    SEEN_FOLDERS.with(|cell| cell.borrow_mut().remove(window));
}

#[cfg(test)]
pub fn kept_for(window: &str) -> Vec<(&'static str, usize)> {
    let kept = SEEN_FOLDERS.with(|cell| usize::from(cell.borrow().contains_key(window)));
    vec![("library::thumbs::SEEN_FOLDERS", kept)]
}

fn finished_paths(list: &DownloadList) -> HashSet<PathBuf> {
    list.items()
        .iter()
        .filter(|download| download.state == DownloadState::Finished && !download.path.is_empty())
        .map(|download| PathBuf::from(&download.path))
        .collect()
}

fn any_private_window(state: &BrowserState) -> bool {
    state.window_order.iter().any(|id| {
        state
            .window(id.as_str())
            .is_some_and(|window| window.kind == WindowKind::Incognito)
    })
}

pub fn gone_paths(before: &HashSet<PathBuf>, after: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut gone: Vec<PathBuf> = before.difference(after).cloned().collect();
    gone.sort();
    gone
}

pub fn private_session_ended(before: bool, now: bool) -> bool {
    before && !now
}

pub fn note(state: &BrowserState, host: &dyn UiHost) {
    let private_windows = any_private_window(state);
    SEEN.with(|cell| {
        let mut seen = cell.borrow_mut();
        let Some(last) = seen.as_mut() else {
            *seen = Some(Seen {
                list: Arc::clone(&state.downloads),
                paths: finished_paths(&state.downloads),
                private_windows,
            });
            return;
        };
        if private_session_ended(last.private_windows, private_windows) {
            host.forget_ephemeral_thumbnails();
        }
        last.private_windows = private_windows;
        if Arc::ptr_eq(&last.list, &state.downloads) {
            return;
        }
        let paths = finished_paths(&state.downloads);
        let gone = gone_paths(&last.paths, &paths);
        if !gone.is_empty() {
            forget_shown(&gone);
            host.forget_thumbnails(Some(&gone));
        }
        last.list = Arc::clone(&state.downloads);
        last.paths = paths;
    });
}

pub fn scale(c: &Chrome) -> f32 {
    let scale = f32::from_bits(c.ui.scale_bits);
    if scale.is_finite() && scale >= 1.0 {
        scale
    } else {
        2.0
    }
}

pub fn thumbnail(c: &Chrome, path: &Path, points: f32, private: bool) -> Option<Arc<RenderImage>> {
    if !c.ui.library.opened_once {
        return None;
    }
    thumbnail_asked(c, path, points, private)
}

pub fn thumbnail_asked(
    c: &Chrome,
    path: &Path,
    points: f32,
    private: bool,
) -> Option<Arc<RenderImage>> {
    if path.as_os_str().is_empty() {
        return None;
    }
    match c
        .host
        .file_thumbnail(path, thumbnail_pixels(points, scale(c)), private)
    {
        ThumbAsk::Ready(image) => {
            if !private {
                keep_shown(path, &image);
            }
            Some(image)
        }
        ThumbAsk::Pending if !private => shown_at_any_size(path),
        ThumbAsk::Unsupported | ThumbAsk::Pending | ThumbAsk::Failed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(paths: &[&str]) -> HashSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_shown_thumbnail_stands_in_at_any_size_until_its_file_leaves() {
        let path = PathBuf::from("/tmp/ardia-standin/a.png");
        let image = Arc::new(RenderImage::new(Vec::new()));
        assert!(shown_at_any_size(&path).is_none());
        keep_shown(&path, &image);
        assert!(shown_at_any_size(&path).is_some_and(|kept| Arc::ptr_eq(&kept, &image)));
        forget_shown(std::slice::from_ref(&path));
        assert!(shown_at_any_size(&path).is_none());
    }

    #[test]
    fn clearing_downloads_forgets_only_the_paths_that_left() {
        let before = set(&["/d/a.png", "/d/b.png", "/d/c.png"]);
        let after = set(&["/d/b.png"]);
        assert_eq!(
            gone_paths(&before, &after),
            vec![PathBuf::from("/d/a.png"), PathBuf::from("/d/c.png")]
        );
        assert!(gone_paths(&after, &before).is_empty());
    }

    fn folder(status: FolderStatus, names: &[&str]) -> Arc<FolderListing> {
        let mut listing = FolderListing::with_status(status);
        listing.files = names
            .iter()
            .map(|name| crate::host::FolderFile {
                path: PathBuf::from(format!("/tmp/ardia-folder/{name}")),
                name: (*name).to_owned(),
                size: 1,
                added_ms: 0,
                modified_ms: 0,
                kind: crate::host::FileMediaKind::Image,
            })
            .collect();
        Arc::new(listing)
    }

    #[test]
    fn files_that_leave_the_folder_lose_their_thumbnails_so_a_recreated_file_is_read_again() {
        let host = crate::mock::MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("library-folder-thumbs"),
        )));
        let full = folder(FolderStatus::Ok, &["a.png", "b.png"]);
        note_folder("w", Some(&full), host.as_ref());
        note_folder("w", Some(&full), host.as_ref());
        assert!(host.forgotten_thumbnails().is_empty());
        note_folder(
            "w",
            Some(&folder(FolderStatus::Missing, &[])),
            host.as_ref(),
        );
        assert_eq!(
            host.forgotten_thumbnails(),
            vec![Some(vec![
                PathBuf::from("/tmp/ardia-folder/a.png"),
                PathBuf::from("/tmp/ardia-folder/b.png")
            ])]
        );
        note_folder("w", Some(&full), host.as_ref());
        assert_eq!(host.forgotten_thumbnails().len(), 1);
        forget_window("w");
        assert_eq!(kept_for("w"), vec![("library::thumbs::SEEN_FOLDERS", 0)]);
    }

    #[test]
    fn a_private_session_ends_when_its_last_window_closes() {
        assert!(private_session_ended(true, false));
        assert!(!private_session_ended(true, true));
        assert!(!private_session_ended(false, false));
        assert!(!private_session_ended(false, true));
    }

    #[test]
    fn notes_forget_removed_downloads_and_private_thumbnails() {
        let host = crate::mock::MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("library-thumbs"),
        )));
        let mut state = BrowserState::default();
        let mut list = DownloadList::default();
        let mut kept = crate::library::items::sample_download("a");
        kept.path = "/tmp/ardia-thumbs/a.png".into();
        list.upsert(kept);
        state.downloads = Arc::new(list);
        note(&state, host.as_ref());
        state.downloads = Arc::new(DownloadList::default());
        note(&state, host.as_ref());
        assert_eq!(
            host.forgotten_thumbnails(),
            vec![Some(vec![PathBuf::from("/tmp/ardia-thumbs/a.png")])]
        );
    }
}
