use std::collections::{BTreeMap, BTreeSet};

use super::Backend::Desktop;
use super::*;

struct Bounds {
    servers: std::ops::RangeInclusive<u32>,
    unsettled: usize,
}

#[derive(Clone)]
struct Request {
    claimed: Claimed,
    alert: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Withdraw(u32),
    RunRemovals,
    Claim,
    Reply(usize, bool),
    Finish(usize),
    DaemonClosed(u32),
    OwnerLeft,
    OwnerArrived,
    BackoffPassed,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct View {
    owned: bool,
    quitting: bool,
    queued: BTreeSet<u32>,
    withdrawals: BTreeSet<u32>,
    closing: BTreeSet<u32>,
    explicit: BTreeSet<u32>,
    due: BTreeSet<(u32, bool)>,
    unanswered: Vec<(u32, bool)>,
    answered: Vec<(u32, bool)>,
}

struct World {
    shared: Arc<Shared>,
    jobs: JobQueue,
    schedule: Mutex<WithdrawalSchedule>,
    queued: BTreeSet<u32>,
    waiting: BTreeMap<u32, u64>,
    alerts: u64,
    unanswered: Vec<Request>,
    answered: Vec<(u32, bool)>,
    owners: u32,
    now: Instant,
    quitting: bool,
}

impl World {
    fn new() -> Self {
        Self {
            shared: DesktopNotifications::answering(None, None).shared.clone(),
            jobs: JobQueue::default(),
            schedule: Mutex::default(),
            queued: BTreeSet::new(),
            waiting: BTreeMap::new(),
            alerts: 0,
            unanswered: Vec::new(),
            answered: Vec::new(),
            owners: 0,
            now: Instant::now(),
            quitting: false,
        }
    }

    fn fork(&self) -> Self {
        let next = Self {
            queued: self.queued.clone(),
            waiting: self.waiting.clone(),
            alerts: self.alerts,
            unanswered: self.unanswered.clone(),
            answered: self.answered.clone(),
            owners: self.owners,
            now: self.now,
            quitting: self.quitting,
            ..Self::new()
        };
        let (from, to) = (self.shared.state(Desktop), next.shared.state(Desktop));
        *to.service.lock() = from.service.lock().clone();
        {
            let (from, mut to) = (from.tracked.lock(), to.tracked.lock());
            to.withdrawals.clone_from(&from.withdrawals);
            to.closing_requests.clone_from(&from.closing_requests);
        }
        next.schedule
            .lock()
            .due
            .clone_from(&self.schedule.lock().due);
        next.jobs
            .pending
            .lock()
            .explicit_removals
            .clone_from(&self.jobs.pending.lock().explicit_removals);
        next
    }

    fn owner(&self) -> Option<String> {
        self.shared.state(Desktop).service.lock().owner.clone()
    }

    fn is_live(&self, request: &Request) -> bool {
        let Claimed { server, claim, .. } = &request.claimed;
        let tracked = self.shared.state(Desktop).tracked.lock();
        tracked.closing_requests.get(server) == Some(claim)
    }

    fn is_wanted(&self, request: &Request) -> bool {
        request.alert.is_some()
            && self.waiting.get(&request.claimed.server).copied() == request.alert
    }

    fn view(&self) -> View {
        let owned = self.owner().is_some();
        let mut unanswered: Vec<_> = self
            .unanswered
            .iter()
            .map(|request| (request.claimed.server, self.is_live(request)))
            .collect();
        unanswered.sort_unstable();
        let mut answered = self.answered.clone();
        answered.sort_unstable();
        let tracked = self.shared.state(Desktop).tracked.lock();
        View {
            owned,
            quitting: self.quitting,
            queued: self.queued.clone(),
            withdrawals: tracked.withdrawals.keys().copied().collect(),
            closing: tracked.closing_requests.keys().copied().collect(),
            explicit: self
                .jobs
                .pending
                .lock()
                .explicit_removals
                .iter()
                .map(|&(_, server)| server)
                .collect(),
            due: self.schedule.lock().due[Desktop.index()]
                .iter()
                .map(|(&server, &at)| (server, at <= self.now))
                .collect(),
            unanswered,
            answered,
        }
    }

