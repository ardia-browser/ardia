use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use telemetry::{consent_now, counts, test_client};

use super::{Driver, EngineHost, HostConfig, MAX_PENDING_LIFECYCLE, Shared};
use crate::client::{EngineClient, LIFECYCLE_CAPACITY, connect};
use crate::process::EngineProcess;
use crate::supervisor::{Supervisor, SupervisorConfig, SupervisorInput};
use crate::teardown::tests::{REFUSED, idle_engine, really_kill};
use crate::teardown::{PATIENCE, Teardown, TeardownError};
use crate::{BackpressureError, Command, EngineEpoch, EngineEvent, LossReason, ShellMessage};

type Killed = Arc<Mutex<Vec<u32>>>;

fn driver(max_consecutive_restarts: u32, refusals: usize) -> (Driver, EngineClient, Killed) {
    let config = HostConfig {
        supervisor: SupervisorConfig {
            startup_timeout_ms: 0,
            shutdown_grace_ms: 0,
            backoff_base_ms: 0,
            max_consecutive_restarts,
            ..SupervisorConfig::default()
        },
        ..HostConfig::default()
    };
    let (client, side) = connect(1, 1);
    let mut driver = Driver::new(idle_engine(), config, side);
    let killed = Killed::default();
    let kills = Arc::clone(&killed);
    driver.kill_tree = Box::new(move |process: &mut EngineProcess, _| {
        let asked = kills.lock().map_or(usize::MAX, |mut kills| {
            kills.push(process.id());
            kills.len()
        });
        if asked <= refusals {
            return Err(REFUSED);
        }
        process.kill_tree_within(PATIENCE)
    });
    (driver, client, killed)
}

fn pids(killed: &Killed) -> Vec<u32> {
    killed.lock().map(|pids| pids.clone()).unwrap_or_default()
}

fn failures_counted() -> Option<u64> {
    counts::take(consent_now().as_ref())
        .into_iter()
        .find(|(field, _)| field == "engine_process_teardown_failures")
        .and_then(|(_, count)| count.as_u64())
}

pub(crate) fn silent_engine_that_outlives_its_host() -> io::Result<(EngineHost, EngineClient)> {
    let (driver, client, _killed) = driver(0, usize::MAX);
    EngineHost::supervise(driver).map(|host| (host, client))
}

fn shut_down_at_once(refusals: usize) -> Teardown {
    let (driver, _client, _killed) = driver(0, refusals);
    driver.shared.stop.store(true, Ordering::Release);
    let host = EngineHost::supervise(driver);
    assert!(host.is_ok(), "{:?}", host.as_ref().err());
    host.map(EngineHost::shutdown).unwrap_or_default()
}

#[test]
fn a_released_host_preserves_an_unfinished_teardown() {
    let (sender, hosts) = std::sync::mpsc::sync_channel(1);
    let Ok((host, _client)) = silent_engine_that_outlives_its_host() else {
        unreachable!("the supervisor starts")
    };
    assert!(sender.try_send(host).is_ok());
    drop(sender);
    let teardown = EngineHost::shutdown_when_released(hosts);
    assert_eq!(teardown.outcome(), Err(REFUSED));
    assert_eq!(teardown.wait_until_gone(really_kill(), || true), Ok(()));
}

#[test]
fn shutdown_returns_a_failed_teardown_and_counts_it_once() {
    let _telemetry = test_client::start_isolated(true);
    let teardown = shut_down_at_once(usize::MAX);
    assert_eq!(teardown.outcome(), Err(REFUSED));
    assert_eq!(failures_counted(), Some(1));
    assert_eq!(teardown.wait_until_gone(really_kill(), || true), Ok(()));
}

#[test]
fn shutdown_returns_a_finished_teardown_and_counts_nothing() {
    let _telemetry = test_client::start_isolated(true);
    assert_eq!(shut_down_at_once(0).outcome(), Ok(()));
    assert_eq!(failures_counted(), None);
}

#[test]
fn an_engine_that_failed_on_its_own_still_reports_its_failed_teardown() {
    let (driver, _client, killed) = driver(1, usize::MAX);
    let shared = Arc::clone(&driver.shared);
    let teardown = driver.run();
    assert_eq!(teardown.outcome(), Err(REFUSED));
    assert_eq!(shared.restarts.load(Ordering::Acquire), 2);
    let pids = pids(&killed);
    assert!(
        pids.iter().all(|pid| Some(pid) == pids.first()),
        "a second engine started beside the first: {pids:?}"
    );
}

