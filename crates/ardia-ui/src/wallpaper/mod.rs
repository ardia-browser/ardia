mod model;
pub(crate) mod paint;
pub(crate) mod photo;
mod storage;

use std::sync::Arc;

use ardia_state::ProfileId;
use chrono::{Local, TimeZone};
use gpui::{App, AppContext, Image, PathPromptOptions, Window};

use crate::host::UiHost;
pub(crate) use model::{Backdrop, Frame, Mode, Preferences, scene};
use model::{Picture, Selection, morning_on};
pub use storage::Wallpapers;

#[derive(Default)]
struct Entry {
    selection: Selection,
    revision: Arc<()>,
    picker: Arc<()>,
    loading: bool,
    error: Option<&'static str>,
    cached: Option<Backdrop>,
}

#[derive(Default)]
struct Gallery {
    scenes: Option<[Picture; 2]>,
    scheduled: bool,
}

impl gpui::Global for Gallery {}

fn gallery(cx: &mut App, daily: bool) -> bool {
    if !cx.has_global::<Gallery>() {
        cx.set_global(Gallery::default());
        let work = cx.background_spawn(async {
            Some([
                Picture::sample(scene(false)).ok()?,
                Picture::sample(scene(true)).ok()?,
            ])
        });
        cx.spawn(async move |cx| {
            let scenes = work.await;
            cx.update(|cx| {
                cx.global_mut::<Gallery>().scenes = scenes;
                cx.refresh_windows();
            });
        })
        .detach();
    }
    if !daily {
        return false;
    }
    const RETRY_MISSING_MIDNIGHT: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    let now = Local::now();
    let today = now.date_naive();
    if !cx.global::<Gallery>().scheduled {
        cx.global_mut::<Gallery>().scheduled = true;
        let delay = today
            .succ_opt()
            .and_then(|tomorrow| tomorrow.and_hms_opt(0, 0, 0))
            .and_then(|midnight| Local.from_local_datetime(&midnight).earliest())
            .and_then(|next| (next - now).to_std().ok())
            .unwrap_or(RETRY_MISSING_MIDNIGHT);
        let timer = cx.background_executor().timer(delay);
        cx.spawn(async move |cx| {
            timer.await;
            cx.update(|cx| {
                cx.global_mut::<Gallery>().scheduled = false;
                cx.refresh_windows();
            });
        })
        .detach();
    }
    morning_on(today)
}

#[derive(Clone, Default)]
pub(crate) struct Panel {
    pub prefs: Preferences,
    pub photo: Option<Arc<Image>>,
    pub backdrop: Option<Backdrop>,
    pub error: Option<&'static str>,
    pub loading: bool,
}

