use std::sync::Arc;

use ardia_mobile_store::history::{Transition, VisitInput};
use ardia_mobile_store::{OpenRequest, SettingKey, SettingValue, TabAction, TabOrigin};
use parking_lot::Mutex;

use super::*;

fn config(dir: &Path, group: Option<&Path>) -> CoreConfig {
    CoreConfig {
        data_dir: dir.join("Core").to_string_lossy().into_owned(),
        app_group_dir: group.map(|g| g.to_string_lossy().into_owned()),
        legacy_expo_db: None,
        worker_threads: 1,
        check_integrity: true,
    }
}

fn open_request(url: &str) -> TabAction {
    TabAction::Open {
        request: OpenRequest::new(url, TabOrigin::Typed),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tabs_change_in_memory_and_announce_it() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let events = core.events();
    let change = core
        .tabs()
        .apply(open_request("https://a.example/"), 10)
        .unwrap();
    let opened = change.opened.unwrap();
    assert_eq!(change.selected_id.as_deref(), Some(opened.id.as_str()));
    assert_eq!(core.tabs().snapshot().open.len(), 1);
    assert_eq!(
        events.next().await,
        Some(CoreEvent::TabsChanged {
            revision: change.revision
        })
    );
    core.close().await.unwrap();
    assert_eq!(events.next().await, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_stream_ends_and_a_cancelled_token_stops_work() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let events = core.events();
    let waiting = {
        let events = Arc::clone(&events);
        tokio::spawn(async move { events.next().await })
    };
    events.close();
    assert_eq!(waiting.await.unwrap(), None);
    let token = CancelToken::new();
    token.cancel();
    let refused = core
        .history()
        .page(None, String::new(), 10, Some(Arc::clone(&token)))
        .await;
    assert_eq!(refused, Err(CoreError::Cancelled));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_omnibox_finds_open_tabs_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    core.tabs()
        .apply(open_request("https://rust-lang.org/"), 1)
        .unwrap();
    core.history()
        .record_visit(VisitInput {
            url: "https://docs.rs/tokio".into(),
            title: "tokio docs".into(),
            transition: Transition::Typed,
            space_id: None,
            visited_ms: 5,
            is_private: false,
        })
        .await
        .unwrap();
    let omnibox = core.omnibox();
    let options = SuggestOptions {
        limit: 8,
        now_ms: 10,
        current_tab_id: None,
        current_url: None,
        prevent_inline: true,
        remote: RemoteSuggestions {
            queries: Vec::new(),
            sites: Vec::new(),
        },
    };
    let found = omnibox
        .suggest("docs".into(), options.clone(), None)
        .await
        .unwrap();
    assert!(found.items.iter().any(
        |item| matches!(item, Suggestion::Page { url, .. } if url.starts_with("https://docs.rs"))
    ));
    let tab = omnibox
        .suggest("rust-lang".into(), options, None)
        .await
        .unwrap();
    assert!(tab.items.iter().any(|item| matches!(
        item,
        Suggestion::Page {
            tab_id: Some(_),
            ..
        }
    )));
    assert_eq!(
        omnibox.classify("example.com".into()),
        InputKind::Url {
            url: "https://example.com".into()
        }
    );
    assert!(omnibox.resolve("hello world".into()).contains("hello"));
    assert_eq!(
        omnibox.parse_remote(vec![b'['; 300 * 1024]).queries.len(),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_outbox_opens_shared_pages_once() {
    let dir = tempfile::tempdir().unwrap();
    let group = tempfile::tempdir().unwrap();
    let group_text = group.path().to_string_lossy().into_owned();
    assert!(
        outbox_enqueue(
            group_text.clone(),
            OutboxAction::Open {
                url: "javascript:alert(1)".into()
            },
            ardia_mobile_store::now_ms()
        )
        .is_err()
    );
    outbox_enqueue(
        group_text.clone(),
        OutboxAction::AddTab {
            url: "https://shared.example/".into(),
            title: "Shared".into(),
            space_id: None,
        },
        ardia_mobile_store::now_ms(),
    )
    .unwrap();
    let core = Core::open(config(dir.path(), Some(group.path())))
        .await
        .unwrap();
    let report = core.ingest_outbox().await.unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(core.tabs().snapshot().open.len(), 1);
    assert_eq!(core.ingest_outbox().await.unwrap().applied, 0);
    assert_eq!(core.tabs().snapshot().open.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_round_trip_and_reject_bad_values() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let settings = core.settings();
    assert_eq!(
        settings.get(SettingKey::AutoArchiveInterval),
        SettingValue::Text("never".into())
    );
    settings
        .set(
            SettingKey::SwipeNavigation,
            SettingValue::Text("anywhere".into()),
        )
        .unwrap();
    assert!(
        settings
            .set(
                SettingKey::SwipeNavigation,
                SettingValue::Text("sideways".into())
            )
            .is_err()
    );
    let entry = settings
        .all()
        .into_iter()
        .find(|entry| entry.key == SettingKey::SwipeNavigation)
        .unwrap();
    assert!(entry.is_explicit);
    assert_eq!(entry.name, "browsing.swipeNavigation");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relative_or_parent_data_dir_is_refused() {
    let mut bad = config(Path::new("/tmp"), None);
    bad.data_dir = "relative/dir".into();
    assert!(matches!(
        Core::open(bad).await,
        Err(CoreError::InvalidInput { .. })
    ));
    let mut parent = config(Path::new("/tmp"), None);
    parent.data_dir = "/tmp/../etc".into();
    assert!(matches!(
        Core::open(parent).await,
        Err(CoreError::InvalidInput { .. })
    ));
}

#[test]
fn external_urls_are_gated_without_leaking_them_in_errors() {
    let refused = validate_external_url(
        "javascript:alert(document.cookie)".into(),
        UrlSource::DeepLinkUnsigned,
    )
    .unwrap_err();
    assert_eq!(
        refused,
        CoreError::InvalidInput {
            field: "url".into(),
            reason: InvalidReason::BlockedScheme
        }
    );
    assert!(!format!("{refused} {refused:?}").contains("cookie"));
    let ok =
        validate_external_url("https://example.com/a".into(), UrlSource::ShareExtension).unwrap();
    assert!(ok.from_another_app);
    assert!(display_url("https://xn--80ak6aa92e.com/".into()).host_is_lookalike);
}

#[test]
fn a_recovery_phrase_is_checked_word_by_word() {
    let entropy = phrase::generate_entropy().unwrap();
    let words: Vec<String> = phrase::words(&entropy)
        .iter()
        .map(|w| (*w).to_owned())
        .collect();
    let check = phrase_check(words.clone());
    assert!(check.is_valid);
    assert_eq!(check.word_count, 24);
    let mut wrong = words;
    wrong[3] = "zzzzqq".into();
    let check = phrase_check(wrong);
    assert!(!check.is_valid);
    assert_eq!(check.unknown_word_indexes, vec![3]);
}

struct Recorder(Mutex<Vec<(LogLevel, String)>>);

impl CoreLogger for Recorder {
    fn log(&self, level: LogLevel, code: String, _count: Option<i64>) {
        self.0.lock().push((level, code));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_logger_gets_codes_at_or_above_its_level() {
    let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
    set_logger(recorder.clone(), LogLevel::Info);
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    core.close().await.unwrap();
    clear_logger();
    let seen = recorder.0.lock().clone();
    assert!(seen.iter().any(|(_, code)| code == "core.open"));
    assert!(seen.iter().all(|(_, code)| !code.contains('/')));
}