#[test]
fn no_engine_starts_until_the_one_before_it_is_gone() {
    let (driver, _client, killed) = driver(2, 2);
    assert_eq!(driver.run().outcome(), Ok(()));
    let pids = pids(&killed);
    assert_eq!(pids.len(), 4, "{pids:?}");
    assert!(pids.iter().take(3).all(|pid| Some(pid) == pids.first()));
}

#[test]
fn a_panicked_supervisor_is_not_a_finished_teardown() {
    let host = EngineHost {
        shared: Arc::new(Shared::default()),
        driver: Some(thread::spawn(|| -> Teardown {
            std::panic::resume_unwind(Box::new(()))
        })),
    };
    assert_eq!(
        host.shutdown().outcome(),
        Err(TeardownError::SupervisorPanicked)
    );
}

#[test]
fn a_blocked_writer_delivers_every_accepted_navigation_in_order() {
    let (mut driver, mut client, _) = driver(0, 0);
    driver.feed(SupervisorInput::Start);
    let Some(generation) = driver.generation.as_mut() else {
        unreachable!("the idle engine starts")
    };
    let (outbox, writer) = std::sync::mpsc::sync_channel(1);
    generation.outbox = outbox;
    let navigate = |tab| Command::Navigate {
        tab,
        url: format!("https://ardia.dev/{tab}"),
    };
    let mut expected = Vec::new();
    for tab in 1..=3 {
        let command = navigate(tab);
        let Ok(seq) = client.submit_command(command.clone()) else {
            unreachable!("the writer, stalled slot and client queue each hold one command")
        };
        expected.push(ShellMessage::Command {
            seq: seq.0,
            command,
        });
        driver.pump_commands();
    }
    assert_eq!(
        client.submit_command(navigate(4)),
        Err(BackpressureError::Full(navigate(4)))
    );
    for message in expected {
        let Ok(frame) = message.to_frame() else {
            unreachable!("a short navigation fits in a frame")
        };
        assert_eq!(writer.try_recv(), Ok(frame));
        driver.pump_commands();
    }
    assert!(writer.try_recv().is_err());
}

#[test]
fn an_idle_engine_lets_its_supervisor_rest_until_the_next_heartbeat() {
    let (mut driver, _client, _killed) = driver(0, 0);
    driver.supervisor = Supervisor::new(SupervisorConfig::default());
    driver.feed(SupervisorInput::Start);
    let epoch = driver.supervisor.epoch();
    driver.feed(SupervisorInput::Alive { epoch });
    let heartbeat = Duration::from_millis(SupervisorConfig::default().heartbeat_interval_ms);
    let rest = driver.rest_for();
    assert!(
        rest > heartbeat / 2 && rest <= heartbeat,
        "an idle supervisor rests {rest:?}"
    );
    driver.stalled = Some(Vec::new());
    assert_eq!(driver.rest_for(), driver.config.poll_interval);
    driver.shared.stop.store(true, Ordering::Release);
    assert_eq!(driver.rest_for(), Duration::ZERO);
}

#[test]
fn a_burst_of_overflows_never_pushes_a_loss_out_of_the_waiting_notices() {
    let (mut driver, mut client, _killed) = driver(0, 0);
    let epoch = EngineEpoch::FIRST;
    let reason = LossReason::Crashed;
    driver.emit(epoch, EngineEvent::Lost { reason });
    let bursts = LIFECYCLE_CAPACITY + MAX_PENDING_LIFECYCLE * 2;
    for _ in 0..LIFECYCLE_CAPACITY {
        driver.report_overflow(epoch, 1);
    }
    driver.emit(epoch, EngineEvent::Lost { reason });
    for _ in LIFECYCLE_CAPACITY..bursts {
        driver.report_overflow(epoch, 1);
    }
    let mut seen = Vec::new();
    client.poll_events(&mut seen, usize::MAX);
    driver.flush_lifecycle();
    client.poll_events(&mut seen, usize::MAX);
    let losses = seen
        .iter()
        .filter(|event| event.value == EngineEvent::Lost { reason });
    assert_eq!(losses.count(), 2);
    let dropped: u64 = seen
        .iter()
        .filter_map(|event| match event.value {
            EngineEvent::Overflowed { dropped } => Some(dropped),
            _ => None,
        })
        .sum();
    assert_eq!(usize::try_from(dropped), Ok(bursts));
}

