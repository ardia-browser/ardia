#[derive(Debug)]
pub struct HistoryStep<N, I> {
    heading_for: Option<I>,
    asked: Option<(N, I)>,
    missed: Option<I>,
    repair: Option<N>,
}

impl<N, I> Default for HistoryStep<N, I> {
    fn default() -> Self {
        Self {
            heading_for: None,
            asked: None,
            missed: None,
            repair: None,
        }
    }
}

impl<N, I> HistoryStep<N, I> {
    pub fn heading_for(&mut self, entry: I) {
        self.heading_for = Some(entry);
    }

    pub fn asked(
        &mut self,
        navigation: N,
        same: impl Fn(&N, &N) -> bool,
        leads_to: impl Fn(&I) -> bool,
    ) {
        let Some(entry) = self.heading_for.take_if(|entry| leads_to(entry)) else {
            return;
        };
        let repairs = self
            .repair
            .as_ref()
            .is_some_and(|repair| same(repair, &navigation));
        self.asked = (!repairs).then_some((navigation, entry));
    }

    pub fn committed(
        &mut self,
        ours: impl Fn(&N) -> bool,
        left_behind: impl Fn(&I) -> bool,
    ) -> bool {
        let committed = self.asked.take_if(|(navigation, _)| ours(navigation));
        self.missed = committed
            .map(|(_, entry)| entry)
            .filter(|entry| left_behind(entry));
        self.missed.is_some()
    }

    pub fn missed(&mut self) -> Option<I> {
        self.missed.take()
    }

    pub fn repairing(&mut self, navigation: Option<N>) {
        self.repair = navigation;
    }
}

#[cfg(test)]
mod tests;
