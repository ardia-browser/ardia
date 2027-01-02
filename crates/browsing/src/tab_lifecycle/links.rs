use std::collections::HashSet;
use std::hash::Hash;

use super::{OpenTab, SpaceFilter, TabEntry, TabLifecycle, TabScope, TabTransition};

#[must_use]
pub fn end_of_links<'a, Id: Eq + Hash + ?Sized, At>(
    page: &'a Id,
    following: impl IntoIterator<Item = (At, &'a Id, Option<&'a Id>)>,
) -> Option<At> {
    let mut family = HashSet::from([page]);
    following
        .into_iter()
        .map_while(|(at, tab, opener)| {
            opener.filter(|opener| family.contains(opener))?;
            family.insert(tab);
            Some(at)
        })
        .last()
}

#[must_use]
pub fn switch_keeps_links<Id: PartialEq + ?Sized>(
    (from, from_opener): (&Id, Option<&Id>),
    (to, to_opener): (&Id, Option<&Id>),
) -> bool {
    from_opener == to_opener || to_opener == Some(from) || from_opener == Some(to)
}

impl TabLifecycle {
    fn opener_of(&self, id: &str) -> Option<&str> {
        let opener = self.openers.get(id).map(String::as_str);
        opener.filter(|opener| self.find(opener).is_some())
    }

    fn closed_opener_of(&self, id: &str) -> Option<&str> {
        let opener = self.openers.get(id).map(String::as_str);
        opener.filter(|opener| self.find(opener).is_none())
    }

    fn row_of(&self, id: &str) -> Option<(TabScope, Option<&String>)> {
        self.find(id)
            .map(|tab| (tab.scope, space_in(&self.space_filter, tab)))
    }

    pub(super) fn apply_open_link(&mut self, open: OpenTab, transition: &mut TabTransition) {
        let (id, page, selecting) = (open.id.clone(), open.after.clone(), open.selecting);
        let last = page.as_deref().filter(|_| !selecting);
        let behind = last.and_then(|page| self.last_link_of(page));
        self.apply_open(open, behind.or_else(|| page.clone()).as_deref(), transition);
        if selecting {
            self.end_links(&id);
        }
        if let Some(page) = page.filter(|page| self.is_private(page) == self.is_private(&id)) {
            self.openers.insert(id, page);
        }
    }

    fn last_link_of(&self, page: &str) -> Option<String> {
        let list = if self.is_private(page) {
            &self.privates
        } else {
            &self.open
        };
        let at = list.iter().position(|tab| tab.id == page)?;
        let (_, rest) = list.split_at(at);
        let (page, rest) = rest.split_first()?;
        let space = space_in(&self.space_filter, page);
        let following = rest
            .iter()
            .filter(|tab| space_in(&self.space_filter, tab) == space)
            .map(|tab| (&tab.id, tab.id.as_str(), self.opener_of(&tab.id)));
        end_of_links(page.id.as_str(), following).cloned()
    }

    pub(super) fn leave_links(&mut self, to: Option<&str>) {
        let (Some(from), Some(to)) = (self.selected_id.as_deref(), to) else {
            return;
        };
        if from == to || self.row_of(from) != self.row_of(to) {
            return;
        }
        let (here, there) = ((from, self.opener_of(from)), (to, self.opener_of(to)));
        if !switch_keeps_links(here, there) {
            self.end_links(to);
        } else if self.closed_opener_of(from) != self.closed_opener_of(to) {
            self.forget_links(|lc, link, page| lc.find(link).and(lc.find(page)).is_none());
        }
    }

    pub fn end_links(&mut self, beside: &str) {
        self.forget_links(|lc, link, _| {
            let row = lc.row_of(link);
            row.is_none() || row == lc.row_of(beside)
        });
    }

    fn forget_links(&mut self, forgets: impl Fn(&Self, &str, &str) -> bool) {
        let mut openers = std::mem::take(&mut self.openers);
        openers.retain(|link, page| !forgets(self, link, page));
        self.openers = openers;
    }

    pub(super) fn forget_gone_links(&mut self) {
        let known: HashSet<&str> = self
            .open
            .iter()
            .chain(&self.privates)
            .map(|tab| tab.id.as_str())
            .chain(self.undo.iter().flatten().map(|closed| closed.id.as_str()))
            .collect();
        self.openers.retain(|id, _| known.contains(id.as_str()));
    }
}

fn space_in<'a>(filter: &'a SpaceFilter, tab: &'a TabEntry) -> Option<&'a String> {
    filter.space_of(tab.space_id.as_ref())
}

#[cfg(test)]
mod tests {
    use super::super::{LifecyclePolicy, TabCommand};
    use super::*;

