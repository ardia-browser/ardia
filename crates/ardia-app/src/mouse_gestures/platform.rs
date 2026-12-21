use serde_json::Value;

use crate::coordinator::AppCoordinator;
use crate::mouse_gestures::{Tracker, tracker};

pub(crate) fn install() {}

pub fn shut_down() {
    tracker(Tracker::clear);
}

pub fn cancel() {
    tracker(Tracker::cancel);
}

pub fn driving<R>(run: impl FnOnce() -> R) -> R {
    run()
}

pub(crate) fn trail_report() -> Value {
    Value::Null
}

pub(crate) fn trail_for(
    _window: &ardia_state::WindowId,
) -> Option<(Vec<(f32, f32)>, Option<String>)> {
    None
}

pub(crate) fn answer(
    _me: &AppCoordinator,
    _engine_window: ardia_engine::EngineWindowId,
    _event: &ardia_engine::MouseGestureEvent,
) -> ardia_engine::GestureAnswer {
    ardia_engine::GestureAnswer::Pass
}
