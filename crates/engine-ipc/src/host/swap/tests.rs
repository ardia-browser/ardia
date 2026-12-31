use super::*;
use crate::hotswap::TabSet;
use crate::{EngineMessage, SurfaceFrame, SurfaceHandle};

#[test]
fn hidden_uncommitted_or_unsized_tabs_prevent_replay() {
    for mask in 0..32 {
        let mut ledger = Ledger::default();
        let epoch = EngineEpoch::FIRST;
        ledger.hand_over_to(epoch);
        let navigate = Command::Navigate {
            tab: 1,
            url: "https://ardia.dev/".into(),
        };
        ledger.sent(&navigate);
        ledger.record_for_replay(1, &navigate);
        if mask & 1 != 0 {
            ledger.received(epoch, &EngineMessage::CommandAck { seq: 1 });
        }
        if mask & 2 != 0 {
            ledger.received(
                epoch,
                &EngineMessage::NavigationCommitted {
                    tab: 1,
                    url: "https://ardia.dev/".into(),
                },
            );
        }
        if mask & 4 != 0 {
            ledger.record_for_replay(
                2,
                &Command::Resize {
                    tab: 1,
                    width: 4,
                    height: 5,
                    scale_bits: 1.0f32.to_bits(),
                },
            );
        }
        if mask & 8 != 0 {
            ledger.received(epoch, &EngineMessage::CommandAck { seq: 2 });
        }
        let request = Request {
            epoch,
            last_command: 2,
            visible: if mask & 16 != 0 {
                TabSet::new(&[1]).unwrap_or(TabSet::EMPTY)
            } else {
                TabSet::EMPTY
            },
            open: Arc::default(),
            issued: Arc::default(),
        };
        assert_eq!(ledger.replay(&request).is_some(), mask == 31, "mask {mask}");
    }
}

const URL: &str = "https://ardia.dev/";

fn swap_one_page(driver: &mut Driver, client: &mut EngineClient) {
    let navigate = Command::Navigate {
        tab: 1,
        url: URL.into(),
    };
    let resize = Command::Resize {
        tab: 1,
        width: 4,
        height: 5,
        scale_bits: 1.0f32.to_bits(),
    };
    for command in [navigate, resize] {
        assert!(client.submit_command(command).is_ok());
        let Ok(sent) = driver.commands.try_recv() else {
            unreachable!("command submitted")
        };
        driver.forward_command(sent);
    }
    {
        let mut ledger = locked(&driver.ledger);
        ledger.received(EngineEpoch::FIRST, &EngineMessage::CommandAck { seq: 2 });
        ledger.received(
            EngineEpoch::FIRST,
            &EngineMessage::NavigationCommitted {
                tab: 1,
                url: URL.into(),
            },
        );
    }
    assert!(client.request_hot_swap(TabSet::new(&[1]).unwrap_or(TabSet::EMPTY)));
    driver.drive_swap();
}

fn standby_says(driver: &mut Driver, value: EngineEvent) {
    let Some(handover) = &driver.handover else {
        unreachable!("standby launched")
    };
    let stamped = Stamped {
        epoch: handover.other.epoch,
        value,
    };
    assert!(handover.other.delivery.try_send(stamped).is_ok());
    driver.drive_swap();
}

fn standby_surface(driver: &Driver) -> EngineEvent {
    let Some(handover) = &driver.handover else {
        unreachable!("standby launched")
    };
    EngineEvent::Surface(SurfaceFrame {
        epoch: handover.other.epoch,
        tab: 1,
        frame_seq: 1,
        handle: SurfaceHandle::MacOsCaContext {
            context_id: 1,
            width: 4,
            height: 5,
            scale_bits: 1.0f32.to_bits(),
        },
    })
}

#[test]
fn a_surface_before_the_replay_commit_cannot_advance_the_client_fence() {
    let (mut driver, mut client, _) = super::super::tests::swap_driver(0);
    let epoch = EngineEpoch::FIRST;
    swap_one_page(&mut driver, &mut client);
    for value in [EngineEvent::Ready, standby_surface(&driver)] {
        standby_says(&mut driver, value);
        let mut events = Vec::new();
        client.poll_events(&mut events, 8);
        assert!(events.is_empty());
        assert_eq!(client.current_epoch(), epoch);
        assert_eq!(client.latest_surface_frame(1), None);
        assert_eq!(driver.published_epoch.load(Ordering::Acquire), 1);
    }
    assert!(driver.handover.is_none());
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited { epoch });
}

