use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ardia_engine::{
    EngineResult, ExtensionMenuClick, ExtensionMenuItem, Reply, TAB_MENU_EXTENSIONS_CAPABILITY,
};
use ardia_state::TabId;
use ardia_ui::host::TabMenuExtensions;
use ardia_ui::host_data::HostTopics;

use crate::coordinator::AppCoordinator;

pub const TAB_MENU_EXTENSIONS_BUDGET: Duration = Duration::from_millis(150);

pub(crate) struct TabMenuRequest {
    tab: TabId,
    serial: u64,
    asked: Instant,
    answer: TabMenuAnswer,
    counted_late: bool,
}

enum TabMenuAnswer {
    Waiting,
    Items(Arc<Vec<ExtensionMenuItem>>),
    Absent,
}

fn answered(
    tab: &TabId,
    waited: Duration,
    answer: EngineResult<Vec<ExtensionMenuItem>>,
) -> TabMenuAnswer {
    match answer {
        Ok(items) => {
            log::debug!(
                "{tab} has {} extension menu items after {} ms",
                items.len(),
                waited.as_millis()
            );
            if items.is_empty() {
                TabMenuAnswer::Absent
            } else {
                TabMenuAnswer::Items(Arc::new(items))
            }
        }
        Err(problem) => {
            log::debug!("{tab} has no extension items for its menu: {problem}");
            TabMenuAnswer::Absent
        }
    }
}

static TAB_MENU_SERIAL: AtomicU64 = AtomicU64::new(0);

