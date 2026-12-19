use super::*;

impl BrowserWindowView {
    pub(super) fn library_morph(
        &mut self,
        base: f32,
        window_w: f32,
        scale: f32,
        now: Instant,
    ) -> (crate::library::Morph, bool) {
        self.watch_library(now);
        let id = self.window_id.as_str();
        let (shown, resting, engaged) = crate::sidebar::pager::with_pager(id, |pager| {
            (pager.shown(now), !pager.moving(), pager.engaged())
        });
        let private = crate::library::private(&self.state, id);
        let section = self.ui.library.shown_section(private);
        let was_held = self.ui.library.morph.page_hold.is_some();
        let morph = crate::library::layout::morph(
            &mut self.ui.library,
            crate::library::layout::MorphInput {
                lead: shown.lead,
                base,
                window_w,
                section,
                profiles: self.state.profile_order.len(),
                scale,
                resting,
                engaged,
                still: crate::sidebar::motion_clock::still(),
                now,
            },
        );
        if morph.lead > 0.0 {
            self.ui.library.opened_once = true;
        }
        let morphing = (shown.lead > 0.0 && !resting)
            || crate::library::layout::room_moving(self.ui.library.room, now)
            || crate::library::layout::page_settling(was_held, morph);
        (morph, morphing)
    }

    pub(super) fn watch_library(&mut self, now: Instant) {
        let id = self.window_id.as_str();
        let available = crate::library::available(&self.state, id);
        let reachable = available && !crate::library::private(&self.state, id);
        let open = crate::sidebar::pager::with_pager(id, |pager| {
            pager.heading_leading() || pager.has_lead() && pager.at_leading()
        });
        if open && !available {
            let cause = if self.state.settings.sidebar_library {
                crate::library::ExitCause::Layout
            } else {
                crate::library::ExitCause::SettingOff
            };
            self.close_library(cause, now);
        }
        crate::sidebar::pager::with_pager(self.window_id.as_str(), |pager| {
            pager.set_leading(available, reachable, now)
        });
    }

    pub(crate) fn library_open(&self) -> bool {
        crate::sidebar::pager::library_heading(self.window_id.as_str())
    }

    pub(crate) fn open_library(
        &mut self,
        cause: crate::library::EntryCause,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let now = crate::sidebar::motion_clock::now();
        let id = self.window_id.as_str();
        let available = crate::library::available(&self.state, id);
        let reachable = available && !crate::library::private(&self.state, id);
        let opened = crate::sidebar::pager::with_pager(id, |pager| {
            pager.set_leading(available, reachable, now);
            pager.open_library(now)
        });
        if !opened {
            ardia_telemetry::counts::count("library_refused_opens");
            return false;
        }
        ardia_telemetry::counts::count(cause.count_name());
        self.ui.library.opened_once = true;
        window.refresh();
        cx.notify();
        true
    }

    pub(crate) fn close_library(&mut self, cause: crate::library::ExitCause, now: Instant) {
        let id = self.window_id.as_str();
        let was_open = crate::sidebar::pager::with_pager(id, |pager| {
            let was_open = pager.heading_leading() || pager.has_lead();
            if cause.forced() {
                pager.close_now();
            } else {
                pager.close_library(now);
            }
            was_open
        });
        if !was_open {
            return;
        }
        if let Some(name) = cause.count_name() {
            ardia_telemetry::counts::count(name);
        }
        self.ui.library.cursor = None;
    }

    pub(super) fn close_library_here(
        &mut self,
        cause: crate::library::ExitCause,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held_focus = self.ui.library.focus != crate::library::LibraryFocus::Page;
        self.close_library(cause, crate::sidebar::motion_clock::now());
        self.ui.library.focus = crate::library::LibraryFocus::Page;
        if held_focus {
            self.return_focus_to_page(window, cx);
        }
        window.refresh();
        cx.notify();
    }

    pub(crate) fn toggle_library(
        &mut self,
        opening: crate::library::EntryCause,
        closing: crate::library::ExitCause,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.library_open() {
            self.close_library_here(closing, window, cx);
        } else {
            self.open_library(opening, window, cx);
        }
    }

    pub(super) fn library_msg(
        &mut self,
        msg: crate::library::LibraryMsg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::library::{EntryCause, ExitCause, LibraryMsg};
        if self.ui.library.apply(&msg) {
            cx.notify();
        }
        match msg {
            LibraryMsg::Open(cause) | LibraryMsg::OpenTo(cause, _) => {
                if !self.library_open() {
                    self.open_library(cause, window, cx);
                }
            }
            LibraryMsg::Toggle(cause) => {
                let closing = match cause {
                    EntryCause::Command => ExitCause::Command,
                    EntryCause::Button | EntryCause::Swipe => ExitCause::Button,
                };
                self.toggle_library(cause, closing, window, cx);
            }
            LibraryMsg::Close(cause) => self.close_library_here(cause, window, cx),
            LibraryMsg::Pick(profile) => {
                let switch = profile != self.shown_profile;
                if switch {
                    let index = self
                        .state
                        .profile_order
                        .iter()
                        .position(|id| *id == profile);
                    if let Some(index) = index {
                        let now = crate::sidebar::motion_clock::now();
                        crate::sidebar::pager::with_pager(self.window_id.as_str(), |pager| {
                            pager.page_to(&profile, index, now, true)
                        });
                    }
                    if let Some(name) = ExitCause::Pick.count_name() {
                        ardia_telemetry::counts::count(name);
                    }
                    self.ui.library.focus = crate::library::LibraryFocus::Page;
                    self.dispatch(
                        Action::SwitchProfile {
                            window: self.window_id.clone(),
                            profile,
                        },
                        window,
                        cx,
                    );
                } else {
                    self.close_library_here(ExitCause::Pick, window, cx);
                }
            }
            LibraryMsg::Section(_)
            | LibraryMsg::Query(_)
            | LibraryMsg::Filter(_)
            | LibraryMsg::Profile(_)
            | LibraryMsg::Cursor(_)
            | LibraryMsg::Focus(_) => {}
        }
    }
}
