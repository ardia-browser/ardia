use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Weak as ArcWeak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSString};

use crate::coordinator::AppCoordinator;
use crate::link_activation::HOLD_LIMIT_SECONDS;
use crate::little_handoff::recent::RecentApps;
use crate::pip_activation::*;
use crate::platform::link_activation::{
    link_just_came, little_ardia_may_open, opened_little_ardia,
};

const COMMAND_FLAG: usize = 1 << 20;

unsafe extern "C" {
    fn ardia_pip_is_video_window(window: *mut c_void) -> bool;
    fn ardia_pip_activation_claimed() -> bool;
    fn ardia_pip_consume_activation() -> bool;
}

fn main_async(work: impl FnOnce() + 'static) {
    crate::counted::main_queue::soon_on_main(crate::counted::token(), work);
}

fn main_after(seconds: f64, work: impl FnOnce() + 'static) {
    crate::counted::main_queue::later_on_main(
        crate::counted::token(),
        std::time::Duration::from_secs_f64(seconds),
        work,
    );
}

#[derive(Default)]
struct Watch {
    coordinator: Option<ArcWeak<AppCoordinator>>,
    background: bool,
    leaving: Leaving,
    apps_left_for: RecentApps<Retained<AnyObject>>,
    command_watch: u64,
    webkit_return: Option<(u64, f64)>,
    little_ardia_may_open: bool,
    pending_focus: Option<u64>,
    last_key_browser: Option<objc2::rc::Weak<AnyObject>>,
}

impl Watch {
    fn webkit_return_pending(&self, now: f64) -> bool {
        self.webkit_return.is_some_and(|(generation, when)| {
            generation == self.command_watch && now - when < JUST_NOW_SECONDS
        })
    }

    fn activating(&mut self, little_ardia_may_open: bool) -> Option<Leaving> {
        self.little_ardia_may_open = little_ardia_may_open;
        (!little_ardia_may_open).then_some(self.leaving)
    }

    fn activated(&mut self, now: f64, chromium_claimed: bool) -> Option<(u64, bool)> {
        let claimed = chromium_claimed || self.webkit_return_pending(now);
        self.webkit_return = None;
        let little_ardia_may_open = std::mem::take(&mut self.little_ardia_may_open);
        self.pending_focus = (!claimed).then_some(self.command_watch);
        Some((self.pending_focus?, little_ardia_may_open))
    }
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn with<T>(body: impl FnOnce(&mut Watch) -> T) -> T {
    WATCH.with(|watch| body(&mut watch.borrow_mut()))
}

fn uptime() -> f64 {
    let info: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(NSProcessInfo), processInfo] };
    info.map_or(0.0, |info| unsafe { msg_send![&*info, systemUptime] })
}

fn app() -> *mut AnyObject {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

fn command_down() -> bool {
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    flags & COMMAND_FLAG != 0
}

fn is_pip(window: &AnyObject) -> bool {
    unsafe { ardia_pip_is_video_window(window as *const AnyObject as *mut c_void) }
}

fn visible(window: &AnyObject) -> bool {
    unsafe { msg_send![window, isVisible] }
}

fn on_active_space(window: &AnyObject) -> bool {
    unsafe { msg_send![window, isOnActiveSpace] }
}

fn scene(
    app: &AnyObject,
    background: bool,
    command_down: impl FnOnce() -> bool,
    is_pip: impl Fn(&AnyObject) -> bool,
) -> (Scene, Option<usize>) {
    let key: Option<Retained<AnyObject>> = unsafe { msg_send![app, keyWindow] };
    let key_is_pip = key.as_deref().is_some_and(&is_pip);
    let pip_key = key
        .as_ref()
        .filter(|w| key_is_pip && visible(w) && on_active_space(w))
        .map(|w| Retained::as_ptr(w) as usize);
    let pip_on_this_space = pip_key.is_some() || {
        let windows: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![app, windows] };
        windows.is_some_and(|windows| {
            windows
                .iter()
                .any(|w| is_pip(&w) && visible(&w) && on_active_space(&w))
        })
    };
    let modal: Option<Retained<AnyObject>> = unsafe { msg_send![app, modalWindow] };
    let scene = Scene {
        background,
        active: unsafe { msg_send![app, isActive] },
        command_down: pip_on_this_space && command_down(),
        modal: modal.is_some(),
        key_is_pip_or_elsewhere: pip_on_this_space
            && (key_is_pip || key.is_none_or(|key| !on_active_space(&key))),
        pip_on_this_space,
    };
    (scene, pip_key)
}

