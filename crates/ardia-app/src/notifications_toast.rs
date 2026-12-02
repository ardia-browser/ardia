use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification,
    ToastNotificationManager, ToastNotifier,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
    StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KF_FLAG_CREATE, PropertiesSystem::IPropertyStore,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{BSTR, HSTRING, IInspectable, Interface as _, h};

use crate::counted;

use super::{
    IconPosted, NotificationResponse, Notifier, PostDone, PostReport, Responder, RichNotification,
};

pub const APP_ID: &str = "Ardia.Browser";
pub const MAX_TITLE_BYTES: usize = 1024;
pub const MAX_BODY_BYTES: usize = 4096;

pub fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

pub fn shown_body(note: &RichNotification) -> String {
    let body = match note.subtitle.as_deref().filter(|s| !s.is_empty()) {
        Some(subtitle) if note.body.is_empty() => subtitle.to_owned(),
        Some(subtitle) => format!("{subtitle}\n{}", note.body),
        None => note.body.clone(),
    };
    cut(&body, MAX_BODY_BYTES)
}

const GROUP: &HSTRING = h!("ardia");
const MAX_PENDING: usize = 16;
const MAX_ACTIVE: usize = 64;
const ICON_LIFETIME: Duration = Duration::from_secs(24 * 3600);
fn tag(id: &str) -> HSTRING {
    let hex = format!("{:x}", Sha256::digest(id.as_bytes()));
    hex[..64].into()
}

fn xml_text(text: &str) -> HSTRING {
    text.chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
        .collect::<String>()
        .into()
}

fn document(note: &RichNotification, icon: Option<&str>) -> windows::core::Result<XmlDocument> {
    let doc = XmlDocument::new()?;
    let toast = doc.CreateElement(h!("toast"))?;
    doc.AppendChild(&toast)?;
    let visual = doc.CreateElement(h!("visual"))?;
    toast.AppendChild(&visual)?;
    let binding = doc.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    visual.AppendChild(&binding)?;
    for text in [cut(&note.title, MAX_TITLE_BYTES), shown_body(note)] {
        let element = doc.CreateElement(h!("text"))?;
        element.SetInnerText(&xml_text(&text))?;
        binding.AppendChild(&element)?;
    }
    if let Some(icon) = icon {
        let image = doc.CreateElement(h!("image"))?;
        image.SetAttribute(h!("placement"), h!("appLogoOverride"))?;
        image.SetAttribute(h!("src"), &icon.into())?;
        binding.AppendChild(&image)?;
    }
    if note.silent {
        let audio = doc.CreateElement(h!("audio"))?;
        audio.SetAttribute(h!("silent"), h!("true"))?;
        toast.AppendChild(&audio)?;
    }
    Ok(doc)
}

fn programs_folder() -> windows::core::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_CREATE, None)?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(folder.as_wide()));
        CoTaskMemFree(Some(folder.0.cast()));
        Ok(path)
    }
}

fn shortcut_identity(path: &Path) -> windows::core::Result<BSTR> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        let identity = link
            .cast::<IPropertyStore>()?
            .GetValue(&PKEY_AppUserModel_ID)?;
        BSTR::try_from(&identity)
    }
}

fn save_shortcut(path: &Path, executable: &Path, app_id: &str) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(executable.as_os_str()))?;
        let properties = link.cast::<IPropertyStore>()?;
        let mut identity = PROPVARIANT::default();
        PropVariantChangeType(
            &mut identity,
            &PROPVARIANT::from(app_id),
            PVCHF_DEFAULT,
            VT_LPWSTR,
        )?;
        properties.SetValue(&PKEY_AppUserModel_ID, &identity)?;
        properties.Commit()?;
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(path.as_os_str()), true)
    }
}

fn ensure_shortcut(folder: &Path, executable: &Path) -> windows::core::Result<()> {
    let primary = folder.join("Ardia.lnk");
    let path = if primary.exists() {
        if shortcut_identity(&primary).is_ok_and(|id| id == APP_ID) {
            return Ok(());
        }
        folder.join("Ardia Notifications.lnk")
    } else {
        primary
    };
    if shortcut_identity(&path).is_ok_and(|id| id == APP_ID) {
        return Ok(());
    }
    save_shortcut(&path, executable, APP_ID)
}

fn notifier() -> anyhow::Result<ToastNotifier> {
    let key = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
    key.set_string("DisplayName", "Ardia")?;
    ensure_shortcut(&programs_folder()?, &std::env::current_exe()?)?;
    Ok(ToastNotificationManager::CreateToastNotifierWithId(
        &APP_ID.into(),
    )?)
}

fn withdraw(id: &str) -> windows::core::Result<()> {
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&tag(id), GROUP, &APP_ID.into())
}

enum Job {
    Post(RichNotification, PostDone),
    Remove(Vec<String>),
    Finished {
        id: String,
        generation: u64,
        action: Option<&'static str>,
    },
    Stop,
}

struct Active {
    toast: ToastNotification,
    handlers: [i64; 3],
    id: String,
    generation: u64,
    info: Vec<(String, String)>,
    icon: Option<PathBuf>,
    posted: Instant,
}

