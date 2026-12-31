use super::*;
use crate::platform::private_bus::PrivateBus;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const MAIL: &str = "ardia-abcdefghijklmnopqrstuvwxyzabcdef-Profile_1.desktop";

#[test]
fn launcher_badges_follow_each_window_and_site_in_every_order() {
    let mut settings = Settings::default();
    for first in 0..4 {
        for second in 0..4 {
            for flags in 0..8 {
                let mut badges = Badges::default();
                settings.show_unread_counts = flags & 1 != 0;
                settings.unread_hidden_sites = if flags & 2 != 0 {
                    vec!["mail.example".into()]
                } else {
                    Vec::new()
                };
                for (window, count) in [(1, first), (2, second)] {
                    badges.note(&json!({"window":window, "desktop":MAIL,"origin":"https://mail.example/","count":0,"title":format!("({count}) Inbox")}));
                }
                let visible = flags & 3 == 1;
                let closing = if flags & 4 == 0 { 1 } else { 2 };
                for (remove, expected) in [
                    (0, first.max(second)),
                    (closing, if closing == 1 { second } else { first }),
                    (3 - closing, 0),
                ] {
                    badges.note(&json!({"window":remove}));
                    badges.refresh(&settings);
                    assert_eq!(
                        badges.wanted.get(MAIL).copied().unwrap_or(0),
                        if visible { expected } else { 0 }
                    );
                }
            }
        }
    }
}

#[test]
fn launcher_badges_prefer_api_counts_and_never_forward_title_text() {
    let mut badges = Badges::default();
    let settings = Settings {
        show_unread_counts: true,
        ..Settings::default()
    };
    for (count, title, expected) in [
        (7, "(21) Mail", 7),
        (0, "(21) Mail", 21),
        (0, "(456) Mail", 99),
        (0, "Mail", 0),
    ] {
        badges.note(&json!({"window":2,"desktop":MAIL,"origin":"https://mail.example/","count":count,"title":title}));
        badges.refresh(&settings);
        assert_eq!(badges.wanted.get(MAIL).copied().unwrap_or(0), expected);
    }
    for desktop in ["../other.desktop", "x.desktop?arg", "wrong", "x\0.desktop"] {
        badges.note(&json!({"window":1,"desktop":desktop,"origin":"https://mail.example/","count":1,"title":""}));
        badges.refresh(&settings);
        assert!(badges.wanted.is_empty());
    }
}

fn shown() -> Settings {
    Settings {
        show_unread_counts: true,
        ..Settings::default()
    }
}

fn want(launcher: &Launcher, count: i64) {
    let mut badges = launcher.0.lock();
    badges.note(&json!({"window":2,"desktop":MAIL,"origin":"https://mail.example/","count":count}));
    badges.refresh(&shown());
}

async fn connect(bus: &PrivateBus) -> Connection {
    zbus::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .await
        .unwrap()
}

struct Updates(MessageStream);

impl Updates {
    async fn on(bus: &Connection) -> Self {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.canonical.Unity.LauncherEntry")
            .unwrap()
            .member("Update")
            .unwrap()
            .build();
        Self(
            MessageStream::for_match_rule(rule, bus, None)
                .await
                .unwrap(),
        )
    }

    async fn next(&mut self) -> i64 {
        let signal = within(&Clock::default(), self.0.next())
            .await
            .flatten()
            .expect("the private bus receives the launcher update")
            .unwrap();
        let body = signal.body();
        let (uri, properties): (String, HashMap<String, zbus::zvariant::OwnedValue>) =
            body.deserialize().unwrap();
        assert_eq!(uri, format!("application://{MAIL}"));
        assert_eq!(properties.len(), 2);
        let count = i64::try_from(&properties["count"]).unwrap();
        assert_eq!(
            bool::try_from(&properties["count-visible"]).unwrap(),
            count != 0
        );
        count
    }
}

async fn reaches(launcher: &Launcher, state: impl Fn(&Badges) -> bool) {
    while !state(&launcher.0.lock()) {
        futures_lite::future::yield_now().await;
    }
}

fn resting(badges: &Badges) -> bool {
    badges.bus.is_some()
}

struct Held(Clock, Arc<AtomicU64>);

impl Held {
    fn new() -> Self {
        let (clock, passed) = (Clock::default(), Arc::new(AtomicU64::new(0)));
        let (start, reading) = (Instant::now(), passed.clone());
        clock.set(move || start + Duration::from_millis(reading.load(Ordering::Relaxed)));
        Self(clock, passed)
    }

    fn pass(&self, time: Duration) {
        self.1.fetch_add(time.as_millis() as u64, Ordering::Relaxed);
        self.0.moved();
    }
}

