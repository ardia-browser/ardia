use super::paths::{Root, paths_touch};
use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask};
use notify::event::{CreateKind, Flag, MetadataKind, ModifyKind, RemoveKind, RenameMode};
use notify::{Event, EventKind};
use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

const CHANGED: mio::Token = mio::Token(0);
const STOP: mio::Token = mio::Token(1);

impl Root {
    pub(super) fn needs_refresh(&self, path: &Path) -> bool {
        paths_touch(path, &self.real)
    }
}

pub(super) struct Ancestors(mio::Waker);

impl Drop for Ancestors {
    fn drop(&mut self) {
        let _ = self.0.wake();
    }
}

impl Ancestors {
    pub(super) fn watch(
        paths: Vec<PathBuf>,
        on_event: impl Fn(notify::Result<Event>) + Send + 'static,
    ) -> std::io::Result<Option<Ancestors>> {
        let inotify = Inotify::init()?;
        let mask = WatchMask::CREATE
            | WatchMask::DELETE
            | WatchMask::MOVED_FROM
            | WatchMask::MOVED_TO
            | WatchMask::MOVE_SELF
            | WatchMask::DELETE_SELF
            | WatchMask::ATTRIB;
        let mut watched = HashMap::new();
        for path in paths {
            match inotify.watches().add(&path, mask) {
                Ok(wd) => {
                    watched.insert(wd, path);
                }
                Err(problem) => log::warn!("[watch] a folder can't be watched: {problem}"),
            }
        }
        if watched.is_empty() {
            return Ok(None);
        }
        let poll = mio::Poll::new()?;
        poll.registry().register(
            &mut mio::unix::SourceFd(&inotify.as_raw_fd()),
            CHANGED,
            mio::Interest::READABLE,
        )?;
        let stop = mio::Waker::new(poll.registry(), STOP)?;
        crate::counted::thread_under(
            "ardia-folder-ancestors",
            crate::counted::token(),
            move || relay(poll, inotify, watched, on_event),
        )?;
        Ok(Some(Ancestors(stop)))
    }
}

fn relay(
    mut poll: mio::Poll,
    mut inotify: Inotify,
    watched: HashMap<WatchDescriptor, PathBuf>,
    on_event: impl Fn(notify::Result<Event>),
) {
    let mut ready = mio::Events::with_capacity(2);
    let mut buffer = [0; 4096];
    loop {
        match poll.poll(&mut ready, None) {
            Err(problem) if problem.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(problem) => return on_event(Err(notify::Error::io(problem))),
            Ok(()) => {}
        }
        if ready.iter().any(|event| event.token() == STOP) {
            return;
        }
        loop {
            let mut events = match inotify.read_events(&mut buffer) {
                Ok(events) => events.peekable(),
                Err(problem) if problem.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(problem) => return on_event(Err(notify::Error::io(problem))),
            };
            if events.peek().is_none() {
                break;
            }
            for event in events {
                if event.mask.contains(EventMask::Q_OVERFLOW) {
                    on_event(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)));
                }
                let (Some(kind), Some(at)) = (kind(event.mask), watched.get(&event.wd)) else {
                    continue;
                };
                let path = event.name.map_or_else(|| at.clone(), |name| at.join(name));
                on_event(Ok(Event::new(kind).add_path(path)));
            }
        }
    }
}

fn kind(mask: EventMask) -> Option<EventKind> {
    if mask.intersects(EventMask::MOVED_FROM | EventMask::MOVED_TO | EventMask::MOVE_SELF) {
        Some(EventKind::Modify(ModifyKind::Name(RenameMode::Any)))
    } else if mask.intersects(EventMask::DELETE | EventMask::DELETE_SELF) {
        Some(EventKind::Remove(RemoveKind::Any))
    } else if mask.contains(EventMask::CREATE) {
        Some(EventKind::Create(CreateKind::Any))
    } else if mask.contains(EventMask::ATTRIB) {
        Some(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)))
    } else {
        None
    }
}
