use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_state::{BrowserState, ProfileId};

use crate::host::{FolderListing, FolderStatus, FolderWatchToken, UiHost};

struct Follow {
    folder: PathBuf,
    token: Option<FolderWatchToken>,
}

thread_local! {
    static FOLLOWS: RefCell<HashMap<String, Follow>> = RefCell::new(HashMap::new());
}

pub fn owning_profile(state: &BrowserState, window: &str) -> Option<ProfileId> {
    state.window(window).map(|window| {
        if window.profile_id.is_incognito() {
            window.profile_id.incognito_original()
        } else {
            window.profile_id.clone()
        }
    })
}

pub fn download_folder(state: &BrowserState, window: &str, host: &dyn UiHost) -> Option<PathBuf> {
    let profile = owning_profile(state, window)?;
    let folder = host.download_settings(&profile)?.folder;
    let folder = PathBuf::from(folder);
    folder.is_absolute().then_some(folder)
}

fn stop(follow: Follow, host: &dyn UiHost) {
    if let Some(token) = follow.token {
        host.stop_folder_watch(token);
    }
}

pub fn follow(window: &str, folder: Option<&Path>, host: &dyn UiHost) {
    FOLLOWS.with(|cell| {
        let mut follows = cell.borrow_mut();
        let same = match (follows.get(window), folder) {
            (Some(follow), Some(folder)) => follow.folder == folder,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = follows.remove(window) {
            stop(old, host);
        }
        if let Some(folder) = folder {
            follows.insert(
                window.to_owned(),
                Follow {
                    folder: folder.to_path_buf(),
                    token: host.watch_folder(folder),
                },
            );
        }
    });
}

pub fn forget_window(window: &str, host: &dyn UiHost) {
    let gone = FOLLOWS.with(|cell| cell.borrow_mut().remove(window));
    if let Some(follow) = gone {
        stop(follow, host);
    }
}

pub fn prune(state: &BrowserState, host: &dyn UiHost) {
    let gone: Vec<Follow> = FOLLOWS.with(|cell| {
        let mut follows = cell.borrow_mut();
        let closed: Vec<String> = follows
            .keys()
            .filter(|window| state.window(window).is_none())
            .cloned()
            .collect();
        closed
            .iter()
            .filter_map(|window| follows.remove(window))
            .collect()
    });
    for follow in gone {
        stop(follow, host);
    }
}

pub fn watching(window: &str) -> Option<PathBuf> {
    FOLLOWS.with(|cell| {
        cell.borrow()
            .get(window)
            .map(|follow| follow.folder.clone())
    })
}

#[cfg(test)]
pub fn kept_for(window: &str) -> Vec<(&'static str, usize)> {
    vec![(
        "library::folder::FOLLOWS",
        usize::from(watching(window).is_some()),
    )]
}

pub struct Shown {
    pub folder: Option<PathBuf>,
    pub listing: Option<Arc<FolderListing>>,
}

impl Shown {
    pub fn status(&self) -> Option<FolderStatus> {
        self.listing.as_ref().map(|listing| listing.status)
    }

    pub fn missing_folder(&self) -> Option<&Path> {
        match self.status() {
            Some(FolderStatus::Missing) => self.folder.as_deref(),
            _ => None,
        }
    }

    pub fn files(&self) -> &[crate::host::FolderFile] {
        self.listing
            .as_ref()
            .filter(|listing| listing.status == FolderStatus::Ok)
            .map_or(&[], |listing| listing.files.as_slice())
    }
}

pub fn media_folder(state: &BrowserState, window: &str, host: &dyn UiHost, live: bool) -> Shown {
    let folder = live.then(|| download_folder(state, window, host)).flatten();
    follow(window, folder.as_deref(), host);
    let listing = folder
        .as_deref()
        .and_then(|folder| host.list_folder_media(folder));
    Shown { folder, listing }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    Url(&'static str),
    Command(&'static str),
}

pub struct Problem {
    pub title: &'static str,
    pub action: Option<(&'static str, Fix)>,
}

pub fn problem(status: FolderStatus) -> Option<Problem> {
    match status {
        FolderStatus::Ok => None,
        FolderStatus::Denied => Some(Problem {
            title: "Can\u{2019}t Open Downloads Folder",
            action: Some((
                "Open System Settings",
                Fix::Url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
                ),
            )),
        }),
        FolderStatus::Missing => Some(Problem {
            title: "Downloads Folder Not Found",
            action: Some(("Open Settings", Fix::Command("openSettings"))),
        }),
        FolderStatus::Unavailable => Some(Problem {
            title: "Downloads Folder Unavailable",
            action: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{FileMediaKind, FolderFile};
    use crate::mock::MockUiHost;

    fn mock() -> Arc<MockUiHost> {
        MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("library-folder"),
        )))
    }

    fn listing(status: FolderStatus) -> FolderListing {
        FolderListing {
            status,
            files: vec![FolderFile {
                path: PathBuf::from("/tmp/ardia-folder/a.png"),
                name: "a.png".into(),
                size: 1,
                added_ms: 1,
                modified_ms: 1,
                kind: FileMediaKind::Image,
            }],
            truncated: false,
        }
    }

    #[test]
    fn the_watch_follows_only_while_media_is_live_and_stops_after() {
        let host = mock();
        let folder = Path::new("/tmp/ardia-folder");
        follow("w1", Some(folder), host.as_ref());
        follow("w1", Some(folder), host.as_ref());
        assert_eq!(host.folder_watches(), vec![folder.to_path_buf()]);
        follow("w1", Some(Path::new("/tmp/ardia-other")), host.as_ref());
        assert_eq!(
            host.folder_watches(),
            vec![PathBuf::from("/tmp/ardia-other")]
        );
        follow("w1", None, host.as_ref());
        assert!(host.folder_watches().is_empty());
        assert!(watching("w1").is_none());
    }

    #[test]
    fn closing_a_window_stops_its_watch() {
        let host = mock();
        follow("gone", Some(Path::new("/tmp/ardia-folder")), host.as_ref());
        prune(&BrowserState::default(), host.as_ref());
        assert!(host.folder_watches().is_empty());
        assert_eq!(kept_for("gone"), vec![("library::folder::FOLLOWS", 0)]);
        follow(
            "closing",
            Some(Path::new("/tmp/ardia-folder")),
            host.as_ref(),
        );
        forget_window("closing", host.as_ref());
        assert!(host.folder_watches().is_empty());
    }

    #[test]
    fn a_missing_folder_hides_its_files_and_names_itself() {
        let shown = Shown {
            folder: Some(PathBuf::from("/tmp/ardia-folder")),
            listing: Some(Arc::new(listing(FolderStatus::Missing))),
        };
        assert_eq!(shown.missing_folder(), Some(Path::new("/tmp/ardia-folder")));
        assert!(shown.files().is_empty());
        let fine = Shown {
            folder: Some(PathBuf::from("/tmp/ardia-folder")),
            listing: Some(Arc::new(listing(FolderStatus::Ok))),
        };
        assert_eq!(fine.files().len(), 1);
        assert!(fine.missing_folder().is_none());
    }

    #[test]
    fn every_problem_reads_short_and_only_fixable_ones_offer_a_button() {
        assert!(problem(FolderStatus::Ok).is_none());
        let denied = problem(FolderStatus::Denied).expect("denied");
        assert_eq!(denied.title, "Can\u{2019}t Open Downloads Folder");
        assert_eq!(denied.action.map(|a| a.0), Some("Open System Settings"));
        let missing = problem(FolderStatus::Missing).expect("missing");
        assert_eq!(missing.action.map(|a| a.0), Some("Open Settings"));
        let unavailable = problem(FolderStatus::Unavailable).expect("unavailable");
        assert!(unavailable.action.is_none());
    }
}