    fn tab(id: &str, after: Option<&str>, selecting: bool, scope: TabScope) -> OpenTab {
        OpenTab {
            id: id.into(),
            scope,
            after: after.map(str::to_owned),
            space_id: None,
            selecting,
            now: 1,
        }
    }

    fn page_and_other(scope: TabScope) -> TabLifecycle {
        let mut lc = TabLifecycle::new(LifecyclePolicy::mobile());
        lc.apply(TabCommand::Open(tab("page", None, true, scope)));
        lc.apply(TabCommand::Open(tab("other", None, false, scope)));
        lc
    }

    fn link(lc: &mut TabLifecycle, id: &str, from: &str) {
        lc.apply(TabCommand::OpenLink(tab(
            id,
            Some(from),
            false,
            TabScope::Regular,
        )));
    }

    fn select(lc: &mut TabLifecycle, id: &str) {
        lc.apply(TabCommand::Select {
            id: Some(id.into()),
            now: 2,
        });
    }

    fn close(lc: &mut TabLifecycle, id: &str, scope: TabScope) {
        lc.apply(TabCommand::Close {
            ids: vec![id.into()],
            scope,
            undoable: true,
            now: 3,
        });
    }

    fn order(lc: &TabLifecycle) -> String {
        let ids: Vec<&str> = lc
            .open
            .iter()
            .chain(&lc.privates)
            .map(|tab| tab.id.as_str())
            .collect();
        ids.join(" ")
    }

    #[test]
    fn links_line_up_behind_their_page_in_the_order_they_were_opened() {
        for scope in [TabScope::Regular, TabScope::Private] {
            let mut lc = page_and_other(scope);
            for id in ["1", "2", "3"] {
                link(&mut lc, id, "page");
            }
            assert_eq!(order(&lc), "page 1 2 3 other");
            link(&mut lc, "2a", "2");
            link(&mut lc, "4", "page");
            assert_eq!(order(&lc), "page 1 2 2a 3 4 other");
        }
    }

    #[test]
    fn links_stay_in_order_when_there_is_no_room_left_between_two_tabs() {
        let mut lc = page_and_other(TabScope::Regular);
        let links: Vec<String> = (0..80).map(|n| format!("l{n}")).collect();
        for id in &links {
            link(&mut lc, id, "page");
        }
        assert_eq!(order(&lc), format!("page {} other", links.join(" ")));
    }

    #[test]
    fn only_a_switch_to_an_unrelated_tab_ends_a_run_of_links() {
        for (visits, expected) in [
            (vec!["1", "page"], "page 1 2 3 other"),
            (vec!["1", "2", "page"], "page 1 2 3 other"),
            (vec!["other", "page"], "page 1 2 3 other"),
            (vec!["1", "other", "page"], "page 3 1 2 other"),
        ] {
            let mut lc = page_and_other(TabScope::Regular);
            link(&mut lc, "1", "page");
            link(&mut lc, "2", "page");
            for id in &visits {
                select(&mut lc, id);
            }
            link(&mut lc, "3", "page");
            assert_eq!(order(&lc), expected, "{visits:?}");
        }
    }

    #[test]
    fn a_link_opened_in_front_starts_a_new_run() {
        let mut lc = page_and_other(TabScope::Regular);
        link(&mut lc, "1", "page");
        lc.apply(TabCommand::OpenLink(tab(
            "front",
            Some("page"),
            true,
            TabScope::Regular,
        )));
        assert_eq!(order(&lc), "page front 1 other");
        select(&mut lc, "page");
        link(&mut lc, "2", "page");
        assert_eq!(order(&lc), "page front 2 1 other");
    }

    #[test]
    fn a_tab_that_is_not_a_link_opens_right_after_the_shown_one() {
        let mut lc = page_and_other(TabScope::Regular);
        link(&mut lc, "1", "page");
        lc.apply(TabCommand::Open(tab(
            "typed",
            Some("page"),
            false,
            TabScope::Regular,
        )));
        assert_eq!(order(&lc), "page typed 1 other");
    }

    #[test]
    fn a_closed_page_or_link_keeps_its_run_when_it_is_reopened() {
        for closed in ["page", "1", "2"] {
            let mut lc = page_and_other(TabScope::Regular);
            link(&mut lc, "1", "page");
            link(&mut lc, "2", "page");
            close(&mut lc, closed, TabScope::Regular);
            lc.apply(TabCommand::ReopenLast { now: 4 });
            link(&mut lc, "3", "page");
            assert_eq!(order(&lc), "page 1 2 3 other", "{closed}");
        }
    }