#[test]
fn launcher_badges_publish_a_typed_update_and_clear_on_the_same_bus() {
    let bus = PrivateBus::start();
    async_io::block_on(async {
        let receiver = connect(&bus).await;
        let mut updates = Updates::on(&receiver).await;
        let launcher = Launcher::default();
        launcher.0.lock().bus = Some(connect(&bus).await);
        for count in [7, 0] {
            want(&launcher, count);
            launcher
                .clone()
                .publish(Clock::default(), Weak::new())
                .await;
            assert!(launcher.0.lock().pending().is_empty());
            assert_eq!(updates.next().await, count);
        }
    });
}

#[test]
fn a_page_that_keeps_changing_its_count_sends_one_update_per_gap() {
    let bus = PrivateBus::start();
    async_io::block_on(async {
        let receiver = connect(&bus).await;
        let mut updates = Updates::on(&receiver).await;
        let launcher = Launcher::default();
        launcher.0.lock().bus = Some(connect(&bus).await);
        let clock = Held::new();
        want(&launcher, 1);
        let page = async {
            assert_eq!(updates.next().await, 1);
            for last in [40, 80] {
                reaches(&launcher, resting).await;
                for count in last - 30..=last {
                    want(&launcher, count);
                    futures_lite::future::yield_now().await;
                }
                clock.pass(SEND_GAP);
                assert_eq!(updates.next().await, last, "the counts between are skipped");
            }
            reaches(&launcher, resting).await;
            clock.pass(SEND_GAP);
        };
        let publish = launcher.clone().publish(clock.0.clone(), Weak::new());
        futures::future::join(publish, page).await;
        assert!(!launcher.0.lock().sending);
    });
}

#[test]
fn a_failed_send_is_tried_again_without_another_page_event() {
    let bus = PrivateBus::start();
    async_io::block_on(async {
        let receiver = connect(&bus).await;
        let mut updates = Updates::on(&receiver).await;
        let launcher = Launcher::default();
        launcher.0.lock().address = Some("unix:path=/nonexistent/ardia-launcher".into());
        want(&launcher, 7);
        let clock = Held::new();
        let recovers = async {
            reaches(&launcher, |badges| badges.failures == 1).await;
            launcher.0.lock().address = Some(bus.address.clone());
            clock.pass(Duration::from_secs(1));
            assert_eq!(updates.next().await, 7);
            reaches(&launcher, resting).await;
            assert_eq!(launcher.0.lock().failures, 0);
            clock.pass(SEND_GAP);
        };
        let publish = launcher.clone().publish(clock.0.clone(), Weak::new());
        futures::future::join(publish, recovers).await;
        assert!(launcher.0.lock().pending().is_empty());
    });
}

#[test]
fn a_bus_that_never_answers_is_left_alone_after_the_last_try() {
    let launcher = Launcher::default();
    launcher.0.lock().address = Some("unix:path=/nonexistent/ardia-launcher".into());
    want(&launcher, 7);
    launcher.0.lock().sending = true;
    let clock = Clock::default();
    let (start, reads) = (Instant::now(), AtomicU64::new(0));
    clock.set(move || start + Duration::from_secs(60 * reads.fetch_add(1, Ordering::Relaxed)));
    async_io::block_on(launcher.clone().publish(clock, Weak::new()));
    let badges = launcher.0.lock();
    assert!(!badges.sending, "nothing keeps waking the app");
    assert_eq!(badges.pending(), [(MAIL.to_owned(), 7)]);
}

#[test]
fn a_dock_that_starts_again_is_sent_the_counts_once_more() {
    let bus = PrivateBus::start();
    async_io::block_on(async {
        let receiver = connect(&bus).await;
        let mut updates = Updates::on(&receiver).await;
        let sender = connect(&bus).await;
        let starts = dock_starts(&sender).await.unwrap();
        let launcher = Launcher::default();
        launcher.0.lock().bus = Some(sender);
        want(&launcher, 7);
        let publish = || launcher.clone().publish(Clock::default(), Weak::new());
        publish().await;
        assert_eq!(updates.next().await, 7);
        assert!(launcher.0.lock().pending().is_empty());
        let dock = connect(&bus).await;
        dock.request_name(DOCK).await.unwrap();
        launcher.clone().follow_dock(starts, |_| false).await;
        assert_eq!(launcher.0.lock().pending(), [(MAIL.to_owned(), 7)]);
        want(&launcher, 0);
        assert_eq!(
            launcher.0.lock().pending(),
            [(MAIL.to_owned(), 0)],
            "the new dock may have read the old count"
        );
        publish().await;
        assert_eq!(updates.next().await, 0);
        assert!(launcher.0.lock().sent.is_empty());
        want(&launcher, 7);
        publish().await;
        assert_eq!(updates.next().await, 7);
        let before = launcher.0.lock().dock_starts;
        launcher.0.lock().dock_starts += 1;
        for (sent, wanted) in [(7, 7), (0, 0)] {
            launcher.0.lock().note_sent(MAIL.into(), sent, before);
            want(&launcher, wanted);
            assert_eq!(
                launcher.0.lock().pending(),
                [(MAIL.to_owned(), wanted)],
                "a count sent before the restart doesn't count as shown"
            );
        }
    });
}
