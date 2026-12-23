use std::cell::{Cell, RefCell};
use std::time::Duration;

use super::{READ_GENERATION, READING, Staged, begin_read, start_read};
use crate::updater::{current_channel, platform};

const FEED_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Asked {
    Background,
    Check,
    Install,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickStep {
    Reading,
    Replacing,
    Settled,
}

type FeedAnswer = Box<dyn FnOnce(Option<String>)>;

thread_local! {
    static CLICK: Cell<Option<(Asked, ClickStep)>> = const { Cell::new(None) };
    static WAITING: RefCell<Option<(u64, FeedAnswer)>> = const { RefCell::new(None) };
}

pub(crate) fn click() -> Option<(Asked, ClickStep)> {
    CLICK.with(Cell::get)
}

pub(crate) fn click_at(at: ClickStep) -> Option<Asked> {
    click().and_then(|(asked, step)| (step == at).then_some(asked))
}

pub(crate) fn replacing() -> bool {
    click_at(ClickStep::Replacing).is_some()
}

pub(crate) fn move_click(asked: Asked, step: ClickStep) {
    CLICK.with(|click| click.set(Some((asked, step))));
}

pub(crate) fn join_click(asked: Asked) -> bool {
    let open = click().filter(|(_, step)| *step != ClickStep::Settled);
    if let Some((before, step)) = open {
        move_click(before.max(asked), step);
    }
    open.is_some()
}

pub(crate) fn end_click() {
    CLICK.with(|click| click.set(None));
    WAITING.with(|waiting| waiting.take());
}

pub(crate) fn ask_feed(held: Staged, asked: Asked, then: impl FnOnce(Option<String>) + 'static) {
    move_click(asked, ClickStep::Reading);
    let channel = current_channel();
    let started = begin_read(&held.build, channel).is_some();
    let generation = READ_GENERATION.with(Cell::get);
    WAITING.with(|waiting| waiting.replace(Some((generation, Box::new(then)))));
    platform::later(FEED_WAIT, move || feed_wait_over(generation));
    if started {
        start_read(held, channel, generation);
    }
}

pub(super) fn take_waiting(generation: u64) -> Option<FeedAnswer> {
    let ours = |waiting: &mut (u64, FeedAnswer)| waiting.0 == generation;
    WAITING.with(|waiting| Some(waiting.borrow_mut().take_if(ours)?.1))
}

pub(crate) fn feed_wait_over(generation: u64) {
    if let Some(then) = take_waiting(generation) {
        log::info!("[updater] the update feed took too long; using the downloaded build");
        READING.with(|reading| reading.borrow_mut().take_if(|read| read.2 == generation));
        then(None);
    }
}