pub fn install(coordinator: &Arc<AppCoordinator>) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let background = coordinator.config().background;
    if background {
        return;
    }
    with(|w| {
        w.coordinator = Some(Arc::downgrade(coordinator));
        w.background = background;
    });
    if INSTALLED.replace(true) {
        return;
    }
    observe_app("NSApplicationDidResignActiveNotification", resigned_active);
    observe_app(
        "NSApplicationWillBecomeActiveNotification",
        will_become_active,
    );
    observe_app("NSApplicationDidBecomeActiveNotification", became_active);
    observe_workspace_activations();
    observe_keys();
}

fn observe_keys() {
    unsafe {
        let block = RcBlock::new(|note: NonNull<AnyObject>| {
            let window: Option<Retained<AnyObject>> = msg_send![note.as_ref(), object];
            let Some(window) = window else {
                return;
            };
            let coordinator = with(|w| w.coordinator.as_ref().and_then(ArcWeak::upgrade));
            if coordinator.is_some_and(|coordinator| is_browser(&coordinator, &window)) {
                with(|w| w.last_key_browser = Some(objc2::rc::Weak::from_retained(&window)));
            }
        });
        crate::note_center::observe_forever(
            crate::note_center::Center::App,
            "NSWindowDidBecomeKeyNotification",
            crate::note_center::Queue::Posting,
            &block,
        );
    }
}

fn observe_app(name: &str, handler: fn()) {
    let block = RcBlock::new(move |_: NonNull<AnyObject>| handler());
    crate::note_center::observe_forever(
        crate::note_center::Center::App,
        name,
        crate::note_center::Queue::Posting,
        &block,
    );
}

fn observe_workspace_activations() {
    unsafe {
        let block = RcBlock::new(|note: NonNull<AnyObject>| {
            let info: Option<Retained<AnyObject>> = msg_send![note.as_ref(), userInfo];
            let key = NSString::from_str("NSWorkspaceApplicationKey");
            let app: Option<Retained<AnyObject>> =
                info.and_then(|info| msg_send![&*info, objectForKey: &*key]);
            if let Some(app) = app {
                let active: bool = !self::app().is_null() && msg_send![self::app(), isActive];
                with(|w| {
                    if !active && w.leaving.watching_command(uptime()) {
                        w.apps_left_for.activated(app);
                    }
                });
            }
        });
        crate::note_center::observe_forever(
            crate::note_center::Center::Workspace,
            "NSWorkspaceDidActivateApplicationNotification",
            crate::note_center::Queue::Posting,
            &block,
        );
    }
}

fn frontmost_application() -> Option<Retained<AnyObject>> {
    let workspace: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
    unsafe { msg_send![&*workspace?, frontmostApplication] }
}

fn resigned_active() {
    let left_at = uptime();
    let command = command_down();
    let destination = frontmost_application();
    let generation = with(|w| {
        w.leaving.resigned(left_at, command);
        w.apps_left_for.clear();
        if let Some(destination) = destination {
            w.apps_left_for.activated(destination);
        }
        w.webkit_return = None;
        w.pending_focus = None;
        w.command_watch += 1;
        w.command_watch
    });
    main_after(COMMAND_WATCH_SECONDS, move || watch_command(generation));
}

fn watch_command(generation: u64) {
    let watching = with(|w| w.command_watch == generation && w.leaving.watching_command(uptime()));
    if !watching {
        return;
    }
    if command_down() {
        with(|w| w.leaving.command_held_since_leaving = true);
    }
    main_after(COMMAND_WATCH_SECONDS, move || watch_command(generation));
}

