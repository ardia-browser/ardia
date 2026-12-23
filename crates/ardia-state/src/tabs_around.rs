use std::collections::HashSet;

use crate::TabId;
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
        let kept: HashSet<&TabId> = kept.iter().collect();
        let list: Vec<&TabId> = state
            .view_tabs(window, None)
            .into_iter()
            .map(|t| &t.id)
            .filter(|id| !state.in_pinned_container(id.as_str()))
            .collect();
        let owned = |tabs: &[&TabId]| tabs.iter().map(|&id| id.clone()).collect::<Vec<_>>();
        let first = list.iter().position(|id| kept.contains(id));
        let last = list.iter().rposition(|id| kept.contains(id));
        Self {
            others: list
                .iter()
                .filter(|id| !kept.contains(*id))
                .map(|&id| id.clone())
                .collect(),
            above: first.map(|at| owned(&list[..at])).unwrap_or_default(),
            below: last.map(|at| owned(&list[at + 1..])).unwrap_or_default(),
        }
    }

    pub fn current(state: &BrowserState, window: &str) -> Self {
        let Some(w) = state.window(window) else {
            return Self::default();
        };
        if w.chrome.selection.len() > 1 {
            return Self::kept(state, window, &w.chrome.selection);
        }
        Self::kept(
            state,
            window,
            w.active_tab().map_or(&[], std::slice::from_ref),
        )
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
