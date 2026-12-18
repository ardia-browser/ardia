use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_state::DownloadId;
use ardia_state::ProfileId;
use ardia_state::downloads::{Download, DownloadState};
use ardia_state::history::HistoryEntry;

use crate::host::{FileMediaKind, FolderFile};
use crate::library::format::extension_of;
use crate::library::model::{ItemKey, MediaKind};
use crate::pages::history_model::{query_words, search_text};

const IMAGE_EXTENSIONS: [&str; 14] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg",
    "ico", "jxl",
];
const VIDEO_EXTENSIONS: [&str; 12] = [
    "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg", "3gp", "ogv", "flv",
];
const AUDIO_EXTENSIONS: [&str; 15] = [
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "aif", "aiff", "wma", "mid", "midi",
    "caf", "alac",
];
const OPAQUE_MIME_TYPES: [&str; 6] = [
    "",
    "application/octet-stream",
    "binary/octet-stream",
    "application/unknown",
    "application/x-download",
    "application/force-download",
];

pub fn media_kind_of_extension(extension: &str) -> Option<MediaKind> {
    let lower = extension.to_ascii_lowercase();
    let lower = lower.as_str();
    if IMAGE_EXTENSIONS.contains(&lower) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&lower) {
        Some(MediaKind::Video)
    } else if AUDIO_EXTENSIONS.contains(&lower) {
        Some(MediaKind::Audio)
    } else {
        None
    }
}

pub fn media_type_of(download: &Download) -> Option<MediaKind> {
    let mime = download.mime_type.trim().to_ascii_lowercase();
    match mime.split('/').next() {
        Some("image") if mime.contains('/') => return Some(MediaKind::Image),
        Some("video") if mime.contains('/') => return Some(MediaKind::Video),
        Some("audio") if mime.contains('/') => return Some(MediaKind::Audio),
        _ => {}
    }
    if !OPAQUE_MIME_TYPES.contains(&mime.as_str()) {
        return None;
    }
    let named = if download.filename.is_empty() {
        download.path.as_str()
    } else {
        download.filename.as_str()
    };
    media_kind_of_extension(extension_of(named))
}