pub(crate) fn claim_webkit_return(needs_activation: bool) {
    with(|watch| {
        watch.pending_focus = None;
        if needs_activation {
            watch.webkit_return = Some((watch.command_watch, uptime()));
        }
    });
}

fn will_become_active() {
    let now = uptime();
    if unsafe { ardia_pip_activation_claimed() } || with(|w| w.webkit_return_pending(now)) {
        return;
    }
    let Some(app) = (unsafe { app().as_ref() }) else {
        return;
    };
    let Some(coordinator) = with(|w| w.coordinator.as_ref().and_then(ArcWeak::upgrade)) else {
        return;
    };
    let (scene, pip_key) = scene(app, with(|w| w.background), command_down, is_pip);
    let little_ardia = scene.pip_on_this_space && little_ardia_may_open();
    let Some(leaving) = with(|w| w.activating(little_ardia)) else {
        if let Some(window) = opened_little_ardia() {
            bring_forward(&window);
        }
        return;
    };
    if !leaving.returns_to_browser(now, &scene, || other_window_here(app, is_pip))
        || another_window_is_key(app, is_pip, |key| is_browser(&coordinator, key))
    {
        return;
    }
    if coordinator.webkit_focus_held_full_screen(pip_key, true) {
        return claim_webkit_return(true);
    }
    let ordered: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![app, orderedWindows] };
    if let Some(browser) = ordered.and_then(|ordered| browser_past_pip(&ordered, &coordinator)) {
        bring_forward(&browser);
    }
}

fn other_window_here(app: &AnyObject, is_pip: impl Fn(&AnyObject) -> bool) -> bool {
    let windows: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![app, windows] };
    windows.is_some_and(|windows| {
        windows.iter().any(|w| {
            let can_be_main: bool = unsafe { msg_send![&*w, canBecomeMainWindow] };
            can_be_main && !is_pip(&w) && visible(&w) && on_active_space(&w)
        })
    })
}

fn another_window_is_key(
    app: &AnyObject,
    is_pip: impl Fn(&AnyObject) -> bool,
    is_browser: impl Fn(&AnyObject) -> bool,
) -> bool {
    let key: Option<Retained<AnyObject>> = unsafe { msg_send![app, keyWindow] };
    key.is_some_and(|key| visible(&key) && !is_pip(&key) && !is_browser(&key))
}

fn bring_forward(window: &AnyObject) {
    let nothing: *const AnyObject = std::ptr::null();
    let _: () = unsafe { msg_send![window, makeKeyAndOrderFront: nothing] };
}

fn became_active() {
    let chromium_claimed = unsafe { ardia_pip_consume_activation() };
    let Some((generation, little_ardia_may_open)) =
        with(|watch| watch.activated(uptime(), chromium_claimed))
    else {
        return;
    };
    main_async(move || settle_focus(generation, little_ardia_may_open));
}

fn settle_focus(generation: u64, little_ardia_may_open: bool) {
    let coordinator = with(|watch| {
        if watch.pending_focus != Some(generation) {
            return None;
        }
        watch.pending_focus = None;
        watch.coordinator.as_ref().and_then(ArcWeak::upgrade)
    });
    let Some(coordinator) = coordinator else {
        return;
    };
    let Some(app) = (unsafe { app().as_ref() }) else {
        return;
    };
    let (scene, pip_key) = scene(app, with(|w| w.background), command_down, is_pip);
    let Some(ordered) = browser_candidates(app, scene, gives_focus_back, || {
        !little_ardia_may_open && coordinator.webkit_focus_held_full_screen(pip_key, false)
    }) else {
        return;
    };
    let little_ardia = opened_little_ardia();
    let another_window_is_key =
        another_window_is_key(app, is_pip, |key| is_browser(&coordinator, key));
    match past_pip(
        another_window_is_key,
        little_ardia.is_some(),
        little_ardia_may_open,
    ) {
        PastPip::KeyWindow => {}
        PastPip::LittleArdia => little_ardia.iter().for_each(|window| bring_forward(window)),
        PastPip::Wait => {
            with(|watch| watch.pending_focus = Some(generation));
            main_after(HOLD_LIMIT_SECONDS, move || {
                settle_focus(generation, link_just_came());
            });
        }
        PastPip::Browser => focus_browser_past_pip(&ordered, &coordinator),
    }
}

