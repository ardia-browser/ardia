use std::sync::Arc;

use ardia_state::{TabId, Topics};
use gpui::{App, AppContext as _, Context, Entity, Window};

use super::BrowserWindowView;
use crate::report::sheet::ReportSheetView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoreDraw {
    Full,
    Quiet,
    AlreadyDrawn,
}

impl StoreDraw {
    pub(super) fn quiet(quiet: bool) -> Self {
        if quiet { Self::Quiet } else { Self::Full }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoreDiff {
    Library,
    TabDetails,
    ActiveTab,
    Other,
}

impl StoreDiff {
    pub(super) fn of(library_only: bool, tab_details_only: bool, active_tab_only: bool) -> Self {
        match (library_only, tab_details_only, active_tab_only) {
            (true, _, _) => Self::Library,
            (_, true, _) => Self::TabDetails,
            (_, _, true) => Self::ActiveTab,
            _ => Self::Other,
        }
    }
}

impl BrowserWindowView {
    pub(super) fn first_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = Arc::clone(&self.state);
        let revision = self.applied_revision;
        self.apply_store(
            state,
            revision,
            Topics::ALL,
            StoreDraw::AlreadyDrawn,
            window,
            cx,
        );
        let view = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            cx.defer(move |cx| {
                let _ = view.update(cx, |view, cx| {
                    view.panel
                        .warm_active_index(&view.state, &view.window_id, cx);
                });
            });
        });
    }

    pub(super) fn redraw_after_store(
        &mut self,
        draw: StoreDraw,
        diff: StoreDiff,
        redraw_card: bool,
        cx: &mut Context<Self>,
    ) {
        match (draw, diff) {
            (StoreDraw::AlreadyDrawn, _) => {}
            (StoreDraw::Quiet, _) => {
                if redraw_card {
                    self.card_pane.invalidate(cx);
                }
            }
            (StoreDraw::Full, StoreDiff::Library) => {
                ardia_telemetry::counts::count("window_library_updates_kept_parts");
                self.sidebar_state = None;
                self.sidebar_pane.redraw_keeping_parts(cx);
                self.strip_pane.redraw_keeping_parts(cx);
                self.card_pane.redraw_keeping_parts(cx);
            }
            (StoreDraw::Full, StoreDiff::TabDetails) => {
                ardia_telemetry::counts::count("window_tab_updates_kept_rows");
                self.sidebar_state = None;
                self.sidebar_pane.redraw_keeping_parts(cx);
                self.strip_pane.redraw_keeping_parts(cx);
                if redraw_card {
                    self.card_pane.invalidate(cx);
                }
            }
            (StoreDraw::Full, StoreDiff::ActiveTab) => {
                ardia_telemetry::counts::count("window_tab_switches_kept_rows");
                self.sidebar_state = None;
                self.card_pane.invalidate(cx);
                cx.notify();
            }
            (StoreDraw::Full, StoreDiff::Other) => {
                self.sidebar_state = None;
                cx.notify();
            }
        }
    }

    pub(super) fn reveal_page_at_once(&self, tab: &TabId, window: &Window, cx: &App) {
        let Some(view) = self.natives.view_of(tab, self.gpui_window, cx) else {
            return;
        };
        if window.reveal_native_view_immediately(&view) {
            ardia_telemetry::counts::count("tab_switch_pages_revealed_at_once");
        }
    }

    pub(super) fn redraw_switch_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.redraw_this_turn();
        cx.notify();
    }

    pub(super) fn restyle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.host
            .note_system_dark(crate::look::system_dark(window.appearance()));
        let restyled = self
            .look
            .refresh(&self.state, self.window_id.as_str(), window.appearance());
        let kept_key_look = self.keeps_key_appearance;
        self.sync_key_appearance(window, cx);
        self.backdrop.retarget(self.backdrop_spec(window, cx));
        let decorations = window.window_decorations();
        let redecorated =
            std::mem::replace(&mut self.styled_decorations, decorations) != decorations;
        if !restyled && !redecorated && kept_key_look == self.keeps_key_appearance {
            ardia_telemetry::counts::count("window_restyles_skipped_unchanged");
            return;
        }
        self.sync_input_styles(cx);
        cx.notify();
    }

    pub(super) fn restyle_on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restyle(window, cx);
        cx.notify();
    }

    pub(super) fn report_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ReportSheetView>> {
        if self.report_sheet.is_none()
            && self
                .host
                .report()
                .is_some_and(|report| report.window.as_ref() == Some(&self.window_id))
        {
            let host = Arc::clone(&self.host);
            let window_id = self.window_id.clone();
            self.report_sheet =
                Some(cx.new(|cx| ReportSheetView::new(host, window_id, window, cx)));
        }
        self.report_sheet.clone()
    }
}