    fn steps(&self, view: &View, bounds: &Bounds) -> Vec<Step> {
        let mut steps = Vec::new();
        let unsettled = view.unanswered.len() + view.answered.len();
        let ready = view.due.iter().filter(|(_, now)| *now).count();
        if view.owned {
            steps.extend(bounds.servers.clone().map(Step::DaemonClosed));
            steps.push(Step::OwnerLeft);
        }
        steps.push(Step::OwnerArrived);
        if view.owned && !view.quitting {
            steps.extend(bounds.servers.clone().map(Step::Withdraw));
        }
        if !view.queued.is_empty() {
            steps.push(Step::RunRemovals);
        } else if !view.quitting {
            steps.push(Step::Quit);
        }
        if ready > 0 && unsettled + ready <= bounds.unsettled {
            steps.push(Step::Claim);
        }
        if ready < view.due.len() {
            steps.push(Step::BackoffPassed);
        }
        for task in 0..self.unanswered.len() {
            steps.extend([Step::Reply(task, true), Step::Reply(task, false)]);
        }
        steps.extend((0..self.answered.len()).map(Step::Finish));
        steps
    }

    fn take(&mut self, step: Step) {
        let state = self.shared.state(Desktop);
        match step {
            Step::Withdraw(server) => {
                let shown = Shown {
                    id: server.to_string(),
                    server,
                    dismissible: false,
                    info: Vec::new(),
                    eligible: false,
                    clicked: false,
                    action: String::new(),
                    activation: None,
                    since: self.now,
                };
                state.tracked.lock().add_post(shown, true);
                self.queued.insert(server);
                self.alerts += 1;
                self.waiting.insert(server, self.alerts);
            }
            Step::RunRemovals => {
                let ids = std::mem::take(&mut self.queued)
                    .iter()
                    .map(u32::to_string)
                    .collect();
                for server in self
                    .jobs
                    .begin_explicit_removals(&self.shared, Desktop, &ids)
                {
                    self.schedule
                        .lock()
                        .schedule_server(Desktop, server, self.now);
                }
            }
            Step::Claim => {
                let due = claim_due(&self.shared, &self.schedule, self.now);
                self.unanswered
                    .extend(due.claimed.into_iter().map(|claimed| Request {
                        alert: self.waiting.get(&claimed.server).copied(),
                        claimed,
                    }));
                for (backend, server) in due.finished {
                    self.jobs
                        .explicit_withdrawal_finished(&self.shared, backend, server);
                }
            }
            Step::Reply(task, closed) => {
                let request = self.unanswered.remove(task);
                let Claimed { server, claim, .. } = request.claimed;
                if closed && self.is_wanted(&request) {
                    self.waiting.remove(&server);
                }
                let retry = settle_close(&mut state.tracked.lock(), server, claim, closed);
                self.answered.push((server, retry));
            }
            Step::Finish(task) => {
                let (server, retry) = self.answered.remove(task);
                let retry_at = retry.then(|| self.now + self.shared.withdrawal_backoff);
                finish_close(
                    &self.shared,
                    &self.jobs,
                    &self.schedule,
                    (Desktop, server),
                    retry_at,
                );
            }
            Step::DaemonClosed(server) => {
                state.tracked.lock().response(server, Signal::Closed(1));
                self.waiting.remove(&server);
            }
            Step::OwnerLeft => {
                self.shared.adopt(Desktop, None);
                self.waiting.clear();
            }
            Step::OwnerArrived => {
                self.owners += 1;
                self.waiting.clear();
                self.shared
                    .adopt(Desktop, Some(format!(":1.{}", self.owners)));
            }
            Step::BackoffPassed => self.now += self.shared.withdrawal_backoff,
            Step::Quit => {
                self.jobs.forget_finished_removals(&self.shared);
                self.quitting = true;
            }
        }
    }

