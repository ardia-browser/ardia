use super::*;
use ardia_engine::EngineEvent;
use ardia_ui::host_data::ExtensionItem;

struct Relaunched {
    world: World,
    _folder: tempfile::TempDir,
}

impl Relaunched {
    fn with_extension(enabled: bool) -> Self {
        let world = World::new(6);
        let folder = tempfile::tempdir().unwrap();
        let (app, engine) = (&world.app, &world.engine);
        engine.set_profile_root(folder.path().to_string_lossy());
        app.bridge.lock().profile_paths.clear();
        engine.set_service_handler("ac_tab_history_generation", |_, _| {
            Ok(json!({ "generation": "g" }))
        });
        let state = app.store().snapshot();
        for tab in &world.hidden {
            let url = &state.tabs[tab].url;
            let file = crate::saved_history::history_file(&folder.path().join("Default"), tab);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let saved = json!({
                "version": 1,
                "state": json!(["https://before.example/", url]).to_string(),
                "url": url,
                "generation": "g",
            });
            std::fs::write(&file, saved.to_string()).unwrap();
            let page = world.engine_tab(tab);
            app.unbind_tab(tab);
            engine.close_now(page).unwrap();
            app.bridge.lock().lifecycle.history_pages.unload(tab);
        }
        let mut idle = (*app.store().snapshot()).clone();
        let tabs = Arc::make_mut(&mut idle.tabs);
        for tab in &world.hidden {
            Arc::make_mut(tabs.get_mut(tab).unwrap()).page = TabPage::IDLE;
        }
        app.store().replace(idle);
        let extension = ExtensionItem {
            id: "a".repeat(32),
            enabled,
            ..ExtensionItem::default()
        };
        let profile = state.tabs[&world.front].profile_id.clone();
        app.bridge
            .lock()
            .extension_lists
            .insert(profile, vec![(extension, false)]);
        Self {
            world,
            _folder: folder,
        }
    }

    fn list(&self) {
        self.world.app.start_listing_restored_tabs();
        for _ in 0..4 {
            self.world.app.poll_parked();
            self.world.pump();
        }
    }

    fn kind(&self, tab: &TabId) -> PageKind {
        self.world.app.store().snapshot().tabs[tab]
            .page
            .kind
            .clone()
    }

    fn loaded(&self, tab: &TabId) -> bool {
        let page = self.world.engine_tab(tab);
        let info = self.world.engine.tab_info(page).unwrap();
        info.committed_document_count > 0
    }
}

#[test]
fn restored_tabs_reach_extensions_without_loading_or_looking_loaded() {
    let relaunched = Relaunched::with_extension(true);
    let world = &relaunched.world;
    let before = world.app.store().snapshot();
    relaunched.list();
    let after = world.app.store().snapshot();
    for tab in &world.hidden {
        let page = world.engine_tab(tab);
        let info = world.engine.tab_info(page).unwrap();
        assert_eq!(info.url, before.tabs[tab].url);
        assert!(!relaunched.loaded(tab));
        assert_eq!(world.engine.navigation_entries(page).unwrap().len(), 2);
        assert_eq!(relaunched.kind(tab), PageKind::Idle);
        assert!(after.tabs[tab].live.can_go_back);
        assert!(!crate::tab_lifecycle::is_awake_engine_tab(
            &world.app.bridge.lock(),
            &after,
            tab
        ));
        assert!(ardia_state::pin_share::is_page_unloaded(&after, tab));
        assert_eq!(after.tabs[tab].title, before.tabs[tab].title);
    }
    assert_eq!(
        after.active_tab(after.window_order[0].as_str()).unwrap().id,
        world.front
    );
    world.app.resync();
    world.pump();
    for tab in &world.hidden {
        assert_eq!(relaunched.kind(tab), PageKind::Idle);
    }
}

#[test]
fn restored_tabs_stay_out_of_chromium_when_nothing_can_use_them() {
    let off = Relaunched::with_extension(false);
    let rescued = Relaunched::with_extension(true);
    rescued.world.app.leave_tabs_unloaded();
    for relaunched in [off, rescued] {
        relaunched.list();
        for tab in &relaunched.world.hidden {
            assert_eq!(relaunched.world.app.engine_tab(tab), None);
        }
    }
}

#[test]
fn a_listed_tab_loads_once_opened_reloaded_at_launch_or_loaded_by_an_extension() {
    let relaunched = Relaunched::with_extension(true);
    relaunched.list();
    let world = &relaunched.world;
    let [clicked, reloaded, extension] = [0, 1, 2].map(|index: usize| world.hidden[index].clone());
    let pages = [&clicked, &reloaded, &extension].map(|tab| world.engine_tab(tab));

    world.activate(&clicked);
    let listed = world.app.store().snapshot().tabs[&reloaded].clone();
    world.app.mark_page_awake(&listed);
    world.pump();
    world.engine.reload_ignoring_cache(pages[2]).unwrap();
    world.pump();

    for (tab, page) in [&clicked, &reloaded, &extension].into_iter().zip(pages) {
        assert_eq!(world.engine_tab(tab), page, "it keeps its page");
        assert!(relaunched.loaded(tab));
        assert_eq!(relaunched.kind(tab), PageKind::Loaded);
    }
    assert!(!relaunched.loaded(&world.hidden[3]));
}

#[test]
fn an_extension_closing_a_listed_tab_closes_it_in_the_sidebar() {
    let relaunched = Relaunched::with_extension(true);
    relaunched.list();
    let world = &relaunched.world;
    let page = world.engine_tab(&world.hidden[0]);
    world.engine.emit(EngineEvent::TabWillClose { tab: page });
    world.pump();
    let state = world.app.store().snapshot();
    assert!(!state.tabs.contains_key(&world.hidden[0]));
    assert!(state.tabs.contains_key(&world.hidden[1]));
}
