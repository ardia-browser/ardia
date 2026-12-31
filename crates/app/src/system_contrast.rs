use crate::platform::system_contrast as platform;

use std::sync::Arc;

use gpui::App;

use crate::coordinator::AppCoordinator;

pub fn install(cx: &mut App, coordinator: &Arc<AppCoordinator>) {
    let (options, reduce_motion) = platform::observe(cx, Arc::downgrade(coordinator));
    options.apply(cx);
    ui::reduce_motion::set_system(reduce_motion, cx);
}
