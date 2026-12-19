use super::*;

impl BrowserWindowView {
    pub(super) fn pager_scroll(
        &mut self,
        phase: gpui::TouchPhase,
        dx: f32,
        dy: f32,
        precise: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(browser) = self.state.window(self.window_id.as_str()).cloned() else {
            return;
        };
        if browser.profile_id.is_incognito() || self.state.profile_order.len() < 2 {
            return;
        }
        let now = crate::sidebar::motion_clock::now();
        let width = self.layout.map_or(1.0, |layout| layout.sidebar_width);
        let outcome = if precise {
            if phase == gpui::TouchPhase::Started {
                self.pager
                    .begin(&self.state, &browser.profile_id, width, now);
            }
            self.pager.precise(phase, dx, dy, width, now)
        } else {
            self.pager.wheel(&self.state, &browser.profile_id, dx, now)
        };
        match outcome {
            PagerOutcome::None => return,
            PagerOutcome::Moved => {
                crate::sidebar::hover_card::interrupt(self.window_id.as_str(), window, cx);
                crate::sidebar::strip_hover::interrupt(self.window_id.as_str(), window);
                crate::sidebar::row_look::clear_hovered(self.window_id.as_str());
                self.pager_tint(window, cx, now);
            }
            PagerOutcome::SwitchTo(profile) => {
                crate::sidebar::hover_card::interrupt(self.window_id.as_str(), window, cx);
                crate::sidebar::strip_hover::interrupt(self.window_id.as_str(), window);
                crate::sidebar::row_look::clear_hovered(self.window_id.as_str());
                self.dispatch(
                    Action::SwitchProfile {
                        window: self.window_id.clone(),
                        profile,
                    },
                    window,
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(super) fn pager_tint(&mut self, window: &mut Window, cx: &App, now: Instant) {
        let Some(browser) = self.state.window(self.window_id.as_str()) else {
            return;
        };
        let current = browser.profile_id.clone();
        let between = crate::sidebar::pager::pager_position(self.window_id.as_str(), now)
            .and_then(|position| {
                crate::sidebar::pager::tint_between(&self.state.profile_order, position)
            })
            .filter(|(lower, upper, _)| !(*lower == current && *upper == current));
        let Some((lower, upper, fraction)) = between else {
            if self.pager.tinting() || self.backdrop.gradients_overridden() {
                self.pager.forget_page_looks();
                self.backdrop.override_gradients(None);
                self.backdrop
                    .aim(self.backdrop_spec(window, cx), false, now);
            }
            return;
        };
        let viewport = window.viewport_size();
        let viewport = [f32::from(viewport.width), f32::from(viewport.height)];
        let own = (
            self.backdrop_spec(window, cx),
            self.look.backdrop_gradients(viewport),
        );
        let from = self.page_look(&lower, &current, own, window, cx, viewport);
        let to = self.page_look(&upper, &current, own, window, cx, viewport);
        let (spec, gradients) = crate::window::backdrop::blend_looks(
            (&from.0, &from.1),
            (&to.0, &to.1),
            fraction,
            viewport,
            window.composites_visual_effects(),
        );
        self.backdrop.aim(spec, false, now);
        self.backdrop.override_gradients(Some(gradients));
    }
}
