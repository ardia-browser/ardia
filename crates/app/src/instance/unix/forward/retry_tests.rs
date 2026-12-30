use super::{RunningArdia, forward_links};
use crate::control_doorbell::{Outcome, refusal_line};
use crate::instance::LinkDelivery::{self, Opened, Pending, Written};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::{self, Cursor, ErrorKind, Write};

#[derive(Clone, Copy, Debug)]
enum Event {
    Open,
    Refuse,
    Busy,
    Full,
    ClosedFull,
    Disconnect,
    LostAnswer,
    Truncated,
}

use Event::*;

#[derive(Clone, Copy, Debug)]
enum Reconnect {
    Available,
    Expired,
    Gone,
}

struct Requests<'a> {
    ids: &'a RefCell<Vec<usize>>,
    events: [Event; 2],
}

impl Write for Requests<'_> {
    fn write(&mut self, frame: &[u8]) -> io::Result<usize> {
        let request: Value = serde_json::from_slice(frame).unwrap();
        let id = request["id"].as_u64().unwrap() as usize;
        self.ids.borrow_mut().push(id);
        match self.events[id] {
            Disconnect | ClosedFull => Err(ErrorKind::BrokenPipe.into()),
            _ => Ok(frame.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn connection(
    ids: &RefCell<Vec<usize>>,
    deliveries: [LinkDelivery; 2],
    events: [Event; 2],
) -> RunningArdia<Cursor<String>, Requests<'_>> {
    let mut replies = String::new();
    for (id, event) in events.into_iter().enumerate() {
        if deliveries[id] != Pending {
            continue;
        }
        let reply = match event {
            Open => json!({"id":id,"result":{"opened":true}}),
            Refuse => json!({"id":id,"error":{"code":"busy"}}),
            Busy => json!({"id":null,"error":{"code":"busy"}}),
            Full | ClosedFull => refusal_line(Outcome::Full),
            Disconnect | LostAnswer => break,
            Truncated => {
                replies.push_str(&refusal_line(Outcome::Full).to_string());
                break;
            }
        };
        replies.push_str(&format!("{reply}\n"));
    }
    RunningArdia {
        reader: Cursor::new(replies),
        writer: Requests { ids, events },
    }
}

#[test]
fn only_pending_links_can_cross_a_retry() {
    let events = [
        Open, Refuse, Busy, Full, ClosedFull, Disconnect, LostAnswer, Truncated,
    ];
    for a in [Pending, Written, Opened] {
        for b in [Pending, Written, Opened] {
            for first in events {
                for second in events {
                    for full in [false, true] {
                        for reconnect in [Reconnect::Available, Reconnect::Expired, Reconnect::Gone]
                        {
                            check([a, b], [first, second], full, reconnect);
                        }
                    }
                }
            }
        }
    }
}

fn check(
    start: [LinkDelivery; 2],
    events: [Event; 2],
    previously_full: bool,
    reconnect: Reconnect,
) {
    let mut expected = start;
    let mut requests = Vec::new();
    let mut full = previously_full;
    let mut retry = false;
    let first = start.iter().position(|state| *state == Pending);
    if previously_full && let Some(id) = first {
        requests.push(id);
    }
    for (id, event) in events.into_iter().enumerate() {
        if expected[id] != Pending {
            continue;
        }
        requests.push(id);
        match event {
            Open => expected[id] = Opened,
            Refuse => expected[id] = Written,
            LostAnswer | Truncated => {
                expected[id] = Written;
                break;
            }
            Full | Busy | ClosedFull => {
                full = true;
                retry = true;
                break;
            }
            Disconnect => {
                retry = !expected.contains(&Opened);
                break;
            }
        }
    }
    let pending = expected;
    let error = match reconnect {
        Reconnect::Expired if retry && full => Some(ErrorKind::ResourceBusy),
        Reconnect::Gone if retry && expected == [Pending; 2] => Some(ErrorKind::ConnectionRefused),
        Reconnect::Available if retry => {
            for (id, delivery) in expected.iter_mut().enumerate() {
                if *delivery == Pending {
                    requests.push(id);
                    *delivery = Opened;
                }
            }
            None
        }
        _ => None,
    };

    let ids = RefCell::new(Vec::new());
    let mut deliveries = start;
    let mut prelude = previously_full;
    let mut retried = false;
    let initial = if prelude { [Full; 2] } else { events };
    let result = forward_links(
        &["https://a.test/".into(), "https://b.test/".into()],
        &mut deliveries,
        Default::default(),
        connection(&ids, start, initial),
        || {
            if std::mem::take(&mut prelude) {
                return Ok(Some(connection(&ids, start, events)));
            }
            assert!(!retried);
            retried = true;
            match reconnect {
                Reconnect::Available => Ok(Some(connection(&ids, pending, [Open; 2]))),
                Reconnect::Expired => Ok(None),
                Reconnect::Gone => Err(ErrorKind::ConnectionRefused.into()),
            }
        },
    );
    assert_eq!(
        (
            ids.into_inner(),
            deliveries,
            retried,
            result.err().map(|e| e.kind())
        ),
        (requests, expected, retry, error),
        "{start:?} {events:?} previously_full={previously_full} {reconnect:?}",
    );
}
