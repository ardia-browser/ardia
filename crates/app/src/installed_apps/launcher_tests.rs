use super::*;
use crate::platform::private_bus::PrivateBus;
use futures_lite::StreamExt;
use serde_json::json;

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

#[test]
fn launcher_badges_publish_a_typed_update_and_clear_on_the_same_bus() {
    let bus = PrivateBus::start();
    async_io::block_on(async {
        let connect = || {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .build()
        };
        let sender = connect().await.unwrap();
        let receiver = connect().await.unwrap();
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.canonical.Unity.LauncherEntry")
            .unwrap()
            .member("Update")
            .unwrap()
            .build();
        let mut signals = zbus::MessageStream::for_match_rule(rule, &receiver, None)
            .await
            .unwrap();
        let launcher = Launcher::default();
        launcher.0.lock().bus = Some(sender);
        let settings = Settings {
            show_unread_counts: true,
            ..Settings::default()
        };
        for count in [7_i64, 0] {
            {
                let mut badges = launcher.0.lock();
                badges.note(&json!({"window":2,"desktop":MAIL,"origin":"https://mail.example/","count":count}));
                badges.refresh(&settings);
            }
            launcher
                .clone()
                .publish(crate::clock::Clock::default())
                .await;
            assert!(launcher.0.lock().next().is_none());
            let signal = futures_lite::future::or(signals.next(), async {
                let _ = crate::clock::Clock::default()
                    .sleep("test-launcher-badge", Duration::from_secs(5))
                    .await;
                None
            })
            .await
            .expect("the private bus receives the launcher update")
            .unwrap();
            let body = signal.body();
            let (uri, properties): (String, HashMap<String, zbus::zvariant::OwnedValue>) =
                body.deserialize().unwrap();
            assert_eq!(uri, format!("application://{MAIL}"));
            assert_eq!(properties.len(), 2);
            assert_eq!(i64::try_from(&properties["count"]).unwrap(), count);
            assert_eq!(
                bool::try_from(&properties["count-visible"]).unwrap(),
                count != 0
            );
        }
    });
}
