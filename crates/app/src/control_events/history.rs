use super::*;
use crate::history_sync::{EngineDeletions, event_profile_folder, owners_of};

fn removal(state: &BrowserState, event: &engine::ServiceEvent) -> Option<Value> {
    if event.off_the_record {
        return None;
    }
    let EngineDeletions { all, ranges, urls } = EngineDeletions::of(event)?;
    let owners = owners_of(state, event_profile_folder(event));
    if owners.is_empty() {
        return None;
    }
    Some(json!({
        "profiles": owners.iter().map(|profile| profile.as_str()).collect::<Vec<_>>(),
        "all": all,
        "ranges": ranges
            .iter()
            .map(|(since, before)| json!({ "since": since, "before": before }))
            .collect::<Vec<_>>(),
        "urls": urls.into_iter().map(shown_url).collect::<Vec<_>>(),
    }))
}

impl AppCoordinator {
    pub(crate) fn note_history_removed(&self, event: &engine::ServiceEvent) {
        if !wanted("history.removed") {
            return;
        }
        if let Some(data) = removal(&self.store().snapshot(), event) {
            emit("history.removed", data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Lines, wait_for};
    use super::*;
    use crate::history_sync::RunningRangeClear;
    use engine::{BrowserEngine, EngineEvent, MockBrowserEngine, ServiceEvent};
    use state::ids::IdGen;

    fn changed(changes: Value) -> ServiceEvent {
        ServiceEvent {
            topic: "history.changed".into(),
            profile: Some("Default".into()),
            off_the_record: false,
            payload: json!({ "changes": changes }),
        }
    }

    fn state() -> Arc<BrowserState> {
        crate::test_fixtures::fresh_store(IdGen::with_launch("history-removed")).snapshot()
    }

    #[test]
    fn a_removal_names_each_page_once_and_every_range() {
        let state = state();
        let removed = removal(
            &state,
            &changed(json!([
                { "kind": "modified", "rows": [{ "u": "https://kept.test/" }] },
                { "kind": "deleted", "all": false, "urls": ["https://a.test/?q=1", "https://b.test/"] },
                { "kind": "deleted", "all": false, "urls": ["https://b.test/", "ardia://settings?pane=sync", null] },
                { "kind": "deleted", "since": 10.5, "before": 20.0 },
                { "kind": "deleted", "since": 30.0 }
            ])),
        );
        assert_eq!(
            removed,
            Some(json!({
                "profiles": [state.profile_order[0].as_str()],
                "all": false,
                "ranges": [{ "since": 10, "before": 20 }, { "since": 30, "before": null }],
                "urls": ["https://a.test/?q=1", "https://b.test/", "ardia://settings"]
            }))
        );
        let wiped = removal(
            &state,
            &changed(json!([{ "kind": "deleted", "all": true }])),
        )
        .expect("a wipe is a removal");
        assert_eq!(wiped["all"], true);
    }

    #[test]
    fn visits_private_windows_and_unknown_profiles_say_nothing() {
        let state = state();
        let page = json!([{ "kind": "deleted", "urls": ["https://a.test/"] }]);
        for quiet in [
            json!([{ "kind": "visit", "u": "https://a.test/" }]),
            json!([{ "kind": "deleted", "all": false, "urls": [] }]),
        ] {
            assert_eq!(removal(&state, &changed(quiet)), None);
        }
        let private = ServiceEvent {
            off_the_record: true,
            ..changed(page.clone())
        };
        assert_eq!(removal(&state, &private), None);
        let stranger = ServiceEvent {
            profile: Some("Profile 9".into()),
            ..changed(page)
        };
        assert_eq!(removal(&state, &stranger), None);
    }

    #[test]
    fn engine_deletions_reach_only_the_programs_that_asked() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let engine = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(
            Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
                "history-event",
            ))),
            engine.clone() as Arc<dyn BrowserEngine>,
            Default::default(),
        );
        app.set_waker(|| {});
        app.start();
        let listen = |connection: u64, params: Value| {
            let buffer = Arc::new(Mutex::new(Vec::new()));
            let writer: Writer = Arc::new(Mutex::new(Box::new(Lines(buffer.clone()))));
            connected(connection, writer);
            app.control_subscribe(connection, &params)
                .expect("subscribed");
            buffer
        };
        let short = listen(7_200_001, json!({ "events": ["*"] }));
        let full = listen(
            7_200_002,
            json!({ "events": ["history.removed"], "fullUrls": true }),
        );
        let other = listen(7_200_003, json!({ "events": ["tab.opened"] }));
        let report = |changes| engine.emit(EngineEvent::Service(changed(changes)));
        let received = |buffer: &Arc<Mutex<Vec<u8>>>, count: usize| {
            let removals = |lines: &[Value]| -> Vec<Value> {
                lines
                    .iter()
                    .filter(|line| line["event"] == "history.removed")
                    .map(|line| line["data"].clone())
                    .collect()
            };
            removals(&wait_for(buffer, &app, |lines| {
                removals(lines).len() >= count
            }))
        };

        report(json!([{ "kind": "deleted", "urls": ["https://a.test/page?q=secret#part"] }]));
        assert_eq!(
            received(&short, 1)[0]["urls"],
            json!(["https://a.test/page"])
        );
        assert_eq!(
            received(&full, 1)[0]["urls"],
            json!(["https://a.test/page?q=secret#part"])
        );

        let state = app.store().snapshot();
        let profile = state.profile_order[0].clone();
        RunningRangeClear::begin(&app, &state.engine_profile(&profile), (10, 20)).answered(false);
        app.forget_visits_between(&profile, Some(10), 20);
        report(json!([{ "kind": "deleted", "since": 10.0 }]));
        let removals = received(&full, 2);
        assert_eq!(removals.len(), 2);
        assert_eq!(
            removals[1]["ranges"],
            json!([{ "since": 10, "before": null }])
        );

        assert!(other.lock().is_empty());
        for connection in 7_200_001..=7_200_003 {
            closed(connection);
        }
    }
}
