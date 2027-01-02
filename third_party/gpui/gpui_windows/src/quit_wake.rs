use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) fn mark_quit_posted(quit_posted: &AtomicBool) {
    quit_posted.store(true, Ordering::SeqCst);
}

pub(crate) fn should_repeat_quit(quit_posted: &AtomicBool) -> bool {
    quit_posted.load(Ordering::SeqCst)
}

pub(crate) fn dispatch_allowed(quit_posted: &AtomicBool) -> bool {
    !quit_posted.load(Ordering::SeqCst)
}

pub(crate) fn claim_wake(wake_posted: &AtomicBool) -> bool {
    !wake_posted.swap(true, Ordering::SeqCst)
}

pub(crate) fn clear_wake(wake_posted: &AtomicBool) {
    wake_posted.store(false, Ordering::SeqCst);
}

pub(crate) fn allow_repost_foreground_tasks(
    quit_posted: &AtomicBool,
    wake_posted: &AtomicBool,
) -> bool {
    if quit_posted.load(Ordering::SeqCst) {
        wake_posted.store(false, Ordering::SeqCst);
        false
    } else {
        true
    }
}

pub(crate) fn take_resume_wake(quit_posted: &AtomicBool, wake_posted: &AtomicBool) -> bool {
    quit_posted.swap(false, Ordering::SeqCst) && !wake_posted.swap(true, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{
        allow_repost_foreground_tasks, claim_wake, clear_wake, dispatch_allowed, mark_quit_posted,
        should_repeat_quit, take_resume_wake,
    };

    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    enum WorkerStep {
        Idle,
        CheckedNotQuitting,
        ClaimedWake,
    }

    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    enum StepKind {
        MainLoop,
        Worker,
        ExternalQuit,
        ModalEatQuit,
    }

    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    struct ModelState {
        quit_posted: bool,
        wake_posted: bool,
        queued_tasks: bool,
        wake_messages: u8,
        quit_in_queue: bool,
        modal_ate_quit: bool,
        loop_exited: bool,
        post_failed: bool,
        worker: WorkerStep,
    }

    fn atomics(state: ModelState) -> (AtomicBool, AtomicBool) {
        (
            AtomicBool::new(state.quit_posted),
            AtomicBool::new(state.wake_posted),
        )
    }

    fn successors(state: ModelState) -> Vec<(ModelState, StepKind)> {
        let mut next = Vec::new();

        match state.worker {
            WorkerStep::Idle => {
                let (quit_posted, _) = atomics(state);
                let mut s = state;
                s.queued_tasks = true;
                if dispatch_allowed(&quit_posted) {
                    s.worker = WorkerStep::CheckedNotQuitting;
                }
                next.push((s, StepKind::Worker));
            }
            WorkerStep::CheckedNotQuitting => {
                let (_, wake_posted) = atomics(state);
                let mut s = state;
                let claimed = claim_wake(&wake_posted);
                s.wake_posted = wake_posted.load(Ordering::SeqCst);
                s.worker = if claimed {
                    WorkerStep::ClaimedWake
                } else {
                    WorkerStep::Idle
                };
                next.push((s, StepKind::Worker));
            }
            WorkerStep::ClaimedWake => {
                let mut posted = state;
                posted.wake_messages = (posted.wake_messages + 1).min(2);
                posted.worker = WorkerStep::Idle;
                next.push((posted, StepKind::Worker));

                let (_, wake_posted) = atomics(state);
                clear_wake(&wake_posted);
                let mut failed = state;
                failed.wake_posted = wake_posted.load(Ordering::SeqCst);
                failed.post_failed = true;
                failed.worker = WorkerStep::Idle;
                next.push((failed, StepKind::Worker));
            }
        }

        if !state.loop_exited {
            let (quit_posted, _) = atomics(state);
            mark_quit_posted(&quit_posted);
            let mut quitting = state;
            quitting.quit_posted = quit_posted.load(Ordering::SeqCst);
            quitting.quit_in_queue = true;
            next.push((quitting, StepKind::ExternalQuit));

            if state.quit_in_queue && !state.modal_ate_quit {
                let mut eaten = state;
                eaten.quit_in_queue = false;
                eaten.modal_ate_quit = true;
                next.push((eaten, StepKind::ModalEatQuit));
            }

            let (repeat_quit_atomic, _) = atomics(state);
            let repeated = should_repeat_quit(&repeat_quit_atomic);
            let mut loop_state = state;
            if repeated {
                loop_state.quit_in_queue = true;
            }

            if loop_state.wake_messages > 0 {
                loop_state.wake_messages -= 1;
                for modal_consumed_quit in [false, true] {
                    let mut after_modal = loop_state;
                    if modal_consumed_quit {
                        after_modal.quit_in_queue = false;
                    }

                    let (_, wake_posted) = atomics(after_modal);
                    clear_wake(&wake_posted);
                    let mut drained = after_modal;
                    drained.queued_tasks = false;
                    drained.wake_posted = wake_posted.load(Ordering::SeqCst);
                    next.push((drained, StepKind::MainLoop));

                    if after_modal.queued_tasks {
                        let (quit_atomic, wake_atomic) = atomics(after_modal);
                        let allow = allow_repost_foreground_tasks(&quit_atomic, &wake_atomic);
                        let mut timed_out = after_modal;
                        timed_out.quit_posted = quit_atomic.load(Ordering::SeqCst);
                        timed_out.wake_posted = wake_atomic.load(Ordering::SeqCst);
                        if allow {
                            let mut posted = timed_out;
                            posted.wake_messages = (posted.wake_messages + 1).min(2);
                            next.push((posted, StepKind::MainLoop));

                            let (_, fail_wake) = atomics(timed_out);
                            clear_wake(&fail_wake);
                            let mut failed = timed_out;
                            failed.wake_posted = fail_wake.load(Ordering::SeqCst);
                            failed.post_failed = true;
                            next.push((failed, StepKind::MainLoop));
                        } else {
                            next.push((timed_out, StepKind::MainLoop));
                        }
                    }
                }
            } else if loop_state.quit_in_queue {
                let (quit_atomic, wake_atomic) = atomics(loop_state);
                let mut exited = loop_state;
                exited.quit_in_queue = false;
                exited.loop_exited = true;
                let resume = take_resume_wake(&quit_atomic, &wake_atomic);
                exited.quit_posted = quit_atomic.load(Ordering::SeqCst);
                exited.wake_posted = wake_atomic.load(Ordering::SeqCst);
                if resume {
                    let mut posted = exited;
                    posted.wake_messages = (posted.wake_messages + 1).min(2);
                    next.push((posted, StepKind::MainLoop));

                    let (_, fail_wake) = atomics(exited);
                    clear_wake(&fail_wake);
                    let mut failed = exited;
                    failed.wake_posted = fail_wake.load(Ordering::SeqCst);
                    failed.post_failed = true;
                    next.push((failed, StepKind::MainLoop));
                } else {
                    next.push((exited, StepKind::MainLoop));
                }
            }
        }

        next
    }

    #[test]
    fn exhaustive_quit_wake_state_space_terminates_without_losing_wakes() {
        let mut seeds = Vec::new();
        for (wake_posted, wake_messages, queued_tasks) in
            [(false, 0, false), (true, 1, true), (true, 1, false)]
        {
            for quit_in_queue in [false, true] {
                seeds.push(ModelState {
                    quit_posted: false,
                    wake_posted,
                    queued_tasks,
                    wake_messages,
                    quit_in_queue,
                    modal_ate_quit: false,
                    loop_exited: false,
                    post_failed: false,
                    worker: WorkerStep::Idle,
                });
            }
        }

        let mut visited = HashSet::new();
        let mut edges: HashMap<ModelState, Vec<(ModelState, StepKind)>> = HashMap::new();
        let mut queue = VecDeque::new();
        for seed in seeds {
            if visited.insert(seed) {
                queue.push_back(seed);
            }
        }

        while let Some(state) = queue.pop_front() {
            if state.quit_posted {
                let (quit_atomic, wake_atomic) = atomics(state);
                assert!(
                    !dispatch_allowed(&quit_atomic),
                    "dispatch allowed while quitting: {state:?}"
                );
                assert!(
                    !allow_repost_foreground_tasks(&quit_atomic, &wake_atomic),
                    "repost allowed while quitting: {state:?}"
                );
                assert!(
                    !wake_atomic.load(Ordering::SeqCst),
                    "wake_posted left set after suppressed repost: {state:?}"
                );
            }

            if state.loop_exited && state.worker == WorkerStep::Idle {
                assert!(
                    !state.quit_posted,
                    "quit_posted stuck true after exit: {state:?}"
                );
                if !state.post_failed && state.queued_tasks {
                    assert!(
                        state.wake_posted && state.wake_messages > 0,
                        "lost wake after exit: {state:?}"
                    );
                }
                if state.post_failed && state.wake_messages == 0 {
                    assert!(
                        !state.wake_posted,
                        "wake_posted wedged after failed post: {state:?}"
                    );
                }
            }

            let succ = successors(state);
            for &(next, _) in &succ {
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
            edges.insert(state, succ);
        }

        println!("reachable_states={}", visited.len());
        assert!(
            visited.len() >= 100,
            "expected >= 100 reachable states, got {}",
            visited.len()
        );

        let quitting: Vec<ModelState> = visited
            .iter()
            .copied()
            .filter(|s| !s.loop_exited && s.quit_posted)
            .collect();
        let mut max_loop_steps: HashMap<ModelState, u8> = HashMap::new();
        for &state in &visited {
            if state.loop_exited {
                max_loop_steps.insert(state, 0);
            }
        }

        for _ in 0..=8 {
            let mut changed = false;
            for &state in &quitting {
                let succ = &edges[&state];
                let mut worst = 0u8;
                let mut all_ready = true;
                let mut saw_progress = false;
                for &(next, kind) in succ {
                    if !matches!(kind, StepKind::MainLoop | StepKind::Worker) || next == state {
                        continue;
                    }
                    saw_progress = true;
                    let Some(&cost) = max_loop_steps.get(&next) else {
                        all_ready = false;
                        break;
                    };
                    let edge_cost = u8::from(kind == StepKind::MainLoop);
                    worst = worst.max(cost.saturating_add(edge_cost));
                }
                if saw_progress && all_ready && max_loop_steps.get(&state) != Some(&worst) {
                    max_loop_steps.insert(state, worst);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        for &state in &quitting {
            let Some(&steps) = max_loop_steps.get(&state) else {
                panic!("quitting state can cycle or deadlock without exiting: {state:?}");
            };
            assert!(
                steps <= 4,
                "quitting state needed {steps} main-loop steps to exit: {state:?}"
            );
        }
    }
}
