use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send};
use objc2_foundation::{NSError, NSString, NSURL, NSUUID};
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionContext, WKWebExtensionContextPermissionStatus,
    WKWebExtensionController, WKWebExtensionControllerConfiguration, WKWebExtensionMatchPattern,
    WKWebExtensionTab, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

use crate::counted::{main_queue, token};
use crate::web_extensions::{WebExtension, change};

const RELOAD_GAP: Duration = Duration::from_millis(50);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ArdiaWebExtensionTab"]
    #[ivars = Weak<WKWebView>]
    struct ExtensionTab;

    unsafe impl NSObjectProtocol for ExtensionTab {}

    unsafe impl WKWebExtensionTab for ExtensionTab {
        #[unsafe(method_id(webViewForWebExtensionContext:))]
        fn web_view(&self, _context: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
            self.ivars().load()
        }
    }
);

struct Loaded {
    extension: WebExtension,
    context: Option<Retained<WKWebExtensionContext>>,
}

#[derive(Default)]
struct Host {
    controller: Option<Retained<WKWebExtensionController>>,
    wanted: Vec<WebExtension>,
    loaded: BTreeMap<String, Loaded>,
}

struct OpenTab {
    controller: Retained<WKWebExtensionController>,
    tab: Retained<ExtensionTab>,
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static HOSTS: RefCell<HashMap<String, Host>> = RefCell::new(HashMap::new());
    static TABS: RefCell<Vec<OpenTab>> = const { RefCell::new(Vec::new()) };
}

fn with_host<R>(profile: &str, run: impl FnOnce(&mut Host) -> R) -> R {
    HOSTS.with(|hosts| run(hosts.borrow_mut().entry(profile.to_owned()).or_default()))
}

pub fn set_enabled(on: bool) -> bool {
    let on = on && available!(macos = 15.4);
    let changed = ENABLED.replace(on) != on;
    if changed && !on {
        let profiles: Vec<String> = HOSTS.with(|hosts| hosts.borrow().keys().cloned().collect());
        for profile in profiles {
            settle(&profile, Vec::new());
        }
    }
    changed
}

pub fn settle(profile: &str, wanted: Vec<WebExtension>) {
    let wanted = if ENABLED.get() { wanted } else { Vec::new() };
    with_host(profile, |host| host.wanted = wanted);
    apply(profile);
}

fn apply(profile: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some((controller, step)) = with_host(profile, |host| {
        let controller = host.controller.clone()?;
        let loaded = host
            .loaded
            .iter()
            .map(|(id, loaded)| (id.clone(), loaded.extension.clone()))
            .collect();
        Some((controller, change(&loaded, &host.wanted)))
    }) else {
        return;
    };
    for id in &step.unload {
        let gone = with_host(profile, |host| host.loaded.remove(id));
        if let Some(context) = gone.and_then(|gone| gone.context)
            && let Err(problem) = unsafe { controller.unloadExtensionContext_error(&context) }
        {
            log::warn!("{id} didn't unload from WebKit: {problem}");
        }
    }
    for next in step.regrant {
        let context = with_host(profile, |host| {
            let loaded = host.loaded.get_mut(&next.id)?;
            loaded.extension = next.clone();
            loaded.context.clone()
        });
        if let Some(context) = context {
            grant(&context, &next, mtm);
        }
    }
    for next in step.load {
        with_host(profile, |host| {
            host.loaded.insert(
                next.id.clone(),
                Loaded {
                    extension: next.clone(),
                    context: None,
                },
            )
        });
        let profile = profile.to_owned();
        if !step.unload.contains(&next.id) {
            read(profile, next, mtm);
            continue;
        }
        main_queue::later_under(token(), RELOAD_GAP, move || {
            if let Some(mtm) = MainThreadMarker::new() {
                read(profile, next, mtm);
            }
        });
    }
}

fn read(profile: String, extension: WebExtension, mtm: MainThreadMarker) {
    let folder = NSURL::fileURLWithPath_isDirectory(
        &NSString::from_str(&extension.folder.to_string_lossy()),
        true,
    );
    let carried = crate::counted::carried();
    let done = RcBlock::new(move |made: *mut WKWebExtension, problem: *mut NSError| {
        let _counting = carried.enter();
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        match unsafe { made.as_ref() } {
            Some(made) => start(&profile, &extension, made, mtm),
            None => {
                let problem = unsafe { problem.as_ref() };
                log::warn!("WebKit can't read {}: {problem:?}", extension.id);
            }
        }
    });
    unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&folder, &done, mtm) };
}