    #[test]
    fn a_closed_page_does_not_end_the_run_of_another_page() {
        let mut lc = page_and_other(TabScope::Regular);
        link(&mut lc, "1", "page");
        link(&mut lc, "2", "page");
        select(&mut lc, "2");
        link(&mut lc, "2a", "2");
        close(&mut lc, "2", TabScope::Regular);
        assert_eq!(lc.selected_id.as_deref(), Some("2a"));
        select(&mut lc, "page");
        link(&mut lc, "3", "page");
        assert_eq!(order(&lc), "page 1 3 2a other");
        lc.apply(TabCommand::ReopenLast { now: 4 });
        assert_eq!(lc.opener_of("2a"), None);
    }

    #[test]
    fn a_run_goes_on_after_a_visit_to_incognito_or_another_space() {
        for (scope, space) in [
            (TabScope::Private, None),
            (TabScope::Regular, Some("work".to_owned())),
        ] {
            let mut lc = page_and_other(TabScope::Regular);
            lc.space_filter = SpaceFilter {
                current: Some("home".into()),
                default_id: Some("home".into()),
                known: vec!["home".into(), "work".into()],
            };
            link(&mut lc, "1", "page");
            link(&mut lc, "2", "page");
            select(&mut lc, "1");
            lc.apply(TabCommand::OpenLink(OpenTab {
                space_id: space,
                ..tab("away", None, true, scope)
            }));
            select(&mut lc, "page");
            link(&mut lc, "3", "page");
            let order: Vec<String> = order(&lc)
                .split(' ')
                .filter(|id| *id != "away")
                .map(str::to_owned)
                .collect();
            assert_eq!(order, ["page", "1", "2", "3", "other"]);
        }
    }

    #[test]
    fn links_skip_tabs_of_another_space_and_leave_a_link_that_moved_there() {
        let mut lc = page_and_other(TabScope::Regular);
        lc.space_filter = SpaceFilter {
            current: Some("home".into()),
            default_id: Some("home".into()),
            known: vec!["home".into(), "work".into()],
        };
        for id in ["1", "2"] {
            link(&mut lc, id, "page");
        }
        lc.apply(TabCommand::MoveToSpace {
            ids: vec!["1".into()],
            space_id: Some("work".into()),
            now: 2,
        });
        assert!(!lc.openers.contains_key("1"));
        lc.apply(TabCommand::MoveToSpace {
            ids: vec!["page".into()],
            space_id: Some("home".into()),
            now: 2,
        });
        link(&mut lc, "3", "page");
        assert_eq!(order(&lc), "page 1 2 3 other");
        let space = lc.find("3").and_then(|tab| tab.space_id.as_deref());
        assert_eq!(space, Some("home"));
    }

    #[test]
    fn tabs_gone_for_good_leave_nothing_behind() {
        let mut lc = page_and_other(TabScope::Private);
        link(&mut lc, "1", "page");
        close(&mut lc, "1", TabScope::Private);
        assert!(lc.openers.is_empty());

        let mut lc = page_and_other(TabScope::Regular);
        link(&mut lc, "1", "page");
        lc.apply(TabCommand::ForgetAll);
        assert!(lc.openers.is_empty());
    }

    #[test]
    fn every_short_sequence_puts_a_link_behind_its_page_and_the_run_it_belongs_to() {
        const STEPS: u32 = 5;
        for steps in 0..8usize.pow(STEPS) {
            let mut lc = page_and_other(TabScope::Regular);
            for at in 0..STEPS {
                let id = format!("{at}");
                let shown = lc.selected_id.clone();
                match steps / 8usize.pow(at) % 8 {
                    op @ 0..=1 => {
                        let Some(page) = shown else { continue };
                        let before = lc.openers.clone();
                        lc.apply(TabCommand::OpenLink(tab(
                            &id,
                            Some(&page),
                            op == 1,
                            TabScope::Regular,
                        )));
                        let place = |id: &str| lc.open.iter().position(|t| t.id == id).unwrap();
                        let (from, to) = (place(&page), place(&id));
                        assert!(from < to);
                        let skipped = &lc.open[from + 1..to];
                        assert!(op == 0 || skipped.is_empty());
                        assert!(skipped.iter().all(|t| before.contains_key(&t.id)));
                        let next = lc.open.get(to + 1).and_then(|t| before.get(&t.id));
                        assert!(op == 1 || next != Some(&page));
                    }
                    2 => select(&mut lc, "page"),
                    3 => select(&mut lc, "other"),
                    4 => select(&mut lc, "0"),
                    5 => close(&mut lc, shown.as_deref().unwrap_or("0"), TabScope::Regular),
                    6 => drop(lc.apply(TabCommand::ReopenLast { now: 4 })),
                    _ => drop(lc.apply(TabCommand::MoveBefore {
                        id: "0".into(),
                        before: Some("page".into()),
                    })),
                }
            }
        }
    }
}