#[test]
fn a_crash_after_the_old_engine_drained_recovers_the_page_in_a_new_epoch() {
    let (mut driver, mut client, _) = super::super::tests::swap_driver(0);
    swap_one_page(&mut driver, &mut client);
    assert_eq!(driver.rest_for(), driver.config.poll_interval);
    let surface = standby_surface(&driver);
    for value in [
        EngineEvent::Ready,
        EngineEvent::CommandAck { seq: 2 },
        EngineEvent::NavigationCommitted {
            tab: 1,
            url: URL.into(),
        },
        surface,
    ] {
        standby_says(&mut driver, value);
    }
    let promoted = EngineEpoch(2);
    assert_eq!(driver.published_epoch.load(Ordering::Acquire), 2);
    let Some(draining) = driver.handover.as_mut() else {
        unreachable!("the old engine drains after the cutover")
    };
    assert_eq!(draining.other.epoch, EngineEpoch::FIRST);
    assert!(
        draining
            .other
            .process
            .kill_tree_within(crate::teardown::PATIENCE)
            .is_ok()
    );
    while driver.handover.is_some() {
        driver.drive_swap();
    }
    client.poll_events(&mut Vec::new(), 16);
    assert_eq!(client.current_epoch(), promoted);

    driver.feed(SupervisorInput::Exited { epoch: promoted });
    driver.feed(SupervisorInput::Tick);
    let mut events = Vec::new();
    client.poll_events(&mut events, 16);
    let recovered = events.iter().find_map(|event| match &event.value {
        EngineEvent::Started { replacing, pages } => Some((event.epoch, *replacing, pages.clone())),
        _ => None,
    });
    let Some((epoch, replacing, pages)) = recovered else {
        unreachable!("the promoted engine is replaced: {events:?}")
    };
    assert_eq!(epoch, EngineEpoch(3));
    assert_eq!(replacing, Some(LossReason::Crashed));
    let urls: Vec<_> = pages.iter().map(|page| (page.tab, &*page.url)).collect();
    assert_eq!(urls, [(1, URL)]);
    assert!(client.submit_command(Command::Close { tab: 1 }).is_ok());
    assert!(
        driver
            .commands
            .try_recv()
            .is_ok_and(|sent| sent.epoch == epoch)
    );
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited { epoch });
}

#[test]
fn a_page_committed_just_before_the_crash_is_recovered_instead_of_the_standbys_copy() {
    const LAST: &str = "https://ardia.dev/last";
    let (mut driver, mut client, _) = super::super::tests::swap_driver(0);
    swap_one_page(&mut driver, &mut client);
    let ledger = Arc::clone(&driver.ledger);
    let Some(active) = driver.generation.as_mut() else {
        unreachable!("the active engine runs")
    };
    active.reader = Some(thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        let last = EngineMessage::NavigationCommitted {
            tab: 1,
            url: LAST.into(),
        };
        locked(&ledger).received(EngineEpoch::FIRST, &last);
    }));
    driver.feed(SupervisorInput::Exited {
        epoch: EngineEpoch::FIRST,
    });
    driver.feed(SupervisorInput::Tick);
    let mut events = Vec::new();
    client.poll_events(&mut events, 16);
    let started: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.value {
            EngineEvent::Started { pages, .. } => Some((event.epoch, pages.clone())),
            _ => None,
        })
        .collect();
    let [(epoch, pages)] = &started[..] else {
        unreachable!("one replacement starts: {events:?}")
    };
    assert_eq!(*epoch, EngineEpoch(3));
    let urls: Vec<_> = pages.iter().map(|page| (page.tab, &*page.url)).collect();
    assert_eq!(urls, [(1, LAST)]);
    driver.feed(SupervisorInput::Shutdown);
    driver.feed(SupervisorInput::Exited { epoch: *epoch });
}
