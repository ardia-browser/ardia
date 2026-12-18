use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_state::ProfileId;
use gpui::{Image, RenderImage};

use crate::host::UiHost;

pub const KEPT: usize = 512;
pub const FRESH_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconKind {
    File,
    Page,
}

struct Kept<T> {
    kind: IconKind,
    scope: Box<str>,
    name: Box<str>,
    size: u32,
    image: Arc<T>,
    at: Instant,
}

pub struct IconCache<T = Image> {
    kept: HashMap<u64, Kept<T>>,
    any_size: HashMap<u64, Arc<T>>,
}

impl<T> Default for IconCache<T> {
    fn default() -> Self {
        IconCache {
            kept: HashMap::new(),
            any_size: HashMap::new(),
        }
    }
}

fn sizeless_key(kind: IconKind, scope: &str, name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    kind.hash(&mut hasher);
    scope.hash(&mut hasher);
    name.hash(&mut hasher);
    hasher.finish()
}

fn key_of(kind: IconKind, scope: &str, name: &str, size: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    kind.hash(&mut hasher);
    scope.hash(&mut hasher);
    name.hash(&mut hasher);
    size.hash(&mut hasher);
    hasher.finish()
}

impl<T> IconCache<T> {
    pub fn look(
        &self,
        kind: IconKind,
        scope: &str,
        name: &str,
        size: u32,
        now: Instant,
    ) -> Option<Arc<T>> {
        let kept = self.kept.get(&key_of(kind, scope, name, size))?;
        let same =
            kept.kind == kind && kept.size == size && &*kept.scope == scope && &*kept.name == name;
        let fresh = now.saturating_duration_since(kept.at) < FRESH_FOR;
        (same && fresh).then(|| Arc::clone(&kept.image))
    }

    pub fn at_any_size(&self, kind: IconKind, scope: &str, name: &str) -> Option<Arc<T>> {
        self.any_size
            .get(&sizeless_key(kind, scope, name))
            .map(Arc::clone)
    }

    pub fn keep(
        &mut self,
        kind: IconKind,
        scope: &str,
        name: &str,
        size: u32,
        image: Arc<T>,
        now: Instant,
    ) {
        if self.kept.len() >= KEPT {
            self.kept
                .retain(|_, kept| now.saturating_duration_since(kept.at) < FRESH_FOR);
            if self.kept.len() >= KEPT {
                self.kept.clear();
            }
        }
        if self.any_size.len() >= KEPT {
            self.any_size.clear();
        }
        self.any_size
            .insert(sizeless_key(kind, scope, name), Arc::clone(&image));
        self.kept.insert(
            key_of(kind, scope, name, size),
            Kept {
                kind,
                scope: scope.into(),
                name: name.into(),
                size,
                image,
                at: now,
            },
        );
    }

    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub fn clear(&mut self) {
        self.kept.clear();
        self.any_size.clear();
    }
}

thread_local! {
    static FILE_ICONS: RefCell<IconCache<Image>> = RefCell::new(IconCache::default());
    static PAGE_ICONS: RefCell<IconCache<RenderImage>> = RefCell::new(IconCache::default());
}

trait Cached: Sized + 'static {
    fn icons() -> &'static std::thread::LocalKey<RefCell<IconCache<Self>>>;
}

impl Cached for Image {
    fn icons() -> &'static std::thread::LocalKey<RefCell<IconCache<Self>>> {
        &FILE_ICONS
    }
}

impl Cached for RenderImage {
    fn icons() -> &'static std::thread::LocalKey<RefCell<IconCache<Self>>> {
        &PAGE_ICONS
    }
}

fn cached<T: Cached>(
    kind: IconKind,
    scope: &str,
    name: &str,
    size: u32,
    ask: impl FnOnce() -> Option<Arc<T>>,
) -> Option<Arc<T>> {
    let now = crate::sidebar::motion_clock::now();
    if let Some(image) = T::icons().with(|cell| cell.borrow().look(kind, scope, name, size, now)) {
        return Some(image);
    }
    let Some(image) = ask() else {
        return T::icons().with(|cell| cell.borrow().at_any_size(kind, scope, name));
    };
    T::icons().with(|cell| {
        cell.borrow_mut()
            .keep(kind, scope, name, size, Arc::clone(&image), now)
    });
    Some(image)
}

pub fn file_icon(host: &dyn UiHost, path: &str, side: f32) -> Option<Arc<Image>> {
    cached(IconKind::File, "", path, side.to_bits(), || {
        host.file_icon(path, side)
    })
}

