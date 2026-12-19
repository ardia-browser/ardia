use super::browser_window::BrowserWindowView;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, NewTab, ProfileId, Topics};
use gpui::{Context, Window};

impl BrowserWindowView {
    pub(crate) fn open_new_tab_in_profile(
        &mut self,
        arg: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = arg.map(ProfileId::new).filter(|profile| {
            self.state.profile(profile.as_str()).is_some()
                && self
                    .state
                    .window(self.window_id.as_str())
                    .is_some_and(|window| window.kind != WindowKind::Incognito)
        }) else {
            return;
        };
        let home = self.host.new_tab_home(&self.window_id);
        let before = self.active_tab().map(|tab| tab.id.clone());
        self.dispatch(
            Action::NewTab {
                window: self.window_id.clone(),
                tab: NewTab {
                    url: home.url.clone(),
                    profile: Some(profile.clone()),
                    background: true,
                    ..NewTab::default()
                },
            },
            window,
            cx,
        );
        let snapshot = self.host.store().snapshot();
        let opened = snapshot.tabs.values().find(|tab| {
            tab.window_id == self.window_id
                && tab.profile_id == profile
                && Some(&tab.id) != before.as_ref()
        });
        if let Some(tab) = opened
            && home.waits
        {
            self.host.settle_new_tab_home(&self.window_id, &tab.id);
        }
        self.on_store(Topics::ALL, window, cx);
    }
}
