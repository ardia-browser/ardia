use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use gpui::{App, EntityId};

use crate::window::{panes, parts};

const MAX_LOOSE_READS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IconKey(u64);

impl IconKey {
    pub fn of_url(url: &str) -> Self {
        Self::hashed("url", url)
    }

    pub fn of_page(page: &str) -> Self {
        Self::hashed("page", page)
    }

    fn hashed(kind: &str, name: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        (kind, name).hash(&mut hasher);
        IconKey(hasher.finish())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Readers<P> {
    Everything,
    Parts(Vec<P>),
}

#[derive(Default)]
struct PartReads {
    pane: Option<EntityId>,
    icons: HashSet<IconKey>,
}

struct IconReads<P> {
    parts: HashMap<P, PartReads>,
    loose: HashSet<IconKey>,
    loose_overflowed: bool,
}

impl<P> Default for IconReads<P> {
    fn default() -> Self {
        IconReads {
            parts: HashMap::new(),
            loose: HashSet::new(),
            loose_overflowed: false,
        }
    }
}

impl<P: Copy + Eq + Hash> IconReads<P> {
    fn note(&mut self, part: Option<P>, pane: Option<EntityId>, icon: IconKey) {
        if let Some(part) = part {
            let reads = self.parts.entry(part).or_default();
            reads.pane = pane;
            reads.icons.insert(icon);
        } else if self.loose.len() < MAX_LOOSE_READS || self.loose.contains(&icon) {
            self.loose.insert(icon);
        } else {
            self.loose_overflowed = true;
        }
    }

    fn forget_part(&mut self, part: P) {
        self.parts.remove(&part);
    }

    fn readers(&mut self, changed: &[IconKey]) -> Readers<P> {
        if self.loose_overflowed || changed.iter().any(|icon| self.loose.contains(icon)) {
            self.loose.clear();
            self.loose_overflowed = false;
            return Readers::Everything;
        }
        Readers::Parts(
            self.parts
                .iter()
                .filter(|(_, reads)| changed.iter().any(|icon| reads.icons.contains(icon)))
                .map(|(part, _)| *part)
                .collect(),
        )
    }
}

thread_local! {
    static READS: RefCell<IconReads<EntityId>> = RefCell::default();
}

pub fn note_icon_read(icon: IconKey) {
    let (part, pane) = (parts::drawing_part(), panes::drawing_pane());
    READS.with_borrow_mut(|reads| reads.note(part, pane, icon));
}

pub(super) fn forget_part(part: EntityId) {
    let _ = READS.try_with(|reads| reads.borrow_mut().forget_part(part));
}

#[must_use = "false means something outside the cached rows shows a changed icon"]
pub fn redraw_readers(changed: &[IconKey], cx: &mut App) -> bool {
    if changed.is_empty() {
        return true;
    }
    let (rows, sidebars) = READS.with_borrow_mut(|reads| match reads.readers(changed) {
        Readers::Everything => (None, HashSet::new()),
        Readers::Parts(rows) => {
            let sidebars = rows
                .iter()
                .filter_map(|row| reads.parts.get(row)?.pane)
                .collect();
            (Some(rows), sidebars)
        }
    });
    let Some(rows) = rows else {
        return false;
    };
    parts::note_hole_in(&rows);
    for id in rows.into_iter().chain(sidebars) {
        cx.notify(id);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICONS: [&str; 2] = ["https://a.test/icon.png", "https://b.test/icon.png"];

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Draw { part: u8, icon: usize },
        DrawLoose { icon: usize },
        Drop { part: u8 },
        Change { icon: usize },
    }

    #[derive(Default)]
    struct Screen {
        versions: [u32; 2],
        parts: HashMap<u8, (usize, u32)>,
        loose: HashMap<usize, u32>,
    }

    impl Screen {
        fn redraw_everything(&mut self, reads: &mut IconReads<u8>) {
            let parts: Vec<_> = self
                .parts
                .iter()
                .map(|(p, (icon, _))| (*p, *icon))
                .collect();
            for (part, icon) in parts {
                self.draw(reads, part, icon);
            }
            let loose: Vec<_> = self.loose.keys().copied().collect();
            for icon in loose {
                self.draw_loose(reads, icon);
            }
        }

        fn draw(&mut self, reads: &mut IconReads<u8>, part: u8, icon: usize) {
            reads.forget_part(part);
            reads.note(Some(part), None, IconKey::of_url(ICONS[icon]));
            self.parts.insert(part, (icon, self.versions[icon]));
        }

        fn draw_loose(&mut self, reads: &mut IconReads<u8>, icon: usize) {
            reads.note(None, None, IconKey::of_url(ICONS[icon]));
            self.loose.insert(icon, self.versions[icon]);
        }

        fn step(&mut self, reads: &mut IconReads<u8>, step: Step) {
            match step {
                Step::Draw { part, icon } => self.draw(reads, part, icon),
                Step::DrawLoose { icon } => self.draw_loose(reads, icon),
                Step::Drop { part } => {
                    reads.forget_part(part);
                    self.parts.remove(&part);
                }
                Step::Change { icon } => {
                    self.versions[icon] += 1;
                    match reads.readers(&[IconKey::of_url(ICONS[icon])]) {
                        Readers::Everything => self.redraw_everything(reads),
                        Readers::Parts(rows) => {
                            for row in rows {
                                let (shown, version) = self.parts[&row];
                                assert_eq!(shown, icon, "a row without the icon stays cached");
                                assert_ne!(version, self.versions[icon]);
                                self.draw(reads, row, shown);
                            }
                        }
                    }
                }
            }
        }

        fn is_current(&self) -> bool {
            let parts = self.parts.values().copied();
            let loose = self.loose.iter().map(|(icon, version)| (*icon, *version));
            parts
                .chain(loose)
                .all(|(icon, version)| version == self.versions[icon])
        }
    }

    #[test]
    fn every_order_of_draws_and_changes_leaves_no_old_icon_on_screen() {
        let mut steps = Vec::new();
        for icon in 0..ICONS.len() {
            steps.push(Step::DrawLoose { icon });
            steps.push(Step::Change { icon });
            for part in 0..2 {
                steps.push(Step::Draw { part, icon });
            }
        }
        steps.extend((0..2).map(|part| Step::Drop { part }));
        const DEPTH: u32 = 5;
        for order in 0..steps.len().pow(DEPTH) {
            let (mut reads, mut screen) = (IconReads::default(), Screen::default());
            let mut taken = Vec::new();
            for at in 0..DEPTH {
                let step = steps[order / steps.len().pow(at) % steps.len()];
                taken.push(step);
                screen.step(&mut reads, step);
                assert!(screen.is_current(), "{taken:?}");
            }
        }
    }

    #[test]
    fn more_loose_reads_than_are_kept_redraw_everything() {
        let mut reads = IconReads::<u8>::default();
        for n in 0..=MAX_LOOSE_READS {
            reads.note(None, None, IconKey::of_url(&format!("https://{n}.test/")));
        }
        assert_eq!(reads.loose.len(), MAX_LOOSE_READS);
        let unseen = [IconKey::of_url("https://unseen.test/")];
        assert_eq!(reads.readers(&unseen), Readers::Everything);
        assert_eq!(reads.readers(&unseen), Readers::Parts(Vec::new()));
    }

    #[test]
    fn a_page_and_an_icon_with_the_same_address_are_told_apart() {
        assert_ne!(IconKey::of_url(ICONS[0]), IconKey::of_page(ICONS[0]));
    }
}
