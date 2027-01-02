use gpui::{AnyElement, Context, Entity, KeyDownEvent, Keystroke, Window};
use state::Action;
use state::boosts::{BoostEdit, MAX_CODE_BYTES, SiteBoost, canonical_origin};
use theme::ThemeMode;

use crate::boosts::{
    BoostCodeTab, BoostMsg, BoostTray, active_theme_or_default, clamp_zap_intensity,
    render_overlay, snippet_for, step_size_pct, theme_subject,
};
use crate::host::HostCommand;
use crate::host::boost::BoostCommand;
use crate::keybindings;
use crate::primitives::text_input::{self, InputEvent, TextInput};
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

use super::BrowserWindowView;

const CODE_TOO_LONG: &str = "Custom code for a site can be up to 64 KB";

type BoostTarget = (state::tabs::Tab, String, SiteBoost);

fn typing(window: &Window) -> bool {
    window
        .context_stack()
        .iter()
        .any(|context| context.contains(text_input::CONTEXT))
}

fn zap_key(keystroke: &Keystroke, can_undo: bool) -> Option<BoostMsg> {
    let held = keystroke.modifiers;
    match keystroke.key.as_str() {
        "[" if !held.modified() => Some(BoostMsg::StepZapIntensity(-1)),
        "]" if !held.modified() => Some(BoostMsg::StepZapIntensity(1)),
        "z" if can_undo && held == keybindings::primary_modifiers() => Some(BoostMsg::UndoZap),
        _ => None,
    }
}

impl BrowserWindowView {
    pub(super) fn boost_overlay(
        &self,
        chrome: &Chrome,
        active: Option<&state::tabs::Tab>,
        page: Rect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = active?;
        let pane = self.active_pane(page, &tab.id);
        render_overlay(chrome, &self.boosts, tab, pane, window, cx)
    }

