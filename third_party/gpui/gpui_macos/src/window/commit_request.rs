#[derive(Debug, Default)]
pub(super) struct CommitRequest {
    require_presentation: bool,
    pending: bool,
    observing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BeforeWaiting {
    Idle,
    Commit,
    AfterCallback,
}

impl CommitRequest {
    #[cfg(test)]
    pub(super) fn requested(&self) -> bool {
        self.require_presentation
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending
    }

    pub(super) fn hand_off_to_next_frame(&mut self) -> bool {
        let requested = self.take();
        if requested {
            self.require_next_frame();
        }
        requested
    }

    pub(super) fn require_next_frame(&mut self) {
        self.require_presentation = true;
    }

    pub(super) fn request(&mut self) -> bool {
        self.require_next_frame();
        self.display()
    }

    pub(super) fn display(&mut self) -> bool {
        self.pending = true;
        !std::mem::replace(&mut self.observing, true)
    }

    pub(super) fn take_for_layer(&mut self, acquisition_pending: bool) -> bool {
        !acquisition_pending && self.take()
    }

    pub(super) fn take(&mut self) -> bool {
        let requested = std::mem::take(&mut self.require_presentation);
        if std::mem::take(&mut self.pending) {
            self.observing = false;
        }
        requested
    }

    pub(super) fn before_waiting(&mut self, closed: bool) -> BeforeWaiting {
        if closed || !self.pending {
            self.observing = false;
            return BeforeWaiting::Idle;
        }
        if super::layout_writes::in_layout_or_display_callback() {
            return BeforeWaiting::AfterCallback;
        }
        self.observing = false;
        BeforeWaiting::Commit
    }

    pub(super) fn observer_failed(&mut self) -> bool {
        self.observing = false;
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unpark_without_a_drawable_waits_for_a_native_frame_without_forcing_a_commit() {
        let mut commit = CommitRequest::default();
        commit.require_next_frame();
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Idle);
        assert!(commit.take());
        assert!(!commit.take());
    }

    #[test]
    fn a_nested_run_loop_cannot_commit_during_layout_or_display() {
        use crate::window::layout_writes::{enter_display_callback, enter_layout_callback};

        let mut commit = CommitRequest::default();
        assert!(commit.request());
        let layout = enter_layout_callback();
        let display = enter_display_callback();
        assert_ne!(commit.before_waiting(false), BeforeWaiting::Commit);
        drop(display);
        assert_ne!(commit.before_waiting(false), BeforeWaiting::Commit);
        drop(layout);
        let display = enter_display_callback();
        assert_ne!(commit.before_waiting(false), BeforeWaiting::Commit);
        drop(display);
        assert!(!commit.request());
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Commit);
        assert!(commit.take());
    }

    #[test]
    fn display_notifications_coalesce_without_forcing_or_losing_a_requested_present() {
        let mut commit = CommitRequest::default();
        assert!(commit.display());
        assert!(!commit.display());
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Commit);
        assert!(!commit.take());
        assert!(commit.display());
        assert!(!commit.request());
        assert!(!commit.display());
        assert!(commit.take());
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Idle);
    }

    #[test]
    fn a_draw_after_a_native_frame_took_the_request_gets_its_own_commit() {
        let mut commit = CommitRequest::default();
        assert!(commit.request());
        assert!(commit.take());
        assert!(commit.request());
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Commit);
    }

    #[test]
    fn a_frame_that_did_not_present_puts_its_request_back() {
        let mut commit = CommitRequest::default();
        assert!(commit.request());
        assert!(commit.take());
        assert!(!commit.requested());
        assert!(
            commit.request(),
            "restoring the request schedules a commit again"
        );
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Commit);
    }

    #[test]
    fn nothing_commits_once_the_window_closes_or_nothing_was_asked() {
        let mut commit = CommitRequest::default();
        assert_eq!(commit.before_waiting(false), BeforeWaiting::Idle);
        assert!(commit.request());
        assert_eq!(commit.before_waiting(true), BeforeWaiting::Idle);
        assert!(commit.request());
        assert!(commit.observer_failed());
    }

    #[test]
    fn hand_off_to_next_frame_clears_pending_and_preserves_required_presentation() {
        let now = Instant::now();
        let mut commit = CommitRequest::default();
        assert!(commit.display());
        assert!(commit.is_pending());
        assert!(!commit.hand_off_to_next_frame());
        assert!(!commit.is_pending());
        assert!(!commit.requested());
        assert_eq!(commit.before_waiting(false, now), BeforeWaiting::Idle);

        assert!(commit.request());
        assert!(commit.is_pending());
        assert!(commit.hand_off_to_next_frame());
        assert!(!commit.is_pending());
        assert!(commit.requested());
        assert_eq!(commit.before_waiting(false, now), BeforeWaiting::Idle);
        assert!(commit.take());
    }
}
