use engine::EngineEvent;

use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn quit_cancel_in_flight(&self) -> bool {
        self.events_ahead
            .lock()
            .iter()
            .any(|event| matches!(event, EngineEvent::QuitCancelled))
            || self
                .feed
                .quit_cancellations_in_flight()
                .is_some_and(|(_, queued)| queued > 0)
    }

    pub(crate) fn event_in_flight(&self, event: &EngineEvent) -> bool {
        self.events_ahead.lock().contains(event) || self.feed.is_queued(event)
    }
}

pub(super) fn touches_the_ledger(event: &EngineEvent) -> bool {
    event.prompt().is_some()
        || matches!(
            event,
            EngineEvent::QuitCancelled
                | EngineEvent::WillShutDown
                | EngineEvent::PageQuestionShown {
                    before_unload: true,
                    ..
                }
                | EngineEvent::DiscardedChanged {
                    discarded: false,
                    ..
                }
        )
        || matches!(event, EngineEvent::MenuCommand { command, .. } if command == "terminateUnanswered")
}
