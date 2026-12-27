pub const PATIENCE_TO_START: f64 = 3.0;
pub const PATIENCE_TO_SHOW: f64 = 1.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Stage {
    #[default]
    Idle,
    Asked,
    Allowed,
    Started,
    Answered,
    Arrived,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wait {
    pub ticket: u64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LostStep<N, I> {
    heading: Option<(I, bool)>,
    navigation: Option<N>,
    entry: Option<I>,
    kept: bool,
    lost: Option<I>,
    second_try: Option<N>,
    stage: Stage,
    ticket: u64,
}

impl<N, I> Default for LostStep<N, I> {
    fn default() -> Self {
        Self {
            heading: None,
            navigation: None,
            entry: None,
            kept: false,
            lost: None,
            second_try: None,
            stage: Stage::Idle,
            ticket: 0,
        }
    }
}

impl<N, I: PartialEq> LostStep<N, I> {
    pub fn heading_for(&mut self, entry: I, kept: bool) {
        if self.entry.as_ref() != Some(&entry) {
            self.forget();
        }
        self.heading = Some((entry, kept));
    }

    pub fn asked(
        &mut self,
        navigation: N,
        repeatable: bool,
        same: impl Fn(&N, &N) -> bool,
        leads_to: impl Fn(&I) -> bool,
    ) {
        self.forget();
        let heading = self.heading.take().filter(|(entry, _)| leads_to(entry));
        let second_try = self.second_try.take_if(|again| same(again, &navigation));
        if let (true, None, Some((entry, kept))) = (repeatable, second_try, heading) {
            self.navigation = Some(navigation);
            self.entry = Some(entry);
            self.kept = kept;
            self.stage = Stage::Asked;
        }
    }

    pub fn allowed(&mut self, ours: impl Fn(&N) -> bool) -> Option<Wait> {
        let asked = self.is_ours(ours);
        self.moves(asked, Stage::Asked, Stage::Allowed)
            .then(|| self.wait(PATIENCE_TO_START))
    }

    pub fn started(&mut self, ours: impl Fn(&N) -> bool) {
        if self.is_ours(ours) {
            self.moves(true, Stage::Allowed, Stage::Started);
        } else {
            self.forget();
        }
    }

    pub fn answered(&mut self) {
        self.moves(true, Stage::Started, Stage::Answered);
    }

    pub fn data_came(&mut self) -> Option<Wait> {
        self.moves(self.kept, Stage::Answered, Stage::Arrived)
            .then(|| self.wait(PATIENCE_TO_SHOW))
    }

    pub fn settled(&mut self, ours: impl Fn(&N) -> bool) {
        if self.is_ours(ours) {
            self.forget();
        }
    }

    pub fn ended(&mut self) {
        self.forget();
        self.heading = None;
        self.second_try = None;
    }

    pub fn waits_for_start(&self) -> bool {
        self.stage == Stage::Allowed
    }

    pub fn waits_for(&self, ticket: u64) -> bool {
        self.ticket == ticket && matches!(self.stage, Stage::Allowed | Stage::Arrived)
    }

    pub fn is_lost(&mut self, ticket: u64) -> bool {
        if !self.waits_for(ticket) {
            return false;
        }
        let entry = self.entry.take();
        self.forget();
        self.lost = entry;
        true
    }

    pub fn take_lost(&mut self) -> Option<I> {
        self.lost.take()
    }

    pub fn went_again(&mut self, navigation: Option<N>) {
        self.second_try = navigation;
    }

    fn is_ours(&self, ours: impl Fn(&N) -> bool) -> bool {
        self.navigation.as_ref().is_some_and(ours)
    }

    fn moves(&mut self, allowed: bool, from: Stage, to: Stage) -> bool {
        let moves = allowed && self.stage == from;
        if moves {
            self.stage = to;
        }
        moves
    }

    fn forget(&mut self) {
        self.navigation = None;
        self.entry = None;
        self.lost = None;
        self.stage = Stage::Idle;
    }

    fn wait(&mut self, seconds: f64) -> Wait {
        self.ticket += 1;
        Wait {
            ticket: self.ticket,
            seconds,
        }
    }
}

#[cfg(test)]
mod tests;
