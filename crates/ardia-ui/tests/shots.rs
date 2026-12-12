#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::sync::Arc;

    use ardia_state::model::TabLayout;
    use ardia_state::settings::SettingsPatch;
    use ardia_state::windows::WindowKind;
    use ardia_state::{Action, NewTab, TabId, WindowId};
    use gpui::{
        AnyWindowHandle, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    };

    use ardia_ui::mock::MockUiHost;
    use ardia_ui::pages::bookmarks::edits;
    use ardia_ui::settings::rows::Pane;
    use ardia_ui::{OpenWindowTarget, UiHost, bind_global_keybindings, open_browser_window};

    fn headless() -> HeadlessAppContext {
        ardia_ui::sidebar::motion_clock::step_by_hand();
        let platform = gpui_platform::current_platform(true);
        let mut cx = HeadlessAppContext::with_platform(
            platform.text_system(),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        cx.update(bind_global_keybindings);
        cx
    }

    fn shots_dir() -> PathBuf {
        let dir = PathBuf::from(
            std::env::var("ARDIA_SHOTS").unwrap_or_else(|_| "/tmp/ardia-shots".into()),
        );
        std::fs::create_dir_all(&dir).expect("the shots folder");
        dir
    }

    fn shot_label() -> String {
        std::env::var("ARDIA_SHOT_LABEL").unwrap_or_else(|_| "now".into())
    }

    const FRAME: std::time::Duration = std::time::Duration::from_micros(16_667);

    struct Shot {
        cx: HeadlessAppContext,
        host: Arc<MockUiHost>,
        window: WindowId,
        handle: AnyWindowHandle,
    }

    impl Shot {
        fn open(prepare: impl FnOnce(&MockUiHost, &WindowId)) -> Shot {
            let cx = headless();
            let host = MockUiHost::fresh();
            let window = host
                .open_window(WindowKind::Main, Some("https://example.com/docs/start"))
                .expect("a window");
            prepare(&host, &window);
            Shot::show(cx, host, window)
        }

        fn relaunched(self) -> Shot {
            let doc = self
                .host
                .store()
                .snapshot()
                .to_session_value()
                .as_object()
                .cloned()
                .expect("a session object");
            let (session, _) = ardia_state::persistence::session::session_from_doc(
                doc,
                ardia_state::persistence::session::LoadOptions::default(),
            );
            let store = Arc::new(ardia_state::BrowserStore::in_memory(
                ardia_state::BrowserState::from_session(session, ardia_state::store::now_ms()),
                ardia_state::ids::IdGen::with_launch("relaunch"),
            ));
            let Shot {
                mut cx,
                window,
                handle,
                ..
            } = self;
            cx.update_window(handle, |_, window, _| window.remove_window())
                .expect("the old window closes");
            cx.run_until_parked();
            Shot::show(cx, MockUiHost::new(store), window)
        }

        fn show(mut cx: HeadlessAppContext, host: Arc<MockUiHost>, window: WindowId) -> Shot {
            let shared: Arc<dyn UiHost> = host.clone();
            let handle = cx
                .update(|cx| {
                    open_browser_window(
                        shared,
                        OpenWindowTarget {
                            window_id: window.clone(),
                            ..OpenWindowTarget::default()
                        },
                        cx,
                    )
                })
                .expect("the window opens");
            let mut shot = Shot {
                cx,
                host,
                window,
                handle,
            };
            shot.settle();
            shot
        }

        fn settings(pane: Pane, patch: SettingsPatch, prepare: impl FnOnce(&MockUiHost)) -> Shot {
            let mut cx = headless();
            let host = MockUiHost::fresh();
            host.open_window(WindowKind::Main, Some("https://example.com/docs/start"))
                .expect("a window");
            host.dispatch(Action::UpdateSettings {
                patch,
                from_sync: false,
            });
            prepare(&host);
            let shared: Arc<dyn UiHost> = host.clone();
            let handle = cx
                .update(|cx| {
                    ardia_ui::settings::request_pane(pane, cx);
                    ardia_ui::open_settings_window(shared, cx)
                })
                .expect("settings open");
            let mut shot = Shot {
                cx,
                host,
                window: WindowId::new("settings"),
                handle,
            };
            shot.settle();
            shot
        }

        fn settle(&mut self) {
            for _ in 0..30 {
                self.cx.run_until_parked();
                std::thread::sleep(std::time::Duration::from_millis(16));
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                self.cx
                    .update_window(self.handle, |_, window, _| window.refresh())
                    .expect("the window is open");
            }
            self.cx.run_until_parked();
        }

        fn act(&mut self, action: Action) {
            self.host.dispatch(action);
            self.settle();
        }

        fn pointer(&mut self, at: Point<Pixels>) {
            self.cx
                .update_window(self.handle, |_, window, cx| {
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: at,
                            pressed_button: None,
                            modifiers: Modifiers::none(),
                        }),
                        cx,
                    );
                })
                .expect("the window is open");
            self.settle();
        }

        fn capture(&mut self) -> (image::RgbaImage, f32) {
            let image = self
                .cx
                .capture_screenshot(self.handle)
                .expect("an offscreen render");
            let scale = image.width() as f32
                / self
                    .cx
                    .update_window(self.handle, |_, window, _| {
                        f32::from(window.viewport_size().width)
                    })
                    .expect("the window is open");
            (image, scale)
        }

        fn save(&mut self, name: &str, top: u32, height: u32) {
            let (image, scale) = self.capture();
            let y = (top as f32 * scale) as u32;
            let h = ((height as f32 * scale) as u32).min(image.height() - y);
            let crop = image::imageops::crop_imm(&image, 0, y, image.width(), h).to_image();
            let dir = shots_dir();
            let label = shot_label();
            let path = dir.join(format!("{name}-{label}.png"));
            crop.save(&path).expect("the png is written");
            eprintln!("wrote {}", path.display());
        }

        fn redraw(&mut self) {
            self.cx
                .update_window(self.handle, |_, window, _| window.refresh())
                .expect("the window is open");
            self.cx.run_until_parked();
        }

        fn film_frame(&mut self, name: &str, n: usize, width: u32, height: u32) {
            self.redraw();
            let (image, scale) = self.capture();
            let w = ((width as f32 * scale) as u32).min(image.width());
            let h = ((height as f32 * scale) as u32).min(image.height());
            let crop = image::imageops::crop_imm(&image, 0, 0, w, h).to_image();
            let dir = shots_dir();
            let label = shot_label();
            let path = dir.join(format!("{name}-{label}-{n:02}.png"));
            crop.save(&path).expect("the png is written");
        }
    }

    fn shoot_the_handoff_card() {
        for dark in [false, true] {
            let look = if dark { "dark" } else { "light" };
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
            });
            let tab = shot
                .host
                .store()
                .snapshot()
                .active_tab(shot.window.as_str())
                .map(|tab| tab.id.clone())
                .expect("an active tab");
            shot.save(&format!("handoff-before-{look}"), 0, 2000);
            shot.host.set_page_overlay(
                tab.clone(),
                ardia_ui::window::page_overlays::PageOverlay {
                    handoff: Some(ardia_ui::window::page_overlays::HandoffCard {
                        id: "shot".into(),
                        site: "example.com".into(),
                        reason: "Solve the CAPTCHA to continue".into(),
                        hint: Some("when your account opens".into()),
                        collapsed: false,
                    }),
                    ..Default::default()
                },
            );
            shot.settle();
            shot.save(&format!("handoff-card-{look}"), 0, 2000);
            shot.host
                .set_page_overlay(tab, ardia_ui::window::page_overlays::PageOverlay::default());
            shot.settle();
            shot.save(&format!("handoff-after-{look}"), 0, 2000);
        }
    }

    fn shoot_the_handoff_pill() {
        for dark in [false, true] {
            let look = if dark { "dark" } else { "light" };
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
            });
            let tab = shot
                .host
                .store()
                .snapshot()
                .active_tab(shot.window.as_str())
                .map(|tab| tab.id.clone())
                .expect("an active tab");
            shot.host.set_page_overlay(
                tab,
                ardia_ui::window::page_overlays::PageOverlay {
                    handoff: Some(ardia_ui::window::page_overlays::HandoffCard {
                        id: "shot".into(),
                        site: "example.com".into(),
                        reason: "Solve the CAPTCHA to continue".into(),
                        hint: Some("when your account opens".into()),
                        collapsed: true,
                    }),
                    ..Default::default()
                },
            );
            shot.settle();
            shot.save(&format!("handoff-pill-{look}"), 0, 2000);
        }
    }

    fn shoot_the_agent_mark() {
        for dark in [false, true] {
            let look = if dark { "dark" } else { "light" };
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
            });
            let tab = shot
                .host
                .store()
                .snapshot()
                .active_tab(shot.window.as_str())
                .map(|tab| tab.id.clone())
                .expect("an active tab");
            shot.host.set_agent_holds(tab.clone(), true);
            shot.host.set_page_overlay(
                tab,
                ardia_ui::window::page_overlays::PageOverlay {
                    agent: true,
                    cursor: Some((220, 140)),
                    ..Default::default()
                },
            );
            shot.settle();
            shot.save(&format!("agent-mark-{look}"), 0, 2000);
        }
    }

    fn shoot_a_hovered_strip_tab() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::SetTabLayout {
                window: Some(window.clone()),
                layout: TabLayout::Top,
            });
            for n in 0..12 {
                let outcome = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(format!("https://w59.example/{n}")),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab");
                if let Some(tab) = outcome.tab {
                    host.dispatch(Action::UpdatePage {
                        tab: tab.clone(),
                        update: ardia_state::actions::PageUpdate {
                            title: Some("New Tab Title Long Enough".into()),
                            ..Default::default()
                        },
                    });
                    tabs.push(tab);
                }
            }
        });
        let hovered = tabs[3].clone();
        let anchor = ardia_ui::sidebar::strip_hover::with(shot.window.as_str(), |s| {
            s.anchors.get(&hovered).copied()
        })
        .expect("the chip is placed");
        shot.pointer(anchor.center());
        shot.save("strip-hovered-tab", 0, 60);
    }

    fn gradient_theme(host: &MockUiHost, appearance: &str) {
        let theme: Arc<ardia_theme::ProfileTheme> = Arc::new(
            serde_json::from_value(serde_json::json!({
                "angle": 90, "grain": 0.4, "intensity": 1, "mode": appearance,
                "texture": "grain", "translucency": 0,
                "stops": [
                    {"color": {"a": 1, "r": 0.18, "g": 0.62, "b": 0.36}, "x": 0.1, "y": 0.5},
                    {"color": {"a": 1, "r": 0.22, "g": 0.38, "b": 0.86}, "x": 0.9, "y": 0.5}
                ]
            }))
            .expect("a profile theme"),
        );
        let profiles: Vec<ardia_state::ProfileId> = host.store().snapshot().profile_order.to_vec();
        for profile in profiles {
            host.dispatch(Action::UpdateProfile {
                profile,
                patch: ardia_state::ProfilePatch {
                    theme: Some(Some(Arc::clone(&theme))),
                    ..Default::default()
                },
            });
        }
    }

    fn hover_and_rest(shot: &mut Shot, at: Point<Pixels>) {
        shot.pointer(at);
        shot.pointer(gpui::point(at.x + gpui::px(2.), at.y));
        for _ in 0..20 {
            shot.cx.advance_clock(std::time::Duration::from_millis(100));
            shot.settle();
        }
    }

    fn shoot_the_tab_hover_cards() {
        let variants: [(&str, &str, &str, bool, bool); 8] = [
            ("dark-glass", "dark", "glass", false, false),
            ("dark-classic", "dark", "classic", false, false),
            ("light-glass", "light", "glass", false, false),
            ("light-classic", "light", "classic", false, false),
            ("gradient-dark-glass", "dark", "glass", false, true),
            ("gradient-light-classic", "light", "classic", false, true),
            ("minimalism-dark", "dark", "glass", true, false),
            ("minimalism-light", "light", "classic", true, false),
        ];
        for (name, appearance, style, minimalism, gradient) in variants {
            for strip in [false, true] {
                let mut tabs: Vec<TabId> = Vec::new();
                let mut shot = Shot::open(|host, window| {
                    tabs = titled_tabs(host, window, 6);
                    host.dispatch(Action::UpdateSettings {
                        patch: SettingsPatch::new()
                            .set("appearance", appearance)
                            .set("spacesFollowAppearance", false)
                            .set("interfaceStyle", style)
                            .set("minimalismMode", minimalism),
                        from_sync: false,
                    });
                    if gradient {
                        gradient_theme(host, appearance);
                    }
                    if strip {
                        host.dispatch(Action::SetTabLayout {
                            window: Some(window.clone()),
                            layout: TabLayout::Top,
                        });
                    }
                });
                let hovered = tabs[2].clone();
                let at = if strip {
                    ardia_ui::sidebar::strip_hover::with(shot.window.as_str(), |s| {
                        s.anchors.get(&hovered).copied()
                    })
                    .expect("the chip is placed")
                    .center()
                } else {
                    row_centre(&mut shot, hovered.as_str())
                };
                hover_and_rest(&mut shot, at);
                let place = if strip { "strip" } else { "sidebar" };
                shot.save(&format!("hover-card-{place}-{name}"), 0, 360);
            }
        }
    }

    fn shoot_the_bookmarks_bar_on_a_light_site_in_a_dark_window() {
        let mut shot = Shot::open(|host, _| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("bookmarksBar", "always")
                    .set("appearance", "dark"),
                from_sync: false,
            });
        });
        let profile = shot
            .host
            .store()
            .snapshot()
            .window(shot.window.as_str())
            .map(|w| ardia_ui::bookmarks_bar::bookmark_profile(&w.profile_id))
            .expect("the window's profile");
        edits::add_url_to_bar(
            shot.host.store(),
            &profile,
            "W59 Index",
            "http://127.0.0.1:8753/",
        )
        .expect("a bookmark");
        edits::add_url_to_bar(
            shot.host.store(),
            &profile,
            "W59 Lettered",
            "https://w59.example/",
        )
        .expect("a bookmark");
        let tab = shot
            .host
            .store()
            .snapshot()
            .active_tab(shot.window.as_str())
            .map(|t| t.id.clone())
            .expect("an active tab");
        shot.act(Action::UpdatePage {
            tab,
            update: ardia_state::actions::PageUpdate {
                theme_color: Some(Some(ardia_theme::RgbaColor::WHITE)),
                ..Default::default()
            },
        });
        shot.save("bookmarks-bar-light-site-dark-window", 0, 110);
    }

    fn titled_tabs(host: &MockUiHost, window: &WindowId, count: usize) -> Vec<TabId> {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("newTabPosition", "nextToCurrent")
                .set("appearance", "dark"),
            from_sync: false,
        });
        (0..count)
            .filter_map(|n| {
                let tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(format!("https://w63.example/{n}")),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab?;
                host.dispatch(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some(format!("Tab {}", n + 1)),
                        ..Default::default()
                    },
                });
                Some(tab)
            })
            .collect()
    }

    struct Film {
        name: &'static str,
        lead: Option<Action>,
        act: Action,
        frames: usize,
        width: u32,
        height: u32,
    }

    fn roll(shot: &mut Shot, film: Film) {
        for _ in 0..15 {
            ardia_ui::sidebar::motion_clock::advance(FRAME);
            shot.film_frame(film.name, 0, film.width, film.height);
        }
        if let Some(lead) = film.lead {
            shot.host.dispatch(lead);
            for _ in 0..3 {
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                shot.film_frame(film.name, 0, film.width, film.height);
            }
        }
        shot.host.dispatch(film.act);
        for n in 1..=film.frames {
            shot.film_frame(film.name, n, film.width, film.height);
            ardia_ui::sidebar::motion_clock::advance(FRAME);
        }
    }

    fn film_a_new_tab_opening_next_to_the_current_one() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 9));
        shot.act(Action::ActivateTab {
            tab: tabs[3].clone(),
        });
        let window = shot.window.clone();
        roll(
            &mut shot,
            Film {
                name: "new-tab-insert",
                lead: None,
                act: Action::NewTab {
                    window,
                    tab: NewTab::default(),
                },
                frames: 14,
                width: 200,
                height: 560,
            },
        );
    }

    fn film_a_new_tab_opening_above_the_new_tab_row() {
        for appearance in ["dark", "light"] {
            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
            shot.act(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("newTabPosition", "bottom")
                    .set("appearance", appearance),
                from_sync: false,
            });
            shot.act(Action::ActivateTab {
                tab: tabs[5].clone(),
            });
            let window = shot.window.clone();
            roll(
                &mut shot,
                Film {
                    name: if appearance == "dark" {
                        "new-tab-end-dark"
                    } else {
                        "new-tab-end-light"
                    },
                    lead: None,
                    act: Action::NewTab {
                        window,
                        tab: NewTab::default(),
                    },
                    frames: 12,
                    width: 220,
                    height: 400,
                },
            );
        }
    }

    fn film_a_group_folding_right_after_a_new_tab() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
        shot.act(Action::CreateGroup {
            tabs: vec![tabs[1].clone(), tabs[2].clone()],
            name: "Reading".into(),
        });
        shot.act(Action::ActivateTab {
            tab: tabs[4].clone(),
        });
        let group = shot
            .host
            .store()
            .snapshot()
            .group_of(tabs[1].as_str())
            .map(|g| g.id.clone())
            .expect("the group");
        let window = shot.window.clone();
        roll(
            &mut shot,
            Film {
                name: "fold-after-new-tab",
                lead: Some(Action::NewTab {
                    window,
                    tab: NewTab::default(),
                }),
                act: Action::UpdateGroup {
                    group,
                    patch: ardia_state::actions::GroupPatch {
                        collapsed: Some(true),
                        ..Default::default()
                    },
                },
                frames: 14,
                width: 200,
                height: 460,
            },
        );
    }

    fn film_a_group_folding(name: &'static str, active: Option<usize>, unfold: bool) {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 7));
        shot.act(Action::CreateGroup {
            tabs: vec![tabs[1].clone(), tabs[2].clone(), tabs[3].clone()],
            name: "Reading".into(),
        });
        shot.act(Action::ActivateTab {
            tab: tabs[active.map_or(5, |ix| ix + 1)].clone(),
        });
        let group = shot
            .host
            .store()
            .snapshot()
            .group_of(tabs[1].as_str())
            .map(|g| g.id.clone())
            .expect("the group");
        let fold = |collapsed| Action::UpdateGroup {
            group: group.clone(),
            patch: ardia_state::actions::GroupPatch {
                collapsed: Some(collapsed),
                ..Default::default()
            },
        };
        if unfold {
            shot.act(fold(true));
        }
        roll(
            &mut shot,
            Film {
                name,
                lead: None,
                act: fold(!unfold),
                frames: 12,
                width: 200,
                height: 400,
            },
        );
    }

    fn film_folding_a_group_holding_the_active_tab() {
        film_a_group_folding("fold-holding-active", Some(0), false);
    }

    fn film_unfolding_a_group_holding_the_active_tab() {
        film_a_group_folding("unfold-holding-active", Some(0), true);
    }

    fn film_folding_a_group_with_the_active_tab_outside() {
        film_a_group_folding("fold-active-outside", None, false);
    }

    fn film_a_space_switch_between_top_apps_and_none() {
        for appearance in ["dark", "light"] {
            let mut spaces = None;
            let mut shot = Shot::open(|host, window| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("addressBar", "sidebar")
                        .set("appearance", appearance),
                    from_sync: false,
                });
                let open = |name: &str| -> TabId {
                    host.store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some(format!("https://{name}.example/")),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab
                        .expect("the tab")
                };
                let (home, top_row) = {
                    let state = host.store().snapshot();
                    let opened = state.window(window.as_str()).expect("the window");
                    (
                        opened.profile_id.clone(),
                        opened
                            .active_tab()
                            .cloned()
                            .expect("the window's first tab"),
                    )
                };
                for name in ["tasks", "search"] {
                    host.dispatch(Action::SetPin {
                        tab: open(name),
                        pin: Some(ardia_state::model::TabPin::TILE),
                    });
                }
                open("home-second");
                host.dispatch(Action::ActivateTab { tab: top_row });
                host.dispatch(Action::CreateProfile {
                    name: "Work".into(),
                    color: None,
                    icon: None,
                });
                let work = host
                    .store()
                    .snapshot()
                    .profile_order
                    .iter()
                    .find(|p| **p != home)
                    .cloned()
                    .expect("the work space");
                host.dispatch(Action::SwitchProfile {
                    window: window.clone(),
                    profile: work.clone(),
                });
                let work_top = host
                    .store()
                    .snapshot()
                    .window(window.as_str())
                    .and_then(|opened| opened.active_tab().cloned());
                let first = open("work-first");
                open("work-second");
                host.dispatch(Action::ActivateTab {
                    tab: work_top.unwrap_or(first),
                });
                host.dispatch(Action::SwitchProfile {
                    window: window.clone(),
                    profile: home.clone(),
                });
                spaces = Some((home, work));
            });
            let (home, work) = spaces.expect("two spaces");
            let name = format!("space-switch-top-apps-{appearance}");
            for _ in 0..15 {
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                shot.film_frame(&name, 0, 240, 240);
            }
            let mut n = 0;
            for profile in [work, home] {
                shot.host.dispatch(Action::SwitchProfile {
                    window: shot.window.clone(),
                    profile,
                });
                for _ in 0..30 {
                    n += 1;
                    shot.film_frame(&name, n, 240, 240);
                    ardia_ui::sidebar::motion_clock::advance(FRAME);
                }
            }
        }
    }

    fn native_edge(shot: &mut Shot, at: Point<Pixels>, over: bool) {
        let scale = ardia_ui::scale::current();
        let window = shot.window.clone();
        shot.host.native_sidebar_edge(
            &window,
            ardia_ui::sidebar::edge_peek::SidebarEdgeEvent {
                over,
                point: [f32::from(at.x) * scale, f32::from(at.y) * scale],
                ..Default::default()
            },
        );
        shot.settle();
    }

    fn page_full_screen(shot: &mut Shot, on: bool) {
        let tab = shot
            .host
            .store()
            .snapshot()
            .active_tab(shot.window.as_str())
            .expect("an active tab")
            .id
            .clone();
        shot.act(Action::UpdatePage {
            tab,
            update: ardia_state::actions::PageUpdate {
                fullscreen: Some(on),
                ..Default::default()
            },
        });
    }

    fn shoot_the_full_screen_edge_sidebar_dismissed() {
        for (how, address_bar) in [("command-s", "toolbar"), ("hide-button", "sidebar")] {
            let mut shot = Shot::open(|host, window| {
                titled_tabs(host, window, 5);
            });
            shot.act(Action::UpdateSettings {
                patch: SettingsPatch::new().set("addressBar", address_bar),
                from_sync: false,
            });
            let window = shot.window.clone();
            shot.act(Action::ToggleSidebar { window });
            page_full_screen(&mut shot, true);
            let edge = gpui::point(gpui::px(1.0), gpui::px(300.0));
            shot.pointer(gpui::point(gpui::px(600.0), gpui::px(300.0)));
            shot.pointer(edge);
            shot.save(
                &format!("full-screen-edge-sidebar-{how}-1-revealed"),
                0,
                2000,
            );
            if address_bar == "sidebar" {
                let button = bounds_of(&mut shot, "arc-sidebar-toggle").center();
                shot.pointer(button);
                mouse(
                    &mut shot,
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: button,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                );
                mouse(
                    &mut shot,
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: button,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                    }),
                );
                native_edge(&mut shot, button, false);
            } else {
                key(&mut shot, "cmd-s");
                native_edge(&mut shot, edge, true);
            }
            shot.save(
                &format!("full-screen-edge-sidebar-{how}-2-pressed"),
                0,
                2000,
            );
            page_full_screen(&mut shot, false);
            shot.pointer(gpui::point(gpui::px(600.0), gpui::px(300.0)));
            native_edge(
                &mut shot,
                gpui::point(gpui::px(600.0), gpui::px(300.0)),
                false,
            );
            shot.save(
                &format!("full-screen-edge-sidebar-{how}-3-left-full-screen"),
                0,
                2000,
            );
        }
    }

    fn film_the_sidebar_closing() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
        shot.act(Action::ActivateTab {
            tab: tabs[3].clone(),
        });
        let window = shot.window.clone();
        roll(
            &mut shot,
            Film {
                name: "sidebar-close",
                lead: None,
                act: Action::ToggleSidebar { window },
                frames: 14,
                width: 260,
                height: 460,
            },
        );
    }

    fn classic_grain_window() -> Shot {
        Shot::open(|host, window| {
            titled_tabs(host, window, 6);
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", "dark")
                    .set("spacesFollowAppearance", false),
                from_sync: false,
            });
            gradient_theme(host, "dark");
            host.dispatch(Action::SetTabLayout {
                window: Some(window.clone()),
                layout: TabLayout::Top,
            });
        })
    }

    const CLASSIC_FILM: (u32, u32) = (2000, 2000);

    fn film_classic_tabs_hiding_and_showing() {
        let mut shot = classic_grain_window();
        let window = shot.window.clone();
        for name in ["classic-tabs-hide", "classic-tabs-show"] {
            roll(
                &mut shot,
                Film {
                    name,
                    lead: None,
                    act: Action::ToggleSidebar {
                        window: window.clone(),
                    },
                    frames: 24,
                    width: CLASSIC_FILM.0,
                    height: CLASSIC_FILM.1,
                },
            );
        }
    }

    fn film_the_classic_strip_peeking_from_the_top_edge() {
        let mut shot = classic_grain_window();
        let window = shot.window.clone();
        shot.act(Action::ToggleSidebar { window });
        let name = "classic-strip-peek";
        let frame = std::time::Duration::from_micros(16_667);
        let away = gpui::point(gpui::px(480.), gpui::px(420.));
        let edge = gpui::point(gpui::px(480.), gpui::px(2.));
        let on_strip = gpui::point(gpui::px(480.), gpui::px(24.));
        ardia_ui::sidebar::motion_clock::step_by_hand();
        let mut n = 0;
        for (at, frames) in [(away, 8), (edge, 2), (on_strip, 30), (away, 40)] {
            mouse(
                &mut shot,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    pressed_button: None,
                    modifiers: Modifiers::none(),
                }),
            );
            for _ in 0..frames {
                shot.film_frame(name, n, CLASSIC_FILM.0, CLASSIC_FILM.1);
                ardia_ui::sidebar::motion_clock::advance(frame);
                n += 1;
            }
        }
        ardia_ui::sidebar::motion_clock::run_freely();
    }

    enum Step {
        Down(Point<Pixels>),
        Move(Point<Pixels>),
        Up(Point<Pixels>),
        Wait(usize),
    }

    fn mouse(shot: &mut Shot, input: PlatformInput) {
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("the window is open");
        shot.cx.run_until_parked();
    }

    fn drive(shot: &mut Shot, name: &str, steps: Vec<Step>, width: u32, height: u32) {
        let mut n = 0;
        let tick = |shot: &mut Shot, n: &mut usize| {
            std::thread::sleep(FRAME);
            ardia_ui::sidebar::motion_clock::advance(FRAME);
            *n += 1;
            shot.film_frame(name, *n, width, height);
        };
        shot.film_frame(name, 0, width, height);
        for step in steps {
            match step {
                Step::Down(at) => mouse(
                    shot,
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                ),
                Step::Move(at) => mouse(
                    shot,
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::none(),
                    }),
                ),
                Step::Up(at) => mouse(
                    shot,
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                    }),
                ),
                Step::Wait(frames) => {
                    for _ in 0..frames {
                        tick(shot, &mut n);
                    }
                    continue;
                }
            }
            tick(shot, &mut n);
        }
    }

    fn placed(shot: &mut Shot, key: &str) -> (f32, f32, f32) {
        shot.settle();
        ardia_ui::sidebar::list_motion::row_frames(shot.window.as_str())
            .into_iter()
            .find(|(id, ..)| id.as_str() == key)
            .map(|(_, top, left, width)| (top, left, width))
            .unwrap_or_else(|| panic!("row {key} is placed"))
    }

    fn row_centre(shot: &mut Shot, key: &str) -> Point<Pixels> {
        let (top, left, width) = placed(shot, key);
        let height = ardia_theme::layout::sidebar::row_height();
        gpui::point(gpui::px(left + width / 2.0), gpui::px(top + height / 2.0))
    }

    fn chip_centre(shot: &mut Shot, split_key: &str, index: usize, panes: usize) -> Point<Pixels> {
        let (top, left, width) = placed(shot, split_key);
        let inset = 4.0;
        let gap = 4.0;
        let chip = (width - inset * 2.0 - gap * (panes as f32 - 1.0)) / panes as f32;
        let height = ardia_theme::layout::sidebar::row_height();
        gpui::point(
            gpui::px(left + inset + index as f32 * (chip + gap) + chip / 2.0),
            gpui::px(top + height / 2.0),
        )
    }

    fn nudge(at: Point<Pixels>, x: f32, y: f32) -> Point<Pixels> {
        gpui::point(at.x + gpui::px(x), at.y + gpui::px(y))
    }

    fn path(from: Point<Pixels>, to: Point<Pixels>, steps: usize) -> Vec<Step> {
        (1..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                Step::Move(gpui::point(
                    from.x + (to.x - from.x) * t,
                    from.y + (to.y - from.y) * t,
                ))
            })
            .collect()
    }

    fn film_holding_a_tab_on_another() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
        shot.act(Action::ActivateTab {
            tab: tabs[4].clone(),
        });
        let from = row_centre(&mut shot, tabs[5].as_str());
        let onto = row_centre(&mut shot, tabs[1].as_str());
        let lifted = nudge(from, 0.0, -12.0);
        let mut steps = vec![Step::Down(from), Step::Move(lifted)];
        steps.extend(path(lifted, onto, 8));
        steps.push(Step::Wait(6));
        steps.push(Step::Wait(12));
        steps.push(Step::Move(nudge(onto, 1.0, 0.0)));
        steps.push(Step::Wait(6));
        steps.push(Step::Up(nudge(onto, 1.0, 0.0)));
        steps.push(Step::Wait(14));
        drive(&mut shot, "hold-on-tab", steps, 220, 420);
    }

    fn film_a_row_dropped_under_a_pinned_group() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 5));
        shot.act(Action::GroupTabs {
            tabs: vec![tabs[0].clone(), tabs[1].clone()],
            name: "Work".into(),
            pinned: true,
        });
        shot.act(Action::ActivateTab {
            tab: tabs[3].clone(),
        });
        let last = row_centre(&mut shot, tabs[1].as_str());
        let from = row_centre(&mut shot, tabs[4].as_str());
        let list_top = ardia_ui::sidebar::list_motion::row_frames(shot.window.as_str())
            .into_iter()
            .filter(|(id, ..)| *id != tabs[0] && *id != tabs[1] && !id.as_str().starts_with('~'))
            .map(|(_, top, ..)| top)
            .fold(f32::MAX, f32::min);
        let under = gpui::point(last.x, gpui::px(list_top - 8.0));
        let lifted = nudge(from, 0.0, -12.0);
        let mut steps = vec![Step::Down(from), Step::Move(lifted)];
        steps.extend(path(lifted, under, 16));
        steps.push(Step::Wait(10));
        steps.push(Step::Up(under));
        steps.push(Step::Wait(14));
        drive(&mut shot, "drop-under-pinned-group", steps, 220, 420);
    }

    fn split_film_stage() -> (Shot, Vec<TabId>, String) {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
        shot.act(Action::SplitTabs {
            tabs: vec![tabs[1].clone(), tabs[2].clone()],
            orientation: ardia_state::model::Orientation::Horizontal,
        });
        shot.act(Action::ActivateTab {
            tab: tabs[4].clone(),
        });
        let split = shot
            .host
            .store()
            .snapshot()
            .split_of(tabs[1].as_str())
            .map(|s| format!("~split:{}", s.id.as_str()))
            .expect("the split");
        (shot, tabs, split)
    }

    fn shoot_the_tab_switcher_over_a_split() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 4));
        shot.act(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("tabSwitcherOrder", "recent")
                .set("tabSwitcherView", "thumbnails"),
            from_sync: false,
        });
        shot.act(Action::SplitTabs {
            tabs: vec![tabs[1].clone(), tabs[2].clone()],
            orientation: ardia_state::model::Orientation::Horizontal,
        });
        for tab in [&tabs[3], &tabs[0], &tabs[1], &tabs[2]] {
            shot.act(Action::ActivateTab { tab: tab.clone() });
        }
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke: gpui::Keystroke::parse("ctrl-tab").expect("a keystroke"),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .expect("the window is open");
        shot.settle();
        assert!(
            ardia_ui::sidebar::tab_switcher::is_open(shot.window.as_str()),
            "the switcher stays open while its keys are held"
        );
        shot.save("tab-switcher-split", 0, 2000);
    }

    fn key(shot: &mut Shot, keys: &'static str) {
        press_key(shot, keys);
        shot.settle();
    }

    fn press_key(shot: &mut Shot, keys: &'static str) {
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke: gpui::Keystroke::parse(keys).expect("a keystroke"),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .expect("the window is open");
        shot.cx.run_until_parked();
    }

    fn shoot_the_copy_url_hint_after_copying_the_address() {
        let layouts = [
            ("toolbar", None, "toolbar"),
            ("sidebar", None, "sidebar"),
            ("sidebar-auto-hide", Some("autoHideTabs"), "sidebar"),
            ("minimalism", Some("minimalismMode"), "toolbar"),
        ];
        for (layout, flag, address_bar) in layouts {
            for look in ["light", "dark"] {
                shoot_the_copy_url_hint_in(layout, flag, address_bar, look);
            }
        }
    }

    fn shoot_the_copy_url_hint_in(layout: &str, flag: Option<&str>, address_bar: &str, look: &str) {
        let mut shot = Shot::open(|host, _| {
            let mut patch = SettingsPatch::new()
                .set("appearance", look)
                .set("addressBar", address_bar);
            if let Some(setting) = flag {
                patch = patch.set(setting, true);
            }
            host.dispatch(Action::UpdateSettings {
                patch,
                from_sync: false,
            });
        });
        key(&mut shot, "cmd-l");
        key(&mut shot, "cmd-c");
        key(&mut shot, "escape");
        for _ in 0..10 {
            shot.cx.advance_clock(std::time::Duration::from_millis(100));
            shot.settle();
        }
        assert!(
            shot.cx
                .update_window(shot.handle, |_, window, _| window
                    .debug_bounds("toast-keys")
                    .is_some())
                .expect("the window is open"),
            "the hint's keycap is drawn in the {layout} layout"
        );
        shot.save(&format!("copy-url-hint-{layout}-{look}"), 0, 2000);
    }

    fn film_the_copy_url_hint_arriving() {
        for look in ["light", "dark"] {
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
            });
            key(&mut shot, "cmd-l");
            key(&mut shot, "cmd-c");
            press_key(&mut shot, "escape");
            for n in 0..48 {
                save_toast_frame(&mut shot, &format!("copy-url-hint-film-{look}"), n);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
            }
        }
    }

    fn save_toast_frame(shot: &mut Shot, name: &str, n: usize) {
        shot.cx
            .update_window(shot.handle, |_, window, _| window.refresh())
            .expect("the window is open");
        shot.cx.run_until_parked();
        let image = shot
            .cx
            .capture_screenshot(shot.handle)
            .expect("an offscreen render");
        let (viewport, toasts) = shot
            .cx
            .update_window(shot.handle, |_, window, _| {
                (
                    f32::from(window.viewport_size().width),
                    window.debug_bounds("toasts"),
                )
            })
            .expect("the window is open");
        let toasts = toasts.expect("the hint's layer is drawn");
        let scale = image.width() as f32 / viewport;
        let centre = f32::from(toasts.center().x);
        let (width, height) = (520.0, 90.0);
        let left = ((centre - width / 2.0).max(0.0) * scale) as u32;
        let top = ((f32::from(toasts.origin.y) - 20.0).max(0.0) * scale) as u32;
        let w = ((width * scale) as u32).min(image.width() - left);
        let h = ((height * scale) as u32).min(image.height() - top);
        let crop = image::imageops::crop_imm(&image, left, top, w, h).to_image();
        let dir = shots_dir();
        let label = shot_label();
        crop.save(dir.join(format!("{name}-{label}-{n:02}.png")))
            .expect("the png is written");
    }

    fn film_a_split_pane_reordered() {
        let (mut shot, _, split) = split_film_stage();
        let a = chip_centre(&mut shot, &split, 0, 2);
        let b = chip_centre(&mut shot, &split, 1, 2);
        let lifted = nudge(a, 14.0, 0.0);
        let mut steps = vec![Step::Down(a), Step::Move(lifted)];
        steps.extend(path(lifted, b, 8));
        steps.push(Step::Wait(8));
        steps.push(Step::Up(b));
        steps.push(Step::Wait(10));
        drive(&mut shot, "split-pane-reorder", steps, 220, 420);
    }

    fn film_a_split_pane_dragged_out() {
        let (mut shot, tabs, split) = split_film_stage();
        let a = chip_centre(&mut shot, &split, 0, 2);
        let onto = nudge(row_centre(&mut shot, tabs[4].as_str()), 0.0, 8.0);
        let lifted = nudge(a, 0.0, 14.0);
        let mut steps = vec![Step::Down(a), Step::Move(lifted)];
        steps.extend(path(lifted, onto, 10));
        steps.push(Step::Wait(8));
        steps.push(Step::Up(onto));
        steps.push(Step::Wait(14));
        drive(&mut shot, "split-pane-drag-out", steps, 220, 420);
    }

    fn bounds_of(shot: &mut Shot, selector: &str) -> gpui::Bounds<Pixels> {
        shot.settle();
        shot.cx
            .update_window(shot.handle, |_, window, _| window.debug_bounds(selector))
            .expect("the window is open")
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    }

    fn film_a_top_app_dragged_into_split_view() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 4));
        shot.act(Action::SetPin {
            tab: tabs[0].clone(),
            pin: Some(ardia_state::model::TabPin::TILE),
        });
        shot.act(Action::ActivateTab {
            tab: tabs[2].clone(),
        });
        let tile = bounds_of(&mut shot, &format!("tile:{}", tabs[0].as_str())).center();
        let page = bounds_of(&mut shot, "page");
        let edge = gpui::point(
            page.origin.x + page.size.width - gpui::px(40.0),
            page.center().y,
        );
        let lifted = nudge(tile, 12.0, 8.0);
        let mut steps = vec![Step::Down(tile), Step::Move(lifted)];
        steps.extend(path(lifted, edge, 16));
        steps.push(Step::Wait(10));
        steps.push(Step::Up(edge));
        steps.push(Step::Wait(30));
        let width = f32::from(page.origin.x + page.size.width) as u32;
        let height = f32::from(page.origin.y + page.size.height) as u32;
        drive(&mut shot, "top-app-split", steps, width, height);
    }

    fn film_a_top_app_held_on_a_sidebar_tab() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| {
            tabs = titled_tabs(host, window, 4);
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("tabHold", "split"),
                from_sync: false,
            });
        });
        shot.act(Action::SetPin {
            tab: tabs[0].clone(),
            pin: Some(ardia_state::model::TabPin::TILE),
        });
        shot.act(Action::ActivateTab {
            tab: tabs[2].clone(),
        });
        let tile = bounds_of(&mut shot, &format!("tile:{}", tabs[0].as_str())).center();
        let (top, left, width) = placed(&mut shot, tabs[2].as_str());
        let height = ardia_theme::layout::sidebar::row_height();
        let right = gpui::point(gpui::px(left + width * 0.75), gpui::px(top + height / 2.0));
        let lifted = nudge(tile, 0.0, 12.0);
        let mut steps = vec![Step::Down(tile), Step::Move(lifted)];
        steps.extend(path(lifted, right, 12));
        steps.push(Step::Wait(24));
        steps.push(Step::Move(nudge(right, 1.0, 0.0)));
        steps.push(Step::Wait(4));
        steps.push(Step::Up(nudge(right, 1.0, 0.0)));
        steps.push(Step::Wait(30));
        let page = bounds_of(&mut shot, "page");
        let width = f32::from(page.origin.x + page.size.width) as u32;
        let height = f32::from(page.origin.y + page.size.height) as u32;
        drive(&mut shot, "top-app-sidebar-split", steps, width, height);
    }

    fn film_a_pinned_folder_opening() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 6));
        for tab in &tabs[..4] {
            shot.act(Action::SetPin {
                tab: tab.clone(),
                pin: Some(ardia_state::model::TabPin::TILE),
            });
        }
        shot.act(Action::AddToTileFolder {
            tabs: tabs[1..4].to_vec(),
            onto: tabs[0].clone(),
            before: None,
        });
        shot.act(Action::ActivateTab {
            tab: tabs[5].clone(),
        });
        let (top, left, width) = placed(&mut shot, tabs[4].as_str());
        let tile = gpui::point(gpui::px(left + width / 2.0), gpui::px(top - 76.0));
        let steps = vec![
            Step::Move(tile),
            Step::Wait(4),
            Step::Down(tile),
            Step::Wait(3),
            Step::Up(tile),
            Step::Wait(14),
        ];
        drive(&mut shot, "pinned-folder-open", steps, 260, 420);
    }

    fn stacked_pr(
        number: u64,
        title: &str,
        section: ardia_state::live::PullRequestSection,
        branches: (&str, &str),
    ) -> ardia_state::live::LiveItem {
        use ardia_state::live::{LiveItem, LiveSourceId, Mergeable, PullRequestInfo};
        LiveItem {
            id: format!("acme/app#{number}"),
            source: LiveSourceId::Github,
            url: format!("https://github.com/acme/app/pull/{number}"),
            title: title.into(),
            subtitle: String::new(),
            icon: None,
            updated_at: 0,
            section: Some(section),
            pr: Some(PullRequestInfo {
                number,
                repo: "acme/app".into(),
                author: "sam".into(),
                author_avatar: None,
                draft: false,
                head_ref: branches.0.into(),
                base_ref: branches.1.into(),
                review: None,
                mergeable: Mergeable::Unknown,
                checks: Vec::new(),
                comments: 0,
                comments_unknown: false,
                unresolved_threads: 0,
                additions: 0,
                deletions: 0,
                changed_files: 0,
                labels: Vec::new(),
                stack: None,
            }),
            doc: None,
        }
    }

    fn film_a_cross_section_stack_in_a_live_folder() {
        use ardia_state::live::github::with_stacks;
        use ardia_state::live::{LiveFolderKind, LiveState, PullRequestSection};
        use std::collections::{HashMap, HashSet};
        const NAME: &str = "live-folder-cross-section-stack";
        const SIZE: (u32, u32) = (300, 560);
        let mut live = LiveState::default();
        let mut shot = Shot::open(|host, window| {
            let profile = host
                .store()
                .snapshot()
                .window(window.as_str())
                .expect("the window")
                .profile_id
                .clone();
            let folder = live.create_folder(
                "lf".into(),
                profile.as_str(),
                LiveFolderKind::PullRequests,
                None,
                0,
            );
            live.update_folder(&folder, |f| f.collapsed = true);
            let fetched = with_stacks(vec![
                stacked_pr(
                    812,
                    "Docs: refresh the setup guide",
                    PullRequestSection::Authored,
                    ("docs", "main"),
                ),
                stacked_pr(
                    901,
                    "Sessions: extract the store",
                    PullRequestSection::Review,
                    ("store", "main"),
                ),
                stacked_pr(
                    902,
                    "Sessions: move the API onto the store",
                    PullRequestSection::Team,
                    ("store-api", "store"),
                ),
                stacked_pr(
                    903,
                    "Sessions: rebuild the panel on the API",
                    PullRequestSection::Team,
                    ("store-ui", "store-api"),
                ),
                stacked_pr(
                    870,
                    "Uploads: deflake the resume test",
                    PullRequestSection::Team,
                    ("uploads", "main"),
                ),
            ]);
            live.apply_fetch(
                &folder,
                fetched,
                &HashMap::new(),
                1,
                &HashSet::new(),
                &HashSet::new(),
            );
            host.set_live(live.clone());
        });
        let header = shot
            .cx
            .update_window(shot.handle, |_, window, _| {
                window.debug_bounds("live-folder-header")
            })
            .expect("the window is open")
            .expect("the live folder header is drawn");
        let at = header.center();
        let mut n = 0;
        let mut roll_frames = |shot: &mut Shot, count: usize| {
            for _ in 0..count {
                shot.film_frame(NAME, n, SIZE.0, SIZE.1);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                n += 1;
            }
        };
        roll_frames(&mut shot, 20);
        mouse(
            &mut shot,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
                first_mouse: false,
            }),
        );
        mouse(
            &mut shot,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
            }),
        );
        for call in shot.host.take_calls() {
            if let ardia_ui::mock::HostCall::Live(command) = call {
                live.apply_local(&command, 2);
            }
        }
        assert!(
            !live.folders["lf"].collapsed,
            "the click on the header opens the folder"
        );
        shot.host.set_live(live);
        roll_frames(&mut shot, 60);
    }

    fn shoot_split_top_apps() {
        for appearance in ["light", "dark"] {
            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", appearance),
                    from_sync: false,
                });
                for (url, title) in [
                    ("https://mail.example/", "Mail"),
                    ("https://chat.example/a", "Chat"),
                    ("https://chat.example/b", "Chat"),
                    ("https://notes.example/", "Notes"),
                ] {
                    let tab = host
                        .store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some(url.into()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab
                        .expect("a tab id");
                    host.dispatch(Action::UpdatePage {
                        tab: tab.clone(),
                        update: ardia_state::actions::PageUpdate {
                            title: Some(title.into()),
                            ..Default::default()
                        },
                    });
                    tabs.push(tab);
                }
            });
            for tab in &tabs[..3] {
                shot.act(Action::SetPin {
                    tab: tab.clone(),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
            }
            shot.act(Action::SplitTabs {
                tabs: vec![tabs[1].clone(), tabs[2].clone()],
                orientation: ardia_state::model::Orientation::Horizontal,
            });
            for (focus, label) in [(1, "left-focused"), (2, "right-focused"), (3, "other-page")] {
                shot.act(Action::ActivateTab {
                    tab: tabs[focus].clone(),
                });
                shot.save(&format!("split-top-apps-{appearance}-{label}"), 0, 240);
            }
        }
    }

    fn shoot_a_saved_layout_put_back() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 9));
        for tab in &tabs[..3] {
            shot.act(Action::SetPin {
                tab: tab.clone(),
                pin: Some(ardia_state::model::TabPin::TILE),
            });
        }
        shot.act(Action::AddToTileFolder {
            tabs: vec![tabs[1].clone()],
            onto: tabs[0].clone(),
            before: None,
        });
        shot.act(Action::SetPin {
            tab: tabs[3].clone(),
            pin: Some(ardia_state::model::TabPin::Row),
        });
        shot.act(Action::GroupTabs {
            tabs: tabs[4..7].to_vec(),
            name: "Work".into(),
            pinned: false,
        });
        shot.act(Action::GroupTabs {
            tabs: tabs[5..7].to_vec(),
            name: "Specs".into(),
            pinned: false,
        });
        let work = shot
            .host
            .store()
            .snapshot()
            .group_of(tabs[4].as_str())
            .map(|g| g.id.clone())
            .expect("the group");
        shot.act(Action::UpdateGroup {
            group: work,
            patch: ardia_state::actions::GroupPatch {
                color: Some(Some(ardia_state::groups::GroupColor::Blue)),
                ..Default::default()
            },
        });
        shot.act(Action::SplitTabs {
            tabs: tabs[7..9].to_vec(),
            orientation: ardia_state::model::Orientation::Horizontal,
        });
        shot.act(Action::ActivateTab {
            tab: tabs[7].clone(),
        });
        shot.save("restore-layout-saved", 0, 560);
        let saved = ardia_state::saved_layout::SavedLayout::of(
            &shot.host.store().snapshot(),
            &shot.window,
            None,
        )
        .expect("the window's layout");
        shot.act(Action::CloseTabs {
            tabs: tabs[4..].to_vec(),
            last_closes_window: false,
        });
        for site in ["elsewhere", "another"] {
            shot.act(Action::NewTab {
                window: shot.window.clone(),
                tab: NewTab {
                    url: Some(format!("https://{site}.example/")),
                    ..NewTab::default()
                },
            });
        }
        shot.save("restore-layout-changed", 0, 560);
        shot.host
            .store()
            .dispatch(Action::RestoreLayout {
                window: shot.window.clone(),
                layout: Box::new(saved),
                close_others: true,
            })
            .expect("the saved layout goes back")
            .layout
            .expect("a restored layout");
        shot.settle();
        shot.save("restore-layout-restored", 0, 560);
    }

    fn shoot_grouping_across_a_nested_group() {
        let mut shot = Shot::open(|host, window| {
            let tabs = titled_tabs(host, window, 4);
            let group = |tabs: Vec<TabId>, name: &str| {
                host.dispatch(Action::GroupTabs {
                    tabs,
                    name: name.into(),
                    pinned: false,
                });
            };
            group(tabs[..3].to_vec(), "Work");
            group(vec![tabs[0].clone(), tabs[1].clone()], "Inner");
            group(vec![tabs[1].clone(), tabs[2].clone()], "Picked");
        });
        shot.settle();
        shot.save("nested-group", 0, 420);
    }

    fn click(shot: &mut Shot, at: Point<Pixels>, click_count: usize) {
        mouse(
            shot,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            }),
        );
        mouse(
            shot,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count,
            }),
        );
    }

    fn film_rapid_closes_landing_on_the_next_row() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| tabs = titled_tabs(host, window, 4));
        let mut rows: Vec<(f32, TabId)> = tabs
            .iter()
            .map(|tab| {
                let row = bounds_of(&mut shot, &format!("tab-row:{}", tab.as_str()));
                (f32::from(row.top()), tab.clone())
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = rows[0].1.clone();
        let second = rows[1].1.clone();
        let name = "rapid-close-rename";
        let row = bounds_of(&mut shot, &format!("tab-row:{}", first.as_str()));
        shot.pointer(row.center());
        let close = bounds_of(&mut shot, "row-close");
        shot.film_frame(name, 0, 560, 360);
        click(&mut shot, close.center(), 1);
        shot.settle();
        shot.film_frame(name, 1, 560, 360);
        let beside = Point::new(close.left() - gpui::px(3.), close.center().y);
        click(&mut shot, beside, 2);
        shot.settle();
        shot.film_frame(name, 2, 560, 360);
        let renaming = shot
            .cx
            .update_window(shot.handle, |_, window, _| {
                window.debug_bounds("rename-input").is_some()
            })
            .expect("the window is open");
        let state = shot.host.store().snapshot();
        eprintln!(
            "{name}: closed {} renaming {renaming} second active {}",
            state.tab(first.as_str()).is_none(),
            state
                .window(shot.window.as_str())
                .and_then(|w| w.active_tab().cloned())
                .is_some_and(|active| active == second)
        );
    }

    fn shoot_the_sidebar_edge_double_clicked_under_a_theme_width() {
        let mut problems = Vec::new();
        let look = ardia_theme::theme_look::parse_look(
            "wide.json",
            serde_json::json!({"metrics": {"sidebarWidth": 236}})
                .as_object()
                .expect("an object"),
            &mut problems,
        );
        assert!(problems.is_empty(), "{problems:?}");
        ardia_theme::theme_look::set_active_look(look);
        let mut shot = Shot::open(|host, window| {
            titled_tabs(host, window, 5);
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("sidebarWidth", 320.0),
                from_sync: false,
            });
        });
        let name = "sidebar-theme-width-reset";
        shot.film_frame(name, 0, 560, 360);
        let edge = bounds_of(&mut shot, "sidebar-resize").center();
        for click_count in 1..=2 {
            mouse(
                &mut shot,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: edge,
                    modifiers: Modifiers::none(),
                    click_count,
                    first_mouse: false,
                }),
            );
            mouse(
                &mut shot,
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: edge,
                    modifiers: Modifiers::none(),
                    click_count,
                }),
            );
        }
        shot.settle();
        shot.film_frame(name, 1, 560, 360);
        eprintln!(
            "{name}: sidebarWidth {}",
            shot.host.store().snapshot().settings.sidebar_width
        );
        ardia_theme::theme_look::set_active_look(None);
    }

    fn shoot_the_selected_row_resting_and_lifted_in_dark_green() {
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| {
            tabs = titled_tabs(host, window, 7);
            let profile = host
                .store()
                .snapshot()
                .window(window.as_str())
                .map(|w| w.profile_id.clone())
                .expect("the window's profile");
            host.dispatch(Action::UpdateProfile {
                profile,
                patch: ardia_state::ProfilePatch {
                    color: Some(ardia_theme::ProfileColor::Green),
                    ..Default::default()
                },
            });
        });
        shot.act(Action::ActivateTab {
            tab: tabs[3].clone(),
        });
        shot.film_frame("selected-row-dark-green", 0, 200, 420);
        let from = row_centre(&mut shot, tabs[3].as_str());
        let steps = vec![
            Step::Down(from),
            Step::Move(nudge(from, 0.0, 4.0)),
            Step::Move(nudge(from, 0.0, 8.0)),
            Step::Move(nudge(from, 0.0, 12.0)),
            Step::Wait(24),
        ];
        drive(&mut shot, "lifted-row-dark-green", steps, 200, 420);
        mouse(
            &mut shot,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: nudge(from, 0.0, 12.0),
                modifiers: Modifiers::none(),
                click_count: 1,
            }),
        );
    }

    fn shoot_the_on_launch_choices_in_settings() {
        for appearance in ["light", "dark"] {
            let mut shot = Shot::settings(
                Pane::General,
                SettingsPatch::new()
                    .set("appearance", appearance)
                    .set("restoreSession", true)
                    .set("restoreTabsUnloaded", true),
                |_| {},
            );
            let (top, height) = reveal(&mut shot, "popup:general.windowsAndTabs");
            shot.save(&format!("on-launch-row-{appearance}"), top, height);
            let at = bounds_of(&mut shot, "popup:general.windowsAndTabs").center();
            click(&mut shot, at, 1);
            shot.save(&format!("on-launch-menu-{appearance}"), top, height + 80);
        }
    }

    fn shoot_a_launch_with_tabs_kept_unloaded() {
        for appearance in ["light", "dark"] {
            for (unloaded, mode) in [
                (false, "keep-windows-and-tabs"),
                (true, "keep-tabs-unloaded"),
            ] {
                let shot = Shot::open(|host, window| {
                    let tabs = tabs_awake_in_chromium(host, window, appearance, TabLayout::Sidebar);
                    host.dispatch(Action::ActivateTab {
                        tab: tabs[2].clone(),
                    });
                    host.dispatch(Action::UpdateSettings {
                        patch: SettingsPatch::new()
                            .set("restoreSession", true)
                            .set("restoreTabsUnloaded", unloaded),
                        from_sync: false,
                    });
                });
                let mut shot = shot.relaunched();
                shot.film_frame(&format!("launch-{mode}-{appearance}"), 0, 900, 520);
            }
        }
    }

    fn shoot_the_auto_hide_tabs_row_in_settings() {
        for dark in [false, true] {
            let mut shot = Shot::settings(
                Pane::Tabs,
                SettingsPatch::new().set("appearance", if dark { "dark" } else { "light" }),
                |_| {},
            );
            shot.save(
                if dark {
                    "settings-tabs-auto-hide-dark"
                } else {
                    "settings-tabs-auto-hide-light"
                },
                0,
                420,
            );
        }
    }

    fn shoot_the_import_window_for_a_browser_without_data() {
        let listed = |id: &str, name: &str| ardia_ui::host_data::ImportBrowser {
            id: id.into(),
            name: name.into(),
            profiles: vec![ardia_ui::host_data::ImportBrowserProfile {
                id: "Default".into(),
                name: "Personal".into(),
                path: format!("/browsers/{id}"),
                is_default: true,
                ..Default::default()
            }],
            kinds: ["bookmarks", "history", "passwords", "cookies"]
                .map(str::to_owned)
                .to_vec(),
            needs_keychain: true,
            ..Default::default()
        };
        for dark in [false, true] {
            let mut cx = headless();
            let host = MockUiHost::fresh();
            host.open_window(WindowKind::Main, Some("https://example.com/docs/start"))
                .expect("a window");
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("appearance", if dark { "dark" } else { "light" }),
                from_sync: false,
            });
            host.set_import_browsers(Some(vec![
                listed("chrome", "Google Chrome"),
                listed("arc", "Arc"),
                listed("firefox", "Firefox"),
            ]));
            let shared: Arc<dyn UiHost> = host.clone();
            let handle = cx
                .update(|cx| {
                    ardia_ui::import::request_source("helium", "Helium", cx);
                    ardia_ui::open_import_window(shared, cx)
                })
                .expect("import opens");
            let mut shot = Shot {
                cx,
                host,
                window: WindowId::new("import"),
                handle,
            };
            shot.settle();
            shot.save(
                if dark {
                    "import-missing-data-dark"
                } else {
                    "import-missing-data-light"
                },
                0,
                600,
            );
        }
    }

    fn settings_shot(language: &str, pane: Pane) -> Shot {
        Shot::settings(
            pane,
            SettingsPatch::new()
                .set("appearance", "light")
                .set("language", language),
            |_| {},
        )
    }

    fn reveal(shot: &mut Shot, selector: &str) -> (u32, u32) {
        let bounds = |shot: &mut Shot, selector: &str| {
            shot.cx
                .update_window(shot.handle, |_, window, _| window.debug_bounds(selector))
                .expect("the window is open")
        };
        for _ in 0..16 {
            let viewport = bounds(shot, "settings-card").expect("the settings card");
            let target = bounds(shot, selector);
            if target.is_some_and(|t| {
                t.origin.y >= viewport.origin.y
                    && t.origin.y + t.size.height <= viewport.origin.y + viewport.size.height
            }) {
                break;
            }
            let center = viewport.center();
            shot.cx
                .update_window(shot.handle, |_, window, cx| {
                    window.dispatch_event(
                        PlatformInput::Scroll(gpui::ScrollEvent {
                            position: center,
                            delta: gpui::ScrollDelta::Pixels(Point {
                                x: Pixels::from(0.0),
                                y: Pixels::from(-300.0),
                            }),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .expect("the window is open");
            shot.settle();
        }
        let target = bounds(shot, selector).expect("the row is drawn");
        let top = (f32::from(target.origin.y) - 90.0).max(0.0) as u32;
        (top, f32::from(target.size.height) as u32 + 240)
    }

    const CONTAINER_PAGES: [(&str, &str, Option<usize>); 5] = [
        ("https://mail.example.com/", "Work Inbox", Some(1)),
        ("https://bank.example.com/", "Checking Account", Some(2)),
        ("https://shop.example.com/", "Shopping Cart", Some(3)),
        ("https://docs.example.com/", "Team Docs", None),
        ("https://home.example.com/", "Family Photos", Some(0)),
    ];

    fn container_tabs(host: &MockUiHost, window: &WindowId) {
        let snapshot = host.store().snapshot();
        let profile = snapshot
            .window(window.as_str())
            .map(|w| w.profile_id.clone())
            .expect("the window's profile");
        let containers: Vec<ardia_state::ContainerId> = snapshot
            .profile(profile.as_str())
            .map(|p| p.containers.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default();
        for (url, title, container) in CONTAINER_PAGES {
            let tab = host
                .store()
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(url.into()),
                        ..NewTab::default()
                    },
                })
                .expect("a new tab")
                .tab
                .expect("its id");
            host.dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: ardia_state::actions::PageUpdate {
                    title: Some(title.into()),
                    ..Default::default()
                },
            });
            if let Some(index) = container {
                host.dispatch(Action::MoveTabToContainer {
                    tab,
                    container: containers.get(index).cloned(),
                });
            }
        }
    }

    fn shoot_tab_containers() {
        for appearance in ["light", "dark"] {
            for indicator in ["tint", "lines", "glossy"] {
                for (layout, name, height) in [
                    (TabLayout::Sidebar, "vertical", 420),
                    (TabLayout::Top, "horizontal", 60),
                ] {
                    let mut shot = Shot::open(|host, window| {
                        host.dispatch(Action::UpdateSettings {
                            patch: SettingsPatch::new()
                                .set("appearance", appearance)
                                .set("containerIndicator", indicator),
                            from_sync: false,
                        });
                        host.dispatch(Action::SetTabLayout {
                            window: Some(window.clone()),
                            layout,
                        });
                        container_tabs(host, window);
                    });
                    shot.save(
                        &format!("tab-containers-{name}-{appearance}-{indicator}"),
                        0,
                        height,
                    );
                }
            }
            let mut shot = settings_shot("en", Pane::Profiles);
            shot.act(Action::UpdateSettings {
                patch: SettingsPatch::new().set("appearance", appearance),
                from_sync: false,
            });
            let (top, height) = reveal(&mut shot, "setting:profiles.containers");
            shot.save(&format!("settings-containers-{appearance}"), top, height);
        }
    }

    fn shoot_the_save_passwords_note_in_settings() {
        use ardia_ui::settings::data::SettingsQuery;
        for appearance in ["light", "dark"] {
            let mut shot = Shot::settings(
                Pane::Profiles,
                SettingsPatch::new().set("appearance", appearance),
                |host| {
                    let profile = ardia_state::ProfileId::from(
                        host.store().snapshot().settings.default_profile_id.clone(),
                    );
                    host.set_profile_flags(
                        profile.clone(),
                        ardia_ui::ProfileFlags {
                            passwords_offered: false,
                            ..ardia_ui::ProfileFlags::default()
                        },
                    );
                    host.set_settings_value(
                        SettingsQuery::Extensions(profile),
                        serde_json::json!({"extensions": [{"id": "icloud", "name": "iCloud Passwords",
                            "enabled": true, "permissions": [
                                "Communicate with cooperating native applications",
                                ardia_state::extension_rules::PRIVACY_WARNING],
                            "apis": ["nativeMessaging", "privacy"]}]}),
                    );
                },
            );
            shot.cx
                .update_window(shot.handle, |root, _, cx| {
                    let view = root
                        .downcast::<ardia_ui::settings::SettingsWindowView>()
                        .expect("the settings view");
                    view.update(cx, |view, cx| {
                        view.reveal("profiles.offerToSavePasswords", cx)
                    });
                })
                .expect("the window is open");
            shot.settle();
            shot.save(&format!("settings-save-passwords-{appearance}"), 0, 2000);
        }
    }

    fn plugins_host(host: &MockUiHost) {
        use ardia_ui::host::{OfficialPlugin, OfficialPluginState, PluginDetail, PluginLine};
        use ardia_ui::plugins::disclosure::{
            AccessDisclosure, AccessItem, AccessToggle, Blast, ToggleState,
        };
        let path_line = "Puts the ardia command on your PATH so terminals, scripts and agents can run it even while Ardia is closed";
        host.set_official_plugins(
            Some(vec![OfficialPlugin {
                name: "cli".into(),
                title: "Command Line".into(),
                blurb: "Drive Ardia from your terminal or an agent.".into(),
                icon: "terminal.fill".into(),
                state: OfficialPluginState::Installed,
                version: Some("0.9.0".into()),
                update: None,
                example: Some("ardia tabs".into()),
            }]),
            None,
        );
        host.set_plugin_details(vec![
            PluginDetail {
                name: "cli".into(),
                title: "Command Line".into(),
                version: Some("0.9.0".into()),
                description: "Drive Ardia from your terminal or an agent.".into(),
                loads: true,
                official: true,
                programs: vec!["ardia".into()],
                consent: vec![
                    PluginLine {
                        icon: "terminal".into(),
                        text: "Ardia control: the ardia command and programs you let in can use every tab and page, your signed-in sites, and uploads and downloads".into(),
                    },
                    PluginLine {
                        icon: "terminal".into(),
                        text: format!("Subprocesses: {path_line}"),
                    },
                ],
                removable: true,
                ..PluginDetail::default()
            },
            PluginDetail {
                name: "tab-notes".into(),
                title: "Tab Notes".into(),
                version: Some("1.2.0".into()),
                description: "Notes for each tab, in a side panel.".into(),
                loads: true,
                active: true,
                enabled: true,
                status: Some("Running".into()),
                consent: vec![PluginLine {
                    icon: "macwindow".into(),
                    text: "Browser & Tabs: Tabs, layouts and live tab events".into(),
                }],
                removable: true,
                ..PluginDetail::default()
            },
        ]);
        host.set_plugin_programs(vec![ardia_ui::plugins::model::PluginPrograms {
            plugin: "cli".into(),
            title: "Command Line".into(),
            programs: vec!["ardia".into()],
            status: ardia_ui::plugins::model::ProgramsStatus::Linked {
                linked: vec!["ardia".into()],
                refused: vec![],
                bin_dir: "~/.local/bin".into(),
            },
        }]);
        host.set_access_disclosures(vec![AccessDisclosure {
            id: "cli".into(),
            title: "Command Line".into(),
            version: "0.9.0".into(),
            description: "Drive Ardia from your terminal or an agent.".into(),
            items: vec![AccessItem {
                blast: Blast::Subprocesses,
                detail: path_line.into(),
            }],
            toggles: vec![ToggleState {
                toggle: AccessToggle::Enabled,
                on: false,
                available: true,
            }],
            ..AccessDisclosure::default()
        }]);
    }

    fn shoot_the_plugins_settings() {
        let open = |pane: Pane, look: &str| {
            Shot::settings(
                pane,
                SettingsPatch::new().set("appearance", look),
                plugins_host,
            )
        };
        for look in ["light", "dark"] {
            let mut list = open(Pane::Plugins, look);
            list.save(&format!("settings-plugins-list-{look}"), 0, 2000);
            let row = list
                .cx
                .update_window(list.handle, |_, window, _| {
                    window.debug_bounds("official:cli")
                })
                .expect("the window is open")
                .expect("the Command Line row");
            press(
                &mut list,
                Point {
                    x: row.origin.x + Pixels::from(120.0),
                    y: row.center().y,
                },
            );
            list.save(&format!("settings-plugins-command-line-{look}"), 0, 2000);
            let mut advanced = open(Pane::Advanced, look);
            advanced
                .cx
                .update_window(advanced.handle, |root, _, cx| {
                    let view = root
                        .downcast::<ardia_ui::settings::SettingsWindowView>()
                        .expect("the settings view");
                    view.update(cx, |view, cx| view.reveal("advanced.automationRules", cx));
                })
                .expect("the window is open");
            advanced.settle();
            advanced.save(&format!("settings-advanced-automation-{look}"), 0, 2000);
        }
    }

    fn shoot_the_control_pill() {
        for look in ["light", "dark"] {
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
                host.stage(|staged| {
                    staged.program_control =
                        Some(ardia_ui::window::page_overlays::ProgramControl {
                            connected: true,
                            runs: 1,
                            caller: Some(ardia_ui::window::page_overlays::ControlCaller {
                                name: "Claude Code".into(),
                                app: None,
                            }),
                            hidden: false,
                        });
                });
            });
            shot.settle();
            shot.save(&format!("control-pill-{look}"), 0, 2000);
        }
    }

    fn shoot_settings_in_each_language() {
        for (language, query) in [
            ("en", "downloads"),
            ("zh-Hans", "下载"),
            ("fr", "téléchargements"),
        ] {
            for (pane, name) in [(Pane::General, "general"), (Pane::Tabs, "tabs")] {
                let mut shot = settings_shot(language, pane);
                shot.save(&format!("settings-{name}-{language}"), 0, 2000);
            }
            let mut shot = settings_shot(language, Pane::General);
            shot.cx
                .update_window(shot.handle, |root, _, cx| {
                    let view = root
                        .downcast::<ardia_ui::settings::SettingsWindowView>()
                        .expect("the settings view");
                    view.update(cx, |view, cx| view.search_for(query, cx));
                })
                .expect("the window is open");
            shot.settle();
            shot.save(&format!("settings-search-{language}"), 0, 2000);
        }
        ardia_ui::i18n::set(ardia_ui::i18n::Locale::English);
    }

    fn shoot_the_browser_window_in_each_language() {
        for language in ["en", "zh-Hans", "fr"] {
            let mut shot = Shot::open(|host, window| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("appearance", "light")
                        .set("language", language),
                    from_sync: false,
                });
                for url in ["https://example.com/news", "https://example.org/mail"] {
                    host.store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some(url.to_owned()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab");
                }
                host.store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab::default(),
                    })
                    .expect("a blank tab");
            });
            shot.save(&format!("browser-{language}"), 0, 2000);
        }
        ardia_ui::i18n::set(ardia_ui::i18n::Locale::English);
    }

    fn shoot_sleeping_and_live_tabs_side_by_side() {
        let titles = [
            "Inbox (live)",
            "Quarterly plan (sleeping)",
            "Design review (live)",
            "Release notes (sleeping)",
            "Team calendar (sleeping)",
            "Docs home (live)",
        ];
        for appearance in ["light", "dark"] {
            for (layout, name, width, height) in [
                (TabLayout::Sidebar, "sidebar", 260, 330),
                (TabLayout::Top, "top", 1100, 48),
            ] {
                let mut tabs: Vec<TabId> = Vec::new();
                let mut shot = Shot::open(|host, window| {
                    host.dispatch(Action::SetTabLayout {
                        window: Some(window.clone()),
                        layout,
                    });
                    host.dispatch(Action::UpdateSettings {
                        patch: SettingsPatch::new()
                            .set("appearance", appearance)
                            .set("fadeUnloadedTabs", true)
                            .set("strikeSleepingTabs", false),
                        from_sync: false,
                    });
                    for (n, title) in titles.iter().enumerate() {
                        let tab = host
                            .store()
                            .dispatch(Action::NewTab {
                                window: window.clone(),
                                tab: NewTab {
                                    url: Some(format!("https://sleeping{n}.example/")),
                                    ..NewTab::default()
                                },
                            })
                            .expect("a new tab")
                            .tab;
                        if let Some(tab) = tab {
                            host.dispatch(Action::UpdatePage {
                                tab: tab.clone(),
                                update: ardia_state::actions::PageUpdate {
                                    title: Some((*title).into()),
                                    ..Default::default()
                                },
                            });
                            tabs.push(tab);
                        }
                    }
                });
                shot.act(Action::SleepTabs {
                    tabs: vec![tabs[1].clone(), tabs[3].clone(), tabs[4].clone()],
                });
                shot.film_frame(
                    &format!("sleeping-tabs-{name}-{appearance}"),
                    0,
                    width,
                    height,
                );
            }
        }
    }

    fn shoot_the_theme_editor_hex_field_in_settings() {
        for dark in [false, true] {
            let mut shot = Shot::settings(
                Pane::Profiles,
                SettingsPatch::new().set("appearance", if dark { "dark" } else { "light" }),
                |host| {
                    let profile = host.store().snapshot().profile_order[0].clone();
                    let mut theme =
                        ardia_theme::ProfileTheme::starting(ardia_theme::RgbaColor::hex(0x3B82F6));
                    theme.look = theme.look.with_stop_color(
                        0,
                        ardia_theme::ThemeColor::from_rgba(ardia_theme::RgbaColor::hex(0xE0457B)),
                    );
                    host.dispatch(Action::UpdateProfile {
                        profile,
                        patch: ardia_state::actions::ProfilePatch {
                            theme: Some(Some(Arc::new(theme))),
                            ..ardia_state::actions::ProfilePatch::default()
                        },
                    });
                },
            );
            let handle = shot.handle;
            let centre = shot
                .cx
                .update_window(handle, |_, window, _| {
                    let size = window.viewport_size();
                    Point::new(size.width * 0.6, size.height * 0.5)
                })
                .expect("the window is open");
            shot.cx
                .update_window(handle, |_, window, cx| {
                    window.dispatch_event(
                        PlatformInput::Scroll(gpui::ScrollEvent {
                            position: centre,
                            delta: gpui::ScrollDelta::Pixels(Point::new(
                                gpui::px(0.),
                                gpui::px(-450.),
                            )),
                            ..gpui::ScrollEvent::default()
                        }),
                        cx,
                    );
                })
                .expect("the window is open");
            shot.settle();
            let height = shot
                .cx
                .update_window(handle, |_, window, _| {
                    f32::from(window.viewport_size().height) as u32
                })
                .expect("the window is open");
            shot.save(
                if dark {
                    "settings-theme-hex-dark"
                } else {
                    "settings-theme-hex-light"
                },
                0,
                height,
            );
        }
    }

    fn press(shot: &mut Shot, at: Point<Pixels>) {
        for input in [
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
            }),
        ] {
            mouse(shot, input);
        }
        shot.settle();
    }

    fn shoot_the_share_sheet_with_and_without_the_native_picker() {
        for look in ["light", "dark"] {
            for native in [false, true] {
                for (index, segment) in [(1usize, "windows"), (2usize, "screen")] {
                    let mut tabs: Vec<TabId> = Vec::new();
                    let mut shot = Shot::open(|host, window| {
                        tabs = titled_tabs(host, window, 1);
                        host.dispatch(Action::UpdateSettings {
                            patch: SettingsPatch::new().set("appearance", look),
                            from_sync: false,
                        });
                        host.set_native_display_picker(native);
                    });
                    shot.host.set_display_request(
                        &tabs[0],
                        ardia_ui::media::share::DisplayRequest {
                            id: format!("shot-{look}-{native}-{segment}"),
                            origin: "https://meet.example".into(),
                            frame_origin: "https://meet.example".into(),
                            audio: Some(ardia_ui::media::share::AudioOffer {
                                tab: true,
                                screen: true,
                                window: Some("application".into()),
                            }),
                            controller: false,
                        },
                    );
                    for _ in 0..10 {
                        shot.cx.advance_clock(std::time::Duration::from_millis(100));
                        shot.settle();
                    }
                    let strip = bounds_of(&mut shot, "share-segments");
                    let third = strip.size.width / 3.0;
                    press(
                        &mut shot,
                        gpui::point(
                            strip.origin.x + third * (index as f32 + 0.5),
                            strip.center().y,
                        ),
                    );
                    let state = if native { "native" } else { "notice" };
                    save_around(
                        &mut shot,
                        &format!("share-{segment}-{state}-{look}"),
                        &["share-picker"],
                    );
                }
            }
        }
    }

    fn shoot_tab_speakers() {
        for (look, surface) in [
            ("light", "row"),
            ("dark", "row"),
            ("light", "strip"),
            ("dark", "strip"),
            ("light", "tile"),
            ("dark", "tile"),
        ] {
            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| {
                tabs = titled_tabs(host, window, 3);
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("appearance", look)
                        .set("showTopAppBadges", true),
                    from_sync: false,
                });
                host.dispatch(Action::SetTabLayout {
                    window: Some(window.clone()),
                    layout: if surface == "strip" {
                        TabLayout::Top
                    } else {
                        TabLayout::Sidebar
                    },
                });
                if surface == "tile" {
                    host.dispatch(Action::SetPin {
                        tab: tabs[0].clone(),
                        pin: Some(ardia_state::model::TabPin::TILE),
                    });
                }
                for tab in &tabs[..2] {
                    host.dispatch(Action::UpdatePage {
                        tab: tab.clone(),
                        update: ardia_state::actions::PageUpdate {
                            audible: Some(true),
                            ..Default::default()
                        },
                    });
                }
            });
            let (width, height) = if surface == "strip" {
                (900, 60)
            } else {
                (260, 300)
            };
            let name = format!("speaker-{surface}-{look}");
            let target = tabs[0].clone();
            let speaker = bounds_of(&mut shot, &format!("{surface}-mute:{target}"));
            shot.pointer(speaker.center());
            shot.film_frame(&name, 0, width, height);
            press(&mut shot, speaker.center());
            shot.pointer(speaker.center());
            shot.film_frame(&name, 1, width, height);
            let state = shot.host.store().snapshot();
            eprintln!(
                "{name}: muted {} selected {}",
                state.tab(target.as_str()).is_some_and(|t| t.muted),
                state
                    .active_tab(shot.window.as_str())
                    .is_some_and(|t| t.id == target)
            );
        }
    }

    struct ShotPanel(&'static str, gpui::Hsla);

    impl gpui::Render for ShotPanel {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            gpui::div()
                .size_full()
                .p(gpui::px(12.0))
                .flex()
                .flex_col()
                .gap(gpui::px(8.0))
                .child(gpui::div().text_size(gpui::px(13.0)).child(self.0))
                .child(
                    gpui::div()
                        .h(gpui::px(48.0))
                        .rounded(gpui::px(8.0))
                        .bg(self.1),
                )
        }
    }

    fn shoot_plugin_chrome_slots_and_docks() {
        use ardia_state::docks::DockEdge;
        use ardia_ui::chrome_slots::{self, Composition, Contribution, DockPanel, SlotId};
        use gpui::{AppContext, IntoElement, ParentElement, Styled};
        let mut shot = Shot::open(|host, window| {
            for n in 0..4 {
                let _ = host.store().dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(format!("https://example.com/page/{n}")),
                        background: true,
                        ..NewTab::default()
                    },
                });
            }
        });
        shot.save("plugin-chrome-stock", 0, 820);
        let mut handles = Vec::new();
        for (edge, name, color) in [
            (DockEdge::Left, "Files", gpui::hsla(0.58, 0.6, 0.55, 0.5)),
            (DockEdge::Right, "Chat", gpui::hsla(0.75, 0.6, 0.6, 0.5)),
            (DockEdge::Right, "Notes", gpui::hsla(0.12, 0.7, 0.6, 0.5)),
            (DockEdge::Top, "Timeline", gpui::hsla(0.33, 0.5, 0.5, 0.5)),
            (DockEdge::Bottom, "Terminal", gpui::hsla(0.0, 0.0, 0.3, 0.6)),
        ] {
            handles.push(shot.cx.update(|cx| {
                let view = cx.new(|_| ShotPanel(name, color));
                chrome_slots::register_dock_panel(
                    edge,
                    DockPanel {
                        id: name.to_lowercase().into(),
                        title: name.into(),
                        owner: "shots".into(),
                        view: view.into(),
                    },
                    cx,
                )
            }));
        }
        handles.push(shot.cx.update(|cx| {
            chrome_slots::register(
                Contribution::new(
                    "shots",
                    SlotId::SidebarTabRow,
                    Composition::Wrap,
                    |_, inner| {
                        gpui::div()
                            .relative()
                            .children(inner)
                            .child(
                                gpui::div()
                                    .absolute()
                                    .top(gpui::px(12.0))
                                    .right(gpui::px(36.0))
                                    .size(gpui::px(8.0))
                                    .rounded_full()
                                    .bg(gpui::hsla(0.0, 0.8, 0.55, 1.0)),
                            )
                            .into_any_element()
                    },
                ),
                cx,
            )
        }));
        shot.settle();
        shot.save("plugin-chrome-docked", 0, 820);
        let root = shot.cx.update(|cx| {
            chrome_slots::register(
                Contribution::new("shots", SlotId::WindowRoot, Composition::Replace, |_, _| {
                    gpui::div()
                        .size_full()
                        .p(gpui::px(10.0))
                        .flex()
                        .flex_row()
                        .gap(gpui::px(10.0))
                        .bg(gpui::hsla(0.6, 0.15, 0.12, 1.0))
                        .child(gpui::div().w(gpui::px(260.0)).h_full().relative().child(
                            chrome_slots::native_slot(Some(SlotId::SidebarRoot.as_str().into())),
                        ))
                        .child(
                            gpui::div()
                                .flex_1()
                                .h_full()
                                .rounded(gpui::px(12.0))
                                .bg(gpui::hsla(0.6, 0.1, 0.95, 1.0)),
                        )
                        .child(gpui::div().w(gpui::px(320.0)).h_full().child(
                            chrome_slots::native_slot(Some(SlotId::DockRight.as_str().into())),
                        ))
                        .into_any_element()
                }),
                cx,
            )
        });
        shot.settle();
        shot.save("plugin-chrome-root-replaced", 0, 820);
        shot.cx.update(|cx| {
            root.dispose(cx);
            for handle in handles {
                handle.dispose(cx);
            }
        });
        shot.settle();
        shot.save("plugin-chrome-restored", 0, 820);
    }

    struct FooterChip;

    impl gpui::Render for FooterChip {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            gpui::div()
                .h(gpui::px(30.0))
                .mt(gpui::px(5.0))
                .px(gpui::px(10.0))
                .flex()
                .items_center()
                .gap(gpui::px(8.0))
                .rounded(gpui::px(8.0))
                .bg(gpui::hsla(0.0, 0.0, 0.5, 0.14))
                .text_size(gpui::px(12.0))
                .child(
                    gpui::div()
                        .size(gpui::px(8.0))
                        .rounded_full()
                        .bg(gpui::hsla(0.36, 0.65, 0.48, 1.0)),
                )
                .child("Focus timer · 24:59")
        }
    }

    fn save_sidebar_bottom(shot: &mut Shot, name: &str) {
        let image = shot
            .cx
            .capture_screenshot(shot.handle)
            .expect("an offscreen render");
        let viewport = shot
            .cx
            .update_window(shot.handle, |_, window, _| window.viewport_size())
            .expect("the window is open");
        let scale = image.width() as f32 / f32::from(viewport.width);
        let band = 240.0_f32.min(f32::from(viewport.height));
        let w = ((300.0 * scale) as u32).min(image.width());
        let h = ((band * scale) as u32).min(image.height());
        let y = image.height() - h;
        let crop = image::imageops::crop_imm(&image, 0, y, w, h).to_image();
        let dir = shots_dir();
        let label = shot_label();
        let path = dir.join(format!("{name}-{label}.png"));
        crop.save(&path).expect("the png is written");
        eprintln!("wrote {}", path.display());
    }

    fn shoot_a_plugin_in_the_sidebar_footer() {
        use ardia_ui::chrome_slots::{self, Composition, SlotId, view_contribution};
        use gpui::AppContext;
        for (name, color) in [
            ("plugin-sidebar-footer-default", None),
            (
                "plugin-sidebar-footer-green",
                Some(ardia_theme::ProfileColor::Green),
            ),
        ] {
            let mut shot = Shot::open(|host, window| {
                titled_tabs(host, window, 4);
                if let Some(color) = color {
                    let profile = host
                        .store()
                        .snapshot()
                        .window(window.as_str())
                        .map(|w| w.profile_id.clone())
                        .expect("the window's profile");
                    host.dispatch(Action::UpdateProfile {
                        profile,
                        patch: ardia_state::ProfilePatch {
                            color: Some(color),
                            ..Default::default()
                        },
                    });
                }
            });
            let mount = shot.cx.update(|cx| {
                let chip = cx.new(|_| FooterChip);
                chrome_slots::register(
                    view_contribution(
                        "shots",
                        SlotId::SidebarFooter,
                        Composition::Append,
                        chip.into(),
                    ),
                    cx,
                )
            });
            shot.settle();
            save_sidebar_bottom(&mut shot, name);
            shot.cx.update(|cx| {
                mount.dispose(cx);
            });
            shot.settle();
        }
    }

    const TAB_FACES_SHELL: &str = r##"