impl AppCoordinator {
    pub(crate) fn open_tab_menu_extensions_for(&self, tab: &TabId) {
        self.bridge.lock().tab_menu_extensions = None;
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            log::debug!("{tab} has no page to ask for extension menu items");
            return;
        };
        if !engine.has_host_capability(TAB_MENU_EXTENSIONS_CAPABILITY) {
            log::debug!("the engine host lists no extension items for tab menus");
            return;
        }
        let asked = self.clock_now();
        let serial = TAB_MENU_SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut reply = engine.extension_tab_menu(engine_tab);
        let ready = reply.try_take();
        let waiting = ready.is_none();
        self.bridge.lock().tab_menu_extensions = Some(TabMenuRequest {
            tab: tab.clone(),
            serial,
            asked,
            answer: match ready {
                Some(answer) => answered(tab, Duration::ZERO, answer),
                None => TabMenuAnswer::Waiting,
            },
            counted_late: false,
        });
        if waiting {
            self.settle_tab_menu_extensions(tab, serial, asked, reply);
        }
    }

    fn settle_tab_menu_extensions(
        &self,
        tab: &TabId,
        serial: u64,
        asked: Instant,
        reply: Reply<Vec<ExtensionMenuItem>>,
    ) {
        let me = self.weak();
        let clock = self.clock();
        let tab = tab.clone();
        self.spawn(async move {
            let answer = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            let waited = clock.now().saturating_duration_since(asked);
            {
                let mut bridge = me.bridge.lock();
                let Some(request) = bridge
                    .tab_menu_extensions
                    .as_mut()
                    .filter(|request| request.serial == serial)
                else {
                    return;
                };
                request.answer = answered(&tab, waited, answer);
            }
            me.signal.emit(HostTopics::TAB_MENU);
        });
        let me = self.weak();
        let deadline = self
            .clock()
            .sleep("tab menu extensions", TAB_MENU_EXTENSIONS_BUDGET);
        self.spawn(async move {
            if deadline.await.is_err() {
                return;
            }
            let Some(me) = me.upgrade() else {
                return;
            };
            let still_waiting =
                me.bridge
                    .lock()
                    .tab_menu_extensions
                    .as_ref()
                    .is_some_and(|request| {
                        request.serial == serial && matches!(request.answer, TabMenuAnswer::Waiting)
                    });
            if still_waiting {
                me.signal.emit(HostTopics::TAB_MENU);
            }
        });
    }

    pub(crate) fn tab_menu_extensions_for(&self, tab: &TabId) -> TabMenuExtensions {
        let now = self.clock_now();
        let mut bridge = self.bridge.lock();
        let Some(request) = bridge
            .tab_menu_extensions
            .as_mut()
            .filter(|request| &request.tab == tab)
        else {
            return TabMenuExtensions::Absent;
        };
        match &request.answer {
            TabMenuAnswer::Items(items) => TabMenuExtensions::Items(Arc::clone(items)),
            TabMenuAnswer::Absent => TabMenuExtensions::Absent,
            TabMenuAnswer::Waiting
                if now.saturating_duration_since(request.asked) < TAB_MENU_EXTENSIONS_BUDGET =>
            {
                TabMenuExtensions::Waiting
            }
            TabMenuAnswer::Waiting => {
                if !request.counted_late {
                    request.counted_late = true;
                    ardia_telemetry::counts::count("extension_tab_menu_late_replies");
                    log::debug!("{tab} opens its menu before its extension items arrive");
                }
                TabMenuExtensions::Absent
            }
        }
    }

    pub(crate) fn click_tab_menu_extension_for(&self, tab: &TabId, click: ExtensionMenuClick) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            log::debug!("{tab} has no page for its extension menu click");
            return;
        };
        ardia_telemetry::counts::count("extension_tab_menu_clicks");
        log::debug!(
            "{tab} runs extension menu item {} of {} with {:?} and {:?}",
            click.id,
            click.extension,
            click.button,
            click.modifiers
        );
        let reply = engine.click_extension_tab_menu(engine_tab, &click);
        let tab = tab.clone();
        self.spawn(async move {
            if let Err(problem) = reply.await {
                log::warn!("{tab} couldn't run its extension menu item: {problem}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::time::{Duration, Instant};

    use ardia_engine::mock::MockCall;
    use ardia_engine::{
        ExtensionMenuButton, ExtensionMenuClick, ExtensionMenuItem, ExtensionMenuModifier,
        TAB_MENU_EXTENSIONS_CAPABILITY,
    };
    use ardia_state::TabId;
    use ardia_ui::host::TabMenuExtensions;
    use ardia_ui::host_data::HostTopics;
    use parking_lot::Mutex;

    use super::TAB_MENU_EXTENSIONS_BUDGET;
    use crate::tab_lifecycle::tests::World;

    fn item(id: &str) -> ExtensionMenuItem {
        ExtensionMenuItem {
            extension: "groups".into(),
            id: id.into(),
            title: id.into(),
            ..ExtensionMenuItem::default()
        }
    }

    fn asks(world: &World) -> usize {
        world
            .engine
            .calls()
            .iter()
            .filter(|call| matches!(call, MockCall::ExtensionTabMenu(_)))
            .count()
    }

    fn capable_world() -> World {
        let world = World::new(0);
        world
            .engine
            .set_host_capability(TAB_MENU_EXTENSIONS_CAPABILITY, true);
        let engine_tab = world.app.engine_tab(&world.front).expect("a page");
        world
            .engine
            .set_extension_tab_menu(engine_tab, vec![item("move"), item("create")]);
        world
    }

    #[test]
    fn a_host_with_the_capability_gives_the_menu_its_items() {
        let world = capable_world();
        world.app.open_tab_menu_extensions_for(&world.front);
        match world.app.tab_menu_extensions_for(&world.front) {
            TabMenuExtensions::Items(items) => {
                assert_eq!(items.as_slice(), [item("move"), item("create")])
            }
            other => panic!("items: {other:?}"),
        }
        assert_eq!(
            world.app.tab_menu_extensions_for(&TabId::new("another")),
            TabMenuExtensions::Absent,
            "the items belong to the tab whose menu asked"
        );
    }

    #[test]
    fn a_host_without_the_capability_is_never_asked() {
        let world = capable_world();
        world
            .engine
            .set_host_capability(TAB_MENU_EXTENSIONS_CAPABILITY, false);
        world.app.open_tab_menu_extensions_for(&world.front);
        assert_eq!(
            world.app.tab_menu_extensions_for(&world.front),
            TabMenuExtensions::Absent
        );
        assert_eq!(asks(&world), 0);
    }

    #[test]
    fn a_tab_without_a_page_is_never_asked() {
        let world = capable_world();
        let pageless = TabId::new("pageless");
        assert!(world.app.engine_tab(&pageless).is_none());
        world.app.open_tab_menu_extensions_for(&pageless);
        assert_eq!(
            world.app.tab_menu_extensions_for(&pageless),
            TabMenuExtensions::Absent
        );
        assert_eq!(asks(&world), 0);
    }

    fn wakes(world: &World) -> (Arc<AtomicUsize>, ardia_ui::host_data::HostSubscription) {
        let woken = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&woken);
        let subscription = world.app.signal.subscribe(HostTopics::TAB_MENU, move |_| {
            seen.fetch_add(1, AtomicOrdering::Relaxed);
        });
        (woken, subscription)
    }

    fn held_clock(world: &World) -> (Instant, Arc<Mutex<Instant>>) {
        let start = Instant::now();
        let now = Arc::new(Mutex::new(start));
        let reading = Arc::clone(&now);
        world.app.set_clock(move || *reading.lock());
        (start, now)
    }

    #[test]
    fn a_slow_host_opens_the_menu_at_the_budget_and_adds_its_items_when_they_arrive() {
        let world = capable_world();
        let (woken, _subscription) = wakes(&world);
        let (start, now) = held_clock(&world);
        world.engine.hold_extension_tab_menus(true);
        world.app.open_tab_menu_extensions_for(&world.front);
        assert_eq!(
            world.app.tab_menu_extensions_for(&world.front),
            TabMenuExtensions::Waiting
        );
        *now.lock() = start + TAB_MENU_EXTENSIONS_BUDGET - Duration::from_millis(1);
        world.app.clock().moved();
        world.app.poll_parked();
        assert_eq!(woken.load(AtomicOrdering::Relaxed), 0);
        assert_eq!(
            world.app.tab_menu_extensions_for(&world.front),
            TabMenuExtensions::Waiting
        );
        *now.lock() = start + TAB_MENU_EXTENSIONS_BUDGET;
        world.app.clock().moved();
        world.app.poll_parked();
        assert_eq!(
            woken.load(AtomicOrdering::Relaxed),
            1,
            "the window is told to draw the menu at the budget, with no frame of its own to wait for"
        );
        assert_eq!(
            world.app.tab_menu_extensions_for(&world.front),
            TabMenuExtensions::Absent
        );
        *now.lock() = start + Duration::from_millis(170);
        assert_eq!(world.engine.answer_held_extension_tab_menus(), 1);
        world.app.poll_parked();
        assert_eq!(woken.load(AtomicOrdering::Relaxed), 2);
        assert!(
            matches!(
                world.app.tab_menu_extensions_for(&world.front),
                TabMenuExtensions::Items(items) if items.len() == 2
            ),
            "items that arrive after the menu opened are added to it"
        );
    }

    #[test]
    fn a_host_answering_within_the_budget_fills_the_menu_and_wakes_the_window() {
        let world = capable_world();
        let (woken, _subscription) = wakes(&world);
        let (start, now) = held_clock(&world);
        world.engine.hold_extension_tab_menus(true);
        world.app.open_tab_menu_extensions_for(&world.front);
        *now.lock() = start + Duration::from_millis(100);
        assert_eq!(world.engine.answer_held_extension_tab_menus(), 1);
        world.app.poll_parked();
        assert_eq!(woken.load(AtomicOrdering::Relaxed), 1);
        assert!(matches!(
            world.app.tab_menu_extensions_for(&world.front),
            TabMenuExtensions::Items(items) if items.len() == 2
        ));
    }

    #[test]
    fn an_answer_for_an_earlier_menu_is_dropped() {
        let world = capable_world();
        let (_start, _now) = held_clock(&world);
        world.engine.hold_extension_tab_menus(true);
        world.app.open_tab_menu_extensions_for(&world.front);
        world.engine.hold_extension_tab_menus(false);
        let engine_tab = world.app.engine_tab(&world.front).expect("a page");
        world
            .engine
            .set_extension_tab_menu(engine_tab, vec![item("only")]);
        world.app.open_tab_menu_extensions_for(&world.front);
        assert_eq!(world.engine.answer_held_extension_tab_menus(), 1);
        world.app.poll_parked();
        match world.app.tab_menu_extensions_for(&world.front) {
            TabMenuExtensions::Items(items) => assert_eq!(items.as_slice(), [item("only")]),
            other => panic!("items: {other:?}"),
        }
    }

    #[test]
    fn a_click_reaches_the_tabs_page_with_its_button_and_modifiers() {
        let world = capable_world();
        let engine_tab = world.app.engine_tab(&world.front).expect("a page");
        let click = ExtensionMenuClick {
            extension: "groups".into(),
            id: "move".into(),
            button: ExtensionMenuButton::Right,
            modifiers: vec![ExtensionMenuModifier::Ctrl],
        };
        world
            .app
            .click_tab_menu_extension_for(&world.front, click.clone());
        world
            .app
            .click_tab_menu_extension_for(&TabId::new("pageless"), click.clone());
        world.pump();
        let clicks: Vec<MockCall> = world
            .engine
            .calls()
            .into_iter()
            .filter(|call| matches!(call, MockCall::ExtensionTabMenuClick(..)))
            .collect();
        assert_eq!(clicks, [MockCall::ExtensionTabMenuClick(engine_tab, click)]);
    }
}
