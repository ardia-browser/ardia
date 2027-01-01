use super::{FrameSource, MacWindowState, layout_writes};
use parking_lot::Mutex;
use std::{
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const SETTLED_AFTER: Duration = Duration::from_millis(200);
const GIVE_UP_AFTER: Duration = Duration::from_millis(500);

pub(super) fn after_frame(window_state: &Rc<Mutex<MacWindowState>>) {
    let mut lock = window_state.lock();
    lock.last_drawn_at = Instant::now();
    if lock.renderer.chrome_surfaces_bound() && lock.chrome_return_task.is_none() {
        schedule(&mut lock, window_state);
    }
}

fn schedule(state: &mut MacWindowState, window_state: &Rc<Mutex<MacWindowState>>) {
    let background = state.background_executor.clone();
    let weak = Rc::downgrade(window_state);
    state.chrome_return_task = Some(state.foreground_executor.spawn(async move {
        let mut wait = SETTLED_AFTER;
        loop {
            background.timer(wait).await;
            layout_writes::after_callbacks().await;
            let Some(window_state) = weak.upgrade() else {
                return;
            };
            let mut lock = window_state.lock();
            match advance(&mut lock, &window_state) {
                Some(next) => wait = next,
                None => {
                    lock.chrome_return_task.take();
                    return;
                }
            }
        }
    }));
}

fn advance(
    state: &mut MacWindowState,
    window_state: &Rc<Mutex<MacWindowState>>,
) -> Option<Duration> {
    if state.renderer.is_returning_to_queue() {
        state.renderer.keep_chrome_surfaces();
        return None;
    }
    let FrameSource::Metal(frames) = &state.frame_source else {
        return None;
    };
    if !state.renderer.chrome_surfaces_bound()
        || state.closed.load(Ordering::Acquire)
        || state.drawable_parking.is_parked()
        || state.request_frame_callback.is_none()
        || !state.composited_groups.placed_keys().is_empty()
    {
        return None;
    }
    let still = state.last_drawn_at.elapsed();
    if still < SETTLED_AFTER {
        return Some(SETTLED_AFTER - still);
    }
    if frames.is_in_gesture_mode()
        || state.frame_demand.pending()
        || state.pending_material_motion
        || state.unpresented_frames > 0
        || !state.deferred_presents.is_empty()
        || state.native_window().inLiveResize()
    {
        return Some(SETTLED_AFTER);
    }
    state.renderer.release_chrome_surfaces();
    require_link_frame(state);
    state
        .present_mode
        .after_discrete_frame(true, Instant::now());
    state.start_display_link(window_state);
    Some(GIVE_UP_AFTER)
}

pub(super) fn after_link_frame(state: &mut MacWindowState) {
    state.renderer.end_link_frame();
    if state.renderer.is_returning_to_queue() {
        require_link_frame(state);
    }
}

fn require_link_frame(state: &mut MacWindowState) {
    state.commit_request.require_next_frame();
    state.frame_demand.request();
}
