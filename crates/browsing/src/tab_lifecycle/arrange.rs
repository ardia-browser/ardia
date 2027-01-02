use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::ops::by_position;
use super::position::renumber;
use super::{TabEntry, TabLifecycle, TabTransition};

impl TabLifecycle {
    pub(super) fn apply_arrange(&mut self, ids: &[String], transition: &mut TabTransition) {
        arrange(&mut self.open, ids, transition);
        arrange(&mut self.privates, ids, transition);
    }
}

fn arrange(list: &mut [TabEntry], ids: &[String], transition: &mut TabTransition) {
    list.sort_by(by_position);
    let at: HashMap<&str, usize> = list
        .iter()
        .enumerate()
        .map(|(index, tab)| (tab.id.as_str(), index))
        .collect();
    let mut seen = HashSet::new();
    let asked: Vec<usize> = ids
        .iter()
        .filter_map(|id| at.get(id.as_str()).copied())
        .filter(|index| seen.insert(*index))
        .collect();
    let mut slots = asked.clone();
    slots.sort_unstable();
    if asked == slots {
        return;
    }
    let was: Vec<f64> = list.iter().map(|tab| tab.position).collect();
    if !was.is_sorted_by(|a, b| a < b) {
        renumber(list);
    }
    let free: Vec<f64> = slots
        .iter()
        .filter_map(|index| list.get(*index).map(|tab| tab.position))
        .collect();
    for (index, position) in asked.into_iter().zip(free) {
        if let Some(tab) = list.get_mut(index) {
            tab.position = position;
        }
    }
    for (tab, was) in list.iter().zip(was) {
        if tab.position.total_cmp(&was) != Ordering::Equal {
            transition.repositioned.push((tab.id.clone(), tab.position));
        }
    }
    list.sort_by(by_position);
    transition.changed = true;
}