fn browser_candidates(
    app: &AnyObject,
    scene: Scene,
    give_back: impl FnOnce(Scene) -> bool,
    restore_full_screen: impl FnOnce() -> bool,
) -> Option<Retained<NSArray<AnyObject>>> {
    let recover = scene.pip_took_the_key();
    if recover && give_back(scene) {
        return None;
    }
    if restore_full_screen() || !recover {
        return None;
    }
    unsafe { msg_send![app, orderedWindows] }
}

fn gives_focus_back(scene: Scene) -> bool {
    let app = with(|w| w.apps_left_for.latest_other().cloned());
    let usable = app.as_ref().is_some_and(|app| {
        let gone: bool = unsafe { msg_send![&**app, isTerminated] };
        !gone
    });
    let consent = crate::counted::token();
    let now = uptime();
    let again = match with(|w| w.leaving.hand_back(now, &scene, usable)) {
        HandBack::No => return false,
        HandBack::Uncertain => return true,
        HandBack::Give { again } => again,
    };
    if again {
        note_hand_back(true, consent.as_ref());
        return true;
    }
    if app
        .as_ref()
        .is_some_and(|app| crate::platform::little_handoff::activate(app))
    {
        with(|w| w.leaving.gave_focus_back_at = Some(now));
        note_hand_back(false, consent.as_ref());
    } else {
        log::info!("the app left for didn't take the activation back");
    }
    true
}

fn browser_past_pip(
    ordered: &NSArray<AnyObject>,
    coordinator: &AppCoordinator,
) -> Option<Retained<AnyObject>> {
    let last_key = with(|w| w.last_key_browser.as_ref().and_then(objc2::rc::Weak::load))
        .map(|window| Retained::as_ptr(&window) as usize);
    let browsers: Vec<Retained<AnyObject>> = ordered
        .iter()
        .filter(|w| {
            let mini: bool = unsafe { msg_send![&**w, isMiniaturized] };
            visible(w) && !mini && is_browser(coordinator, w)
        })
        .collect();
    let shown: Vec<BrowserShown> = browsers
        .iter()
        .map(|w| BrowserShown {
            on_active_space: on_active_space(w),
            last_key: last_key == Some(Retained::as_ptr(w) as usize),
        })
        .collect();
    browser_to_focus(&shown).map(|picked| browsers[picked].clone())
}

fn focus_browser_past_pip(ordered: &NSArray<AnyObject>, coordinator: &AppCoordinator) {
    let Some(browser) = browser_past_pip(ordered, coordinator) else {
        return;
    };
    let consent = crate::counted::token();
    let generation = with(|watch| watch.command_watch);
    bring_forward(&browser);
    let browser = objc2::rc::Weak::from_retained(&browser);
    main_after(RETURN_CHECK_SECONDS, move || {
        if with(|watch| watch.command_watch != generation) {
            return;
        }
        let app = app();
        let active = !app.is_null() && unsafe { msg_send![app, isActive] };
        let Some(browser) = browser.load() else {
            return;
        };
        if !active {
            return;
        }
        let key: bool = unsafe { msg_send![&*browser, isKeyWindow] };
        note_return(on_active_space(&browser) && key, consent.as_ref());
    });
}

fn is_browser(coordinator: &AppCoordinator, window: &AnyObject) -> bool {
    coordinator
        .window_of_native(window as *const AnyObject as usize)
        .is_some_and(|id| {
            coordinator
                .store()
                .snapshot()
                .window(id.as_str())
                .is_some_and(|w| w.kind.shows_sidebar())
        })
}

impl AppCoordinator {
    pub(crate) fn hold_auto_pip_for_window_exit(&self) {
        if let Some(engine) = self.engine() {
            let now = self.clock_now();
            self.bridge
                .lock()
                .media
                .full_screen_pip_hold
                .hold_for(now, crate::media::AUTO_PIP_FULL_SCREEN_TAIL);
            self.apply_auto_pip_for(&self.store.snapshot(), &engine);
        }
    }