pub fn page_favicon(host: &dyn UiHost, profile: &ProfileId, url: &str) -> Option<Arc<RenderImage>> {
    cached(IconKind::Page, profile.as_str(), url, 0, || {
        host.page_favicon(profile, url)
    })
}

pub fn forget_all() {
    FILE_ICONS.with(|cell| cell.borrow_mut().clear());
    PAGE_ICONS.with(|cell| cell.borrow_mut().clear());
}

#[cfg(test)]
pub fn kept() -> usize {
    FILE_ICONS.with(|cell| cell.borrow().len()) + PAGE_ICONS.with(|cell| cell.borrow().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Arc<Image> {
        Arc::new(Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]))
    }

    #[test]
    fn a_kept_icon_is_found_without_asking_again() {
        let now = Instant::now();
        let mut cache = IconCache::default();
        let icon = image();
        cache.keep(IconKind::File, "", "/a.png", 22, Arc::clone(&icon), now);
        let found = cache.look(
            IconKind::File,
            "",
            "/a.png",
            22,
            now + Duration::from_secs(1),
        );
        assert!(found.is_some_and(|found| Arc::ptr_eq(&found, &icon)));
    }

    #[test]
    fn an_icon_kept_at_one_size_stands_in_while_another_size_is_drawn() {
        let now = Instant::now();
        let mut cache = IconCache::default();
        let small = image();
        cache.keep(IconKind::File, "", "/a.png", 22, Arc::clone(&small), now);
        assert!(cache.look(IconKind::File, "", "/a.png", 64, now).is_none());
        let stand_in = cache.at_any_size(IconKind::File, "", "/a.png");
        assert!(stand_in.is_some_and(|found| Arc::ptr_eq(&found, &small)));
        assert!(cache.at_any_size(IconKind::File, "", "/b.png").is_none());
        assert!(cache.at_any_size(IconKind::Page, "", "/a.png").is_none());
        cache.clear();
        assert!(cache.at_any_size(IconKind::File, "", "/a.png").is_none());
    }

    #[test]
    fn another_size_profile_or_kind_is_a_different_icon() {
        let now = Instant::now();
        let mut cache = IconCache::default();
        cache.keep(IconKind::Page, "p1", "https://a.test/", 0, image(), now);
        assert!(
            cache
                .look(IconKind::Page, "p2", "https://a.test/", 0, now)
                .is_none()
        );
        assert!(
            cache
                .look(IconKind::File, "p1", "https://a.test/", 0, now)
                .is_none()
        );
        assert!(
            cache
                .look(IconKind::Page, "p1", "https://a.test/", 1, now)
                .is_none()
        );
    }

    #[test]
    fn an_icon_is_asked_for_again_once_it_is_stale() {
        let now = Instant::now();
        let mut cache = IconCache::default();
        cache.keep(IconKind::File, "", "/a.png", 22, image(), now);
        assert!(
            cache
                .look(IconKind::File, "", "/a.png", 22, now + FRESH_FOR)
                .is_none()
        );
    }

    #[test]
    fn the_cache_never_grows_past_its_bound() {
        let now = Instant::now();
        let mut cache = IconCache::default();
        let icon = image();
        for at in 0..KEPT * 3 {
            cache.keep(
                IconKind::File,
                "",
                &format!("/file-{at}.png"),
                22,
                Arc::clone(&icon),
                now,
            );
            assert!(cache.len() <= KEPT);
        }
    }

    #[test]
    fn a_missing_icon_is_not_kept_so_it_is_asked_for_next_frame() {
        forget_all();
        let asked = std::cell::Cell::new(0);
        for _ in 0..3 {
            let found = cached::<Image>(IconKind::File, "", "/missing.png", 22, || {
                asked.set(asked.get() + 1);
                None
            });
            assert!(found.is_none());
        }
        assert_eq!(asked.get(), 3);
        assert_eq!(kept(), 0);
    }

    #[test]
    fn a_found_icon_is_asked_for_once_per_freshness_window() {
        forget_all();
        let asked = std::cell::Cell::new(0);
        let icon = image();
        for _ in 0..5 {
            let found = cached(IconKind::File, "", "/once.png", 22, || {
                asked.set(asked.get() + 1);
                Some(Arc::clone(&icon))
            });
            assert!(found.is_some());
        }
        assert_eq!(asked.get(), 1);
        forget_all();
    }
}