fn start(profile: &str, asked: &WebExtension, made: &WKWebExtension, mtm: MainThreadMarker) {
    let Some((controller, extension)) = with_host(profile, |host| {
        let waiting = host.loaded.get(&asked.id)?;
        (waiting.context.is_none() && waiting.extension.same_files(asked))
            .then(|| Some((host.controller.clone()?, waiting.extension.clone())))?
    }) else {
        return;
    };
    let id = &extension.id;
    let context =
        unsafe { WKWebExtensionContext::initForExtension(WKWebExtensionContext::alloc(mtm), made) };
    unsafe {
        context.setUniqueIdentifier(&NSString::from_str(id));
        if let Some(base) =
            NSURL::URLWithString(&NSString::from_str(&format!("webkit-extension://{id}/")))
        {
            context.setBaseURL(&base);
        }
    }
    grant(&context, &extension, mtm);
    match unsafe { controller.loadExtensionContext_error(&context) } {
        Ok(()) => {
            log::info!("{id} loaded into WebKit tabs");
            let open: Vec<Retained<ExtensionTab>> = TABS.with(|tabs| {
                let tabs = tabs.borrow();
                let here = tabs.iter().filter(|open| open.controller == controller);
                here.map(|open| open.tab.clone()).collect()
            });
            for tab in open {
                unsafe { context.didOpenTab(ProtocolObject::from_ref(&*tab)) };
            }
            with_host(profile, |host| {
                if let Some(loaded) = host.loaded.get_mut(id) {
                    loaded.context = Some(context);
                }
            });
        }
        Err(problem) => log::warn!("{id} didn't load in WebKit: {problem}"),
    }
}

fn grant(context: &WKWebExtensionContext, extension: &WebExtension, mtm: MainThreadMarker) {
    let status = |granted: bool| {
        if granted {
            WKWebExtensionContextPermissionStatus::GrantedExplicitly
        } else {
            WKWebExtensionContextPermissionStatus::DeniedExplicitly
        }
    };
    unsafe {
        let made = context.webExtension();
        for permission in made
            .requestedPermissions()
            .iter()
            .chain(made.optionalPermissions().iter())
        {
            let granted = extension.apis.contains(&permission.to_string());
            context.setPermissionStatus_forPermission(status(granted), &permission);
        }
        let held: BTreeSet<String> = context
            .grantedPermissionMatchPatterns()
            .keys()
            .map(|pattern| pattern.string().to_string())
            .collect();
        for host in extension.hosts.difference(&held) {
            let pattern = WKWebExtensionMatchPattern::initWithString_error(
                WKWebExtensionMatchPattern::alloc(mtm),
                &NSString::from_str(host),
            );
            if let Ok(pattern) = pattern {
                context.setPermissionStatus_forMatchPattern(status(true), &pattern);
            }
        }
    }
}

fn controller_for(
    profile: &str,
    store: &WKWebsiteDataStore,
    mtm: MainThreadMarker,
) -> Option<Retained<WKWebExtensionController>> {
    if let Some(controller) = with_host(profile, |host| host.controller.clone()) {
        return Some(controller);
    }
    let identifier: Retained<NSUUID> = unsafe { store.identifier() }?;
    let controller = unsafe {
        let configuration =
            WKWebExtensionControllerConfiguration::configurationWithIdentifier(&identifier, mtm);
        configuration.setDefaultWebsiteDataStore(Some(store));
        WKWebExtensionController::initWithConfiguration(
            WKWebExtensionController::alloc(mtm),
            &configuration,
        )
    };
    with_host(profile, |host| host.controller = Some(controller.clone()));
    Some(controller)
}

pub(crate) mod hooks {
    use super::*;

    pub fn attach(configuration: &WKWebViewConfiguration, profile: &str, private: bool) {
        let Some(mtm) = MainThreadMarker::new().filter(|_| ENABLED.get() && !private) else {
            return;
        };
        let store = unsafe { configuration.websiteDataStore() };
        if let Some(controller) = controller_for(profile, &store, mtm) {
            unsafe { configuration.setWebExtensionController(Some(&controller)) };
            apply(profile);
        }
    }

    pub fn opened(web: &WKWebView) {
        if !available!(macos = 15.4) {
            return;
        }
        let Some(controller) = (unsafe { web.configuration().webExtensionController() }) else {
            return;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let tab = ExtensionTab::alloc(mtm).set_ivars(Weak::from(web));
        let tab: Retained<ExtensionTab> = unsafe { msg_send![super(tab), init] };
        unsafe { controller.didOpenTab(ProtocolObject::from_ref(&*tab)) };
        TABS.with(|tabs| tabs.borrow_mut().push(OpenTab { controller, tab }));
    }

    pub fn closed(web: &WKWebView) {
        let gone: Vec<OpenTab> = TABS.with(|tabs| {
            let shows_other = |open: &OpenTab| {
                let shown = open.tab.ivars().load();
                shown.is_some_and(|shown| !std::ptr::eq(&*shown, web))
            };
            let (kept, gone) = tabs.take().into_iter().partition(shows_other);
            tabs.replace(kept);
            gone
        });
        for OpenTab { controller, tab } in gone {
            unsafe {
                controller.didCloseTab_windowIsClosing(ProtocolObject::from_ref(&*tab), false)
            };
        }
    }
}
