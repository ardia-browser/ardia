pub(super) fn wants_raw_transaction_present(
    in_gesture: bool,
    pending_material_motion: bool,
    in_commit_frame: bool,
    fast_composition_transaction: bool,
) -> bool {
    in_gesture || pending_material_motion || in_commit_frame || fast_composition_transaction
}

pub(super) fn should_clear_chrome_transaction_after_draw(
    chrome_transaction: bool,
    drew: bool,
    has_deferred_delivery: bool,
) -> bool {
    chrome_transaction && (!drew || has_deferred_delivery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum ChromeSurfaceState {
        None,
        Bound,
        Leaving,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    struct WindowTxState {
        idle_detached: bool,
        link_attached: bool,
        in_gesture: bool,
        pending_material_motion: bool,
        in_commit_frame: bool,
        fast_composition_transaction: bool,
        presents_with_transaction: bool,
        chrome_transaction: bool,
        chrome_surfaces: ChromeSurfaceState,
        deferred_present_pending: bool,
        deferred_binds_chrome: bool,
        renewal_pending: bool,
        live_resize: bool,
    }

    impl WindowTxState {
        fn initial() -> Self {
            Self {
                idle_detached: true,
                link_attached: false,
                in_gesture: false,
                pending_material_motion: false,
                in_commit_frame: false,
                fast_composition_transaction: false,
                presents_with_transaction: false,
                chrome_transaction: false,
                chrome_surfaces: ChromeSurfaceState::None,
                deferred_present_pending: false,
                deferred_binds_chrome: false,
                renewal_pending: false,
                live_resize: false,
            }
        }

        fn uses_chrome_surfaces(self) -> bool {
            self.chrome_transaction || self.chrome_surfaces == ChromeSurfaceState::Bound
        }

        fn chrome_surfaces_bound(self) -> bool {
            self.chrome_surfaces == ChromeSurfaceState::Bound
        }

        fn presents_in_transaction(self) -> bool {
            self.presents_with_transaction
                || self.chrome_transaction
                || self.renewal_pending
                || self.chrome_surfaces != ChromeSurfaceState::None
        }

        fn transient_transaction(self) -> bool {
            self.presents_with_transaction
                || self.chrome_transaction
                || self.renewal_pending
                || self.chrome_surfaces == ChromeSurfaceState::Leaving
        }

        fn idle_transaction_stuck(self) -> bool {
            self.idle_detached
                && (self.transient_transaction()
                    || (self.presents_in_transaction() && !self.chrome_surfaces_bound()))
        }

        fn clear_idle_transaction(&mut self) {
            self.chrome_transaction = false;
            if !wants_raw_transaction_present(
                self.in_gesture,
                self.pending_material_motion,
                self.in_commit_frame,
                self.fast_composition_transaction,
            ) {
                self.presents_with_transaction = false;
            }
        }

        fn draw_scene(
            &mut self,
            material_changes: bool,
            has_chrome: bool,
            link_callback: bool,
            early_return: bool,
            defers_present: bool,
        ) {
            let material_changes = material_changes || self.live_resize;
            let chrome_tx = material_changes && has_chrome;
            self.chrome_transaction = chrome_tx;
            if self.in_commit_frame && !material_changes && self.presents_with_transaction {
                self.presents_with_transaction = false;
            }
            let presents_material_changes = !self.presents_with_transaction
                && material_changes
                && !(link_callback && self.uses_chrome_surfaces());
            let onset = presents_material_changes && link_callback;
            if presents_material_changes {
                if !onset && self.link_attached {
                    self.link_attached = false;
                }
                self.pending_material_motion = onset;
                self.presents_with_transaction = true;
            }
            if early_return {
                self.chrome_transaction = false;
                if presents_material_changes && !onset {
                    self.presents_with_transaction = false;
                }
                return;
            }
            let uses_chrome = self.uses_chrome_surfaces();
            if defers_present && (self.presents_in_transaction()) {
                self.deferred_present_pending = true;
                self.deferred_binds_chrome = uses_chrome;
            } else {
                if uses_chrome {
                    self.chrome_surfaces = ChromeSurfaceState::Bound;
                } else if self.chrome_surfaces == ChromeSurfaceState::Leaving {
                    self.chrome_surfaces = ChromeSurfaceState::None;
                }
                self.renewal_pending = false;
            }
            if should_clear_chrome_transaction_after_draw(chrome_tx, true, true) {
                self.chrome_transaction = false;
            }
            if presents_material_changes && !onset {
                self.presents_with_transaction = false;
            }
        }

        fn present_ready(&mut self, exit_during_layout: bool) {
            if !self.deferred_present_pending {
                return;
            }
            self.deferred_present_pending = false;
            self.presents_with_transaction = true;
            if self.deferred_binds_chrome {
                self.chrome_surfaces = ChromeSurfaceState::Bound;
            } else if self.chrome_surfaces == ChromeSurfaceState::Leaving {
                self.chrome_surfaces = ChromeSurfaceState::None;
            }
            self.deferred_binds_chrome = false;
            self.renewal_pending = false;
            if exit_during_layout {
                self.exit_gesture_mode();
                self.stop_display_link();
            }
            self.presents_with_transaction = wants_raw_transaction_present(
                self.in_gesture,
                self.pending_material_motion,
                self.in_commit_frame,
                self.fast_composition_transaction,
            );
        }

        fn enter_gesture(&mut self) {
            self.stop_display_link();
            self.in_gesture = true;
            self.idle_detached = false;
            self.presents_with_transaction = true;
        }

        fn exit_gesture_mode(&mut self) {
            if self.in_gesture {
                self.in_gesture = false;
                self.presents_with_transaction = false;
            }
            self.chrome_transaction = false;
        }

        fn stop_display_link(&mut self) {
            if std::mem::take(&mut self.pending_material_motion) && !self.in_gesture {
                self.presents_with_transaction = false;
            }
            self.link_attached = false;
        }

        fn attach_display_link(&mut self) {
            self.in_gesture = false;
            self.pending_material_motion = false;
            self.presents_with_transaction = false;
            self.chrome_transaction = false;
            self.link_attached = true;
            self.idle_detached = false;
        }

        fn gesture_tick_exit(&mut self, has_work: bool) {
            if !self.in_gesture {
                return;
            }
            self.in_gesture = false;
            self.presents_with_transaction = false;
            self.clear_idle_transaction();
            if has_work || self.live_resize {
                self.attach_display_link();
            } else {
                self.idle_detached = true;
            }
        }

        fn present_resize(&mut self, has_chrome: bool) {
            self.live_resize = true;
            self.pending_material_motion = false;
            self.enter_gesture();
            self.draw_scene(true, has_chrome, false, false, true);
        }

        fn begin_commit_frame(&mut self) {
            if self.in_gesture || self.in_commit_frame {
                return;
            }
            self.in_commit_frame = true;
            self.presents_with_transaction = true;
            self.stop_display_link();
        }

        fn end_commit_frame(&mut self) {
            if !self.in_commit_frame {
                return;
            }
            self.in_commit_frame = false;
            self.clear_idle_transaction();
        }

        fn set_fast_composition_transaction(&mut self, enabled: bool) {
            self.fast_composition_transaction = enabled;
            if enabled {
                self.presents_with_transaction = true;
            } else {
                self.clear_idle_transaction();
            }
        }

        fn commit_frame(
            &mut self,
            parked: bool,
            has_callback: bool,
            material_changes: bool,
            has_chrome: bool,
        ) {
            if std::mem::take(&mut self.pending_material_motion) {
                if !parked {
                    self.enter_gesture();
                    return;
                }
                self.clear_idle_transaction();
            }
            if self.in_gesture || self.in_commit_frame || !has_callback {
                return;
            }
            self.in_commit_frame = true;
            self.fast_composition_transaction = true;
            self.presents_with_transaction = true;
            self.stop_display_link();
            self.draw_scene(material_changes, has_chrome, false, false, false);
            self.in_commit_frame = false;
            self.fast_composition_transaction = false;
            self.presents_with_transaction = false;
            self.chrome_transaction = false;
        }

        fn detach_idle_link(&mut self) {
            if self.link_attached
                && !self.in_frame_or_motion()
                && !self.in_commit_frame
                && !self.in_gesture
            {
                self.idle_detached = true;
                self.stop_display_link();
                self.clear_idle_transaction();
            }
        }

        fn recover_frame_source(&mut self) {
            self.exit_gesture_mode();
            if self.chrome_surfaces == ChromeSurfaceState::Bound {
                self.chrome_surfaces = ChromeSurfaceState::Leaving;
            }
            self.idle_detached = true;
            self.stop_display_link();
            self.clear_idle_transaction();
        }

        fn in_frame_or_motion(self) -> bool {
            self.pending_material_motion
        }

        fn settle_to_idle(mut self) -> Self {
            self.live_resize = false;
            if self.in_commit_frame {
                self.end_commit_frame();
            }
            if self.fast_composition_transaction {
                self.set_fast_composition_transaction(false);
            }
            if self.deferred_present_pending {
                self.present_ready(false);
            }
            if self.pending_material_motion {
                self.commit_frame(false, true, false, false);
            }
            if self.in_gesture {
                self.gesture_tick_exit(false);
            }
            if self.link_attached {
                self.detach_idle_link();
            }
            if self.chrome_surfaces == ChromeSurfaceState::Leaving || self.renewal_pending {
                self.draw_scene(false, false, false, false, false);
            }
            if self.deferred_present_pending {
                self.present_ready(false);
            }
            self.idle_detached = true;
            self
        }
    }

    #[test]
    fn exhaustive_transaction_state_machine_never_sticks_on_idle() {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        let mut saw_present_ready_in_commit_frame = false;
        let mut saw_present_ready_in_fast_composition = false;
        let start = WindowTxState::initial();
        visited.insert(start);
        queue.push_back(start);

        while let Some(state) = queue.pop_front() {
            assert_eq!(
                state.presents_in_transaction(),
                state.transient_transaction() || state.chrome_surfaces_bound()
            );

            let settled = state.settle_to_idle();
            assert!(!settled.presents_with_transaction, "{settled:?}");
            assert!(!settled.chrome_transaction, "{settled:?}");
            assert!(!settled.transient_transaction(), "{settled:?}");
            assert!(!settled.idle_transaction_stuck(), "{settled:?}");

            if settled.chrome_surfaces == ChromeSurfaceState::Bound {
                assert!(settled.presents_in_transaction());
                let mut leaked_raw = settled;
                leaked_raw.presents_with_transaction = true;
                assert!(leaked_raw.idle_transaction_stuck());

                let mut leaked_chrome = settled;
                leaked_chrome.chrome_transaction = true;
                assert!(leaked_chrome.idle_transaction_stuck());
            }

            let mut next_states = Vec::with_capacity(20);
            for material in [false, true] {
                for chrome in [false, true] {
                    for early in [false, true] {
                        for defers in [false, true] {
                            let mut next = state;
                            next.draw_scene(material, chrome, state.link_attached, early, defers);
                            next_states.push(next);
                        }
                    }
                }
            }
            for exit_during_layout in [false, true] {
                let mut next = state;
                next.present_ready(exit_during_layout);
                if state.deferred_present_pending {
                    let only_commit = state.in_commit_frame
                        && !state.fast_composition_transaction
                        && !state.in_gesture
                        && !state.pending_material_motion;
                    if only_commit {
                        assert!(next.presents_with_transaction, "{next:?}");
                        saw_present_ready_in_commit_frame = true;
                    }
                    let only_fast_composition = state.fast_composition_transaction
                        && !state.in_commit_frame
                        && !state.in_gesture
                        && !state.pending_material_motion;
                    if only_fast_composition {
                        assert!(next.presents_with_transaction, "{next:?}");
                        saw_present_ready_in_fast_composition = true;
                    }
                }
                next_states.push(next);
            }
            {
                let mut next = state;
                next.begin_commit_frame();
                next_states.push(next);
            }
            {
                let mut next = state;
                next.end_commit_frame();
                next_states.push(next);
            }
            for enabled in [false, true] {
                let mut next = state;
                next.set_fast_composition_transaction(enabled);
                next_states.push(next);
            }
            {
                let mut next = state;
                next.enter_gesture();
                next_states.push(next);
            }
            for has_work in [false, true] {
                let mut next = state;
                next.gesture_tick_exit(has_work);
                next_states.push(next);
            }
            for parked in [false, true] {
                for has_cb in [false, true] {
                    for material in [false, true] {
                        let mut next = state;
                        next.commit_frame(parked, has_cb, material, true);
                        next_states.push(next);
                    }
                }
            }
            {
                let mut next = state;
                next.attach_display_link();
                next_states.push(next);
            }
            {
                let mut next = state;
                next.detach_idle_link();
                next_states.push(next);
            }
            {
                let mut next = state;
                next.exit_gesture_mode();
                next.stop_display_link();
                next_states.push(next);
            }
            {
                let mut next = state;
                next.recover_frame_source();
                next_states.push(next);
            }
            {
                let mut next = state;
                next.renewal_pending = true;
                next_states.push(next);
            }
            for has_chrome in [false, true] {
                let mut next = state;
                next.present_resize(has_chrome);
                next_states.push(next);
            }
            if state.live_resize {
                let mut next = state;
                next.live_resize = false;
                next_states.push(next);
            }

            for next in next_states {
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }

        assert!(visited.len() > 40, "explored {} states", visited.len());
        assert!(saw_present_ready_in_commit_frame);
        assert!(saw_present_ready_in_fast_composition);
    }

    #[test]
    fn wants_raw_transaction_present_matches_full_truth_table() {
        let cases = [
            ((false, false, false, false), false),
            ((false, false, false, true), true),
            ((false, false, true, false), true),
            ((false, false, true, true), true),
            ((false, true, false, false), true),
            ((false, true, false, true), true),
            ((false, true, true, false), true),
            ((false, true, true, true), true),
            ((true, false, false, false), true),
            ((true, false, false, true), true),
            ((true, false, true, false), true),
            ((true, false, true, true), true),
            ((true, true, false, false), true),
            ((true, true, false, true), true),
            ((true, true, true, false), true),
            ((true, true, true, true), true),
        ];
        for (
            (in_gesture, pending_material_motion, in_commit_frame, fast_composition_transaction),
            expected,
        ) in cases
        {
            assert_eq!(
                wants_raw_transaction_present(
                    in_gesture,
                    pending_material_motion,
                    in_commit_frame,
                    fast_composition_transaction,
                ),
                expected,
                "in_gesture={in_gesture} pending_material_motion={pending_material_motion} in_commit_frame={in_commit_frame} fast_composition_transaction={fast_composition_transaction}",
            );
        }
    }

    #[test]
    fn present_ready_preserves_transaction_while_in_commit_frame() {
        for exit_during_layout in [false, true] {
            let mut state = WindowTxState::initial();
            state.begin_commit_frame();
            state.draw_scene(true, true, false, false, true);
            assert!(state.in_commit_frame);
            assert!(!state.in_gesture);
            assert!(!state.pending_material_motion);
            assert!(!state.fast_composition_transaction);
            assert!(state.deferred_present_pending);
            state.present_ready(exit_during_layout);
            assert!(!state.deferred_present_pending);
            assert!(state.presents_with_transaction);
            state.end_commit_frame();
            assert!(!state.in_commit_frame);
            assert!(!state.presents_with_transaction);
            assert!(!state.transient_transaction());
        }
    }

    #[test]
    fn present_ready_preserves_transaction_while_fast_composition_is_active() {
        for exit_during_layout in [false, true] {
            let mut state = WindowTxState::initial();
            state.set_fast_composition_transaction(true);
            state.draw_scene(true, true, false, false, true);
            assert!(state.fast_composition_transaction);
            assert!(!state.in_gesture);
            assert!(!state.pending_material_motion);
            assert!(!state.in_commit_frame);
            assert!(state.deferred_present_pending);
            state.present_ready(exit_during_layout);
            assert!(!state.deferred_present_pending);
            assert!(state.presents_with_transaction);
            state.set_fast_composition_transaction(false);
            assert!(!state.fast_composition_transaction);
            assert!(!state.presents_with_transaction);
            assert!(!state.transient_transaction());
        }
    }

    #[test]
    fn present_ready_never_resurrects_transaction_after_gesture_exits_during_layout() {
        let mut state = WindowTxState::initial();
        state.enter_gesture();
        state.draw_scene(true, true, false, false, true);
        assert!(state.deferred_present_pending);
        assert!(state.presents_with_transaction);
        state.present_ready(true);
        assert!(!state.in_gesture);
        assert!(!state.presents_with_transaction);
        assert!(!state.chrome_transaction);
        assert!(!state.transient_transaction());
    }

    #[test]
    fn parked_commit_frame_clears_pending_material_motion_transaction() {
        let mut state = WindowTxState::initial();
        state.attach_display_link();
        state.draw_scene(true, false, true, false, false);
        assert!(state.pending_material_motion);
        assert!(state.presents_with_transaction);
        state.commit_frame(true, false, false, false);
        assert!(!state.pending_material_motion);
        assert!(!state.presents_with_transaction);
    }
}