    fn check(&self, view: &View, path: &[Step]) {
        let owner = self.owner();
        assert!(
            self.waiting.keys().eq(&view.withdrawals),
            "a removal was dropped or outlived its alert: {path:?} {view:?}"
        );
        let mut requested = BTreeSet::new();
        for request in &self.unanswered {
            let wanted = self.is_wanted(request);
            assert_eq!(
                self.is_live(request),
                wanted,
                "only a request for the waiting alert holds its claim: {path:?} {view:?}"
            );
            if wanted {
                assert_eq!(Some(&request.claimed.owner), owner.as_ref());
                assert!(
                    requested.insert(request.claimed.server),
                    "an alert was closed twice at once: {path:?} {view:?}"
                );
            }
        }
        assert_eq!(
            requested, view.closing,
            "a claim has no request: {path:?} {view:?}"
        );
        let retrying = |server| view.answered.contains(&(server, true));
        let scheduled = |server| view.due.iter().any(|&(due, _)| due == server);
        for &server in &view.withdrawals {
            assert!(
                view.queued.contains(&server)
                    || view.closing.contains(&server)
                    || scheduled(server)
                    || retrying(server),
                "a removal was lost: {path:?} {view:?}"
            );
            assert!(
                view.queued.contains(&server) || view.explicit.contains(&server),
                "shutdown would not wait for a removal: {path:?} {view:?}"
            );
        }
        for &server in view.explicit.iter().filter(|_| view.quitting) {
            assert!(
                scheduled(server)
                    || view.unanswered.iter().any(|&(task, _)| task == server)
                    || view.answered.iter().any(|&(task, _)| task == server),
                "shutdown would wait for a finished removal: {path:?} {view:?}"
            );
        }
    }

    fn settle(mut self, path: &[Step]) {
        self.take(Step::RunRemovals);
        if !self.quitting {
            self.take(Step::Quit);
        }
        for _ in 0..4 {
            self.take(Step::Claim);
            while !self.unanswered.is_empty() {
                self.take(Step::Reply(0, true));
            }
            while !self.answered.is_empty() {
                self.take(Step::Finish(0));
            }
            self.take(Step::BackoffPassed);
        }
        let view = self.view();
        assert!(
            view.withdrawals.is_empty()
                && view.closing.is_empty()
                && view.explicit.is_empty()
                && view.due.is_empty(),
            "removals never settle: {path:?} {view:?}"
        );
    }
}

fn walk(bounds: &Bounds) {
    let start = World::new();
    let mut seen = HashSet::from([start.view()]);
    let mut frontier = VecDeque::from([(start, Vec::new())]);
    let mut retried = false;
    let mut outlived_its_alert = false;
    while let Some((world, path)) = frontier.pop_front() {
        let view = world.view();
        retried |= view.answered.contains(&(1, true));
        outlived_its_alert |=
            view.unanswered.contains(&(1, false)) && view.unanswered.contains(&(1, true));
        for step in world.steps(&view, bounds) {
            let mut next = world.fork();
            next.take(step);
            let view = next.view();
            let mut path = path.clone();
            path.push(step);
            next.check(&view, &path);
            if seen.insert(view) {
                next.fork().settle(&path);
                frontier.push_back((next, path));
            }
        }
    }
    assert!(retried && outlived_its_alert);
}

#[test]
fn every_order_of_withdrawal_events_closes_each_alert_once_and_loses_none() {
    walk(&Bounds {
        servers: 1..=1,
        unsettled: 3,
    });
}

#[test]
fn removals_of_two_alerts_stay_independent_in_every_order() {
    walk(&Bounds {
        servers: 1..=2,
        unsettled: 2,
    });
}

#[test]
fn quitting_does_not_wait_for_a_removal_the_service_closed_itself() {
    let mut world = World::new();
    for step in [
        Step::OwnerArrived,
        Step::Withdraw(1),
        Step::RunRemovals,
        Step::Claim,
        Step::Withdraw(1),
        Step::Reply(0, true),
        Step::Finish(0),
        Step::DaemonClosed(1),
        Step::RunRemovals,
        Step::Quit,
    ] {
        world.take(step);
    }
    assert_eq!(world.view().explicit, BTreeSet::new());
}