#[test]
fn recovery_skips_the_epoch_of_an_aborted_standby() {
    use crate::hotswap::{HotSwapInput, TabSet};
    use crate::{EngineEpoch, Supervisor, SupervisorAction, SupervisorInput};
    let mut supervisor = Supervisor::new(SupervisorConfig::default());
    supervisor.step(0, SupervisorInput::Start);
    let epoch = supervisor.epoch();
    supervisor.step(1, SupervisorInput::Alive { epoch });
    let Some((mut swap, _)) = supervisor.begin_swap(2, TabSet::EMPTY) else {
        unreachable!("the running engine can swap")
    };
    swap.step(3, HotSwapInput::Cancel);
    supervisor.step(4, SupervisorInput::Exited { epoch });
    let SupervisorAction::Spawn { epoch: replacement } =
        supervisor.step(100, SupervisorInput::Tick)
    else {
        unreachable!("the supervisor restarts")
    };
    assert!(
        replacement > swap.last_issued(),
        "reused standby epoch {replacement:?}"
    );
    assert_eq!(replacement, EngineEpoch(3));
}

#[test]
fn every_sequence_of_aborts_promotions_and_losses_restarts_above_all_issued_epochs() {
    use crate::hotswap::{HotSwapAction, HotSwapInput, TabSet};
    use crate::{EngineEpoch, Supervisor, SupervisorAction, SupervisorInput};
    for trace in 0..4u32.pow(7) {
        let mut supervisor = Supervisor::new(SupervisorConfig::default());
        supervisor.step(0, SupervisorInput::Start);
        let mut epoch = EngineEpoch::FIRST;
        let mut issued = 1;
        for step in 0..7 {
            let now = u64::from(step) * 10_000;
            supervisor.step(now, SupervisorInput::Alive { epoch });
            let Some((mut swap, standby)) = supervisor.begin_swap(now, TabSet::EMPTY) else {
                unreachable!("active engine")
            };
            issued += 1;
            assert_eq!(standby, EngineEpoch(issued));
            match trace / 4u32.pow(step) % 4 {
                0 => {
                    swap.step(now, HotSwapInput::Cancel);
                    continue;
                }
                1 => {
                    assert_eq!(
                        swap.step(now, HotSwapInput::Ready { epoch: standby }),
                        HotSwapAction::CutOverTo(standby)
                    );
                    supervisor.promote(now, true);
                    assert_eq!(
                        supervisor.step(now, SupervisorInput::Exited { epoch }),
                        SupervisorAction::None
                    );
                    epoch = standby;
                    continue;
                }
                2 => {
                    swap.step(now, HotSwapInput::Lost { epoch });
                    supervisor.promote(now, false);
                    epoch = standby;
                }
                _ => {
                    swap.step(now, HotSwapInput::Lost { epoch: standby });
                }
            }
            assert!(
                matches!(supervisor.step(now, SupervisorInput::Exited { epoch }), SupervisorAction::Kill { epoch: killed, .. } if killed == epoch)
            );
            issued += 1;
            epoch = EngineEpoch(issued);
            assert_eq!(
                supervisor.step(now + 5_000, SupervisorInput::Tick),
                SupervisorAction::Spawn { epoch }
            );
        }
    }
}

pub(super) fn swap_driver(refusals: usize) -> (Driver, EngineClient, Killed) {
    use crate::{EngineEpoch, Supervisor, SupervisorInput};
    let (mut driver, mut client, killed) = driver(4, refusals);
    driver.supervisor = Supervisor::new(SupervisorConfig {
        backoff_base_ms: 0,
        ..SupervisorConfig::default()
    });
    driver.requests = Some(client.enable_swaps());
    driver.feed(SupervisorInput::Start);
    driver.feed(SupervisorInput::Alive {
        epoch: EngineEpoch::FIRST,
    });
    client.poll_events(&mut Vec::new(), 8);
    (driver, client, killed)
}