pub fn media_kind_of_file(kind: FileMediaKind) -> MediaKind {
    match kind {
        FileMediaKind::Image => MediaKind::Image,
        FileMediaKind::Video => MediaKind::Video,
        FileMediaKind::Audio => MediaKind::Audio,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MediaSource {
    Download(Box<Download>),
    File(FolderFile),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaItem {
    pub key: ItemKey,
    pub media: MediaKind,
    pub at: Option<i64>,
    pub source: MediaSource,
    pub private: bool,
}

impl MediaItem {
    pub fn name(&self) -> &str {
        match &self.source {
            MediaSource::Download(download) => shown_filename(download),
            MediaSource::File(file) => &file.name,
        }
    }

    pub fn path(&self) -> &Path {
        match &self.source {
            MediaSource::Download(download) => Path::new(&download.path),
            MediaSource::File(file) => &file.path,
        }
    }

    pub fn size(&self) -> f64 {
        match &self.source {
            MediaSource::Download(download) if download.total > 0.0 => download.total,
            MediaSource::Download(download) => download.received,
            MediaSource::File(file) => file.size as f64,
        }
    }

    pub fn mime_type(&self) -> &str {
        match &self.source {
            MediaSource::Download(download) => &download.mime_type,
            MediaSource::File(file) => match file.kind {
                FileMediaKind::Image => "image/*",
                FileMediaKind::Video => "video/*",
                FileMediaKind::Audio => "audio/*",
            },
        }
    }

    fn search_fields(&self) -> (String, String) {
        match &self.source {
            MediaSource::Download(download) => download_search_fields(download),
            MediaSource::File(file) => (file.name.clone(), String::new()),
        }
    }
}

pub fn shown_filename(download: &Download) -> &str {
    if !download.filename.is_empty() {
        return &download.filename;
    }
    download
        .path
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(&download.url)
}

fn download_search_fields(download: &Download) -> (String, String) {
    let name = if download.filename.is_empty() {
        extension_of(&download.path).to_owned()
    } else {
        download.filename.clone()
    };
    (name, download.url.clone())
}

fn unique_by_id(downloads: &[Download]) -> impl Iterator<Item = &Download> {
    let mut seen: HashSet<&DownloadId> = HashSet::with_capacity(downloads.len());
    downloads
        .iter()
        .filter(move |download| seen.insert(&download.id))
}

fn start_ms(download: &Download) -> Option<i64> {
    download
        .start_time
        .filter(|start| start.is_finite())
        .map(|start| start as i64)
}

fn inside(path: &str, folder: &Path) -> bool {
    !path.is_empty() && Path::new(path).starts_with(folder)
}

pub struct MediaInputs<'a> {
    pub downloads: &'a [Download],
    pub files: &'a [FolderFile],
    pub kind: Option<MediaKind>,
    pub missing_folder: Option<&'a Path>,
}

pub fn media_items(inputs: MediaInputs<'_>) -> Vec<MediaItem> {
    let wanted = |media: MediaKind| inputs.kind.is_none_or(|kind| kind == media);
    let mut items = Vec::new();
    let mut downloaded: HashSet<PathBuf> = HashSet::new();
    let mut private_paths: HashSet<&str> = HashSet::new();
    for download in unique_by_id(inputs.downloads) {
        if download.off_the_record == Some(true) && !download.path.is_empty() {
            private_paths.insert(download.path.as_str());
        }
        if download.state != DownloadState::Finished {
            continue;
        }
        let Some(media) = media_type_of(download) else {
            continue;
        };
        if inputs
            .missing_folder
            .is_some_and(|folder| inside(&download.path, folder))
        {
            continue;
        }
        if !download.path.is_empty() {
            downloaded.insert(PathBuf::from(&download.path));
        }
        if wanted(media) {
            items.push(MediaItem {
                key: ItemKey::Download(download.id.as_str().to_owned()),
                media,
                at: start_ms(download),
                private: download.off_the_record == Some(true),
                source: MediaSource::Download(Box::new(download.clone())),
            });
        }
    }
    for file in inputs.files {
        let media = media_kind_of_file(file.kind);
        if !wanted(media) || !downloaded.insert(file.path.clone()) {
            continue;
        }
        let private = file
            .path
            .to_str()
            .is_some_and(|path| private_paths.contains(path));
        items.push(MediaItem {
            key: ItemKey::File(file.path.clone()),
            media,
            at: Some(file.added_ms),
            private,
            source: MediaSource::File(file.clone()),
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.at.unwrap_or(i64::MAX)));
    items
}

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadItem {
    pub key: ItemKey,
    pub at: Option<i64>,
    pub download: Download,
}

pub fn download_items(downloads: &[Download]) -> Vec<DownloadItem> {
    unique_by_id(downloads)
        .filter(|download| download.state != DownloadState::Cancelled)
        .map(|download| DownloadItem {
            key: ItemKey::Download(download.id.as_str().to_owned()),
            at: start_ms(download),
            download: download.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileItem {
    pub id: ProfileId,
    pub name: String,
    pub tab_count: usize,
    pub current: bool,
}

pub fn history_key(entry: &HistoryEntry) -> ItemKey {
    ItemKey::History(entry.url.clone())
}

pub trait Searchable {
    fn search_text(&self) -> String;
}

impl Searchable for MediaItem {
    fn search_text(&self) -> String {
        let (name, url) = self.search_fields();
        search_text(&[&name, &url])
    }
}

impl Searchable for DownloadItem {
    fn search_text(&self) -> String {
        let (name, url) = download_search_fields(&self.download);
        search_text(&[&name, &url])
    }
}

impl Searchable for HistoryEntry {
    fn search_text(&self) -> String {
        search_text(&[&self.title, &self.url])
    }
}

impl Searchable for ProfileItem {
    fn search_text(&self) -> String {
        search_text(&[&self.name])
    }
}

fn matches_all(text: &str, words: &[String]) -> bool {
    words.iter().all(|word| text.contains(word.as_str()))
}

pub fn search_items<T: Searchable + Clone>(items: &[T], query: &str) -> Vec<T> {
    let words = query_words(query);
    if words.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| matches_all(&item.search_text(), &words))
        .cloned()
        .collect()
}

#[derive(Clone, Debug)]
pub struct SearchIndex {
    texts: Arc<[String]>,
}

impl SearchIndex {
    pub fn of<T: Searchable>(items: &[T]) -> SearchIndex {
        SearchIndex {
            texts: items.iter().map(Searchable::search_text).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchMemo {
    query: String,
    positions: Option<Arc<[usize]>>,
    wider: Option<Arc<SearchMemo>>,
}

impl SearchMemo {
    pub fn positions(&self) -> Option<&[usize]> {
        self.positions.as_deref()
    }

    pub fn query(&self) -> &str {
        &self.query
    }
}

pub fn refined_search(
    memo: Option<&Arc<SearchMemo>>,
    index: &SearchIndex,
    query: &str,
) -> Arc<SearchMemo> {
    let words = query_words(query);
    let normal = words.join(" ");
    let mut base = memo.cloned();
    while let Some(wider) = base.clone() {
        if normal.starts_with(&wider.query) {
            break;
        }
        base = wider.wider.clone();
    }
    if let Some(found) = base.as_ref().filter(|found| found.query == normal) {
        return Arc::clone(found);
    }
    if words.is_empty() {
        return Arc::new(SearchMemo {
            query: normal,
            positions: None,
            wider: base,
        });
    }
    let from = base.as_ref().and_then(|found| found.positions.clone());
    let positions: Arc<[usize]> = match from {
        Some(from) => from
            .iter()
            .copied()
            .filter(|at| matches_all(&index.texts[*at], &words))
            .collect(),
        None => (0..index.texts.len())
            .filter(|at| matches_all(&index.texts[*at], &words))
            .collect(),
    };
    Arc::new(SearchMemo {
        query: normal,
        positions: Some(positions),
        wider: base,
    })
}

pub fn searched<T: Clone>(items: &[T], memo: &SearchMemo) -> Vec<T> {
    match memo.positions() {
        None => items.to_vec(),
        Some(positions) => positions
            .iter()
            .filter_map(|at| items.get(*at).cloned())
            .collect(),
    }
}

#[cfg(test)]
pub(crate) fn sample_download(id: &str) -> Download {
    Download {
        id: DownloadId::new(id),
        url: format!("https://dl.example/{id}"),
        filename: id.to_owned(),
        path: format!("/Users/me/Downloads/{id}"),
        state: DownloadState::Finished,
        paused: false,
        dangerous: None,
        failure_reason: None,
        received: 1.0,
        total: 1.0,
        speed: 0.0,
        mime_type: String::new(),
        profile: None,
        off_the_record: None,
        staging: None,
        start_time: Some(1.0),
        file: None,
        extra: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn download(id: &str, edit: impl FnOnce(&mut Download)) -> Download {
        let mut made = sample_download(id);
        edit(&mut made);
        made
    }

    fn mime(id: &str, mime_type: &str) -> Download {
        download(id, |d| d.mime_type = mime_type.into())
    }

    fn downloads() -> Vec<Download> {
        vec![
            mime("photo.png", "image/png"),
            mime("clip", "video/mp4"),
            mime("song", "audio/mpeg"),
            download("holiday.JPG", |_| {}),
            download("talk.mp4", |_| {}),
            download("podcast.mp3", |_| {}),
            mime("report.pdf", "application/pdf"),
            download("notes.txt", |_| {}),
            download("half.png", |d| {
                d.mime_type = "image/png".into();
                d.state = DownloadState::Downloading;
            }),
            download("broken.mov", |d| {
                d.mime_type = "video/quicktime".into();
                d.state = DownloadState::Failed;
            }),
            download("stopped.wav", |d| {
                d.mime_type = "audio/wav".into();
                d.state = DownloadState::Cancelled;
            }),
            mime("named-like-audio.mp3", "image/png"),
        ]
    }

    fn file(name: &str, kind: FileMediaKind, added: i64) -> FolderFile {
        FolderFile {
            path: PathBuf::from(format!("/Users/me/Downloads/{name}")),
            name: name.to_owned(),
            size: 10,
            added_ms: added,
            modified_ms: added,
            kind,
        }
    }

    fn media(
        downloads: &[Download],
        kind: Option<MediaKind>,
        files: &[FolderFile],
    ) -> Vec<MediaItem> {
        media_items(MediaInputs {
            downloads,
            files,
            kind,
            missing_folder: None,
        })
    }

    fn names(items: &[MediaItem]) -> Vec<String> {
        items.iter().map(|item| item.name().to_owned()).collect()
    }

    fn sorted(mut names: Vec<String>) -> Vec<String> {
        names.sort();
        names
    }

    #[test]
    fn media_shows_finished_pictures_videos_and_audio_by_mime_or_extension() {
        let all = downloads();
        assert_eq!(
            sorted(names(&media(&all, Some(MediaKind::Image), &[]))),
            ["holiday.JPG", "named-like-audio.mp3", "photo.png"]
        );
        assert_eq!(
            sorted(names(&media(&all, Some(MediaKind::Video), &[]))),
            ["clip", "talk.mp4"]
        );
        assert_eq!(
            sorted(names(&media(&all, Some(MediaKind::Audio), &[]))),
            ["podcast.mp3", "song"]
        );
        assert_eq!(media(&all, None, &[]).len(), 7);
        assert!(media(&[], None, &[]).is_empty());
    }

    #[test]
    fn the_folders_own_files_merge_newest_first_and_each_file_once() {
        let downloads = vec![
            download("photo.png", |d| {
                d.mime_type = "image/png".into();
                d.start_time = Some(300.0);
            }),
            download("talk.mp4", |d| d.start_time = Some(100.0)),
        ];
        let files = vec![
            file("screenshot.png", FileMediaKind::Image, 400),
            file("photo.png", FileMediaKind::Image, 299),
            file("voice.m4a", FileMediaKind::Audio, 200),
            file("movie.mov", FileMediaKind::Video, 50),
        ];
        let all = media(&downloads, None, &files);
        assert_eq!(
            names(&all),
            [
                "screenshot.png",
                "photo.png",
                "voice.m4a",
                "talk.mp4",
                "movie.mov"
            ]
        );
        assert_eq!(all[1].key, ItemKey::Download("photo.png".into()));
        assert_eq!(
            all[0].key,
            ItemKey::File(PathBuf::from("/Users/me/Downloads/screenshot.png"))
        );
        assert_eq!(
            names(&media(&downloads, Some(MediaKind::Audio), &files)),
            ["voice.m4a"]
        );
        assert_eq!(
            names(&media(&downloads, Some(MediaKind::Video), &files)),
            ["talk.mp4", "movie.mov"]
        );
        assert_eq!(names(&search_items(&all, "screenshot")), ["screenshot.png"]);
    }

    #[test]
    fn items_in_a_missing_folder_are_dropped() {
        let downloads = vec![
            mime("gone.png", "image/png"),
            download("kept.png", |d| {
                d.mime_type = "image/png".into();
                d.path = "/Volumes/Other/kept.png".into();
            }),
        ];
        let items = media_items(MediaInputs {
            downloads: &downloads,
            files: &[],
            kind: None,
            missing_folder: Some(Path::new("/Users/me/Downloads")),
        });
        assert_eq!(names(&items), ["kept.png"]);
    }

    #[test]
    fn a_folder_file_a_private_window_downloaded_stays_private() {
        let downloads = vec![download("private-photo.jpg", |d| {
            d.off_the_record = Some(true);
            d.state = DownloadState::Downloading;
        })];
        let files = vec![
            file("private-photo.jpg", FileMediaKind::Image, 5),
            file("plain.jpg", FileMediaKind::Image, 4),
        ];
        let items = media(&downloads, None, &files);
        assert!(items[0].private);
        assert!(!items[1].private);
    }

    #[test]
    fn downloads_lists_every_kind_except_cancelled_once_each() {
        let all = downloads();
        let items = download_items(&all);
        assert_eq!(items.len(), all.len() - 1);
        assert!(
            items
                .iter()
                .all(|item| item.download.state != DownloadState::Cancelled)
        );
        let held = download("held", |d| {
            d.path = String::new();
            d.state = DownloadState::Downloading;
            d.dangerous = Some(true);
        });
        let repeated = download_items(&[held, sample_download("a.zip"), sample_download("a.zip")]);
        let keys: Vec<ItemKey> = repeated.into_iter().map(|item| item.key).collect();
        assert_eq!(
            keys,
            [
                ItemKey::Download("held".into()),
                ItemKey::Download("a.zip".into())
            ]
        );
    }

    fn visit(url: &str, title: &str, last_visit: i64) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: title.into(),
            favicon: None,
            visits: 1,
            last_visit,
            visit_times: Vec::new(),
        }
    }

    fn history() -> Vec<HistoryEntry> {
        vec![
            visit(
                "https://github.com/ardia/ardia",
                "Ardia Browser Repository",
                3,
            ),
            visit("https://news.example.org/a", "Morning Headlines", 2),
            visit("https://cooking.example/pasta", "Fresh Pasta Recipes", 1),
        ]
    }

    fn urls(found: Vec<HistoryEntry>) -> Vec<String> {
        found.into_iter().map(|entry| entry.url).collect()
    }

    #[test]
    fn search_matches_titles_and_hosts_ignoring_case_and_spacing() {
        let items = history();
        let pasta = ["https://cooking.example/pasta"];
        assert_eq!(urls(search_items(&items, "PASTA")), pasta);
        assert_eq!(urls(search_items(&items, "  fresh   recipes ")), pasta);
        assert_eq!(urls(search_items(&items, "recipes fresh")), pasta);
        assert_eq!(
            urls(search_items(&items, "github")),
            ["https://github.com/ardia/ardia"]
        );
        assert_eq!(
            urls(search_items(&items, "news.example")),
            ["https://news.example.org/a"]
        );
        assert!(search_items(&items, "pasta headlines").is_empty());
        assert!(search_items(&items, "zzzz").is_empty());
        assert_eq!(search_items(&items, "   ").len(), 3);
        let all = downloads();
        assert_eq!(
            names(&search_items(&media(&all, None, &[]), "HOLIDAY")),
            ["holiday.JPG"]
        );
        let found: Vec<ItemKey> = search_items(&download_items(&all), "report")
            .into_iter()
            .map(|item| item.key)
            .collect();
        assert_eq!(found, [ItemKey::Download("report.pdf".into())]);
    }

    #[test]
    fn a_refined_search_narrows_as_you_type_and_reuses_wider_results() {
        let items: Vec<HistoryEntry> = (0..2000)
            .map(|at| {
                visit(
                    &format!("https://site{}.example/{at}", at % 37),
                    &format!("Page {at} topic {}", at % 11),
                    1_000_000 - at,
                )
            })
            .collect();
        let index = SearchIndex::of(&items);
        let mut memo = refined_search(None, &index, "");
        assert_eq!(searched(&items, &memo).len(), items.len());
        let mut typed = Vec::new();
        for query in ["t", "to", "top", "topic", "topic 1", "topic 10"] {
            memo = refined_search(Some(&memo), &index, query);
            typed.push(Arc::clone(&memo));
            assert_eq!(
                searched(&items, &memo),
                search_items(&items, query),
                "{query}"
            );
        }
        for earlier in typed.iter().rev().skip(1) {
            memo = refined_search(Some(&memo), &index, earlier.query());
            assert!(Arc::ptr_eq(&memo, earlier), "back to {}", earlier.query());
        }
        let sibling = refined_search(Some(&typed[5]), &index, "topic 2");
        assert_eq!(searched(&items, &sibling), search_items(&items, "topic 2"));
    }

    #[test]
    fn a_hundred_thousand_entries_search_finds_every_match() {
        let items: Vec<HistoryEntry> = (0..100_000)
            .map(|at| {
                visit(
                    &format!("https://site{}.example/page/{at}", at % 997),
                    &format!("Page {at} about topic {}", at % 53),
                    at,
                )
            })
            .collect();
        let index = SearchIndex::of(&items);
        let memo = refined_search(None, &index, "topic 52");
        let found = searched(&items, &memo);
        assert!(found.len() >= 100_000 / 53);
        assert!(
            found
                .iter()
                .all(|entry| format!("{} {}", entry.title, entry.url).contains("52"))
        );
    }
}