    fn webkit_focus_held_full_screen(
        &self,
        pip_key_window: Option<usize>,
        activating: bool,
    ) -> bool {
        let state = self.store().snapshot();
        let Some(window_id) = crate::menu_bridge::focused_window(&state) else {
            return false;
        };
        let Some(window) = state.window(window_id.as_str()) else {
            return false;
        };
        let owner = self
            .engine_window(&window.id)
            .and_then(|engine_window| self.hosted_native_window(engine_window))
            .map(|native| native.handle());
        crate::reconcile::shown_tabs(&state, window)
            .iter()
            .any(|tab| {
                crate::webkit::page::focus_fullscreen_window(tab, owner, pip_key_window, activating)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::NSObject;
    use objc2::{AnyThread, DefinedClass, Message, define_class};

    #[derive(Default)]
    struct Queries {
        keyless: bool,
        hidden: bool,
        elsewhere: bool,
        ordered: Cell<usize>,
        space: Cell<usize>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ArdiaActivationProbe"]
        #[ivars = Queries]
        struct Probe;

        impl Probe {
            #[unsafe(method_id(windows))]
            fn windows(&self) -> Retained<NSArray<Self>> {
                NSArray::from_slice(&[self])
            }

            #[unsafe(method_id(orderedWindows))]
            fn ordered_windows(&self) -> Retained<NSArray<Self>> {
                let count = &self.ivars().ordered;
                count.set(count.get() + 1);
                NSArray::from_slice(&[self])
            }

            #[unsafe(method_id(keyWindow))]
            fn key_window(&self) -> Option<Retained<Self>> {
                (!self.ivars().keyless).then(|| self.retain())
            }

            #[unsafe(method_id(modalWindow))]
            fn modal_window(&self) -> Option<Retained<Self>> {
                None
            }

            #[unsafe(method(isActive))]
            fn active(&self) -> bool {
                true
            }

            #[unsafe(method(canBecomeMainWindow))]
            fn can_become_main(&self) -> bool {
                !self.ivars().keyless
            }

            #[unsafe(method(isVisible))]
            fn visible(&self) -> bool {
                !self.ivars().hidden
            }

            #[unsafe(method(isOnActiveSpace))]
            fn on_active_space(&self) -> bool {
                let count = &self.ivars().space;
                count.set(count.get() + 1);
                !self.ivars().elsewhere
            }
        }
    );

    fn probe(queries: Queries) -> Retained<Probe> {
        let this = Probe::alloc().set_ivars(queries);
        unsafe { msg_send![super(this), init] }
    }

    #[test]
    fn no_pip_skips_window_order_and_space_queries() {
        let app = probe(Queries::default());
        let (scene, key) = scene(&app, false, || false, |_| false);
        assert_eq!(key, None);
        let mut checked_full_screen = false;
        let ordered = browser_candidates(
            &app,
            scene,
            |_| panic!("unexpected handback"),
            || {
                checked_full_screen = true;
                false
            },
        );
        assert!(checked_full_screen);
        assert!(ordered.is_none());
        assert_eq!(app.ivars().ordered.get(), 0);
        assert_eq!(app.ivars().space.get(), 0);
    }

    #[test]
    fn hidden_or_off_space_pip_never_orders_browsers() {
        for hidden in [true, false] {
            let app = probe(Queries {
                keyless: true,
                hidden,
                elsewhere: true,
                ..Queries::default()
            });
            let (scene, key) = scene(&app, false, || false, |_| true);
            assert_eq!(key, None);
            assert!(!scene.pip_took_the_key());
            assert_eq!(app.ivars().ordered.get(), 0);
            assert_eq!(app.ivars().space.get(), usize::from(!hidden));
        }
    }

    #[test]
    fn a_webkit_return_is_pending_for_a_second_and_only_until_ardia_is_left_again() {
        let mut watch = Watch {
            command_watch: 3,
            webkit_return: Some((3, 10.0)),
            ..Watch::default()
        };
        assert!(watch.webkit_return_pending(10.5));
        assert!(!watch.webkit_return_pending(11.5));
        watch.command_watch = 4;
        assert!(!watch.webkit_return_pending(10.5));
    }

    #[test]
    fn the_browser_stays_back_for_little_ardia_until_a_wait_ends_with_nothing_open() {
        let mut watch = Watch {
            command_watch: 3,
            ..Watch::default()
        };
        assert_eq!(watch.activating(true), None);
        let Some((3, may_open)) = watch.activated(10.0, false) else {
            panic!("the later step still has to check who has the keyboard");
        };
        assert_eq!(past_pip(false, false, may_open), PastPip::Wait);
        assert_eq!(past_pip(false, true, may_open), PastPip::LittleArdia);
        let no_link_came = false;
        assert_eq!(past_pip(false, false, no_link_came), PastPip::Browser);
    }

    #[test]
    fn a_window_picked_in_the_dock_menu_keeps_the_keyboard() {
        let settings = probe(Queries {
            elsewhere: true,
            ..Queries::default()
        });
        let picked = another_window_is_key(&settings, |_| false, |_| false);
        assert!(picked);
        assert_eq!(past_pip(picked, false, false), PastPip::KeyWindow);
        assert_eq!(past_pip(picked, true, true), PastPip::KeyWindow);
    }

    #[test]
    fn the_pip_a_browser_window_or_a_hidden_window_is_not_another_window_with_the_keyboard() {
        let shown = probe(Queries::default());
        assert!(!another_window_is_key(&shown, |_| true, |_| false));
        assert!(!another_window_is_key(&shown, |_| false, |_| true));
        let hidden = probe(Queries {
            hidden: true,
            ..Queries::default()
        });
        assert!(!another_window_is_key(&hidden, |_| false, |_| false));
        let no_key = probe(Queries {
            keyless: true,
            ..Queries::default()
        });
        assert!(!another_window_is_key(&no_key, |_| false, |_| false));
    }

    #[test]
    fn the_answer_about_little_ardia_is_used_for_one_activation() {
        let mut watch = Watch::default();
        assert_eq!(watch.activating(true), None);
        assert_eq!(watch.activated(10.0, true), None);
        assert_eq!(watch.activating(false), Some(Leaving::default()));
        assert_eq!(watch.activated(12.0, false), Some((0, false)));
    }

    #[test]
    fn only_a_shown_main_window_on_this_space_keeps_the_activation_here() {
        let shown = |queries, pip| other_window_here(&probe(queries), move |_| pip);
        assert!(shown(Queries::default(), false));
        assert!(!shown(Queries::default(), true));
        for queries in [
            Queries {
                keyless: true,
                ..Queries::default()
            },
            Queries {
                hidden: true,
                ..Queries::default()
            },
            Queries {
                elsewhere: true,
                ..Queries::default()
            },
        ] {
            assert!(!shown(queries, false));
        }
    }

    #[test]
    fn only_the_browser_fallback_needs_window_order() {
        let app = probe(Queries::default());
        let (scene, _) = scene(&app, false, || false, |_| true);
        assert!(browser_candidates(&app, scene, |_| false, || true).is_none());
        assert_eq!(app.ivars().ordered.get(), 0);
        assert!(browser_candidates(&app, scene, |_| false, || false).is_some());
        assert_eq!(app.ivars().ordered.get(), 1);
    }

    #[test]
    fn visible_pip_hands_back_without_ordering_browsers() {
        let mut leaving = Leaving::default();
        leaving.resigned(10.0, false);
        for keyless in [false, true] {
            let app = probe(Queries {
                keyless,
                ..Queries::default()
            });
            let (scene, key) = scene(&app, false, || false, |_| true);
            assert_eq!(key, (!keyless).then_some(Retained::as_ptr(&app) as usize));
            let ordered = browser_candidates(
                &app,
                scene,
                |scene| leaving.hand_back(10.4, &scene, true) == HandBack::Give { again: false },
                || panic!("handback must take precedence"),
            );
            assert!(ordered.is_none());
            assert_eq!(app.ivars().ordered.get(), 0);
            assert_eq!(app.ivars().space.get(), 1);
        }
    }
}