#[test]
fn an_unreaped_standby_blocks_the_next_spawn_and_both_trees_survive_a_failed_shutdown() {
    use crate::hotswap::TabSet;
    use crate::{EngineEpoch, SupervisorInput};
    let (mut driver, mut client, killed) = swap_driver(usize::MAX);
    let active = driver.shared.engine_pid.load(Ordering::Acquire);
    assert!(client.request_hot_swap(TabSet::EMPTY));
    driver.drive_swap();
    assert!(driver.handover.is_some());
    assert!(!client.request_hot_swap(TabSet::EMPTY));
    assert!(client.cancel_hot_swap());
    driver.drive_swap();
    assert_eq!(driver.old_tree.outcome(), Err(REFUSED));
    assert_eq!(driver.shared.engine_pid.load(Ordering::Acquire), active);
    assert!(client.request_hot_swap(TabSet::EMPTY));
    driver.drive_swap();
    assert!(driver.handover.is_none());
    assert_eq!(pids(&killed).len(), 2);
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch::FIRST,
    });
    let reaped = Killed::default();
    let observed = Arc::clone(&reaped);
    let mut kill: crate::teardown::KillTree = Box::new(move |process, patience| {
        if let Ok(mut ids) = observed.lock() {
            ids.push(process.id());
        }
        process.kill_tree_within(patience)
    });
    driver.old_tree.attempt(&mut kill, PATIENCE);
    assert_eq!(pids(&reaped), [pids(&killed)[0], active]);
    assert_eq!(driver.old_tree.outcome(), Ok(()));
}

#[test]
fn a_command_cancels_warmup_and_the_client_addresses_recovery_after_the_skipped_epoch() {
    use crate::hotswap::TabSet;
    use crate::{Command, EngineEpoch, SupervisorInput};
    let (mut driver, mut client, _) = swap_driver(0);
    assert!(client.request_hot_swap(TabSet::EMPTY));
    driver.drive_swap();
    assert!(driver.handover.is_some());
    assert!(client.submit_command(Command::Close { tab: 9 }).is_ok());
    driver.drive_swap();
    assert!(driver.handover.is_none());
    assert_eq!(driver.published_epoch.load(Ordering::Acquire), 1);
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch::FIRST,
    });
    client.poll_events(&mut Vec::new(), 8);
    assert!(
        driver
            .commands
            .try_recv()
            .is_ok_and(|sent| sent.epoch == EngineEpoch::FIRST)
    );
    assert!(client.submit_command(Command::Close { tab: 10 }).is_ok());
    assert!(
        driver
            .commands
            .try_recv()
            .is_ok_and(|sent| sent.epoch == EngineEpoch(3))
    );
    driver.feed(SupervisorInput::Tick);
    assert_eq!(driver.published_epoch.load(Ordering::Acquire), 3);
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch(3),
    });
}

#[test]
fn the_promoted_standby_is_supervised_even_if_the_active_dies_before_ready() {
    use crate::hotswap::TabSet;
    use crate::{EngineEpoch, SupervisorInput};
    let (mut driver, mut client, _) = swap_driver(0);
    assert!(client.request_hot_swap(TabSet::EMPTY));
    driver.drive_swap();
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch::FIRST,
    });
    assert_eq!(driver.published_epoch.load(Ordering::Acquire), 2);
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch(2),
    });
    driver.feed(SupervisorInput::Tick);
    assert_eq!(driver.published_epoch.load(Ordering::Acquire), 3);
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch(3),
    });
}

#[test]
fn waiting_for_the_other_tree_does_not_spend_the_active_engines_response_budget() {
    use crate::{KillReason, Supervisor, SupervisorAction, SupervisorInput};
    let config = SupervisorConfig::default();
    for ready in [false, true] {
        let mut supervisor = Supervisor::new(config);
        supervisor.step(0, SupervisorInput::Start);
        let epoch = supervisor.epoch();
        let (limit, reason) = if ready {
            supervisor.step(0, SupervisorInput::Alive { epoch });
            (config.hang_timeout_ms, KillReason::Hung)
        } else {
            (config.startup_timeout_ms, KillReason::StartupTimeout)
        };
        let wait = 20_000;
        supervisor.exclude_teardown(wait);
        assert!(!matches!(
            supervisor.step(wait + limit - 1, SupervisorInput::Tick),
            SupervisorAction::Kill { .. }
        ));
        assert_eq!(
            supervisor.step(wait + limit, SupervisorInput::Tick),
            SupervisorAction::Kill { epoch, reason }
        );
    }
}
