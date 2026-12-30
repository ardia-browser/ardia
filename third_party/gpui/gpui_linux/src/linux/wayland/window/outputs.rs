use super::{ObjectId, Output, wl_surface};
use collections::HashMap;

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct WindowOutputs {
    entered: HashMap<ObjectId, Option<Output>>,
    pub(super) display: Option<(ObjectId, Output)>,
}

pub(super) enum OutputEvent<'a> {
    Enter(Option<Output>),
    Leave,
    Changed(&'a Output),
    Removed,
}

impl WindowOutputs {
    pub(super) fn apply(&mut self, id: &ObjectId, event: OutputEvent<'_>) -> bool {
        let current = self.display.as_ref().is_some_and(|(key, _)| key == id);
        match event {
            OutputEvent::Enter(output) => {
                self.entered.insert(id.clone(), output);
            }
            OutputEvent::Leave => {
                if self.entered.remove(id).is_none() {
                    return false;
                }
            }
            OutputEvent::Changed(output) => {
                if let Some(entered) = self.entered.get_mut(id) {
                    *entered = Some(output.clone());
                } else if current {
                    self.display = Some((id.clone(), output.clone()));
                } else {
                    return false;
                }
            }
            OutputEvent::Removed => {
                if self.entered.remove(id).is_none() && !current {
                    return false;
                }
                if current {
                    self.display = None;
                }
            }
        }

        let previous = self.display.as_ref().map(|(id, _)| id);
        if let Some((id, output)) = self
            .entered
            .iter()
            .filter_map(|(id, output)| Some((id, output.as_ref()?)))
            .max_by_key(|(id, output)| (output.scale, Some(*id) == previous))
        {
            self.display = Some((id.clone(), output.clone()));
        }
        true
    }

    pub(super) fn scale(&self) -> i32 {
        self.entered
            .values()
            .flatten()
            .map(|output| output.scale)
            .max()
            .unwrap_or(1)
            .max(1)
    }

    pub(super) fn buffer_scale(&self, version: u32, fractional: bool) -> Option<i32> {
        (!fractional && version < wl_surface::EVT_PREFERRED_BUFFER_SCALE_SINCE)
            .then(|| self.scale())
    }
}

#[cfg(test)]
mod tests {
    use super::OutputEvent::*;
    use super::*;
    use gpui::{Bounds, DevicePixels, Point, size};
    use wayland_client::{
        Connection, Proxy, delegate_noop,
        protocol::{wl_output, wl_registry},
    };

    struct Probe;

    delegate_noop!(Probe: ignore wl_registry::WlRegistry);
    delegate_noop!(Probe: ignore wl_output::WlOutput);

    fn ids() -> (Connection, [ObjectId; 2]) {
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let connection = Connection::from_socket(socket).unwrap();
        let queue = connection.new_event_queue::<Probe>();
        let qh = queue.handle();
        let registry = connection.display().get_registry(&qh, ());
        let outputs = [1, 2].map(|global| {
            registry
                .bind::<wl_output::WlOutput, _, _>(global, 4, &qh, ())
                .id()
        });
        (connection, outputs)
    }

    fn output(scale: i32) -> Output {
        Output {
            name: None,
            bounds: Bounds::new(
                Point::default(),
                size(DevicePixels(1920), DevicePixels(1080)),
            ),
            scale,
            subpixel: None,
            refresh_interval: None,
        }
    }

    #[test]
    fn reconnecting_a_display_does_not_revive_its_old_scale_or_membership() {
        let (_connection, [old, new]) = ids();
        let mut window = WindowOutputs::default();
        window.apply(&old, Enter(Some(output(2))));
        window.apply(&old, Leave);
        window.apply(&old, Changed(&output(3)));
        assert_eq!(window.display, Some((old.clone(), output(3))));
        window.apply(&old, Removed);
        window.apply(&new, Enter(None));
        assert_eq!(window.display, None);
        window.apply(&new, Changed(&output(1)));
        assert!(!window.apply(&old, Changed(&output(3))));
        assert_eq!(window.display, Some((new, output(1))));
        assert_eq!(window.scale(), 1);
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Enter,
        Leave,
        Remove,
        Done(i32),
    }

    #[test]
    fn every_order_of_output_changes_keeps_the_best_live_display_and_surface_scale() {
        let (_connection, ids) = ids();
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![(WindowOutputs::default(), [false; 2], [None; 2])];
        while let Some((window, entered, scales)) = todo.pop() {
            let previous = window
                .display
                .as_ref()
                .and_then(|(id, _)| ids.iter().position(|key| key == id));
            if !seen.insert((entered, scales, previous)) {
                continue;
            }
            for (index, id) in ids.iter().enumerate() {
                for step in [
                    Step::Enter,
                    Step::Leave,
                    Step::Remove,
                    Step::Done(1),
                    Step::Done(2),
                    Step::Done(3),
                ] {
                    let mut next = window.clone();
                    let (mut active, mut live, mut last) = (entered, scales, previous);
                    match step {
                        Step::Enter => {
                            active[index] = true;
                            next.apply(id, Enter(live[index].map(output)));
                        }
                        Step::Leave => {
                            active[index] = false;
                            next.apply(id, Leave);
                        }
                        Step::Remove => {
                            active[index] = false;
                            live[index] = None;
                            last = last.filter(|&old| old != index);
                            next.apply(id, Removed);
                        }
                        Step::Done(scale) => {
                            live[index] = Some(scale);
                            next.apply(id, Changed(&output(scale)));
                        }
                    }
                    let trace =
                        format_args!("{entered:?} {scales:?} {previous:?} -> {index} {step:?}");
                    let best = (0..2).filter(|&i| active[i]).filter_map(|i| live[i]).max();
                    let current = next.display.as_ref().map(|(id, display)| {
                        let i = ids.iter().position(|key| key == id).unwrap();
                        assert_eq!(live[i], Some(display.scale), "{trace}");
                        i
                    });
                    if let Some(high) = best {
                        let selected = current.unwrap();
                        assert!(active[selected], "{trace}");
                        assert_eq!(live[selected], Some(high), "{trace}");
                        if let Some(old) = last
                            && active[old]
                            && live[old] == best
                        {
                            assert_eq!(selected, old, "{trace}");
                        }
                    } else {
                        assert_eq!(current, last, "{trace}");
                    }
                    let scale = best.unwrap_or(1);
                    assert_eq!(next.scale(), scale, "{trace}");
                    for version in 3..=6 {
                        for fractional in [false, true] {
                            let expected = (!fractional && version < 6).then_some(scale);
                            assert_eq!(next.buffer_scale(version, fractional), expected, "{trace}");
                        }
                    }
                    todo.push((next, active, live));
                }
            }
        }
        assert_eq!(seen.len(), 97);
    }
}