impl Drop for Active {
    fn drop(&mut self) {
        let _ = self.toast.RemoveActivated(self.handlers[0]);
        let _ = self.toast.RemoveDismissed(self.handlers[1]);
        let _ = self.toast.RemoveFailed(self.handlers[2]);
        if let Some(path) = self.icon.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn show(
    notifier: &ToastNotifier,
    note: &RichNotification,
    generation: u64,
    jobs: &mpsc::Sender<counted::Counted<Job>>,
) -> windows::core::Result<Active> {
    let icon = note
        .icon
        .as_ref()
        .and_then(|path| url::Url::from_file_path(path).ok());
    let document = document(note, icon.as_ref().map(url::Url::as_str))?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.SetTag(&tag(&note.id))?;
    toast.SetGroup(GROUP)?;
    let finished = {
        let jobs = jobs.clone();
        let id = note.id.clone();
        move |action| {
            let _ = jobs.send(counted::Counted::new(Job::Finished {
                id: id.clone(),
                generation,
                action,
            }));
            Ok(())
        }
    };
    let activated = finished.clone();
    let dismissed = finished.clone();
    let dismissible = note.dismissible;
    let mut active = Active {
        handlers: [0; 3],
        toast,
        id: note.id.clone(),
        generation,
        info: note.info.clone(),
        icon: None,
        posted: Instant::now(),
    };
    active.handlers[0] = active.toast.Activated(&TypedEventHandler::<
        ToastNotification,
        IInspectable,
    >::new(move |_, _| {
        activated(Some("click"))
    }))?;
    active.handlers[1] = active.toast.Dismissed(&TypedEventHandler::<
        ToastNotification,
        ToastDismissedEventArgs,
    >::new(move |_, args| {
        let action = (dismissible
            && args.as_ref().and_then(|a| a.Reason().ok())
                == Some(ToastDismissalReason::UserCanceled))
        .then_some("close");
        dismissed(action)
    }))?;
    active.handlers[2] = active.toast.Failed(&TypedEventHandler::<
        ToastNotification,
        ToastFailedEventArgs,
    >::new(move |_, _| finished(None)))?;
    notifier.Show(&active.toast)?;
    if icon.is_some() {
        active.icon.clone_from(&note.icon);
    }
    Ok(active)
}

fn worker(
    inbox: mpsc::Receiver<counted::Counted<Job>>,
    jobs: mpsc::Sender<counted::Counted<Job>>,
    pending: Arc<AtomicUsize>,
    responder: Option<Responder>,
) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut notifier_handle = None;
    let mut active = VecDeque::<Active>::new();
    let mut generation = 0u64;
    loop {
        while active
            .front()
            .is_some_and(|item| item.posted.elapsed() >= ICON_LIFETIME)
        {
            if let Some(oldest) = active.pop_front() {
                let _ = withdraw(&oldest.id);
            }
        }
        let job = match inbox.recv_timeout(Duration::from_secs(60)) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        };
        let _counting = job.enter();
        match job.into_inner() {
            Job::Post(note, done) => {
                pending.fetch_sub(1, Ordering::Relaxed);
                generation += 1;
                let result = (|| -> anyhow::Result<Active> {
                    initialized.clone()?;
                    if notifier_handle.is_none() {
                        notifier_handle = Some(notifier()?);
                    }
                    Ok(show(
                        notifier_handle.as_ref().unwrap(),
                        &note,
                        generation,
                        &jobs,
                    )?)
                })();
                match result {
                    Ok(posted) => {
                        active.retain(|old| old.id != posted.id);
                        let icon = if posted.icon.is_some() {
                            IconPosted::Attached
                        } else if note.icon.is_some() {
                            IconPosted::Rejected(None)
                        } else {
                            IconPosted::None
                        };
                        active.push_back(posted);
                        if active.len() > MAX_ACTIVE
                            && let Some(oldest) = active.pop_front()
                        {
                            let _ = withdraw(&oldest.id);
                        }
                        done(PostReport {
                            icon,
                            ..PostReport::default()
                        });
                    }
                    Err(problem) => {
                        log::warn!("[notifications] a toast wasn't shown: {problem}");
                        done(PostReport {
                            failed: true,
                            ..PostReport::default()
                        });
                    }
                }
            }
            Job::Remove(ids) => {
                for id in ids {
                    if let Err(problem) = withdraw(&id) {
                        log::warn!("[notifications] a toast wasn't removed: {problem}");
                    }
                    active.retain(|old| old.id != id);
                }
            }
            Job::Finished {
                id,
                generation,
                action,
            } => {
                let Some(at) = active
                    .iter()
                    .position(|old| old.id == id && old.generation == generation)
                else {
                    continue;
                };
                let Some(posted) = active.remove(at) else {
                    continue;
                };
                if let (Some(action), Some(answer)) = (action, &responder) {
                    answer(NotificationResponse {
                        id,
                        action: action.into(),
                        activation_token: None,
                        info: posted.info.clone(),
                    });
                }
            }
            Job::Stop => break,
        }
    }
    for item in active {
        let _ = withdraw(&item.id);
    }
    drop(notifier_handle);
    if initialized.is_ok() {
        unsafe { RoUninitialize() };
    }
}

