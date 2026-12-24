use crate::TabId;
use crate::commands::Command;
use crate::state::BrowserState;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabsAround {
    pub others: Vec<TabId>,
    pub above: Vec<TabId>,
    pub below: Vec<TabId>,
}

impl TabsAround {
    pub fn kept(state: &BrowserState, window: &str, kept: &[TabId]) -> Self {
        if kept.is_empty() {
            return Self::default();
        }
        let list: Vec<TabId> = state
            .view_tabs(window, None)
            .iter()
            .filter(|t| !state.in_pinned_container(t.id.as_str()))
            .map(|t| t.id.clone())
            .collect();
        let first = list.iter().position(|id| kept.contains(id));
        let last = list.iter().rposition(|id| kept.contains(id));
        Self {
            above: first.map_or_else(Vec::new, |at| list[..at].to_vec()),
            below: last.map_or_else(Vec::new, |at| list[at + 1..].to_vec()),
            others: list.into_iter().filter(|id| !kept.contains(id)).collect(),
        }
    }

    pub fn current(state: &BrowserState, window: &str) -> Self {
        let Some(w) = state.window(window) else {
            return Self::default();
        };
        let kept = if w.chrome.selection.len() > 1 {
            w.chrome.selection.as_slice()
        } else {
            w.active_tab().map_or(&[][..], std::slice::from_ref)
        };
        Self::kept(state, window, kept)
    }

    pub fn closed_by(&self, command: Command) -> &[TabId] {
        match command {
            Command::CloseOtherTabs => &self.others,
            Command::CloseTabsAbove => &self.above,
            Command::CloseTabsBelow => &self.below,
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{Action, NewTab};
    use crate::ids::IdGen;
    use crate::store::BrowserStore;
    use crate::windows::WindowKind;

    #[test]
    fn nothing_is_around_when_no_tab_is_kept_and_pinned_groups_are_never_listed() {
        let store = BrowserStore::in_memory(BrowserState::default(), IdGen::with_launch("around"));
        let window = store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            })
            .expect("a window opens")
            .window
            .expect("its id");
        let tabs = ["a", "b", "c"].map(|name| {
            store
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(format!("https://{name}.example/")),
                        ..NewTab::default()
                    },
                })
                .expect("a tab opens")
                .tab
                .expect("its id")
        });
        store
            .dispatch(Action::GroupTabs {
                tabs: vec![tabs[0].clone()],
                name: "Pinned".into(),
                pinned: true,
            })
            .expect("a pinned group");
        let state = store.snapshot();
        assert_eq!(
            TabsAround::kept(&state, window.as_str(), &[]),
            TabsAround::default()
        );
        let around = TabsAround::kept(&state, window.as_str(), &tabs[1..2]);
        assert!(!around.others.contains(&tabs[0]));
        assert!(around.others.contains(&tabs[2]));
        assert_eq!(around.others.len(), around.above.len() + around.below.len());
        let from_pinned = TabsAround::kept(&state, window.as_str(), &tabs[..1]);
        assert!(from_pinned.above.is_empty() && from_pinned.below.is_empty());
        assert!(from_pinned.others.contains(&tabs[1]));
    }
}
