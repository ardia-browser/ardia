use std::cell::RefCell;

use ardia_engine::{EngineTabId, EngineWindowId, GestureAnswer, GesturePhase, MouseGestureEvent};
use ardia_state::{TabId, WindowId};
use serde_json::{Value, json};

use crate::coordinator::{AppCoordinator, ShellEffect};
use crate::mouse_gestures::{Point, Release, Site, Tracker, Verdict, admits, enabled, tracker};

struct Trail {
    window: WindowId,
    points: Vec<Point>,
    title: Option<&'static str>,
}

thread_local! {
    static TRAIL: RefCell<Option<Trail>> = const { RefCell::new(None) };
}

pub(crate) fn install() {
    clear_trail();
}

pub fn shut_down() {
    tracker(Tracker::clear);
    clear_trail();
}

pub fn cancel() {
    tracker(Tracker::cancel);
    clear_trail();
}

pub fn driving<R>(run: impl FnOnce() -> R) -> R {
    run()
}

fn clear_trail() {
    TRAIL.with_borrow_mut(|trail| *trail = None);
}

fn drawn_at(window: WindowId, points: Vec<Point>, title: Option<&'static str>) {
    TRAIL.with_borrow_mut(|trail| {
        *trail = Some(Trail {
            window,
            points,
            title,
        });
    });
}

pub(crate) fn trail_for(window: &WindowId) -> Option<(Vec<(f32, f32)>, Option<String>)> {
    TRAIL.with_borrow(|trail| {
        let trail = trail.as_ref().filter(|trail| trail.window == *window)?;
        Some((
            trail
                .points
                .iter()
                .map(|point| (point.x as f32, point.y as f32))
                .collect(),
            trail.title.map(str::to_owned),
        ))
    })
}

pub(crate) fn trail_report() -> Value {
    TRAIL.with_borrow(|trail| match trail {
        Some(trail) => json!({
            "window": trail.window.as_str(),
            "points": trail.points.len(),
            "title": trail.title,
        }),
        None => Value::Null,
    })
}

fn site_of(
    me: &AppCoordinator,
    window: &WindowId,
    engine_tab: Option<EngineTabId>,
) -> Option<Site> {
    let engine_tab = engine_tab?;
    let tab: TabId = me.state_tab(engine_tab)?;
    let state = me.store().snapshot();
    admits(&state, window, &tab).then(|| Site {
        window: window.clone(),
        tab,
        page: engine_tab.get() as usize,
    })
}

