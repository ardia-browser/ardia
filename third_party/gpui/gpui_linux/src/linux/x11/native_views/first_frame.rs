use gpui::NativeViewId;
use gpui_util::ResultExt as _;
use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    protocol::{
        damage::{self, ConnectionExt as _},
        xproto::{self, ConnectionExt as _},
    },
};

use super::{AttachedView, NativeViewPlacement, X11NativeViews};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameWatch {
    damage: damage::Damage,
    created_at: u16,
    armed_at: u16,
}

impl FrameWatch {
    fn hears(self, event: &damage::NotifyEvent) -> bool {
        let since_created = |sequence: u16| sequence.wrapping_sub(self.created_at);
        self.damage == event.damage && since_created(event.sequence) >= since_created(self.armed_at)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum FirstFrame {
    #[default]
    Hidden,
    Awaited {
        watch: Option<FrameWatch>,
        keeps_page_below: bool,
    },
    Drawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Shown { covers_a_page: bool },
    Placed,
    Reshaped,
    Uncovered,
    Drew,
    Gone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Steps {
    drop: Option<FrameWatch>,
    open_host: bool,
    restore_host: bool,
    repaint: bool,
    cover_page: bool,
    watch: bool,
}

impl FirstFrame {
    pub(super) fn keeps_page_below(self) -> bool {
        matches!(
            self,
            Self::Awaited {
                keeps_page_below: true,
                ..
            }
        )
    }

    fn watch(self) -> Option<FrameWatch> {
        match self {
            Self::Awaited { watch, .. } => watch,
            Self::Hidden | Self::Drawn => None,
        }
    }

    fn after(self, change: Change) -> (Self, Steps) {
        let kept = self.keeps_page_below();
        let ended = Steps {
            drop: self.watch(),
            restore_host: kept,
            ..Steps::default()
        };
        match (self, change) {
            (_, Change::Shown { covers_a_page }) => (
                Self::Awaited {
                    watch: None,
                    keeps_page_below: covers_a_page,
                },
                Steps {
                    open_host: covers_a_page,
                    restore_host: kept && !covers_a_page,
                    ..ended
                },
            ),
            (Self::Awaited { .. }, Change::Placed | Change::Reshaped) => (
                Self::Awaited {
                    watch: None,
                    keeps_page_below: kept,
                },
                Steps {
                    drop: self.watch(),
                    cover_page: change == Change::Placed && !kept,
                    watch: true,
                    ..Steps::default()
                },
            ),
            (
                Self::Awaited {
                    watch,
                    keeps_page_below: true,
                },
                Change::Uncovered,
            ) => (
                Self::Awaited {
                    watch,
                    keeps_page_below: false,
                },
                Steps {
                    restore_host: true,
                    repaint: true,
                    ..Steps::default()
                },
            ),
            (_, Change::Drew) => (Self::Drawn, ended),
            (_, Change::Gone) => (Self::Hidden, ended),
            (_, Change::Placed | Change::Reshaped | Change::Uncovered) => (self, Steps::default()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UndrawnPage {
    PaintsItself,
    ShowsHost,
    KeepsPixels,
}

pub(super) fn covers_a_page_below(
    placement: NativeViewPlacement,
    mut below: impl Iterator<Item = NativeViewPlacement>,
) -> bool {
    below.any(|below| below.container == placement.container)
}

impl X11NativeViews {
    fn reports_damage(&self) -> bool {
        if let Some(known) = self.damage.get() {
            return known;
        }
        let reports = self
            .xcb
            .extension_information(damage::X11_EXTENSION_NAME)
            .ok()
            .flatten()
            .is_some()
            && self
                .xcb
                .damage_query_version(1, 1)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some();
        self.damage.set(Some(reports));
        reports
    }

    pub(crate) fn frame_shown(&self, id: NativeViewId) -> Option<bool> {
        self.views
            .borrow()
            .iter()
            .find(|attached| attached.id == id && attached.view_alive)
            .filter(|attached| attached.undrawn != UndrawnPage::PaintsItself)
            .map(|attached| attached.first_frame == FirstFrame::Drawn)
    }

    pub(super) fn stop_painting_undrawn(
        &self,
        view: xproto::Window,
        host_depth: Option<u8>,
    ) -> UndrawnPage {
        if !self.shapes || !self.reports_damage() {
            return UndrawnPage::PaintsItself;
        }
        let depth = self
            .xcb
            .get_geometry(view)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|geometry| geometry.depth);
        let (Some(depth), Some(host_depth)) = (depth, host_depth) else {
            return UndrawnPage::PaintsItself;
        };
        let (background, undrawn) = if depth == host_depth {
            (
                u32::from(xproto::BackPixmap::PARENT_RELATIVE),
                UndrawnPage::ShowsHost,
            )
        } else {
            (x11rb::NONE, UndrawnPage::KeepsPixels)
        };
        self.xcb
            .change_window_attributes(
                view,
                &xproto::ChangeWindowAttributesAux::new().background_pixmap(background),
            )
            .map_err(anyhow::Error::from)
            .and_then(|cookie| cookie.check().map_err(anyhow::Error::from))
            .log_err()
            .map_or(UndrawnPage::PaintsItself, |()| undrawn)
    }

    fn cover_kept_pixels(&self, attached: &AttachedView) {
        if attached.undrawn != UndrawnPage::KeepsPixels {
            return;
        }
        self.xcb
            .change_window_attributes(
                attached.view,
                &xproto::ChangeWindowAttributesAux::new()
                    .background_pixel(attached.host_pixel | 0xFF00_0000),
            )
            .log_err();
        self.xcb
            .clear_area(true, attached.view, 0, 0, 0, 0)
            .log_err();
        self.xcb
            .change_window_attributes(
                attached.view,
                &xproto::ChangeWindowAttributesAux::new().background_pixmap(x11rb::NONE),
            )
            .log_err();
    }

    pub(super) fn first_frame_changes(&self, attached: &mut AttachedView, change: Change) {
        let paints_itself = attached.undrawn == UndrawnPage::PaintsItself;
        let change = match change {
            Change::Shown { covers_a_page } => Change::Shown {
                covers_a_page: covers_a_page && !paints_itself,
            },
            Change::Placed | Change::Reshaped if paints_itself => return,
            change => change,
        };
        let (next, steps) = attached.first_frame.after(change);
        attached.first_frame = next;
        if let Some(watch) = steps.drop {
            self.xcb.damage_destroy(watch.damage).log_err();
        }
        if steps.open_host {
            self.set_host_background(
                attached,
                &xproto::ChangeWindowAttributesAux::new().background_pixmap(x11rb::NONE),
            );
        }
        if steps.restore_host {
            self.set_host_background(
                attached,
                &xproto::ChangeWindowAttributesAux::new().background_pixel(attached.host_pixel),
            );
        }
        if steps.repaint {
            for window in [attached.container, attached.view] {
                self.xcb.clear_area(true, window, 0, 0, 0, 0).log_err();
            }
        }
        if steps.cover_page {
            self.cover_kept_pixels(attached);
        }
        if steps.watch
            && let FirstFrame::Awaited { watch, .. } = &mut attached.first_frame
        {
            *watch = self.arm_frame_watch(attached.view).log_err();
            self.ask_for_a_frame(attached);
        }
    }

    fn set_host_background(
        &self,
        attached: &AttachedView,
        background: &xproto::ChangeWindowAttributesAux,
    ) {
        self.xcb
            .change_window_attributes(attached.container, background)
            .log_err();
    }

    fn ask_for_a_frame(&self, attached: &AttachedView) {
        let Some(placement) = attached.placement else {
            return;
        };
        let [_, _, width, height] = placement.view_window();
        let expose = xproto::ExposeEvent {
            response_type: xproto::EXPOSE_EVENT,
            sequence: 0,
            window: attached.view,
            x: 0,
            y: 0,
            width: width as u16,
            height: height as u16,
            count: 0,
        };
        self.xcb
            .send_event(false, attached.view, xproto::EventMask::EXPOSURE, expose)
            .log_err();
    }

    fn arm_frame_watch(&self, view: xproto::Window) -> anyhow::Result<FrameWatch> {
        let damage = self.xcb.generate_id()?;
        let created = self
            .xcb
            .damage_create(damage, view, damage::ReportLevel::NON_EMPTY)?;
        let armed = self.xcb.damage_subtract(damage, x11rb::NONE, x11rb::NONE)?;
        Ok(FrameWatch {
            damage,
            created_at: created.sequence_number() as u16,
            armed_at: armed.sequence_number() as u16,
        })
    }

    pub(crate) fn view_damaged(&self, event: &damage::NotifyEvent) {
        let mut views = self.views.borrow_mut();
        let Some(attached) = views.iter_mut().find(|attached| {
            attached.view == event.drawable
                && attached
                    .first_frame
                    .watch()
                    .is_some_and(|watch| watch.hears(event))
        }) else {
            return;
        };
        self.first_frame_changes(attached, Change::Drew);
        self.xcb.flush().log_err();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Point, ScaledPixels, size};

    fn placed(container: [i32; 4]) -> NativeViewPlacement {
        NativeViewPlacement {
            container,
            view: [0, 0, container[2], container[3]],
            round_visible: false,
            layout: size(
                ScaledPixels(container[2] as f32),
                ScaledPixels(container[3] as f32),
            ),
            scales: Point { x: 1., y: 1. },
        }
    }

    fn damaged(damage: damage::Damage, sequence: u16) -> damage::NotifyEvent {
        damage::NotifyEvent {
            response_type: 0,
            level: damage::ReportLevel::NON_EMPTY,
            sequence,
            drawable: 7,
            damage,
            timestamp: 0,
            area: xproto::Rectangle::default(),
            geometry: xproto::Rectangle::default(),
        }
    }

    #[test]
    fn only_damage_after_the_watch_was_armed_is_a_frame() {
        for created_at in [40, 0, u16::MAX - 1, u16::MAX] {
            let armed_at = created_at.wrapping_add(2);
            let watch = FrameWatch {
                damage: 3,
                created_at,
                armed_at,
            };
            assert!(!watch.hears(&damaged(3, created_at)));
            assert!(!watch.hears(&damaged(3, created_at.wrapping_add(1))));
            for later in [0, 1, 1 << 14, 1 << 15, 50_000] {
                assert!(watch.hears(&damaged(3, armed_at.wrapping_add(later))));
            }
            assert!(!watch.hears(&damaged(4, armed_at.wrapping_add(1))));
        }
    }

    #[test]
    fn only_a_page_in_the_same_place_is_kept_below() {
        let page = placed([200, 50, 1000, 700]);
        let peek = placed([300, 80, 800, 600]);
        let beside = placed([1200, 50, 1000, 700]);
        assert!(covers_a_page_below(page, [page].into_iter()));
        assert!(covers_a_page_below(page, [beside, page].into_iter()));
        assert!(!covers_a_page_below(peek, [page].into_iter()));
        assert!(!covers_a_page_below(beside, [page].into_iter()));
        assert!(!covers_a_page_below(page, std::iter::empty()));
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Page {
        Hidden,
        Blank,
        Drew,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum DrawsWhile {
        Idle,
        PlacedUnwatched,
        WatchUnarmed,
        ArmedUnasked,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Shown(bool, DrawsWhile),
        Moved(bool, DrawsWhile),
        Reshaped(DrawsWhile),
        PageDraws,
        NoticeArrives,
        Hidden,
    }

    #[derive(Clone, Debug)]
    struct World {
        frame: FirstFrame,
        page: Page,
        drew_since_shown: bool,
        host_open: bool,
        watched: Option<(FrameWatch, bool)>,
        asked: bool,
        notices: Vec<(damage::Damage, u16)>,
        sequence: u16,
    }

    const CREATED: u16 = 1;
    const ARMED: u16 = 2;
    const LATER: u16 = 3;
    const MOST_NOTICES: usize = 4;

    impl World {
        fn new() -> Self {
            Self {
                frame: FirstFrame::Hidden,
                page: Page::Hidden,
                drew_since_shown: false,
                host_open: false,
                watched: None,
                asked: false,
                notices: Vec::new(),
                sequence: 0,
            }
        }

        fn key(&self) -> String {
            let age = |damage: damage::Damage| u32::from(self.sequence) - damage;
            format!(
                "{:?} {:?} {} {} {:?} {} {:?}",
                std::mem::discriminant(&self.frame),
                self.page,
                self.drew_since_shown,
                self.host_open,
                self.watched.map(|(_, heard)| heard),
                self.asked,
                self.notices
                    .iter()
                    .map(|(damage, sequence)| (age(*damage).min(1), *sequence))
                    .collect::<Vec<_>>()
            )
        }

        fn page_draws(&mut self) {
            self.page = Page::Drew;
            self.drew_since_shown = true;
            if let Some((watch, heard @ false)) = &mut self.watched {
                self.notices.push((watch.damage, LATER));
                *heard = true;
            }
        }

        fn change(&mut self, change: Change, draws: DrawsWhile) {
            let covered = self.frame.keeps_page_below();
            let (next, steps) = self.frame.after(change);
            self.frame = next;
            assert_eq!(
                steps.drop,
                self.watched
                    .filter(|_| steps.drop.is_some())
                    .map(|(watch, _)| watch),
                "drops a watch the server doesn't have"
            );
            if steps.drop.is_some() {
                self.watched = None;
            }
            self.host_open = (self.host_open || steps.open_host) && !steps.restore_host;
            if steps.repaint || steps.cover_page {
                assert!(
                    !(covered && next.keeps_page_below()),
                    "paints over the page kept below"
                );
                assert_ne!(change, Change::Reshaped, "a new shape wipes a drawn frame");
                self.page = Page::Blank;
            }
            if !steps.watch {
                return;
            }
            if draws == DrawsWhile::PlacedUnwatched {
                self.page_draws();
            }
            assert_eq!(self.watched, None, "leaves a watch behind on the server");
            self.sequence += 1;
            let watch = FrameWatch {
                damage: u32::from(self.sequence),
                created_at: CREATED,
                armed_at: ARMED,
            };
            self.notices.push((watch.damage, CREATED));
            if draws == DrawsWhile::WatchUnarmed {
                self.page_draws();
            }
            self.watched = Some((watch, false));
            if draws == DrawsWhile::ArmedUnasked {
                self.page_draws();
            }
            let FirstFrame::Awaited { watch: known, .. } = &mut self.frame else {
                panic!("watches a page that isn't awaited");
            };
            *known = Some(watch);
            self.asked = true;
        }

        fn after(&self, event: Event) -> Option<Self> {
            let mut world = self.clone();
            let shown = self.page != Page::Hidden;
            match event {
                Event::Shown(covers_a_page, draws) if !shown => {
                    world.page = Page::Blank;
                    world.drew_since_shown = false;
                    world.change(Change::Shown { covers_a_page }, DrawsWhile::Idle);
                    world.change(Change::Placed, draws);
                }
                Event::Moved(covers_a_page, draws) if shown => {
                    if world.frame.keeps_page_below() && !covers_a_page {
                        world.change(Change::Uncovered, DrawsWhile::Idle);
                    }
                    world.change(Change::Placed, draws);
                }
                Event::Reshaped(draws) => world.change(Change::Reshaped, draws),
                Event::PageDraws if shown => {
                    world.asked = false;
                    world.page_draws();
                }
                Event::NoticeArrives if !self.notices.is_empty() => {
                    let (damage, sequence) = world.notices.remove(0);
                    let heard = world
                        .frame
                        .watch()
                        .is_some_and(|watch| watch.hears(&damaged(damage, sequence)));
                    if heard {
                        world.change(Change::Drew, DrawsWhile::Idle);
                    }
                }
                Event::Hidden if shown => {
                    world.change(Change::Gone, DrawsWhile::Idle);
                    world.page = Page::Hidden;
                    world.asked = false;
                }
                _ => return None,
            }
            (world.notices.len() <= MOST_NOTICES).then_some(world)
        }

        fn holds(&self) {
            assert_eq!(
                self.host_open,
                self.frame.keeps_page_below(),
                "the host's background is out of step: {self:?}"
            );
            assert_eq!(
                self.watched.map(|(watch, _)| watch),
                self.frame.watch(),
                "the server and the app disagree on the watch: {self:?}"
            );
            assert_eq!(
                self.frame == FirstFrame::Hidden,
                self.page == Page::Hidden,
                "a page on screen is not followed: {self:?}"
            );
            if self.frame == FirstFrame::Drawn {
                assert!(self.drew_since_shown, "shown before it drew: {self:?}");
            }
        }

        fn settles(&self) {
            let mut world = self.clone();
            if world.page == Page::Hidden {
                return;
            }
            if world.asked {
                world = world.after(Event::PageDraws).unwrap_or_else(|| {
                    let mut world = self.clone();
                    world.asked = false;
                    world.page_draws();
                    world
                });
            }
            while !world.notices.is_empty() {
                world = world.after(Event::NoticeArrives).expect("a notice waits");
            }
            assert_eq!(
                (world.frame, world.page),
                (FirstFrame::Drawn, Page::Drew),
                "the page's frame is never noticed: {self:?}"
            );
        }
    }

    #[test]
    fn every_order_of_events_ends_with_the_page_shown_once_it_drew() {
        let moments = [
            DrawsWhile::Idle,
            DrawsWhile::PlacedUnwatched,
            DrawsWhile::WatchUnarmed,
            DrawsWhile::ArmedUnasked,
        ];
        let mut events = vec![Event::PageDraws, Event::NoticeArrives, Event::Hidden];
        for draws in moments {
            events.push(Event::Reshaped(draws));
            for covers_a_page in [false, true] {
                events.push(Event::Shown(covers_a_page, draws));
                events.push(Event::Moved(covers_a_page, draws));
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut open = vec![World::new()];
        let mut ended_drawn = false;
        while let Some(world) = open.pop() {
            if !seen.insert(world.key()) {
                continue;
            }
            world.holds();
            world.settles();
            ended_drawn |= world.frame == FirstFrame::Drawn;
            open.extend(events.iter().filter_map(|event| world.after(*event)));
        }
        assert!(ended_drawn && seen.len() > 100, "{} states", seen.len());
    }
}