#[derive(Default)]
pub struct DesktopNotifications {
    jobs: Mutex<Option<mpsc::Sender<counted::Counted<Job>>>>,
    pending: Arc<AtomicUsize>,
    responder: Option<Responder>,
}

impl Drop for DesktopNotifications {
    fn drop(&mut self) {
        if let Some(jobs) = self.jobs.get_mut() {
            let _ = jobs.send(counted::Counted::new(Job::Stop));
        }
    }
}

impl DesktopNotifications {
    pub(super) fn answering(responder: Option<Responder>) -> Self {
        Self {
            jobs: Mutex::new(None),
            pending: Arc::default(),
            responder,
        }
    }

    fn sender(&self) -> std::io::Result<mpsc::Sender<counted::Counted<Job>>> {
        let mut jobs = self.jobs.lock();
        if let Some(jobs) = jobs.as_ref() {
            return Ok(jobs.clone());
        }
        let (send, receive) = mpsc::channel();
        let responses = send.clone();
        let pending = self.pending.clone();
        let responder = self.responder.clone();
        crate::counted::thread_under("ardia-toast-worker", crate::counted::token(), move || {
            worker(receive, responses, pending, responder)
        })?;
        *jobs = Some(send.clone());
        Ok(send)
    }
}

impl Notifier for DesktopNotifications {
    fn post(&self, id: &str, title: &str, body: &str) {
        self.post_rich(&RichNotification {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            ..RichNotification::default()
        });
    }

    fn post_rich(&self, note: &RichNotification) {
        self.post_rich_reporting(note, Box::new(|_| {}));
    }

    fn post_rich_reporting(&self, note: &RichNotification, done: PostDone) {
        let failed = PostReport {
            failed: true,
            ..PostReport::default()
        };
        let Ok(jobs) = self.sender() else {
            done(failed);
            return;
        };
        if self
            .pending
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < MAX_PENDING).then_some(n + 1)
            })
            .is_err()
        {
            done(failed);
            return;
        }
        let job = counted::Counted::new(Job::Post(note.clone(), done));
        if let Err(mpsc::SendError(job)) = jobs.send(job) {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            job.run(|job| {
                if let Job::Post(_, done) = job {
                    done(failed);
                }
            });
        }
    }

    fn remove(&self, ids: &[String]) {
        if let Some(jobs) = self.jobs.lock().as_ref() {
            let _ = jobs.send(counted::Counted::new(Job::Remove(ids.to_vec())));
        }
    }

    fn app_active(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_tags_are_stable_and_distinguish_notifications() {
        let id = "界".repeat(100);
        assert_eq!(tag(&id).len(), 64);
        assert_eq!(tag(&id), tag(&id.clone()));
        assert_ne!(tag(&id), tag("another"));
    }

    #[test]
    fn a_clean_start_menu_gets_an_ardia_app_id_without_replacing_other_shortcuts() {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.unwrap();
        let folder = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let primary = folder.path().join("Ardia.lnk");
        save_shortcut(&primary, &exe, "Ardia.Other").unwrap();
        ensure_shortcut(folder.path(), &exe).unwrap();
        assert_eq!(
            shortcut_identity(&primary).unwrap().to_string(),
            "Ardia.Other"
        );
        let fallback = folder.path().join("Ardia Notifications.lnk");
        assert_eq!(shortcut_identity(&fallback).unwrap().to_string(), APP_ID);
        std::fs::remove_file(&primary).unwrap();
        ensure_shortcut(folder.path(), &exe).unwrap();
        assert_eq!(shortcut_identity(&primary).unwrap().to_string(), APP_ID);
        unsafe { RoUninitialize() };
    }

    #[test]
    fn posting_and_removing_are_queued_for_the_worker() {
        let desktop = DesktopNotifications::default();
        let (send, receive) = mpsc::channel();
        *desktop.jobs.lock() = Some(send);
        desktop.post("web:one", "One", "body");
        desktop.remove(&["web:one".into()]);
        let Job::Post(note, _) = receive.try_recv().unwrap().into_inner() else {
            panic!("expected a queued post");
        };
        assert_eq!(note.id, "web:one");
        assert!(
            matches!(receive.try_recv().unwrap().into_inner(), Job::Remove(ids) if ids == ["web:one"])
        );
    }

    #[test]
    fn toast_xml_contains_safe_text_site_icon_and_silence() {
        let setup = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        setup.unwrap();
        let note = RichNotification {
            title: "a\0<&".into(),
            subtitle: Some("Site".into()),
            body: "b".into(),
            silent: true,
            ..RichNotification::default()
        };
        let xml = document(&note, Some("file:///C:/site%20icon.png"))
            .unwrap()
            .GetXml()
            .unwrap()
            .to_string();
        assert!(xml.contains("a&lt;&amp;"));
        assert!(xml.contains("Site\nb"));
        assert!(xml.contains("appLogoOverride"));
        assert!(xml.contains("file:///C:/site%20icon.png"));
        assert!(xml.contains("silent=\"true\""));
        unsafe { RoUninitialize() };
    }
}