pub(crate) fn answer(
    me: &AppCoordinator,
    engine_window: EngineWindowId,
    event: &MouseGestureEvent,
) -> GestureAnswer {
    let Some(window) = me.engine_windows.get(&engine_window) else {
        return GestureAnswer::Pass;
    };
    let live = enabled() && !me.is_shutting_down();
    let at = Point::new(event.x as f64, event.y as f64);
    match event.phase {
        GesturePhase::Down => {
            let site = (event.modifiers == 0 && live)
                .then(|| site_of(me, &window, event.tab))
                .flatten();
            match tracker(|tracker| tracker.press(event.time, site, at, at, false)) {
                Verdict::Pass => GestureAnswer::Pass,
                Verdict::Swallow | Verdict::Draw { .. } => GestureAnswer::Swallow,
            }
        }
        GesturePhase::Drag => {
            if !live {
                cancel();
            }
            match tracker(|tracker| tracker.drag(at)) {
                Verdict::Pass => GestureAnswer::Pass,
                Verdict::Swallow => GestureAnswer::Swallow,
                Verdict::Draw { points, title } => {
                    drawn_at(window.clone(), points, title);
                    me.effect(ShellEffect::MouseGestureTrail { window });
                    GestureAnswer::Swallow
                }
            }
        }
        GesturePhase::Up => {
            let release = tracker(|tracker| tracker.release(event.time, at, live, |_, _| true));
            clear_trail();
            me.effect(ShellEffect::MouseGestureTrail {
                window: window.clone(),
            });
            match release {
                Release::Pass => GestureAnswer::Pass,
                Release::Replay => GestureAnswer::Replay,
                Release::Run { site, action } => {
                    me.post(move |coordinator| {
                        let ran = coordinator.run_mouse_gesture(&site, action);
                        tracker(|tracker| tracker.ran(action, ran));
                    });
                    GestureAnswer::Swallow
                }
                Release::Cancelled | Release::PageGone | Release::Unrecognized => {
                    GestureAnswer::Swallow
                }
            }
        }
        GesturePhase::Cancel => {
            tracker(Tracker::cancel);
            clear_trail();
            me.effect(ShellEffect::MouseGestureTrail { window });
            GestureAnswer::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ardia_engine::{BrowserEngine, EngineTabId, EngineWindowId, MockBrowserEngine};
    use ardia_state::BrowserStore;
    use ardia_state::actions::{Action, NewTab};

    use super::*;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct App {
        app: Arc<AppCoordinator>,
        window: WindowId,
        engine_window: EngineWindowId,
        engine_tab: EngineTabId,
    }

    fn pump(app: &AppCoordinator) {
        for _ in 0..12 {
            app.poll_parked();
            if app.pump().rounds == 0 && app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn started() -> App {
        let engine = Arc::new(MockBrowserEngine::started());
        let shared: Arc<dyn BrowserEngine> = engine;
        let store: Arc<BrowserStore> = Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("linux-gestures"),
        ));
        let app = AppCoordinator::new(store, shared, crate::CoordinatorConfig::default());
        app.set_waker(|| {});
        app.start();
        pump(&app);
        let window = app.store().snapshot().window_order[0].clone();
        let tab = app
            .store()
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://page.example/".into()),
                    ..NewTab::default()
                },
            })
            .expect("a tab")
            .tab
            .expect("its id");
        pump(&app);
        let engine_window = app.engine_windows.left(&window).expect("an engine window");
        let engine_tab = app.engine_tabs.left(&tab).expect("an engine tab");
        App {
            app,
            window,
            engine_window,
            engine_tab,
        }
    }

    fn event(app: &App, phase: GesturePhase, x: f32, y: f32) -> MouseGestureEvent {
        MouseGestureEvent {
            phase,
            tab: Some(app.engine_tab),
            x,
            y,
            screen_x: x,
            screen_y: y,
            modifiers: 0,
            time: 1.0,
        }
    }

    fn ask(app: &App, phase: GesturePhase, x: f32, y: f32) -> GestureAnswer {
        answer(&app.app, app.engine_window, &event(app, phase, x, y))
    }

    #[test]
    fn a_right_press_without_gestures_enabled_is_left_to_the_page() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        assert_eq!(
            ask(&app, GesturePhase::Down, 10.0, 10.0),
            GestureAnswer::Pass
        );
        assert_eq!(ask(&app, GesturePhase::Up, 10.0, 10.0), GestureAnswer::Pass);
    }

    #[test]
    fn a_plain_right_click_asks_for_the_menu_and_leaves_no_trail() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        app.app.apply_mouse_gestures(true);
        assert_eq!(
            ask(&app, GesturePhase::Down, 10.0, 10.0),
            GestureAnswer::Swallow
        );
        assert_eq!(
            ask(&app, GesturePhase::Up, 10.0, 10.0),
            GestureAnswer::Replay
        );
        assert!(trail_for(&app.window).is_none());
        app.app.apply_mouse_gestures(false);
    }

    #[test]
    fn a_leftward_stroke_draws_a_trail_and_runs_back_on_release() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        app.app.apply_mouse_gestures(true);
        assert_eq!(
            ask(&app, GesturePhase::Down, 400.0, 300.0),
            GestureAnswer::Swallow
        );
        let mut trail = None;
        let mut x = 400.0;
        for _ in 0..12 {
            x -= 10.0;
            assert_eq!(
                ask(&app, GesturePhase::Drag, x, 300.0),
                GestureAnswer::Swallow
            );
            trail = trail_for(&app.window);
        }
        let (points, title) = trail.expect("a drawn trail");
        assert!(points.len() > 1);
        assert_eq!(title.as_deref(), Some("Back"));
        assert_eq!(
            ask(&app, GesturePhase::Up, x, 300.0),
            GestureAnswer::Swallow
        );
        assert!(trail_for(&app.window).is_none());
        pump(&app.app);
        assert_eq!(tracker(|tracker| tracker.outcome().label()), "back");
        app.app.apply_mouse_gestures(false);
    }

    #[test]
    fn a_cancelled_gesture_stops_watching_and_leaves_the_page_alone() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        app.app.apply_mouse_gestures(true);
        assert_eq!(
            ask(&app, GesturePhase::Down, 100.0, 100.0),
            GestureAnswer::Swallow
        );
        ask(&app, GesturePhase::Drag, 80.0, 100.0);
        assert_eq!(
            ask(&app, GesturePhase::Cancel, 80.0, 100.0),
            GestureAnswer::Pass
        );
        assert!(trail_for(&app.window).is_none());
        assert_eq!(
            ask(&app, GesturePhase::Down, 100.0, 100.0),
            GestureAnswer::Swallow
        );
        app.app.apply_mouse_gestures(false);
    }

    #[test]
    fn a_press_with_a_held_modifier_is_left_to_the_page() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        app.app.apply_mouse_gestures(true);
        let mut shifted = event(&app, GesturePhase::Down, 10.0, 10.0);
        shifted.modifiers = 1;
        assert_eq!(
            answer(&app.app, app.engine_window, &shifted),
            GestureAnswer::Pass
        );
        app.app.apply_mouse_gestures(false);
    }

    #[test]
    fn the_test_report_describes_the_drawn_trail() {
        let _serial = SERIAL.lock().unwrap();
        let _scope = crate::control_scope::ControlScope::isolated();
        let app = started();
        app.app.apply_mouse_gestures(true);
        ask(&app, GesturePhase::Down, 400.0, 300.0);
        ask(&app, GesturePhase::Drag, 370.0, 300.0);
        let report = crate::mouse_gestures::test_report();
        assert_eq!(report["trail"]["window"], json!(app.window.as_str()));
        assert_eq!(report["trail"]["title"], json!("Back"));
        ask(&app, GesturePhase::Up, 370.0, 300.0);
        pump(&app.app);
        app.app.apply_mouse_gestures(false);
    }
}