    pub(crate) fn on_boost_code_input(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Cancel) {
            self.dismiss_by_key(window, cx);
            return;
        }
        if !matches!(event, InputEvent::Changed { .. }) {
            return;
        }
        let Some(target) = self.active_boost_target() else {
            return;
        };
        let (tab, origin, boost) = &target;
        let shown = (tab.profile_id.clone(), origin.clone(), self.boosts.code_tab);
        if self.boosts.synced_key.as_ref() != Some(&shown) {
            self.sync_code_editor(&tab.profile_id, origin, boost, true, cx);
            return;
        }
        let code = self.boosts.code_input.read(cx).text().to_owned();
        if self.boosts.code_tab.code_of(boost) != code {
            self.save_code(target, code, window, cx);
        }
    }

    pub(crate) fn boost_open_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.state.active_tab(self.window_id.as_str()).cloned() else {
            return;
        };
        if !state::boosts::offered(&self.state, &tab) {
            return;
        }
        if self.boosts.is_open_for(&tab.id) {
            self.boost_msg(BoostMsg::Close, window, cx);
        } else {
            self.boost_msg(BoostMsg::Open(tab.id.clone()), window, cx);
        }
    }

    pub(crate) fn boost_toggle_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, origin, mut boost)) = self
            .state
            .active_tab(self.window_id.as_str())
            .and_then(|tab| self.boost_target(tab))
        else {
            return;
        };
        if !boost.has_changes() {
            self.boost_msg(BoostMsg::Open(tab.id), window, cx);
            return;
        }
        boost.enabled = !boost.enabled;
        self.save_boost(tab.profile_id, origin, boost, window, cx);
    }

    pub(crate) fn boost_dock_shown(&self) -> bool {
        self.state
            .active_tab(self.window_id.as_str())
            .is_some_and(|tab| {
                self.boosts.is_open_for(&tab.id) && state::boosts::offered(&self.state, tab)
            })
    }

    pub(super) fn boost_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.boost_dock_shown() {
            return false;
        }
        let msg = if self.boosts.tray == BoostTray::None {
            BoostMsg::Close
        } else {
            BoostMsg::SetTray(BoostTray::None)
        };
        self.boost_msg(msg, window, cx);
        true
    }

    pub(super) fn boost_takes_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zapping = self
            .state
            .active_tab(self.window_id.as_str())
            .is_some_and(|tab| self.boosts.is_zap_open_for(&tab.id));
        if !zapping || self.boost_keys_held_elsewhere() || typing(window) {
            return;
        }
        let Some(msg) = zap_key(&event.keystroke, self.can_undo_zap()) else {
            return;
        };
        cx.stop_propagation();
        self.boost_msg(msg, window, cx);
    }

    fn boost_keys_held_elsewhere(&self) -> bool {
        self.panel.is_open()
            || self.confirm_close.is_some()
            || self.ui.menu.is_some()
            || self.ui.rename.is_some()
            || self.host.pin_dialog_open(&self.window_id)
            || self.host.extension_install(&self.window_id).is_some()
            || self
                .state
                .window(self.window_id.as_str())
                .is_some_and(|window| window.chrome.popover.is_some())
    }

    fn can_undo_zap(&self) -> bool {
        self.active_boost_target()
            .is_some_and(|(_, _, boost)| !boost.zapped.is_empty())
    }

    fn active_boost_target(&self) -> Option<BoostTarget> {
        self.boosts
            .open_tab
            .as_ref()
            .and_then(|id| self.state.tab(id.as_str()))
            .or_else(|| self.state.active_tab(self.window_id.as_str()))
            .and_then(|tab| self.boost_target(tab))
    }

    fn boost_target_of(&self, subject: &str) -> Option<BoostTarget> {
        self.active_boost_target().filter(|(tab, origin, _)| {
            let profile = self.state.engine_profile(&tab.profile_id);
            theme_subject(&profile, origin) == subject
        })
    }

    fn boost_target(&self, tab: &state::tabs::Tab) -> Option<BoostTarget> {
        if !state::boosts::offered(&self.state, tab) {
            return None;
        }
        let origin = canonical_origin(&tab.url)?;
        let engine_profile = self.state.engine_profile(&tab.profile_id);
        let boost = self
            .state
            .boosts
            .get(&engine_profile, &origin)
            .cloned()
            .unwrap_or_default();
        Some((tab.clone(), origin, boost))
    }

    pub(super) fn settle_boosts(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.boosts.open_tab.as_ref() else {
            return;
        };
        let here = self
            .state
            .tab(tab.as_str())
            .is_some_and(|tab| tab.window_id == self.window_id);
        if !here {
            self.close_boosts();
            cx.notify();
            return;
        }
        match self.boosts.tray {
            BoostTray::Zap if !self.host.boost_session(tab).zap_active => {
                self.boosts.tray = BoostTray::None;
                cx.notify();
            }
            BoostTray::Code => {
                self.style_code_editor(cx);
                if let Some((tab, origin, boost)) = self.active_boost_target() {
                    self.sync_code_editor(&tab.profile_id, &origin, &boost, false, cx);
                }
            }
            _ => {}
        }
    }

    fn style_code_editor(&self, cx: &mut Context<Self>) {
        let style = text_input::text_field_style(&self.look);
        self.boosts
            .code_input
            .update(cx, |input, cx| input.set_style(style, cx));
    }

    fn close_boosts(&mut self) {
        if let Some(tab) = self.boosts.open_tab.take() {
            self.host
                .send(HostCommand::Boost(BoostCommand::StopZap(tab.clone())));
            self.host
                .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab)));
        }
        self.boosts.tray = BoostTray::None;
        self.boosts.synced_key = None;
        self.boosts.refused = false;
    }

    fn refuse_boost(&mut self, why: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.boosts.refused, true) {
            return;
        }
        self.dispatch(
            Action::PushToast {
                window: self.window_id.clone(),
                toast: crate::popovers::toast::toast(
                    why,
                    state::windows::ToastKind::Error,
                    None,
                    crate::sidebar::motion_clock::now_ms(),
                ),
            },
            window,
            cx,
        );
    }

    fn save_boost(
        &mut self,
        profile: state::ProfileId,
        origin: String,
        boost: SiteBoost,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let engine_profile = self.state.engine_profile(&profile);
        let boost = boost.sanitized();
        let refusal = self.state.boosts.refusal(&engine_profile, &origin, &boost);
        if let Some(refused) = refusal {
            self.refuse_boost(refused.message(), window, cx);
            return false;
        }
        self.boosts.refused = false;
        self.dispatch(
            Action::Boost(BoostEdit {
                profile,
                origin,
                boost: Some(boost),
            }),
            window,
            cx,
        );
        cx.notify();
        true
    }

    fn save_code(
        &mut self,
        (tab, origin, mut boost): BoostTarget,
        code: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = if code.len() > MAX_CODE_BYTES {
            self.refuse_boost(CODE_TOO_LONG, window, cx);
            false
        } else {
            match self.boosts.code_tab {
                BoostCodeTab::Css => boost.css = code,
                BoostCodeTab::Js => boost.js = code,
            }
            self.save_boost(tab.profile_id, origin, boost, window, cx)
        };
        if !saved && let Some((tab, origin, kept)) = self.active_boost_target() {
            self.sync_code_editor(&tab.profile_id, &origin, &kept, true, cx);
        }
    }

    fn sync_code_editor(
        &mut self,
        profile: &state::ProfileId,
        origin: &str,
        boost: &SiteBoost,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let key = (profile.clone(), origin.to_owned(), self.boosts.code_tab);
        let same_target = self.boosts.synced_key.as_ref() == Some(&key);
        let code = self.boosts.code_tab.code_of(boost).to_owned();
        if !force && same_target && self.boosts.synced_code == code {
            return;
        }
        let shown = self.boosts.code_input.read(cx).text() == code;
        self.boosts.synced_key = Some(key);
        self.boosts.synced_code.clone_from(&code);
        if same_target && shown {
            return;
        }
        let placeholder = match self.boosts.code_tab {
            BoostCodeTab::Css => "Custom CSS for this site…",
            BoostCodeTab::Js => "JavaScript to run on this page…",
        };
        self.boosts.code_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, cx);
            if same_target {
                input.set_text(code, false, cx);
            } else {
                input.reset_text(code, cx);
            }
        });
    }

    pub(super) fn boost_msg(&mut self, msg: BoostMsg, window: &mut Window, cx: &mut Context<Self>) {
        match msg {
            BoostMsg::Open(tab_id) => {
                self.boosts.refused = false;
                if let Some(prev) = self.boosts.open_tab.clone() {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::StopZap(prev.clone())));
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(prev)));
                }
                if let Some(tab) = self.state.tab(tab_id.as_str()).cloned()
                    && state::boosts::offered(&self.state, &tab)
                {
                    self.boosts.open_tab = Some(tab_id);
                    self.boosts.tray = BoostTray::Theme;
                    self.boosts.synced_key = None;
                    cx.notify();
                }
            }
            BoostMsg::Close => {
                self.close_boosts();
                self.return_focus_to_page(window, cx);
                cx.notify();
            }
            BoostMsg::SetTray(tray) => {
                let Some((tab, origin, boost)) = self.active_boost_target() else {
                    return;
                };
                let prev = self.boosts.tray;
                self.boosts.tray = tray;
                if prev == BoostTray::Zap && tray != BoostTray::Zap {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::StopZap(tab.id.clone())));
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(
                            tab.id.clone(),
                        )));
                }
                if tray == BoostTray::Zap && prev != BoostTray::Zap {
                    let level = self.host.boost_session(&tab.id).zap_intensity.clamp(1, 4);
                    self.host.send(HostCommand::Boost(BoostCommand::StartZap {
                        tab: tab.id,
                        intensity: level,
                    }));
                }
                if tray == BoostTray::Code {
                    self.style_code_editor(cx);
                    self.sync_code_editor(&tab.profile_id, &origin, &boost, true, cx);
                }
                cx.notify();
            }
            BoostMsg::SetEnabled(enabled) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.enabled = enabled;
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetTheme(subject, theme) => {
                if let Some((tab, origin, mut boost)) = self.boost_target_of(&subject) {
                    boost.theme = Some(theme);
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::ChoosePreset(color) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    let mode = boost.theme.as_ref().map_or(ThemeMode::Auto, |t| t.mode);
                    let mut next = crate::theme_editor::preset_starting_theme(color.spec().swatch);
                    next.mode = mode;
                    boost.theme = Some(next);
                    self.boosts.selected_stop = 0;
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetThemeMode(mode) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    let mut next = active_theme_or_default(&boost);
                    next.mode = mode;
                    boost.theme = Some(next);
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SelectStop(index) => {
                self.boosts.selected_stop = index;
                cx.notify();
            }
            BoostMsg::SetTexture(subject, texture) => {
                if let Some((tab, origin, mut boost)) = self.boost_target_of(&subject) {
                    let next = crate::theme_editor::with_texture(
                        &active_theme_or_default(&boost),
                        texture,
                    );
                    boost.theme = Some(next);
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetFont(font) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.font = font;
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetSizePct(pct) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.size_pct = state::boosts::clamp_size_pct(pct);
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::StepSizePct(delta) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.size_pct = step_size_pct(boost.size_pct, delta);
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetTextCase(text_case) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.text_case = text_case;
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::SetZapIntensity(intensity) => {
                if let Some((tab, _, _)) = self.active_boost_target() {
                    let level = clamp_zap_intensity(i32::from(intensity));
                    self.host
                        .send(HostCommand::Boost(BoostCommand::SetZapIntensity {
                            tab: tab.id,
                            intensity: level,
                        }));
                    cx.notify();
                }
            }
            BoostMsg::StepZapIntensity(delta) => {
                if let Some((tab, _, _)) = self.active_boost_target() {
                    let cur = i32::from(self.host.boost_session(&tab.id).zap_intensity);
                    let next = clamp_zap_intensity(cur + i32::from(delta));
                    self.host
                        .send(HostCommand::Boost(BoostCommand::SetZapIntensity {
                            tab: tab.id,
                            intensity: next,
                        }));
                    cx.notify();
                }
            }
            BoostMsg::UndoZap => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target()
                    && boost.undo_zap().is_some()
                {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab.id)));
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::RestoreZap(id) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target()
                    && boost.restore_zap(&id).is_some()
                {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab.id)));
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::ClearZaps => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target()
                    && boost.clear_zaps()
                {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab.id)));
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::GhostPreview(selectors) => {
                if let Some((tab, _, _)) = self.active_boost_target() {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::GhostPreview {
                            tab: tab.id,
                            selectors,
                        }));
                }
            }
            BoostMsg::ClearGhostPreview => {
                if let Some((tab, _, _)) = self.active_boost_target() {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab.id)));
                }
            }
            BoostMsg::SetCodeTab(code_tab) => {
                self.boosts.code_tab = code_tab;
                if let Some((tab, origin, boost)) = self.active_boost_target() {
                    self.sync_code_editor(&tab.profile_id, &origin, &boost, true, cx);
                }
                cx.notify();
            }
            BoostMsg::SetCodeEnabled(enabled) => {
                if let Some((tab, origin, mut boost)) = self.active_boost_target() {
                    boost.code_enabled = enabled;
                    self.save_boost(tab.profile_id, origin, boost, window, cx);
                }
            }
            BoostMsg::InsertSnippet(index) => {
                if let Some((_, snippet)) = snippet_for(self.boosts.code_tab, index)
                    && let Some(target) = self.active_boost_target()
                {
                    let mut code = self.boosts.code_tab.code_of(&target.2).to_owned();
                    if !code.trim().is_empty() {
                        code.push('\n');
                    }
                    code.push_str(snippet);
                    self.save_code(target, code, window, cx);
                }
            }
            BoostMsg::RunJs => {
                if let Some((tab, _, boost)) = self.active_boost_target()
                    && !boost.js.trim().is_empty()
                {
                    self.host.send(HostCommand::Boost(BoostCommand::RunJs {
                        tab: tab.id,
                        code: boost.js,
                    }));
                }
            }
            BoostMsg::ResetAll => {
                self.boosts.refused = false;
                if let Some((tab, origin, _)) = self.active_boost_target() {
                    self.host
                        .send(HostCommand::Boost(BoostCommand::StopZap(tab.id.clone())));
                    self.host
                        .send(HostCommand::Boost(BoostCommand::ClearGhostPreview(tab.id)));
                    self.dispatch(
                        Action::Boost(BoostEdit {
                            profile: tab.profile_id.clone(),
                            origin: origin.clone(),
                            boost: None,
                        }),
                        window,
                        cx,
                    );
                    self.boosts.synced_key = None;
                    if self.boosts.tray == BoostTray::Code {
                        self.sync_code_editor(
                            &tab.profile_id,
                            &origin,
                            &SiteBoost::default(),
                            true,
                            cx,
                        );
                    }
                    cx.notify();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