pub(crate) fn panel(host: &Arc<dyn UiHost>, profile: &ProfileId, cx: &mut App) -> Panel {
    if profile.is_incognito() {
        return Panel::default();
    }
    let store = host.wallpapers();
    let mut entries = store.entries.lock();
    let entry = entries.entry(profile.clone()).or_insert_with(|| {
        let entry = Entry {
            loading: store.persistent(),
            ..Entry::default()
        };
        if entry.loading {
            let profile = profile.clone();
            let store = store.clone();
            let revision = entry.revision.clone();
            let work = cx.background_spawn(async move {
                let loaded = store.load(&profile);
                if let Some(entry) = store.entries.lock().get_mut(&profile)
                    && Arc::ptr_eq(&entry.revision, &revision)
                {
                    entry.loading = false;
                    match loaded {
                        Ok(selection) => entry.selection = selection,
                        Err(_) => entry.error = Some("Couldn’t load the saved background."),
                    }
                }
            });
            cx.spawn(async move |cx| {
                work.await;
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
        entry
    });
    let prefs = entry.selection.prefs;
    if prefs.mode != Mode::Default && (entry.cached.is_none() || prefs.mode == Mode::Daily) {
        let morning = matches!(prefs.mode, Mode::Dawn | Mode::Morning | Mode::Daily)
            && gallery(cx, prefs.mode == Mode::Daily);
        let scenes = cx.try_global::<Gallery>().and_then(|g| g.scenes.as_ref());
        entry.cached = entry.selection.backdrop(scenes, morning);
    }
    Panel {
        prefs,
        photo: entry
            .selection
            .photo
            .as_ref()
            .map(|picture| picture.image.clone()),
        backdrop: entry.cached.clone(),
        loading: entry.loading,
        error: entry.error,
    }
}

pub(crate) fn current(
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    cx: &mut App,
) -> Option<Backdrop> {
    panel(host, profile, cx).backdrop
}

fn edit(
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    cx: &mut App,
    apply: impl FnOnce(&mut Selection),
) {
    if profile.is_incognito()
        || !host
            .store()
            .read(|state| state.profile(profile.as_str()).is_some())
    {
        return;
    }
    let store = host.wallpapers().clone();
    let revision = {
        let mut entries = store.entries.lock();
        let Some(entry) = entries.get_mut(profile).filter(|entry| !entry.loading) else {
            return;
        };
        apply(&mut entry.selection);
        entry
            .selection
            .prefs
            .normalize(entry.selection.photo.is_some());
        entry.cached = None;
        entry.error = None;
        entry.picker = Arc::default();
        entry.revision = Arc::default();
        entry.revision.clone()
    };
    cx.refresh_windows();
    if store.persistent() {
        let profile = profile.clone();
        let write = store.begin_write();
        let work = cx.background_spawn(async move {
            let saved = store.save(&profile, &revision).is_ok();
            write.done(saved);
            if !saved
                && let Some(entry) = store.entries.lock().get_mut(&profile)
                && Arc::ptr_eq(&entry.revision, &revision)
            {
                entry.error = Some("Couldn’t save the background. Changes are temporary.");
                return true;
            }
            false
        });
        cx.spawn(async move |cx| {
            if work.await {
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }
}

pub(crate) fn change(
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    edit_prefs: impl FnOnce(&mut Preferences),
    cx: &mut App,
) {
    edit(host, profile, cx, |selection| {
        edit_prefs(&mut selection.prefs)
    });
}

pub(crate) fn remove_photo(host: &Arc<dyn UiHost>, profile: &ProfileId, cx: &mut App) {
    edit(host, profile, cx, |selection| selection.photo = None);
}

pub(crate) fn choose(
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    window: &mut Window,
    cx: &mut App,
) {
    let ticket = {
        let mut entries = host.wallpapers().entries.lock();
        let Some(entry) = entries.get_mut(profile).filter(|e| !e.loading) else {
            return;
        };
        entry.picker = Arc::default();
        Arc::downgrade(&entry.picker)
    };
    let profile = profile.clone();
    let host = host.clone();
    pick(window, cx, Picture::jpeg, move |result, _, cx| {
        if ticket.upgrade().is_none() {
            return;
        }
        match result {
            Ok(picture) => edit(&host, &profile, cx, |selection| {
                selection.photo = Some(picture);
                selection.prefs.mode = Mode::Custom;
                selection.prefs.set_frame(Frame::default());
            }),
            Err(_) => {
                if let Some(entry) = host.wallpapers().entries.lock().get_mut(&profile) {
                    entry.error = Some("Couldn’t open this image. Try a smaller JPEG or PNG.");
                }
                cx.refresh_windows();
            }
        }
    });
}

pub(crate) fn pick<T: Send + 'static>(
    window: &mut Window,
    cx: &mut App,
    transform: impl FnOnce(Vec<u8>) -> anyhow::Result<T> + Send + 'static,
    done: impl FnOnce(anyhow::Result<T>, &mut Window, &mut App) + 'static,
) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(crate::i18n::t("Choose image").into()),
    });
    window
        .spawn(cx, async move |cx| {
            let result = match crate::file_prompt::picked_path(paths).await {
                Ok(None) => return,
                Err(_) => Err(anyhow::anyhow!("Unable to open the image picker")),
                Ok(Some(path)) => {
                    cx.background_spawn(async move { photo::import(&path).and_then(transform) })
                        .await
                }
            };
            let _ = cx.update(|window, cx| done(result, window, cx));
        })
        .detach();
}

#[cfg(test)]
pub(crate) fn sample_photo(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("blue-sun.png");
    std::fs::write(&path, include_bytes!("../../assets/ntp-mark/blue-sun.png")).unwrap();
    path
}

#[cfg(test)]
mod tests;
