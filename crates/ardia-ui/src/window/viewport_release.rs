use std::collections::HashMap;

use ardia_state::TabId;
use gpui::{Context, NativeView, Window};

use crate::window::browser_window::BrowserWindowView;
use crate::window::native_views::Released;
use crate::window::viewports::Frame;

impl BrowserWindowView {
    pub(crate) fn release_detached_viewports(
        &mut self,
        me: gpui::WindowId,
        stock: &HashMap<TabId, (Option<NativeView>, Option<NativeView>)>,
        frame: &mut Frame,
        root_replaced: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let released = if root_replaced {
            let mounted = &frame.mounted;
            let released = self.natives.retain_handing_focus_to(
                me,
                |tab| stock.contains_key(tab) || mounted.iter().any(|(kept, _)| kept == tab),
                &self.focus,
                window,
                cx,
            );
            if !released.views.is_empty() {
                ardia_telemetry::counts::add("tab_viewports_detached", released.views.len() as u64);
            }
            released
        } else {
            let gone: Vec<TabId> = std::mem::take(&mut frame.unmounted)
                .into_iter()
                .filter(|tab| !stock.contains_key(tab))
                .collect();
            if gone.is_empty() {
                Released::default()
            } else {
                ardia_telemetry::counts::add("tab_viewports_detached", gone.len() as u64);
                self.natives.retain_handing_focus_to(
                    me,
                    |tab| !gone.contains(tab),
                    &self.focus,
                    window,
                    cx,
                )
            }
        };
        if released.held_focus {
            ardia_telemetry::counts::count("page_focus_released_by_detached_viewport");
        }
        released.held_focus
    }
}