import { NativeSlot, PinnedFolder, PinnedTile, StripTab, TabGroup, TabHoverCard, TabRow } from "ardia/widgets";
export default function Faces(_props: any, _cx: any) {
  const mail = { url: "https://mail.example/", title: "Mail", favicon: null, unreadCount: 3 };
  const chat = { url: "https://chat.example/a", title: "Chat", favicon: null, audible: true };
  const notes = { url: "https://notes.example/", title: "Notes", favicon: null, active: true };
  const docs = { url: "https://docs.example/", title: "Docs", favicon: null, discarded: true };
  const news = { url: "https://news.example/", title: "News", favicon: null };
  const music = { url: "https://music.example/", title: "Music", favicon: null };
  const maps = { url: "https://maps.example/", title: "Maps", favicon: null };
  return (
    <div class="flex flex-row size-full">
      <div class="w-64 h-full relative"><NativeSlot name="sidebar.root" /></div>
      <div class="w-64 h-full flex flex-col gap-2 p-2">
        <div class="flex flex-row gap-2">
          <PinnedTile {...mail} width={56} />
          <PinnedTile {...chat} width={56} />
          <PinnedTile {...notes} width={56} />
        </div>
        <div class="flex flex-row gap-2">
          <PinnedFolder members={[news, music]} width={56} />
          <PinnedFolder members={[news, music, maps]} open width={56} />
          <PinnedFolder members={[notes, news]} width={56} />
        </div>
        <TabRow {...notes} />
        <TabRow {...docs} />
        <TabRow {...chat} depth={1} loading />
        <TabGroup title="Work" color="blue">
          <TabRow {...docs} />
          <TabRow {...maps} />
        </TabGroup>
        <TabGroup title="Later" open={false} />
        <div class="flex flex-row">
          <StripTab {...notes} width={150} />
          <StripTab {...mail} width={120} />
          <StripTab {...docs} width={40} />
        </div>
      </div>
      <div class="w-72 h-full flex flex-col gap-2 p-2">
        <TabHoverCard
          {...maps}
          actions={[
            { id: "pin", icon: "pin", label: "Pin" },
            { id: "bookmark", icon: "bookmark", label: "Bookmark" },
            { id: "split", icon: "rectangle.split.2x1", label: "Split" },
          ]}
        />
        <TabHoverCard
          {...docs}
          homeUrl="https://docs.example/start"
          actions={[
            { id: "pin", icon: "pin.slash", label: "Unpin" },
            { id: "bookmark", icon: "bookmark.fill", label: "Bookmark", active: true },
            { id: "reset", icon: "arrow.uturn.backward", label: "Reset" },
          ]}
        />
      </div>
    </div>
  );
}
"##;

    fn film_a_plugin_command_from_the_command_bar() {
        use ardia_state::omnibox::suggest::Suggestion;
        use ardia_state::windows::{CommandBarPlacementState, CommandBarState};
        use ardia_ui::plugins::commands::PluginCommandRegistry;
        use ardia_ui::window::browser_window::BrowserWindowView;
        const ACTION: &str = "plugin:youtube-summary/youtube-summary.active";
        let mut shot = Shot::open(|host, window| {
            let _ = host.store().dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://www.youtube.com/watch?v=summary".into()),
                    ..NewTab::default()
                },
            });
        });
        let store = Arc::clone(shot.host.store());
        let tab = store
            .snapshot()
            .active_tab(shot.window.as_str())
            .map(|tab| tab.id.clone())
            .expect("an active tab");
        shot.cx.update(|cx| {
            ardia_ui::keybindings::plugins::set_command_sink(
                Some(std::rc::Rc::new(
                    move |owner: &str, command: &str, _: &mut gpui::App| {
                        eprintln!("plugin-command-bar: {owner} got {command}");
                        let _ = store.dispatch(Action::UpdatePage {
                            tab: tab.clone(),
                            update: ardia_state::PageUpdate {
                                title: Some(format!("{owner} got {command}")),
                                ..ardia_state::PageUpdate::default()
                            },
                        });
                    },
                )),
                cx,
            );
            cx.default_global::<PluginCommandRegistry>().set_owner(
                "plugin:youtube-summary",
                vec![(
                    "youtube-summary.active".to_owned(),
                    "Summarize to Obsidian".to_owned(),
                )],
            );
        });
        let typed = shot
            .handle
            .downcast::<BrowserWindowView>()
            .expect("a browser window");
        let name = "plugin-command-bar";
        let mut n = 0;
        let mut film = |shot: &mut Shot, frames: usize| {
            for _ in 0..frames {
                shot.film_frame(name, n, 1400, 900);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                n += 1;
            }
        };
        film(&mut shot, 20);
        shot.act(Action::SetCommandBar {
            window: shot.window.clone(),
            state: CommandBarState {
                open: true,
                initial_text: String::new(),
                new_tab: None,
                placement: CommandBarPlacementState::Centred,
            },
        });
        film(&mut shot, 10);
        for letter in "summarize".split("").filter(|letter| !letter.is_empty()) {
            shot.cx
                .update_window(shot.handle, |_, window, cx| {
                    window
                        .dispatch_keystroke(gpui::Keystroke::parse(letter).expect("a letter"), cx);
                })
                .expect("the window is open");
            shot.settle();
            film(&mut shot, 3);
        }
        film(&mut shot, 20);
        let chosen = |shot: &mut Shot| {
            shot.cx.update(|cx| {
                typed.read(cx).is_ok_and(|view| {
                    matches!(view.panel().chosen(), Some(Suggestion::Action { id, .. }) if id == ACTION)
                })
            })
        };
        let mut found = chosen(&mut shot);
        for _ in 0..12 {
            if found {
                break;
            }
            key(&mut shot, "down");
            film(&mut shot, 8);
            found = chosen(&mut shot);
        }
        eprintln!("plugin-command-bar: the plugin row is offered: {found}");
        film(&mut shot, 20);
        if found {
            key(&mut shot, "enter");
        } else {
            key(&mut shot, "escape");
        }
        film(&mut shot, 60);
    }

    fn film_a_late_engine_reply_under_a_title_match() {
        use ardia_state::omnibox::suggest::Suggestion;
        use ardia_ui::window::browser_window::BrowserWindowView;
        const ATLAS: &str = "https://docs.example/reference";
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("addressBar", "toolbar"),
                from_sync: false,
            });
            let profile = host
                .store()
                .snapshot()
                .window(window.as_str())
                .map(|w| w.profile_id.clone())
                .expect("a profile");
            host.dispatch(Action::RecordVisit {
                profile,
                url: ATLAS.into(),
                title: "Atlas reference".into(),
                favicon: None,
            });
        });
        let view = shot
            .handle
            .downcast::<BrowserWindowView>()
            .expect("a browser window");
        let name = "late-engine-reply";
        let mut n = 0;
        let mut film = |shot: &mut Shot, frames: usize| {
            for _ in 0..frames {
                shot.film_frame(name, n, 1400, 900);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                n += 1;
            }
        };
        let top_row = |shot: &mut Shot| {
            shot.cx.update(|cx| {
                view.read(cx).ok().and_then(|view| {
                    let panel = view.panel();
                    panel
                        .result
                        .items
                        .get(panel.selected_index())
                        .and_then(Suggestion::url)
                        .map(str::to_owned)
                })
            })
        };
        film(&mut shot, 15);
        key(&mut shot, "cmd-l");
        film(&mut shot, 10);
        for letter in ["a", "t", "l", "a", "s"] {
            shot.cx
                .update_window(shot.handle, |_, window, cx| {
                    window
                        .dispatch_keystroke(gpui::Keystroke::parse(letter).expect("a letter"), cx);
                })
                .expect("the window is open");
            shot.settle();
            film(&mut shot, 4);
        }
        film(&mut shot, 45);
        eprintln!(
            "late-engine-reply: before the reply Enter opens {:?}",
            top_row(&mut shot)
        );
        let ask = shot
            .host
            .take_suggestion_asks()
            .pop()
            .expect("a search suggestion request");
        let _ = ask.answer.send(Some(
            r#"["atlas",["atlas obscura","atlas mountains","atlas shrugged"]]"#.to_owned(),
        ));
        shot.settle();
        film(&mut shot, 60);
        eprintln!(
            "late-engine-reply: after the reply Enter opens {:?}",
            top_row(&mut shot)
        );
        key(&mut shot, "enter");
        film(&mut shot, 60);
        let opened = shot
            .host
            .store()
            .snapshot()
            .active_tab(shot.window.as_str())
            .map(|tab| tab.url.clone());
        eprintln!("late-engine-reply: Enter opened {opened:?}");
    }

    fn shoot_plugin_tab_faces() {
        use ardia_shell::{MemorySource, MountSpec, RuntimeConfig, ShellRuntime, ShellView};
        use ardia_ui::chrome_slots::{self, Composition, SlotId, view_contribution};
        use gpui::AppContext;
        let wait = std::time::Duration::from_secs(30);
        for (appearance, minimalism) in [
            ("light", false),
            ("dark", false),
            ("light", true),
            ("dark", true),
        ] {
            let mut shot = Shot::open(|host, window| {
                for (url, title) in [
                    ("https://mail.example/", "Mail"),
                    ("https://chat.example/a", "Chat"),
                    ("https://notes.example/", "Notes"),
                    ("https://docs.example/", "Docs"),
                    ("https://news.example/", "News"),
                    ("https://music.example/", "Music"),
                    ("https://maps.example/", "Maps"),
                ] {
                    let tab = host
                        .store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some(url.into()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab
                        .expect("a tab id");
                    host.dispatch(Action::UpdatePage {
                        tab,
                        update: ardia_state::actions::PageUpdate {
                            title: Some(title.into()),
                            ..Default::default()
                        },
                    });
                }
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("appearance", appearance)
                        .set("minimalismMode", minimalism),
                    from_sync: false,
                });
            });
            let state = shot.host.store().snapshot();
            let find = |prefix: &str| {
                state
                    .tabs
                    .values()
                    .find(|tab| tab.url.starts_with(prefix))
                    .map(|tab| tab.id.clone())
                    .expect("a staged tab")
            };
            let (mail, chat, notes, docs, news, music, maps) = (
                find("https://mail.example/"),
                find("https://chat.example/"),
                find("https://notes.example/"),
                find("https://docs.example/"),
                find("https://news.example/"),
                find("https://music.example/"),
                find("https://maps.example/"),
            );
            for tab in [&mail, &chat, &news, &music] {
                shot.act(Action::SetPin {
                    tab: tab.clone(),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
            }
            shot.act(Action::AddToTileFolder {
                tabs: vec![music],
                onto: news,
                before: None,
            });
            shot.act(Action::CreateGroup {
                tabs: vec![docs.clone(), maps.clone()],
                name: "Work".into(),
            });
            let group = shot
                .host
                .store()
                .snapshot()
                .group_of(docs.as_str())
                .map(|g| g.id.clone())
                .expect("the group");
            shot.act(Action::UpdateGroup {
                group,
                patch: ardia_state::actions::GroupPatch {
                    color: Some(Some(ardia_state::groups::GroupColor::Blue)),
                    ..Default::default()
                },
            });
            shot.act(Action::ActivateTab { tab: notes });
            let source = MemorySource::new();
            source.insert("faces.tsx", TAB_FACES_SHELL);
            let runtime = ShellRuntime::spawn(
                RuntimeConfig::memory(source)
                    .widgets(Arc::new(ardia_ui::shell_widgets::ardia_widgets())),
            )
            .expect("the shell runtime starts");
            let shell = shot.cx.update(|cx| {
                cx.new(|cx| ShellView::manual(runtime.clone(), MountSpec::new("faces.tsx"), cx))
            });
            let mount = shot.cx.update(|cx| {
                chrome_slots::register(
                    view_contribution(
                        "shots",
                        SlotId::WindowRoot,
                        Composition::Replace,
                        shell.clone().into(),
                    ),
                    cx,
                )
            });
            let deadline = std::time::Instant::now() + wait;
            loop {
                let live = shot.cx.update(|cx| {
                    shell.update(cx, |view, cx| {
                        view.flush(wait, cx);
                        view.snapshot().is_some() || view.failure().is_some()
                    })
                });
                shot.settle();
                if live || std::time::Instant::now() > deadline {
                    break;
                }
            }
            let mode = if minimalism { "-minimalism" } else { "" };
            shot.save(&format!("plugin-tab-faces-{appearance}{mode}"), 0, 520);
            let stock_row = shot
                .cx
                .update_window(shot.handle, |_, window, _| {
                    window.debug_bounds(&format!("tab-row:{}", maps.as_str()))
                })
                .ok()
                .flatten();
            if let Some(row) = stock_row {
                hover_and_rest(&mut shot, row.center());
                shot.save(&format!("plugin-hover-card-{appearance}{mode}"), 0, 520);
            }
            shot.cx.update(|cx| {
                mount.dispose(cx);
            });
            shot.settle();
            runtime.shutdown(wait);
        }
    }

    fn save_around(shot: &mut Shot, name: &str, selectors: &[&str]) {
        for _ in 0..10 {
            shot.cx.advance_clock(std::time::Duration::from_millis(100));
            shot.settle();
        }
        let image = shot
            .cx
            .capture_screenshot(shot.handle)
            .expect("an offscreen render");
        let (viewport, found) = shot
            .cx
            .update_window(shot.handle, |_, window, _| {
                (
                    f32::from(window.viewport_size().width),
                    selectors
                        .iter()
                        .filter_map(|selector| window.debug_bounds(selector))
                        .collect::<Vec<_>>(),
                )
            })
            .expect("the window is open");
        let scale = image.width() as f32 / viewport;
        let margin = 16.0;
        let left = found
            .iter()
            .map(|b| f32::from(b.origin.x))
            .fold(f32::MAX, f32::min)
            - margin;
        let top = found
            .iter()
            .map(|b| f32::from(b.origin.y))
            .fold(f32::MAX, f32::min)
            - margin;
        let right = found
            .iter()
            .map(|b| f32::from(b.origin.x + b.size.width))
            .fold(0.0, f32::max)
            + margin;
        let bottom = found
            .iter()
            .map(|b| f32::from(b.origin.y + b.size.height))
            .fold(0.0, f32::max)
            + margin;
        let x = (left.max(0.0) * scale) as u32;
        let y = (top.max(0.0) * scale) as u32;
        let w = (((right - left.max(0.0)) * scale) as u32).min(image.width() - x);
        let h = (((bottom - top.max(0.0)) * scale) as u32).min(image.height() - y);
        let crop = image::imageops::crop_imm(&image, x, y, w, h).to_image();
        let dir = shots_dir();
        let label = shot_label();
        let path = dir.join(format!("{name}-{label}.png"));
        crop.save(&path).expect("the png is written");
        eprintln!("wrote {}", path.display());
    }

    fn shoot_an_extension_popup_before_its_page_paints() {
        for look in ["light", "dark"] {
            let mut shot = Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", look),
                    from_sync: false,
                });
            });
            shot.host.set_extension_popup(
                shot.window.clone(),
                Some(ardia_ui::host_data::ExtensionPopupView {
                    extension_id: "popup".into(),
                    name: "Popup".into(),
                    view: None,
                    size: (320.0, 400.0),
                    sized: true,
                }),
            );
            shot.redraw();
            for (moment, step) in [("rising", 60), ("shown", 600)] {
                ardia_ui::sidebar::motion_clock::advance(std::time::Duration::from_millis(step));
                shot.redraw();
                drawn_now(&mut shot, "extension-popup").expect("the popup is drawn");
                shot.save(&format!("extension-popup-{look}-{moment}"), 0, 480);
            }
        }
    }

    fn shoot_adaptive_dark_mode_in_site_controls() {
        use ardia_ui::site::SitePanel;
        use ardia_ui::site::model::SiteBlocker;
        for (look, sites) in [
            ("light", serde_json::json!({})),
            ("dark", serde_json::json!({})),
            (
                "dark-on-for-site",
                serde_json::json!({"news.example": true}),
            ),
        ] {
            let mut tab = None;
            let mut shot = Shot::open(|host, window| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("appearance", if look == "light" { "light" } else { "dark" })
                        .set("adaptiveDarkModeSites", sites.clone()),
                    from_sync: false,
                });
                tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some("https://news.example/story".into()),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab;
            });
            let tab = tab.expect("the news tab");
            shot.act(Action::UpdatePage {
                tab: tab.clone(),
                update: ardia_state::actions::PageUpdate {
                    title: Some("A story".into()),
                    ..Default::default()
                },
            });
            shot.host.set_site_panel(
                tab,
                SitePanel {
                    blocker: Some(SiteBlocker {
                        enabled: true,
                        allowed: false,
                    }),
                    ..SitePanel::default()
                },
            );
            shot.act(Action::SetPopover {
                window: shot.window.clone(),
                popover: Some(ardia_state::windows::Popover::SiteControls),
            });
            save_around(
                &mut shot,
                &format!("site-adaptive-dark-{look}"),
                &["site-controls"],
            );
        }
    }

    fn shoot_adaptive_dark_mode_in_appearance_settings() {
        for dark in [false, true] {
            let mut shot = settings_shot("en", Pane::Appearance);
            shot.act(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", if dark { "dark" } else { "light" })
                    .set("adaptiveDarkMode", dark),
                from_sync: false,
            });
            shot.save(
                if dark {
                    "settings-appearance-adaptive-dark-dark"
                } else {
                    "settings-appearance-adaptive-dark-light"
                },
                0,
                560,
            );
        }
    }

    fn shoot_automatic_picture_in_picture_in_site_controls() {
        use ardia_ui::site::SitePanel;
        use ardia_ui::site::model::{AUTO_PIP, SiteBlocker, SiteSettings};
        for look in ["light", "dark"] {
            for (state, everywhere, site_off) in [
                ("on", true, false),
                ("off-for-site", true, true),
                ("off-everywhere", false, false),
            ] {
                let mut tab = None;
                let mut shot = Shot::open(|host, window| {
                    host.dispatch(Action::UpdateSettings {
                        patch: SettingsPatch::new()
                            .set("appearance", look)
                            .set("autoPictureInPicture", everywhere),
                        from_sync: false,
                    });
                    tab = host
                        .store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some("https://www.youtube.com/watch?v=w63".into()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab;
                });
                let tab = tab.expect("the video tab");
                shot.act(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some("A video".into()),
                        ..Default::default()
                    },
                });
                shot.host.set_site_panel(
                    tab,
                    SitePanel {
                        video: true,
                        blocker: Some(SiteBlocker {
                            enabled: true,
                            allowed: false,
                        }),
                        settings: Some(SiteSettings::from_json(&serde_json::json!({
                            AUTO_PIP: {
                                "value": if site_off || !everywhere { "block" } else { "allow" },
                                "isDefault": !site_off
                            },
                            "sound": {"value": "allow", "isDefault": false}
                        }))),
                        ..SitePanel::default()
                    },
                );
                shot.act(Action::SetPopover {
                    window: shot.window.clone(),
                    popover: Some(ardia_state::windows::Popover::SiteControls),
                });
                save_around(
                    &mut shot,
                    &format!("site-auto-pip-{state}-{look}"),
                    &["site-controls"],
                );
                if state == "on" {
                    let row = bounds_of(&mut shot, "site-auto-pip").center();
                    press(&mut shot, row);
                    save_around(
                        &mut shot,
                        &format!("site-auto-pip-menu-{look}"),
                        &["site-controls", "context-menu"],
                    );
                }
            }
        }
    }

    fn grainy_space(host: &MockUiHost, dark: bool) {
        let mode = if dark { "dark" } else { "light" };
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("appearance", mode)
                .set("spacesFollowAppearance", false),
            from_sync: false,
        });
        let theme: Arc<ardia_theme::ProfileTheme> = Arc::new(
            serde_json::from_value(serde_json::json!({
                "angle": 135, "grain": 1, "intensity": 1, "mode": mode, "texture": "grain", "translucency": 0,
                "stops": [
                    {"color": {"a": 1, "r": 0.48, "g": 0.25, "b": 0.86}, "x": 0.2, "y": 0.2},
                    {"color": {"a": 1, "r": 0.96, "g": 0.55, "b": 0.24}, "x": 0.8, "y": 0.8}
                ]
            }))
            .expect("a profile theme"),
        );
        let profiles: Vec<_> = host.store().snapshot().profile_order.to_vec();
        for profile in profiles {
            host.dispatch(Action::UpdateProfile {
                profile,
                patch: ardia_state::ProfilePatch {
                    theme: Some(Some(Arc::clone(&theme))),
                    ..Default::default()
                },
            });
        }
    }

    fn shoot_the_sidebar_grain_without_native_materials() {
        for dark in [false, true] {
            let mode = if dark { "dark" } else { "light" };
            let mut shot = Shot::open(|host, window| {
                grainy_space(host, dark);
                titled_tabs(host, window, 5);
            });
            shot.film_frame(&format!("docked-sidebar-grain-{mode}"), 0, 360, 460);
            let window = shot.window.clone();
            shot.act(Action::ToggleSidebar { window });
            shot.pointer(Point {
                x: Pixels::from(300.0),
                y: Pixels::from(300.0),
            });
            shot.pointer(Point {
                x: Pixels::from(1.0),
                y: Pixels::from(300.0),
            });
            shot.settle();
            shot.film_frame(&format!("peek-sidebar-grain-{mode}"), 0, 360, 460);
        }
    }

    fn tabs_awake_in_chromium(
        host: &MockUiHost,
        window: &WindowId,
        appearance: &str,
        layout: TabLayout,
    ) -> Vec<TabId> {
        host.dispatch(Action::SetTabLayout {
            window: Some(window.clone()),
            layout,
        });
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("appearance", appearance)
                .set("fadeUnloadedTabs", true),
            from_sync: false,
        });
        let titles = ["Inbox", "Quarterly plan", "Design review", "Release notes"];
        let tabs: Vec<TabId> = titles
            .iter()
            .enumerate()
            .filter_map(|(n, title)| {
                let tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(format!("https://bulk-sleep{n}.example/")),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab?;
                host.dispatch(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some((*title).into()),
                        engine_tab_id: Some(Some(format!("engine-{n}"))),
                        ..Default::default()
                    },
                });
                Some(tab)
            })
            .collect();
        host.dispatch(Action::ActivateTab {
            tab: tabs[0].clone(),
        });
        tabs
    }

    fn right_click(shot: &mut Shot, at: Point<Pixels>) {
        for input in [
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
            }),
        ] {
            mouse(shot, input);
        }
        shot.settle();
    }

    fn drawn(shot: &mut Shot, selector: &str) -> Option<gpui::Bounds<Pixels>> {
        shot.settle();
        shot.cx
            .update_window(shot.handle, |_, window, _| window.debug_bounds(selector))
            .expect("the window is open")
    }

    fn pick_and_reopen(shot: &mut Shot, name: &str, item: &str, reopen_at: Point<Pixels>) {
        let Some(bounds) = drawn(shot, item) else {
            eprintln!("{name}: {item} is not in the menu");
            return;
        };
        press(shot, bounds.center());
        shot.film_frame(&format!("{name}-slept"), 0, 300, 260);
        right_click(shot, reopen_at);
        shot.film_frame(&format!("{name}-reopened"), 0, 560, 620);
    }

    fn shoot_bulk_sleep_tab_menus() {
        for appearance in ["light", "dark"] {
            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| {
                tabs = tabs_awake_in_chromium(host, window, appearance, TabLayout::Sidebar)
            });
            let background = row_centre(&mut shot, tabs[2].as_str());
            right_click(&mut shot, background);
            let name = format!("bulk-sleep-sidebar-one-{appearance}");
            shot.film_frame(&name, 0, 560, 620);
            pick_and_reopen(&mut shot, &name, "menu-sleepOthers", background);

            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| {
                tabs = tabs_awake_in_chromium(host, window, appearance, TabLayout::Sidebar)
            });
            shot.act(Action::SelectTabs {
                window: shot.window.clone(),
                tabs: vec![tabs[0].clone(), tabs[2].clone()],
            });
            let selected = row_centre(&mut shot, tabs[2].as_str());
            right_click(&mut shot, selected);
            let name = format!("bulk-sleep-sidebar-selection-{appearance}");
            shot.film_frame(&name, 0, 560, 620);
            pick_and_reopen(&mut shot, &name, "menu-sleepOthers", selected);

            let mut tabs: Vec<TabId> = Vec::new();
            let mut shot = Shot::open(|host, window| {
                tabs = tabs_awake_in_chromium(host, window, appearance, TabLayout::Sidebar)
            });
            shot.act(Action::SetTabLayout {
                window: Some(shot.window.clone()),
                layout: TabLayout::Top,
            });
            shot.act(Action::SelectTabs {
                window: shot.window.clone(),
                tabs: vec![tabs[1].clone(), tabs[3].clone()],
            });
            let chip = ardia_ui::sidebar::strip_hover::with(shot.window.as_str(), |s| {
                s.anchors.get(&tabs[3]).copied()
            })
            .expect("the chip is placed")
            .center();
            right_click(&mut shot, chip);
            let name = format!("bulk-sleep-strip-selection-{appearance}");
            shot.film_frame(&name, 0, 1400, 360);
            if let Some(bounds) = drawn(&mut shot, "menu-sleep") {
                press(&mut shot, bounds.center());
                shot.film_frame(&format!("{name}-slept"), 0, 1400, 60);
            }
        }
    }

    fn shoot_mute_tab_and_mute_site_after_a_relaunch() {
        for appearance in ["light", "dark"] {
            let mut tabs: Vec<TabId> = Vec::new();
            let shot = Shot::open(|host, window| {
                tabs = tabs_awake_in_chromium(host, window, appearance, TabLayout::Sidebar);
                for (tab, title) in tabs.iter().zip(["Radio", "Podcast", "Docs", "Radio again"]) {
                    host.dispatch(Action::UpdatePage {
                        tab: tab.clone(),
                        update: ardia_state::actions::PageUpdate {
                            title: Some(title.into()),
                            ..Default::default()
                        },
                    });
                }
                host.dispatch(Action::UpdatePage {
                    tab: tabs[3].clone(),
                    update: ardia_state::actions::PageUpdate {
                        url: Some("https://bulk-sleep0.example/later".into()),
                        ..Default::default()
                    },
                });
                host.dispatch(Action::SetSiteMuted {
                    tab: tabs[0].clone(),
                    muted: true,
                });
                host.dispatch(Action::SetMuted {
                    tab: tabs[1].clone(),
                    muted: true,
                });
            });
            let mut shot = shot.relaunched();
            let name = format!("mute-relaunched-sidebar-{appearance}");
            shot.film_frame(&name, 0, 300, 330);
            let docs = row_centre(&mut shot, tabs[2].as_str());
            right_click(&mut shot, docs);
            shot.film_frame(&format!("mute-menu-plain-tab-{appearance}"), 0, 560, 620);
            key(&mut shot, "escape");
            let podcast = row_centre(&mut shot, tabs[1].as_str());
            right_click(&mut shot, podcast);
            shot.film_frame(&format!("mute-menu-muted-tab-{appearance}"), 0, 560, 620);
            key(&mut shot, "escape");
            let radio = row_centre(&mut shot, tabs[3].as_str());
            right_click(&mut shot, radio);
            shot.film_frame(&format!("mute-menu-muted-site-{appearance}"), 0, 560, 620);
        }
    }

    fn shoot_the_sidebar_media_card() {
        for dark in [false, true] {
            for muted in [false, true] {
                let mode = if dark { "dark" } else { "light" };
                let state = if muted { "muted" } else { "playing" };
                let mut shot = Shot::open(|host, window| {
                    host.dispatch(Action::UpdateSettings {
                        patch: SettingsPatch::new().set("appearance", mode),
                        from_sync: false,
                    });
                    let first = host
                        .store()
                        .snapshot()
                        .active_tab(window.as_str())
                        .map(|t| t.id.clone())
                        .expect("the first tab");
                    let tab = host
                        .store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some("https://music.example/album".into()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab
                        .expect("its id");
                    let report =
                        ardia_ui::media::session::NowPlaying::sanitized(&serde_json::json!({
                            "title": "Northern Lights",
                            "artist": "The Quiet Hours",
                            "playbackState": "playing",
                            "position": 72.0,
                            "duration": 241.0,
                            "playbackRate": 1.0,
                            "timestamp": ardia_ui::media::mini_player::now_ms(),
                            "actions": ["play", "pause", "nexttrack", "previoustrack"],
                            "controllable": true,
                            "volume": 0.6,
                        }));
                    host.set_now_playing(&tab, report, ardia_ui::media::mini_player::now_ms());
                    if muted {
                        host.dispatch(Action::SetMuted { tab, muted: true });
                    }
                    host.dispatch(Action::ActivateTab { tab: first });
                });
                shot.settle();
                let card = bounds_of(&mut shot, "sidebar-player");
                shot.pointer(card.center());
                save_around(
                    &mut shot,
                    &format!("sidebar-media-card-{mode}-{state}"),
                    &["sidebar-player-group"],
                );
            }
        }
    }

    struct MediaFilm {
        shot: Shot,
        name: String,
        frame: usize,
    }

    impl MediaFilm {
        fn tick(&mut self, frames: usize) {
            for _ in 0..frames {
                self.shot.cx.advance_clock(FRAME);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                self.shot.cx.run_until_parked();
                let name = self.name.clone();
                self.shot.film_frame(&name, self.frame, 760, 900);
                self.frame += 1;
            }
        }

        fn input(&mut self, event: PlatformInput) {
            self.shot
                .cx
                .update_window(self.shot.handle, |_, window, cx| {
                    window.dispatch_event(event, cx);
                })
                .expect("the window is open");
        }

        fn glide(&mut self, from: Point<Pixels>, to: Point<Pixels>, frames: usize, held: bool) {
            for step in 1..=frames {
                let t = step as f32 / frames as f32;
                let at = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
                self.input(PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    pressed_button: held.then_some(MouseButton::Left),
                    modifiers: Modifiers::none(),
                }));
                self.tick(1);
            }
        }

        fn press(&mut self, at: Point<Pixels>) {
            self.input(PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
                first_mouse: false,
            }));
        }

        fn release(&mut self, at: Point<Pixels>) {
            self.input(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: 1,
            }));
        }

        fn click(&mut self, at: Point<Pixels>) {
            self.press(at);
            self.tick(4);
            self.release(at);
            self.tick(1);
        }

        fn find(&mut self, selector: &str) -> Option<gpui::Bounds<Pixels>> {
            self.shot
                .cx
                .update_window(self.shot.handle, |_, window, _| {
                    window.refresh();
                    window.debug_bounds(selector)
                })
                .expect("the window is open")
        }
    }

    fn pip_opened(host: &MockUiHost, tab: &TabId) {
        host.set_media_pip_open(tab, true);
    }

    fn film_the_media_players_volume_pill_pip_and_artwork_corners() {
        for mode in ["light", "dark"] {
            let mut tabs: Vec<TabId> = Vec::new();
            let shot = Shot::open(|host, window| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", mode),
                    from_sync: false,
                });
                let first = host
                    .store()
                    .snapshot()
                    .active_tab(window.as_str())
                    .map(|t| t.id.clone())
                    .expect("the first tab");
                for (url, title, artist, video, volume) in [
                    (
                        "https://video.example/watch",
                        "Northern Lights (Live)",
                        "The Quiet Hours",
                        true,
                        0.7,
                    ),
                    (
                        "https://music.example/album",
                        "Slow Tide",
                        "Harbour Lights",
                        false,
                        0.5,
                    ),
                ] {
                    let tab = host
                        .store()
                        .dispatch(Action::NewTab {
                            window: window.clone(),
                            tab: NewTab {
                                url: Some(url.into()),
                                ..NewTab::default()
                            },
                        })
                        .expect("a new tab")
                        .tab
                        .expect("its id");
                    let report =
                        ardia_ui::media::session::NowPlaying::sanitized(&serde_json::json!({
                            "title": title,
                            "artist": artist,
                            "playbackState": "playing",
                            "position": 72.0,
                            "duration": 241.0,
                            "playbackRate": 1.0,
                            "timestamp": ardia_ui::media::mini_player::now_ms(),
                            "actions": ["play", "pause", "nexttrack", "previoustrack"],
                            "controllable": true,
                            "hasVideo": video,
                            "volume": volume,
                        }));
                    host.set_now_playing(&tab, report, ardia_ui::media::mini_player::now_ms());
                    tabs.push(tab);
                }
                host.dispatch(Action::SetPin {
                    tab: tabs[0].clone(),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
                host.dispatch(Action::ActivateTab { tab: first });
            });
            let profile = shot
                .host
                .store()
                .snapshot()
                .window(shot.window.as_str())
                .expect("the window")
                .profile_id
                .clone();
            let window = shot.window.clone();
            let mut film = MediaFilm {
                shot,
                name: format!("media-pill-{mode}"),
                frame: 0,
            };
            film.tick(12);
            let tile = film
                .find(&format!("tile:{}", tabs[0].as_str()))
                .expect("the pinned tile");
            let start = gpui::point(tile.center().x + gpui::px(260.0), tile.center().y);
            film.glide(start, tile.center(), 12, false);
            let mut waited = 0;
            let player = loop {
                film.glide(
                    tile.center(),
                    tile.center() + gpui::point(gpui::px(1.0), gpui::px(0.0)),
                    1,
                    false,
                );
                waited += 1;
                if let Some(player) = film.find("mini-player") {
                    break player;
                }
                assert!(waited < 240, "the hover player shows");
            };
            film.tick(20);
            let at = |x: f32, y: f32| player.origin + gpui::point(gpui::px(x), gpui::px(y));
            film.glide(tile.center(), at(38.0, 38.0), 14, false);
            film.tick(30);
            let speaker = at(88.0, 59.0);
            film.glide(at(38.0, 38.0), speaker, 12, false);
            film.tick(24);
            film.press(at(140.0, 59.0));
            film.tick(2);
            film.glide(at(140.0, 59.0), at(250.0, 52.0), 18, true);
            film.release(at(250.0, 52.0));
            film.tick(12);
            film.glide(at(250.0, 52.0), speaker, 10, false);
            film.tick(8);
            film.click(speaker);
            film.tick(24);
            film.click(speaker);
            film.tick(16);
            let pip = at(300.0, 59.0);
            film.glide(speaker, pip, 12, false);
            film.tick(16);
            film.click(pip);
            pip_opened(&film.shot.host, &tabs[0]);
            film.tick(30);
            let card = film.find("sidebar-player").expect("the sidebar card");
            film.glide(pip, card.center(), 20, false);
            film.tick(36);
            let key = format!("sidebar-player:{}:{}", window.as_str(), profile);
            let mute = film
                .find(&format!("{key}:mute"))
                .expect("the card's speaker");
            film.glide(card.center(), mute.center(), 12, false);
            film.tick(26);
            film.click(mute.center());
            film.tick(24);
            film.click(mute.center());
            film.tick(16);
            if let Some(row) = film.find("sidebar-player-stack-0") {
                film.glide(mute.center(), row.center(), 14, false);
                film.tick(12);
                film.click(row.center());
                film.tick(24);
                let mute = film
                    .find(&format!("{key}:mute"))
                    .expect("the new lead's speaker");
                film.glide(row.center(), mute.center(), 14, false);
                film.tick(28);
                let away = gpui::point(
                    mute.center().x + gpui::px(40.0),
                    mute.center().y - gpui::px(40.0),
                );
                film.glide(mute.center(), away, 10, false);
                film.tick(30);
            }
        }
    }

    struct HiddenFieldLook;

    impl HiddenFieldLook {
        fn wear() -> Self {
            let doc = serde_json::json!({"layout": {"hide": ["addressField"]}});
            let mut problems = Vec::new();
            let look = ardia_theme::theme_look::parse_look(
                "hidden-field.json",
                doc.as_object().expect("an object"),
                &mut problems,
            );
            assert!(problems.is_empty(), "{problems:?}");
            ardia_theme::theme_look::set_thread_look(
                ardia_theme::theme_look::ThreadLook::from_override(look),
            );
            HiddenFieldLook
        }
    }

    impl Drop for HiddenFieldLook {
        fn drop(&mut self) {
            ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        }
    }

    fn film_the_selected_row_pill_through_a_held_space_swipe() {
        let mut selected = None;
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("addressBar", "sidebar")
                    .set("appearance", "dark"),
                from_sync: false,
            });
            let open = |url: &str| {
                host.store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(url.into()),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab
                    .expect("a tab")
            };
            for url in [
                "https://mail.test/",
                "https://x.test/",
                "https://music.test/",
            ] {
                host.dispatch(Action::SetPin {
                    tab: open(url),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
            }
            let video = open("https://video.test/");
            host.dispatch(Action::SetPin {
                tab: video.clone(),
                pin: Some(ardia_state::model::TabPin::Row),
            });
            let home = host
                .store()
                .snapshot()
                .window(window.as_str())
                .expect("the window")
                .profile_id
                .clone();
            host.dispatch(Action::UpdateProfile {
                profile: home.clone(),
                patch: ardia_state::ProfilePatch {
                    pinned_collapsed: Some(true),
                    ..ardia_state::ProfilePatch::default()
                },
            });
            host.dispatch(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            });
            host.dispatch(Action::SwitchProfile {
                window: window.clone(),
                profile: home,
            });
            host.dispatch(Action::ActivateTab { tab: video.clone() });
            selected = Some(video);
        });
        let selected = selected.expect("the selected tab");
        let at = Point {
            x: Pixels::from(110.0),
            y: Pixels::from(300.0),
        };
        let swipe = |dx: f32, phase| {
            PlatformInput::Scroll(gpui::ScrollEvent {
                position: at,
                delta: gpui::ScrollDelta::Pixels(Point {
                    x: Pixels::from(dx),
                    y: Pixels::from(0.0),
                }),
                gesture_phase: phase,
                ..Default::default()
            })
        };
        let frame = std::time::Duration::from_micros(16_667);
        ardia_ui::sidebar::motion_clock::step_by_hand();
        mouse(&mut shot, swipe(0.0, gpui::ScrollPhase::Began));
        for n in 0..36 {
            if n < 6 {
                mouse(&mut shot, swipe(-12.0, gpui::ScrollPhase::Changed));
            }
            shot.host.dispatch(Action::UpdatePage {
                tab: selected.clone(),
                update: ardia_state::actions::PageUpdate {
                    title: Some(format!("({n}) Video")),
                    ..Default::default()
                },
            });
            ardia_ui::sidebar::motion_clock::advance(frame);
            shot.film_frame("selected-pill-swipe", n, 300, 260);
        }
        ardia_ui::sidebar::motion_clock::run_freely();
    }

    fn shoot_a_scrolled_arc_sidebar_with_its_field_hidden() {
        for (name, minimalism) in [
            ("arc-scrolled-minimalism", true),
            ("arc-scrolled-theme-hidden-field", false),
        ] {
            let _look = (!minimalism).then(HiddenFieldLook::wear);
            let mut shot = Shot::open(|host, window| {
                titled_tabs(host, window, 40);
                let patch = if minimalism {
                    SettingsPatch::new().set("minimalismMode", true)
                } else {
                    SettingsPatch::new().set("addressBar", "sidebar")
                };
                host.dispatch(Action::UpdateSettings {
                    patch,
                    from_sync: false,
                });
            });
            shot.cx
                .update_window(shot.handle, |_, window, cx| {
                    window.dispatch_event(
                        PlatformInput::Scroll(gpui::ScrollEvent {
                            position: Point {
                                x: Pixels::from(110.0),
                                y: Pixels::from(400.0),
                            },
                            delta: gpui::ScrollDelta::Pixels(Point {
                                x: Pixels::from(0.0),
                                y: Pixels::from(-240.0),
                            }),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .expect("the window is open");
            shot.settle();
            shot.film_frame(name, 0, 300, 200);
        }
    }

    fn window_image(
        shot: &mut Shot,
        handle: AnyWindowHandle,
        width: f32,
        height: f32,
    ) -> image::RgbaImage {
        shot.cx
            .update_window(handle, |_, window, _| window.refresh())
            .expect("the window is open");
        shot.cx.run_until_parked();
        let image = shot
            .cx
            .capture_screenshot(handle)
            .expect("an offscreen render");
        let scale = image.width() as f32
            / shot
                .cx
                .update_window(handle, |_, window, _| {
                    f32::from(window.viewport_size().width)
                })
                .expect("the window is open");
        let w = ((width * scale) as u32).min(image.width());
        let h = ((height * scale) as u32).min(image.height());
        image::imageops::crop_imm(&image, 0, 0, w, h).to_image()
    }

    const REVEAL_FLASH_OUTLASTED: std::time::Duration = std::time::Duration::from_secs(2);

    fn sidebar_text_stage(appearance: &str, minimalism: bool) -> (Shot, AnyWindowHandle) {
        use ardia_ui::settings::{SettingsDestination, request};
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", appearance)
                    .set("minimalismMode", minimalism),
                from_sync: false,
            });
            let mut tabs = Vec::new();
            for (url, title) in [
                ("https://mail.example/", "Mail"),
                ("https://calendar.example/", "Calendar"),
                ("https://chat.example/", "Chat"),
                (
                    "https://docs.example/plan",
                    "Quarterly planning: goals, owners and dates",
                ),
                ("https://docs.example/review", "Design review notes"),
                ("https://docs.example/spec", "Sidebar spec"),
                (
                    "https://news.example/",
                    "Morning news: the week ahead in tech",
                ),
                ("https://recipes.example/", "Weeknight recipes"),
            ] {
                let tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(url.into()),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab
                    .expect("a tab id");
                host.dispatch(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some(title.into()),
                        ..Default::default()
                    },
                });
                tabs.push(tab);
            }
            for tab in &tabs[..3] {
                host.dispatch(Action::SetPin {
                    tab: tab.clone(),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
            }
            host.dispatch(Action::GroupTabs {
                tabs: tabs[3..6].to_vec(),
                name: "Work".into(),
                pinned: false,
            });
            host.dispatch(Action::GroupTabs {
                tabs: tabs[4..6].to_vec(),
                name: "Design".into(),
                pinned: false,
            });
            host.dispatch(Action::ActivateTab {
                tab: tabs[4].clone(),
            });
        });
        let shared: Arc<dyn UiHost> = shot.host.clone();
        let settings = shot
            .cx
            .update(|cx| {
                request(
                    SettingsDestination {
                        reveal: Some("appearance.sidebarTextSize"),
                        ..SettingsDestination::pane(Pane::Appearance)
                    },
                    cx,
                );
                ardia_ui::open_settings_window(shared, cx)
            })
            .expect("settings open");
        shot.settle();
        ardia_ui::sidebar::motion_clock::advance(REVEAL_FLASH_OUTLASTED);
        shot.settle();
        (shot, settings)
    }

    fn sidebar_text_frame(shot: &mut Shot, settings: AnyWindowHandle, name: &str, n: usize) {
        shot.settle();
        let main = shot.handle;
        let browser = window_image(shot, main, 300.0, 600.0);
        let pane = window_image(shot, settings, 820.0, 600.0);
        let height = browser.height().max(pane.height());
        let mut frame = image::RgbaImage::from_pixel(
            browser.width() + pane.width(),
            height,
            image::Rgba([128, 128, 128, 255]),
        );
        image::imageops::overlay(&mut frame, &browser, 0, 0);
        image::imageops::overlay(&mut frame, &pane, i64::from(browser.width()), 0);
        let dir = shots_dir();
        let label = shot_label();
        let path = dir.join(format!("{name}-{label}-{n:02}.png"));
        frame.save(&path).expect("the png is written");
        eprintln!("wrote {}", path.display());
    }

    fn film_sidebar_text_sizes() {
        let walk = [
            serde_json::json!("default"),
            serde_json::json!(11),
            serde_json::json!(12),
            serde_json::json!("default"),
            serde_json::json!(14),
            serde_json::json!("large"),
            serde_json::json!(16),
            serde_json::json!("larger"),
            serde_json::json!(18),
            serde_json::json!(19),
            serde_json::json!(20),
        ];
        for appearance in ["light", "dark"] {
            let (mut shot, settings) = sidebar_text_stage(appearance, false);
            for (n, size) in walk.iter().enumerate() {
                shot.host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("sidebarTextSize", size.clone()),
                    from_sync: false,
                });
                sidebar_text_frame(
                    &mut shot,
                    settings,
                    &format!("sidebar-text-size-{appearance}"),
                    n,
                );
            }
        }
        let (mut shot, settings) = sidebar_text_stage("light", true);
        for (n, size) in [serde_json::json!(11), serde_json::json!(20)]
            .iter()
            .enumerate()
        {
            shot.host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("sidebarTextSize", size.clone()),
                from_sync: false,
            });
            sidebar_text_frame(&mut shot, settings, "sidebar-text-size-minimalism", n);
        }
    }

    fn link_drop_stage(look: &str, layout: TabLayout) -> (Shot, TabId) {
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("appearance", look),
                from_sync: false,
            });
            host.dispatch(Action::SetTabLayout {
                window: Some(window.clone()),
                layout,
            });
            for (n, title) in ["Reading list", "Release notes"].iter().enumerate() {
                let tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(format!("https://w8603.example/{n}")),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab
                    .expect("a tab id");
                host.dispatch(Action::UpdatePage {
                    tab,
                    update: ardia_state::actions::PageUpdate {
                        title: Some((*title).to_owned()),
                        ..Default::default()
                    },
                });
            }
        });
        let first = shot
            .host
            .store()
            .snapshot()
            .windows
            .get(&shot.window)
            .and_then(|w| w.tab_ids.first().cloned())
            .expect("a first tab");
        shot.act(Action::ActivateTab { tab: first.clone() });
        (shot, first)
    }

    fn file_drop(shot: &mut Shot, event: gpui::FileDropEvent) {
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_event(PlatformInput::FileDrop(event), cx);
            })
            .expect("the window is open");
        shot.settle();
    }

    fn save_with_drag(shot: &mut Shot, name: &str, at: Option<Point<Pixels>>) {
        let (mut image, scale) = shot.capture();
        if let Some(at) = at {
            let (cx, cy) = (f32::from(at.x) * scale, f32::from(at.y) * scale);
            let (w, h) = (150.0 * scale, 26.0 * scale);
            let (left, top) = (cx + 6.0 * scale, cy + 6.0 * scale);
            for y in 0..image.height() {
                for x in 0..image.width() {
                    let (fx, fy) = (x as f32, y as f32);
                    let inside = fx >= left && fx < left + w && fy >= top && fy < top + h;
                    let edge = inside
                        && (fx < left + 2.0 * scale
                            || fx >= left + w - 2.0 * scale
                            || fy < top + 2.0 * scale
                            || fy >= top + h - 2.0 * scale);
                    let dot = (fx - cx).powi(2) + (fy - cy).powi(2) <= (5.0 * scale).powi(2);
                    if dot || edge {
                        image.put_pixel(x, y, image::Rgba([37, 99, 235, 255]));
                    } else if inside {
                        image.put_pixel(x, y, image::Rgba([219, 234, 254, 235]));
                    }
                }
            }
        }
        let path = shots_dir().join(format!("{name}-{}.png", shot_label()));
        image.save(&path).expect("the png is written");
        eprintln!("wrote {}", path.display());
    }

    fn shoot_a_link_dropped_on_the_sidebar() {
        for look in ["light", "dark"] {
            for mode in ["docked", "floating", "horizontal"] {
                let layout = if mode == "horizontal" {
                    TabLayout::Top
                } else {
                    TabLayout::Sidebar
                };
                let (mut shot, first) = link_drop_stage(look, layout);
                if mode == "floating" {
                    let window = shot.window.clone();
                    shot.act(Action::ToggleSidebar { window });
                    shot.pointer(Point {
                        x: Pixels::from(300.0),
                        y: Pixels::from(300.0),
                    });
                    shot.pointer(Point {
                        x: Pixels::from(1.0),
                        y: Pixels::from(300.0),
                    });
                }
                let target = match mode {
                    "horizontal" => {
                        let strip = bounds_of(&mut shot, "tab-strip");
                        Point {
                            x: strip.origin.x + strip.size.width * 0.6,
                            y: strip.center().y,
                        }
                    }
                    _ => bounds_of(&mut shot, "sidebar-empty").center(),
                };
                let name = format!("link-drop-{mode}-{look}");
                let viewport = bounds_of(&mut shot, "page");
                let from = if mode == "floating" {
                    let panel = bounds_of(&mut shot, "peek-sidebar");
                    Point {
                        x: panel.origin.x + panel.size.width - Pixels::from(18.0),
                        y: viewport.origin.y + viewport.size.height * 0.3,
                    }
                } else {
                    Point {
                        x: viewport.origin.x + viewport.size.width * 0.55,
                        y: viewport.origin.y + viewport.size.height * 0.45,
                    }
                };
                let mut frame = 0;
                let mut save = |shot: &mut Shot, at: Option<Point<Pixels>>| {
                    frame += 1;
                    save_with_drag(shot, &format!("{name}-f{frame:03}"), at);
                };
                for _ in 0..8 {
                    save(&mut shot, None);
                }
                file_drop(
                    &mut shot,
                    gpui::FileDropEvent::ItemsEntered {
                        position: from,
                        items: gpui::ExternalItems {
                            urls: vec!["https://dropped.example/saved-for-later".into()],
                            ..Default::default()
                        },
                    },
                );
                let steps = 22;
                for step in 0..=steps {
                    let t = step as f32 / steps as f32;
                    let eased = 1.0 - (1.0 - t).powi(3);
                    let at = Point {
                        x: from.x + (target.x - from.x) * eased,
                        y: from.y + (target.y - from.y) * eased,
                    };
                    file_drop(&mut shot, gpui::FileDropEvent::Pending { position: at });
                    save(&mut shot, Some(at));
                }
                for _ in 0..8 {
                    file_drop(&mut shot, gpui::FileDropEvent::Pending { position: target });
                    save(&mut shot, Some(target));
                }
                file_drop(&mut shot, gpui::FileDropEvent::Submit { position: target });
                for _ in 0..24 {
                    shot.settle();
                    save(&mut shot, None);
                }
                let state = shot.host.store().snapshot();
                let active = state.active_tab(shot.window.as_str()).map(|t| t.id.clone());
                let dropped = state
                    .tabs
                    .values()
                    .filter(|t| t.url.starts_with("https://dropped.example/"))
                    .count();
                eprintln!(
                    "link-drop {mode} {look}: dropped tabs {dropped}, still on the first tab {}",
                    active.as_ref() == Some(&first)
                );
            }
        }
    }

    fn drawn_icon(paint: impl Fn(f32, f32) -> [u8; 4]) -> Arc<gpui::Image> {
        let side = 64u32;
        let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
            let at = |v: u32| (v as f32 + 0.5) / side as f32;
            image::Rgba(paint(at(x), at(y)))
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            out.into_inner(),
        ))
    }

    fn calendar_mark(x: f32, y: f32) -> [u8; 4] {
        let inside = (0.08..0.92).contains(&x) && (0.08..0.92).contains(&y);
        let band = y < 0.32;
        let cell = (((x - 0.08) * 6.0) as u32).is_multiple_of(2)
            && !(((y - 0.32) * 6.0) as u32).is_multiple_of(2);
        match (inside, band, cell) {
            (false, ..) => [0, 0, 0, 0],
            (true, true, _) => [26, 115, 232, 255],
            (true, false, true) => [66, 133, 244, 255],
            _ => [255, 255, 255, 255],
        }
    }

    fn sign_in_mark(x: f32, y: f32) -> [u8; 4] {
        let (dx, dy) = (x - 0.5, y - 0.5);
        let r = (dx * dx + dy * dy).sqrt();
        if !(0.24..0.46).contains(&r) {
            return [0, 0, 0, 0];
        }
        match (dx >= 0.0, dy >= 0.0) {
            (true, false) => [234, 67, 53, 255],
            (false, false) => [251, 188, 5, 255],
            (false, true) => [52, 168, 83, 255],
            (true, true) => [66, 133, 244, 255],
        }
    }

    fn plain_mark(rgb: [u8; 3]) -> impl Fn(f32, f32) -> [u8; 4] {
        move |x, y| {
            let (dx, dy) = (x - 0.5, y - 0.5);
            if dx.abs() < 0.42 && dy.abs() < 0.42 {
                [rgb[0], rgb[1], rgb[2], 255]
            } else {
                [0, 0, 0, 0]
            }
        }
    }

    fn film_a_top_app_sent_to_sign_in() {
        const CALENDAR: &str = "https://calendar.google.com/";
        const CALENDAR_ICON: &str = "https://calendar.google.com/favicon.ico";
        const SIGN_IN: &str = "https://accounts.google.com/v3/signin/identifier";
        const SIGN_IN_ICON: &str = "https://accounts.google.com/favicon.ico";
        let mut calendar = None;
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("appearance", "light"),
                from_sync: false,
            });
            host.set_favicon_image(CALENDAR_ICON, drawn_icon(calendar_mark));
            host.set_favicon_image(SIGN_IN_ICON, drawn_icon(sign_in_mark));
            for (url, title, icon, rgb) in [
                (CALENDAR, "Calendar", CALENDAR_ICON, None),
                (
                    "https://mail.example/",
                    "Mail",
                    "https://mail.example/favicon.ico",
                    Some([217, 48, 37]),
                ),
                (
                    "https://notes.example/",
                    "Notes",
                    "https://notes.example/favicon.ico",
                    Some([249, 171, 0]),
                ),
                (
                    "https://chat.example/",
                    "Chat",
                    "https://chat.example/favicon.ico",
                    Some([30, 142, 62]),
                ),
            ] {
                if let Some(rgb) = rgb {
                    host.set_favicon_image(icon, drawn_icon(plain_mark(rgb)));
                }
                let tab = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(url.into()),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab
                    .expect("a tab id");
                host.dispatch(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some(title.into()),
                        favicon: Some(Some(icon.into())),
                        ..Default::default()
                    },
                });
                host.dispatch(Action::SetPin {
                    tab: tab.clone(),
                    pin: Some(ardia_state::model::TabPin::TILE),
                });
                if calendar.is_none() {
                    calendar = Some(tab);
                }
            }
        });
        let tab = calendar.expect("the calendar tile");
        shot.act(Action::ActivateTab { tab: tab.clone() });
        let (width, height) = (320, 260);
        let mut n = 0;
        let mut hold = |shot: &mut Shot, frames: usize| {
            for _ in 0..frames {
                std::thread::sleep(FRAME);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                shot.film_frame("top-app-sign-in", n, width, height);
                n += 1;
            }
        };
        let page = |shot: &mut Shot, url: Option<&str>, title: Option<&str>, icon: Option<&str>| {
            shot.host.dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: ardia_state::actions::PageUpdate {
                    url: url.map(str::to_owned),
                    title: title.map(str::to_owned),
                    favicon: icon.map(|icon| Some(icon.to_owned())),
                    ..Default::default()
                },
            });
            shot.cx.run_until_parked();
        };
        hold(&mut shot, 45);
        page(
            &mut shot,
            Some(SIGN_IN),
            Some("Sign in - Google Accounts"),
            None,
        );
        hold(&mut shot, 8);
        page(&mut shot, None, None, Some(SIGN_IN_ICON));
        hold(&mut shot, 75);
        page(
            &mut shot,
            Some("https://calendar.google.com/calendar/u/0/r"),
            Some("Calendar"),
            None,
        );
        hold(&mut shot, 8);
        page(&mut shot, None, None, Some(CALENDAR_ICON));
        hold(&mut shot, 45);
    }

    fn little_shot(url: &str) -> Shot {
        let mut cx = headless();
        let host = MockUiHost::fresh();
        let window = host
            .open_window(WindowKind::LittleArdia, Some(url))
            .expect("a Little Ardia window");
        let shared: Arc<dyn UiHost> = host.clone();
        let handle = cx
            .update(|cx| {
                ardia_ui::open_little_ardia_window(
                    shared,
                    OpenWindowTarget {
                        window_id: window.clone(),
                        ..OpenWindowTarget::default()
                    },
                    cx,
                )
            })
            .expect("Little Ardia opens");
        let mut shot = Shot {
            cx,
            host,
            window,
            handle,
        };
        shot.settle();
        shot
    }

    struct Reel {
        name: &'static str,
        n: usize,
        width: u32,
        height: u32,
        pointer: Point<Pixels>,
        cursor: Vec<String>,
    }

    impl Reel {
        fn frames(&mut self, shot: &mut Shot, count: usize) {
            for _ in 0..count {
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                shot.cx.advance_clock(FRAME);
                shot.film_frame(self.name, self.n, self.width, self.height);
                self.cursor.push(format!(
                    "{} {} {}",
                    self.n,
                    f32::from(self.pointer.x),
                    f32::from(self.pointer.y)
                ));
                self.n += 1;
            }
        }

        fn glide(&mut self, shot: &mut Shot, to: Point<Pixels>, count: usize) {
            let from = self.pointer;
            for step in 1..=count {
                let t = step as f32 / count as f32;
                let eased = 1.0 - (1.0 - t) * (1.0 - t);
                self.pointer = gpui::point(
                    from.x + (to.x - from.x) * eased,
                    from.y + (to.y - from.y) * eased,
                );
                mouse(
                    shot,
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: self.pointer,
                        pressed_button: None,
                        modifiers: Modifiers::none(),
                    }),
                );
                self.frames(shot, 1);
            }
        }

        fn click(&mut self, shot: &mut Shot) {
            let at = self.pointer;
            mouse(
                shot,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                }),
            );
            self.frames(shot, 3);
            mouse(
                shot,
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::none(),
                    click_count: 1,
                }),
            );
            self.frames(shot, 1);
        }
    }

    fn drawn_now(shot: &mut Shot, selector: &str) -> Option<gpui::Bounds<Pixels>> {
        shot.cx
            .update_window(shot.handle, |_, window, _| window.debug_bounds(selector))
            .expect("the window is open")
    }

    fn film_an_app_link_prompt_in_little_ardia() {
        use ardia_ui::site::SitePage;
        use ardia_ui::site::model::ExternalAppAsk;
        let mut shot = little_shot("https://music.example/album/42");
        let tab = shot
            .host
            .store()
            .snapshot()
            .active_tab(shot.window.as_str())
            .map(|tab| tab.id.clone())
            .expect("Little Ardia's tab");
        let (width, height) = shot
            .cx
            .update_window(shot.handle, |_, window, _| {
                let size = window.viewport_size();
                (f32::from(size.width) as u32, f32::from(size.height) as u32)
            })
            .expect("the window is open");
        let card = drawn_now(&mut shot, "little-ardia-card").expect("the page card");
        let link = gpui::point(
            card.left() + card.size.width * 0.5,
            card.top() + card.size.height * 0.55,
        );
        let mut reel = Reel {
            name: "little-ardia-app-link",
            n: 0,
            width,
            height,
            pointer: gpui::point(
                card.left() + card.size.width * 0.7,
                card.top() + card.size.height * 0.8,
            ),
            cursor: Vec::new(),
        };
        let ask = |shot: &mut Shot, id: &str| {
            shot.host.set_site_page(
                tab.clone(),
                Some(SitePage {
                    external_app: Some(ExternalAppAsk {
                        id: id.into(),
                        title: "Open \u{201c}Music\u{201d}?".into(),
                        message: Some("music.example wants to open this application.".into()),
                        remember: Some(
                            "Always allow music.example to open links of this type".into(),
                        ),
                        ..ExternalAppAsk::default()
                    }),
                    ..SitePage::default()
                }),
            );
            shot.host
                .signal()
                .emit(ardia_ui::host_data::HostTopics::SITE);
        };
        let answer = |shot: &mut Shot, reel: &mut Reel, button: &str| {
            let Some(bounds) = drawn_now(shot, button) else {
                eprintln!("{button} is not drawn in Little Ardia");
                reel.frames(shot, 40);
                return;
            };
            reel.glide(shot, bounds.center(), 24);
            reel.frames(shot, 10);
            reel.click(shot);
            shot.host.set_site_page(tab.clone(), None);
            shot.host
                .signal()
                .emit(ardia_ui::host_data::HostTopics::SITE);
        };
        reel.frames(&mut shot, 20);
        reel.glide(&mut shot, link, 20);
        reel.frames(&mut shot, 6);
        reel.click(&mut shot);
        ask(&mut shot, "x-cancel");
        reel.frames(&mut shot, 75);
        answer(&mut shot, &mut reel, "external-app-cancel");
        reel.frames(&mut shot, 40);
        reel.glide(&mut shot, link, 24);
        reel.frames(&mut shot, 6);
        reel.click(&mut shot);
        ask(&mut shot, "x-open");
        reel.frames(&mut shot, 75);
        answer(&mut shot, &mut reel, "external-app-open");
        reel.frames(&mut shot, 45);
        let path = shots_dir().join(format!("{}-{}-cursor.txt", reel.name, shot_label()));
        std::fs::write(&path, reel.cursor.join("\n")).expect("the cursor track is written");
        eprintln!("wrote {} frames and {}", reel.n, path.display());
    }

    fn favicon_png(paint: impl Fn(f32, f32) -> [u8; 4]) -> Arc<gpui::Image> {
        let side = 32;
        let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
            image::Rgba(paint(x as f32 - 15.5, y as f32 - 15.5))
        });
        let mut png = std::io::Cursor::new(Vec::new());
        pixels
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("a png");
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            png.into_inner(),
        ))
    }

    fn glyph_favicon([r, g, b]: [u8; 3]) -> Arc<gpui::Image> {
        favicon_png(move |dx, dy| {
            let radius = (dx * dx + dy * dy).sqrt();
            if radius < 14.0 && (radius > 9.0 || dx.abs() < 3.0) {
                [r, g, b, 255]
            } else {
                [0, 0, 0, 0]
            }
        })
    }

    fn colourful_favicon() -> Arc<gpui::Image> {
        favicon_png(|dx, dy| {
            if dx.abs() > 14.0 || dy.abs() > 11.0 {
                [0, 0, 0, 0]
            } else if dx > -5.0 && dx < 7.0 && dy.abs() < (7.0 - dx) * 0.6 {
                [255, 255, 255, 255]
            } else {
                [255, 0, 0, 255]
            }
        })
    }

    fn icon_pixels(image: &image::RgbaImage, scale: f32, at: gpui::Bounds<Pixels>) -> Vec<[u8; 4]> {
        let x0 = (f32::from(at.origin.x) * scale).round().max(0.0) as u32;
        let y0 = (f32::from(at.origin.y) * scale).round().max(0.0) as u32;
        let x1 =
            ((f32::from(at.origin.x + at.size.width) * scale).round() as u32).min(image.width());
        let y1 =
            ((f32::from(at.origin.y + at.size.height) * scale).round() as u32).min(image.height());
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| image.get_pixel(x, y).0))
            .collect()
    }

    fn icon_legibility(pixels: &[[u8; 4]]) -> f32 {
        let mut shown: Vec<f32> = pixels
            .iter()
            .map(|pixel| ardia_theme::RgbaColor::from(*pixel).luminance())
            .collect();
        if shown.is_empty() {
            return 0.0;
        }
        shown.sort_by(f32::total_cmp);
        let dim = shown[shown.len() / 10];
        let bright = shown[shown.len() * 9 / 10];
        (bright + 0.05) / (dim + 0.05)
    }

    fn icon_mean(pixels: &[[u8; 4]]) -> [f32; 3] {
        let n = pixels.len().max(1) as f32;
        let mut mean = [0.0; 3];
        for pixel in pixels {
            for (channel, value) in mean.iter_mut().zip(pixel) {
                *channel += f32::from(*value) / 255.0 / n;
            }
        }
        mean
    }

    #[derive(Debug)]
    struct Measured {
        name: String,
        low_contrast: bool,
        loaded: bool,
        legibility: f32,
        mean: [f32; 3],
        samples: usize,
    }

    struct FaviconCase {
        title: &'static str,
        image: Arc<gpui::Image>,
        loaded: bool,
        tile: bool,
        low_contrast: bool,
    }

    fn favicon_cases(selected_row: bool) -> Vec<FaviconCase> {
        let dark = || glyph_favicon([12, 12, 14]);
        let whatsapp = || glyph_favicon([7, 94, 84]);
        let case = |title, image, loaded, tile, low_contrast| FaviconCase {
            title,
            image,
            loaded,
            tile,
            low_contrast,
        };
        let mut cases = vec![
            case("Dark glyph", dark(), true, true, true),
            case("Dark glyph closed", dark(), false, true, true),
            case("Colourful app", colourful_favicon(), true, true, false),
            case("Dark glyph", dark(), true, false, true),
            case("Dark glyph unloaded", dark(), false, false, true),
            case("WhatsApp-like", whatsapp(), true, false, true),
            case("WhatsApp-like unloaded", whatsapp(), false, false, true),
            case("Colourful", colourful_favicon(), true, false, false),
            case(
                "Colourful unloaded",
                colourful_favicon(),
                false,
                false,
                false,
            ),
        ];
        if selected_row {
            cases.push(case("Selected dark glyph", dark(), true, false, true));
        }
        cases
    }

    fn favicon_contrast_window(
        look: &str,
        (width, height): (u32, u32),
        dress: impl Fn(&MockUiHost, &WindowId),
    ) -> Vec<Measured> {
        let strip = look.starts_with("strip");
        let cases = favicon_cases(!strip);
        let mut tabs: Vec<TabId> = Vec::new();
        let mut shot = Shot::open(|host, window| {
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", "dark")
                    .set("fadeUnloadedTabs", true)
                    .set("closedTopAppTiles", false),
                from_sync: false,
            });
            dress(host, window);
            for (n, case) in cases.iter().enumerate() {
                let icon = format!("https://icons.example/{look}-{n}.png");
                host.set_favicon_image(&icon, Arc::clone(&case.image));
                let Some(tab) = host
                    .store()
                    .dispatch(Action::NewTab {
                        window: window.clone(),
                        tab: NewTab {
                            url: Some(format!("https://contrast{n}.example/")),
                            ..NewTab::default()
                        },
                    })
                    .expect("a new tab")
                    .tab
                else {
                    continue;
                };
                host.dispatch(Action::UpdatePage {
                    tab: tab.clone(),
                    update: ardia_state::actions::PageUpdate {
                        title: Some(case.title.into()),
                        favicon: Some(Some(icon)),
                        engine_tab_id: case.loaded.then(|| Some(format!("engine-{n}"))),
                        ..Default::default()
                    },
                });
                if case.tile {
                    host.dispatch(Action::SetPin {
                        tab: tab.clone(),
                        pin: Some(ardia_state::model::TabPin::TILE),
                    });
                }
                tabs.push(tab);
            }
            let shown = if strip { tabs.first() } else { tabs.last() };
            if let Some(shown) = shown {
                host.dispatch(Action::ActivateTab { tab: shown.clone() });
            }
            host.dispatch(Action::SleepTabs {
                tabs: cases
                    .iter()
                    .zip(&tabs)
                    .filter(|(case, _)| !case.loaded)
                    .map(|(_, tab)| tab.clone())
                    .collect(),
            });
        });
        shot.settle();
        shot.film_frame(&format!("favicon-contrast-{look}"), 0, width, height);
        let (image, scale) = shot.capture();
        cases
            .iter()
            .zip(&tabs)
            .map(|(case, tab)| {
                let selector = match (strip, case.tile) {
                    (false, true) => format!("tile-icon:{}", tab.as_str()),
                    (false, false) => format!("tab-icon:{}", tab.as_str()),
                    (true, true) => format!("strip-pin-icon:{}", tab.as_str()),
                    (true, false) => format!("strip-icon:{}", tab.as_str()),
                };
                let pixels = drawn(&mut shot, &selector)
                    .map(|at| icon_pixels(&image, scale, at))
                    .unwrap_or_default();
                let name = format!("{look}/{}", case.title);
                let legibility = icon_legibility(&pixels);
                eprintln!("favicon-contrast: {name} legibility {legibility:.2}");
                Measured {
                    name,
                    low_contrast: case.low_contrast,
                    loaded: case.loaded,
                    legibility,
                    mean: icon_mean(&pixels),
                    samples: pixels.len(),
                }
            })
            .collect()
    }

    fn shoot_favicon_contrast_on_dark_and_tinted_sidebars() {
        let mut measured = Vec::new();
        measured.extend(favicon_contrast_window("dark", SIDEBAR_FRAME, |_, _| {}));
        measured.extend(favicon_contrast_window(
            "green",
            SIDEBAR_FRAME,
            |host, window| {
                let profile = host
                    .store()
                    .snapshot()
                    .window(window.as_str())
                    .map(|w| w.profile_id.clone())
                    .expect("the window's profile");
                host.dispatch(Action::UpdateProfile {
                    profile,
                    patch: ardia_state::ProfilePatch {
                        color: Some(ardia_theme::ProfileColor::Green),
                        ..Default::default()
                    },
                });
            },
        ));
        measured.extend(favicon_contrast_window(
            "gradient",
            SIDEBAR_FRAME,
            |host, _| {
                gradient_theme(host, "dark");
            },
        ));
        measured.extend(favicon_contrast_window(
            "light",
            SIDEBAR_FRAME,
            |host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("appearance", "light"),
                    from_sync: false,
                });
            },
        ));
        measured.extend(favicon_contrast_window(
            "strip-dark",
            STRIP_FRAME,
            |host, window| {
                host.dispatch(Action::SetTabLayout {
                    window: Some(window.clone()),
                    layout: TabLayout::Top,
                });
            },
        ));
        let unsampled: Vec<&str> = measured
            .iter()
            .filter(|shown| shown.samples == 0)
            .map(|shown| shown.name.as_str())
            .collect();
        assert!(
            unsampled.is_empty(),
            "favicons with no drawn icon to measure: {unsampled:?}"
        );
        let faint: Vec<&Measured> = measured
            .iter()
            .filter(|shown| shown.low_contrast && shown.legibility < LEGIBLE_FAVICON)
            .collect();
        assert!(
            faint.is_empty(),
            "favicons below {LEGIBLE_FAVICON}:1 on their sidebar: {faint:?}"
        );
        for pair in measured.windows(2) {
            let [loaded, unloaded] = pair else {
                continue;
            };
            if loaded.low_contrast || unloaded.low_contrast || !loaded.loaded || unloaded.loaded {
                continue;
            }
            let faded = loaded
                .mean
                .iter()
                .zip(unloaded.mean)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(
                faded > COLOURFUL_FADE,
                "{}: a colourful unloaded favicon still fades (moved {faded:.3})",
                unloaded.name
            );
        }
    }

    const COLOURFUL_FADE: f32 = 0.08;
    const SIDEBAR_FRAME: (u32, u32) = (300, 560);
    const STRIP_FRAME: (u32, u32) = (1280, 120);
    const LEGIBLE_FAVICON: f32 = 2.0;

    pub fn main() {
        if std::env::var_os("ARDIA_SHOTS").is_none() {
            eprintln!("shots: set ARDIA_SHOTS=<dir> and ARDIA_SHOT_LABEL=<label> to render them");
            return;
        }
        let films: &[(&str, fn())] = &[
            (
                "favicon-contrast",
                shoot_favicon_contrast_on_dark_and_tinted_sidebars,
            ),
            ("sidebar-link-drop", shoot_a_link_dropped_on_the_sidebar),
            ("sidebar-text-size", film_sidebar_text_sizes),
            (
                "little-ardia-app-link",
                film_an_app_link_prompt_in_little_ardia,
            ),
            ("settings-languages", shoot_settings_in_each_language),
            (
                "browser-languages",
                shoot_the_browser_window_in_each_language,
            ),
            (
                "sidebar-grain",
                shoot_the_sidebar_grain_without_native_materials,
            ),
            ("plugin-chrome", shoot_plugin_chrome_slots_and_docks),
            (
                "plugin-command-bar",
                film_a_plugin_command_from_the_command_bar,
            ),
            (
                "late-engine-reply",
                film_a_late_engine_reply_under_a_title_match,
            ),
            ("plugin-tab-faces", shoot_plugin_tab_faces),
            (
                "plugin-sidebar-footer",
                shoot_a_plugin_in_the_sidebar_footer,
            ),
            (
                "site-auto-pip",
                shoot_automatic_picture_in_picture_in_site_controls,
            ),
            ("sleeping-tabs", shoot_sleeping_and_live_tabs_side_by_side),
            (
                "copy-url-hint",
                shoot_the_copy_url_hint_after_copying_the_address,
            ),
            ("copy-url-hint-film", film_the_copy_url_hint_arriving),
            ("tab-speakers", shoot_tab_speakers),
            (
                "share-native-picker",
                shoot_the_share_sheet_with_and_without_the_native_picker,
            ),
            (
                "settings-auto-hide",
                shoot_the_auto_hide_tabs_row_in_settings,
            ),
            (
                "settings-save-passwords",
                shoot_the_save_passwords_note_in_settings,
            ),
            (
                "settings-theme-hex",
                shoot_the_theme_editor_hex_field_in_settings,
            ),
            ("settings-plugins", shoot_the_plugins_settings),
            ("control-pill", shoot_the_control_pill),
            ("tab-containers", shoot_tab_containers),
            (
                "new-tab-insert",
                film_a_new_tab_opening_next_to_the_current_one,
            ),
            ("new-tab-end", film_a_new_tab_opening_above_the_new_tab_row),
            (
                "fold-after-new-tab",
                film_a_group_folding_right_after_a_new_tab,
            ),
            (
                "fold-holding-active",
                film_folding_a_group_holding_the_active_tab,
            ),
            (
                "unfold-holding-active",
                film_unfolding_a_group_holding_the_active_tab,
            ),
            (
                "fold-active-outside",
                film_folding_a_group_with_the_active_tab_outside,
            ),
            ("sidebar-close", film_the_sidebar_closing),
            (
                "full-screen-edge-sidebar",
                shoot_the_full_screen_edge_sidebar_dismissed,
            ),
            (
                "space-switch-top-apps",
                film_a_space_switch_between_top_apps_and_none,
            ),
            ("hold-on-tab", film_holding_a_tab_on_another),
            (
                "drop-under-pinned-group",
                film_a_row_dropped_under_a_pinned_group,
            ),
            ("split-pane-reorder", film_a_split_pane_reordered),
            ("split-pane-drag-out", film_a_split_pane_dragged_out),
            ("tab-switcher-split", shoot_the_tab_switcher_over_a_split),
            ("split-top-apps", shoot_split_top_apps),
            ("pinned-folder-open", film_a_pinned_folder_opening),
            (
                "live-folder-cross-section-stack",
                film_a_cross_section_stack_in_a_live_folder,
            ),
            ("top-app-sign-in", film_a_top_app_sent_to_sign_in),
            ("top-app-split", film_a_top_app_dragged_into_split_view),
            (
                "top-app-sidebar-split",
                film_a_top_app_held_on_a_sidebar_tab,
            ),
            ("nested-group", shoot_grouping_across_a_nested_group),
            ("restore-layout", shoot_a_saved_layout_put_back),
            (
                "rapid-close-rename",
                film_rapid_closes_landing_on_the_next_row,
            ),
            (
                "selected-row-dark-green",
                shoot_the_selected_row_resting_and_lifted_in_dark_green,
            ),
            ("tab-hover-cards", shoot_the_tab_hover_cards),
            ("handoff-card", shoot_the_handoff_card),
            ("handoff-pill", shoot_the_handoff_pill),
            ("agent-mark", shoot_the_agent_mark),
            (
                "sidebar-theme-width-reset",
                shoot_the_sidebar_edge_double_clicked_under_a_theme_width,
            ),
            (
                "arc-scrolled-hidden-field",
                shoot_a_scrolled_arc_sidebar_with_its_field_hidden,
            ),
            ("sidebar-media-card", shoot_the_sidebar_media_card),
            (
                "media-pill",
                film_the_media_players_volume_pill_pip_and_artwork_corners,
            ),
            ("bulk-sleep-menus", shoot_bulk_sleep_tab_menus),
            (
                "selected-pill-swipe",
                film_the_selected_row_pill_through_a_held_space_swipe,
            ),
            (
                "mute-relaunch",
                shoot_mute_tab_and_mute_site_after_a_relaunch,
            ),
            (
                "adaptive-dark-site-controls",
                shoot_adaptive_dark_mode_in_site_controls,
            ),
            (
                "adaptive-dark-settings",
                shoot_adaptive_dark_mode_in_appearance_settings,
            ),
            (
                "extension-popup",
                shoot_an_extension_popup_before_its_page_paints,
            ),
            (
                "import-missing-data",
                shoot_the_import_window_for_a_browser_without_data,
            ),
            (
                "on-launch-settings",
                shoot_the_on_launch_choices_in_settings,
            ),
            (
                "launch-tabs-unloaded",
                shoot_a_launch_with_tabs_kept_unloaded,
            ),
            ("classic-tabs-toggle", film_classic_tabs_hiding_and_showing),
            (
                "classic-strip-peek",
                film_the_classic_strip_peeking_from_the_top_edge,
            ),
        ];
        if let Ok(only) = std::env::var("ARDIA_SHOT_ONLY") {
            for &(name, film) in films {
                if only.split(',').any(|o| o == name) {
                    film();
                }
            }
            return;
        }
        shoot_a_hovered_strip_tab();
        shoot_the_bookmarks_bar_on_a_light_site_in_a_dark_window();
        for &(_, film) in films {
            film();
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
