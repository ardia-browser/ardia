use std::{collections::HashMap, io::Read as _, os::unix::net::UnixStream};

use gpui::{px, size};
use wayland_client::{Connection, EventQueue, Proxy as _, protocol::wl_registry};

use super::*;

const IMAGE: Image = Image {
    pixels_per_grid: GRID,
    radius: 16.,
    focused: true,
};

fn floating() -> ShadowFrame {
    ShadowFrame {
        wanted: true,
        draws_own_frame: true,
        fills_screen: false,
        tiling: Tiling::default(),
        size: size(px(900.), px(600.)),
        radii: Corners::all(px(16.)),
        scale: 1.,
        focused: true,
    }
}

#[test]
fn a_shadow_needs_a_floating_window_in_its_own_frame() {
    assert!(floating().shown().is_some());
    for (why, frame) in [
        (
            "not asked for",
            ShadowFrame {
                wanted: false,
                ..floating()
            },
        ),
        (
            "the desktop draws the frame",
            ShadowFrame {
                draws_own_frame: false,
                ..floating()
            },
        ),
        (
            "maximized or full screen",
            ShadowFrame {
                fills_screen: true,
                ..floating()
            },
        ),
        (
            "smaller than its corners",
            ShadowFrame {
                size: size(px(79.), px(600.)),
                ..floating()
            },
        ),
    ] {
        assert_eq!(frame.shown(), None, "{why}");
    }
}

#[test]
fn focus_follows_what_the_desktop_calls_the_active_window() {
    use xdg_toplevel::State;
    let states = |states: &[State]| -> Vec<u8> {
        states
            .iter()
            .flat_map(|state| u32::from(*state).to_ne_bytes())
            .collect()
    };
    assert!(is_activated(&states(&[State::Activated])));
    assert!(is_activated(&states(&[State::Resizing, State::Activated])));
    assert!(!is_activated(&states(&[])));
    assert!(!is_activated(&states(&[State::Resizing, State::TiledLeft])));
}

#[test]
fn the_pieces_surround_the_window_once_and_leave_tiled_edges_bare() {
    let (width, height) = (300, 200);
    for bits in 0..16 {
        let tiling = Tiling {
            top: bits & 1 != 0,
            left: bits & 2 != 0,
            right: bits & 4 != 0,
            bottom: bits & 8 != 0,
        };
        let pieces = pieces(width, height, tiling);
        for y in -MARGIN..height + MARGIN {
            for x in -MARGIN..width + MARGIN {
                let covering = pieces
                    .iter()
                    .flatten()
                    .filter(|piece| {
                        (piece.position.0..piece.position.0 + piece.size.0).contains(&x)
                            && (piece.position.1..piece.position.1 + piece.size.1).contains(&y)
                    })
                    .count();
                let past_open = (x < 0 && !tiling.left)
                    || (x >= width && !tiling.right)
                    || (y < 0 && !tiling.top)
                    || (y >= height && !tiling.bottom);
                let past_tiled = (x < 0 && tiling.left)
                    || (x >= width && tiling.right)
                    || (y < 0 && tiling.top)
                    || (y >= height && tiling.bottom);
                if past_tiled {
                    assert_eq!(covering, 0, "{tiling:?}: past a tiled edge at {x},{y}");
                } else if past_open {
                    assert_eq!(covering, 1, "{tiling:?}: outside at {x},{y}");
                }
            }
        }
    }
}

fn alpha_at(image: &Image, contents: &[u8], x: i32, y: i32) -> u8 {
    let side = image.pixels(SIDE);
    contents[((y * side + x) * 4 + 3) as usize]
}

#[test]
fn the_shadow_fades_out_from_the_window_and_is_softer_without_focus() {
    for pixels_per_grid in [8, 10, 12, 16] {
        let focused = Image {
            pixels_per_grid,
            ..IMAGE
        };
        let unfocused = Image {
            focused: false,
            ..focused
        };
        let side = focused.pixels(SIDE);
        let edge = focused.pixels(MARGIN);
        let [strong, soft] = [focused, unfocused].map(|image| {
            let contents = draw(&image);
            assert_eq!(contents.len(), (side * side * 4) as usize);
            assert!(
                contents
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[..3] == [0; 3])
            );
            let row: Vec<u8> = (0..=side / 2)
                .map(|x| alpha_at(&image, &contents, x, side / 2))
                .collect();
            assert!(row[0] <= 1, "{image:?}: it ends before its margin does");
            assert!(row[..edge as usize].is_sorted(), "{image:?}: {row:?}");
            assert!(row[edge as usize..].iter().all(|alpha| *alpha == 0));
            assert_eq!(alpha_at(&image, &contents, 0, 0), 0);
            for (x, y) in [(3, 40), (20, 9), (edge, edge)] {
                let alpha = alpha_at(&image, &contents, x, y);
                for (x, y) in [(side - 1 - x, y), (x, side - 1 - y), (y, x)] {
                    assert_eq!(alpha_at(&image, &contents, x, y), alpha);
                }
            }
            row[edge as usize - 1]
        });
        assert!((44..=60).contains(&strong), "{strong}");
        assert!((20..=32).contains(&soft), "{soft}");
    }
}

#[test]
fn the_shadow_meets_a_rounded_corner_without_a_gap_or_an_overlap() {
    let contents = draw(&IMAGE);
    let corner = alpha_at(&IMAGE, &contents, MARGIN, MARGIN);
    assert!(
        (10..=20).contains(&corner),
        "the cut corner shows the shadow: {corner}"
    );
    let inside = alpha_at(&IMAGE, &contents, MARGIN + 6, MARGIN + 6);
    assert_eq!(inside, 0, "nothing is drawn under the window");
}

struct RegistryOnly;

wayland_client::delegate_noop!(RegistryOnly: ignore wl_registry::WlRegistry);

struct Recorded {
    connection: Connection,
    server: UnixStream,
    globals: ShadowGlobals,
    window: wl_surface::WlSurface,
    _queues: (EventQueue<RegistryOnly>, EventQueue<WaylandClientStatePtr>),
}

impl Recorded {
    fn new() -> Self {
        let (client, server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let registry_queue = connection.new_event_queue::<RegistryOnly>();
        let queue = connection.new_event_queue::<WaylandClientStatePtr>();
        let qh = queue.handle();
        let registry = connection
            .display()
            .get_registry(&registry_queue.handle(), ());
        let globals = ShadowGlobals {
            compositor: registry.bind(1, 4, &qh, ()),
            subcompositor: registry.bind(2, 1, &qh, ()),
            viewporter: registry.bind(3, 1, &qh, ()),
            shm: registry.bind(4, 1, &qh, ()),
            shm_file: crate::linux::shm_file,
            qh,
        };
        let window = globals.compositor.create_surface(&globals.qh, ());
        let mut recorded = Self {
            connection,
            server,
            globals,
            window,
            _queues: (registry_queue, queue),
        };
        recorded.sent();
        recorded
    }

    fn sync(&mut self, shadow: &mut WindowShadow, frame: ShadowFrame) -> Vec<(u32, u32, Vec<u32>)> {
        shadow.sync(Some(self.globals.clone()), &self.window, frame);
        self.sent()
    }

    fn sent(&mut self) -> Vec<(u32, u32, Vec<u32>)> {
        self.connection.flush().unwrap();
        self.server.set_nonblocking(true).unwrap();
        let mut bytes = Vec::new();
        let _ = self.server.read_to_end(&mut bytes);
        let words: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_ne_bytes(*word))
            .collect();
        let mut requests = Vec::new();
        let mut at = 0;
        while at + 2 <= words.len() {
            let end = at + (words[at + 1] >> 16) as usize / 4;
            requests.push((
                words[at],
                words[at + 1] & 0xffff,
                words[at + 2..end].to_vec(),
            ));
            at = end;
        }
        requests
    }
}

const ATTACH: u32 = 1;
const DAMAGE_BUFFER: u32 = 9;
const SET_INPUT_REGION: u32 = 5;
const COMMIT: u32 = 6;

#[test]
fn clicks_fall_through_every_piece_and_nothing_shows_before_the_window_does() {
    let mut recorded = Recorded::new();
    let mut shadow = WindowShadow::default();
    let sent = recorded.sync(&mut shadow, floating());
    let compositor = recorded.globals.compositor.id().protocol_id();
    let created = |opcode: u32| -> Vec<u32> {
        sent.iter()
            .filter(|(object, op, _)| (*object, *op) == (compositor, opcode))
            .map(|(_, _, args)| args[0])
            .collect()
    };
    let window = recorded.window.id().protocol_id();
    let surfaces = created(0);
    let regions = created(1);
    assert_eq!(surfaces.len(), PIECES);
    for surface in &surfaces {
        let region = sent
            .iter()
            .find(|(object, op, _)| (*object, *op) == (*surface, SET_INPUT_REGION))
            .map(|(_, _, args)| args[0])
            .expect("an input region");
        assert!(regions.contains(&region));
        assert!(
            !sent
                .iter()
                .any(|(object, op, _)| (*object, *op) == (region, 1)),
            "the region is empty"
        );
    }
    assert!(
        !sent
            .iter()
            .any(|(object, op, _)| *object == window && [ATTACH, COMMIT].contains(op)),
        "the window commits its own frame"
    );
    for piece in &shadow.surfaces {
        let subsurface = piece.subsurface.id().protocol_id();
        let ops: Vec<u32> = sent
            .iter()
            .filter(|(object, _, _)| *object == subsurface)
            .map(|(_, op, _)| *op)
            .collect();
        assert_eq!(
            ops,
            [4, 3, 1],
            "synchronized, below the window, then placed"
        );
    }
}

#[test]
fn a_resize_moves_the_shadow_without_drawing_it_again() {
    let mut recorded = Recorded::new();
    let mut shadow = WindowShadow::default();
    recorded.sync(&mut shadow, floating());
    assert_eq!(recorded.sync(&mut shadow, floating()), []);

    let pool = recorded.globals.shm.id().protocol_id();
    let wider = ShadowFrame {
        size: size(px(1000.), px(600.)),
        ..floating()
    };
    let sent = recorded.sync(&mut shadow, wider);
    assert!(!sent.is_empty());
    assert!(sent.iter().all(|(object, _, _)| *object != pool));

    for focused in [false, true, false] {
        recorded.sync(&mut shadow, ShadowFrame { focused, ..wider });
    }
    assert_eq!(shadow.images.len(), 2, "one image with focus, one without");
    for scale in [1.25, 1.5, 1.75, 2., 1.] {
        recorded.sync(&mut shadow, ShadowFrame { scale, ..wider });
        let shown = shadow.shown.map(|shown| shown.image);
        assert_eq!(shadow.images.last().map(|(image, _)| *image), shown);
        assert!(shadow.images.len() <= IMAGES_KEPT);
    }
}

#[test]
fn a_new_image_is_damaged_whole_so_no_old_pixel_blends_in_beside_a_piece() {
    let mut recorded = Recorded::new();
    let mut shadow = WindowShadow::default();
    recorded.sync(&mut shadow, floating());
    let unfocused = ShadowFrame {
        focused: false,
        ..floating()
    };
    let sent = recorded.sync(&mut shadow, unfocused);
    for piece in &shadow.surfaces {
        let surface = piece.surface.id().protocol_id();
        let requests: Vec<_> = sent
            .iter()
            .filter(|(object, _, _)| *object == surface)
            .map(|(_, op, args)| (*op, args.clone()))
            .collect();
        let whole = i32::MAX as u32;
        assert_eq!(requests[1], (DAMAGE_BUFFER, vec![0, 0, whole, whole]));
        assert_eq!(requests.len(), 3, "attach, damage, commit: {requests:?}");
    }
}

#[test]
fn a_shadow_that_could_not_be_made_is_hidden_and_tried_again() {
    let mut recorded = Recorded::new();
    let works = recorded.globals.shm_file;
    let fails = |_: &[u8]| anyhow::bail!("no shared memory");
    let mut shadow = WindowShadow::default();
    recorded.globals.shm_file = fails;
    assert_eq!(recorded.sync(&mut shadow, floating()), []);
    recorded.globals.shm_file = works;
    assert!(!recorded.sync(&mut shadow, floating()).is_empty());
    assert_eq!(shadow.shown, floating().shown());

    let unfocused = ShadowFrame {
        focused: false,
        ..floating()
    };
    recorded.globals.shm_file = fails;
    let hidden = recorded.sync(&mut shadow, unfocused);
    for piece in &shadow.surfaces {
        let surface = piece.surface.id().protocol_id();
        assert!(hidden.contains(&(surface, ATTACH, vec![0, 0, 0])));
    }
    assert_eq!(recorded.sync(&mut shadow, unfocused), []);
    recorded.globals.shm_file = works;
    assert!(!recorded.sync(&mut shadow, unfocused).is_empty());
    assert_eq!(shadow.shown, unfocused.shown());
}

#[test]
fn a_window_that_stops_floating_takes_every_piece_away() {
    let mut recorded = Recorded::new();
    for frame in [
        ShadowFrame {
            fills_screen: true,
            ..floating()
        },
        ShadowFrame {
            draws_own_frame: false,
            ..floating()
        },
        ShadowFrame {
            wanted: false,
            ..floating()
        },
    ] {
        let mut shadow = WindowShadow::default();
        assert_eq!(recorded.sync(&mut shadow, frame), [], "{frame:?}");
        assert!(shadow.surfaces.is_empty());
        recorded.sync(&mut shadow, floating());
        let sent = recorded.sync(&mut shadow, frame);
        let mut last: HashMap<u32, Vec<(u32, Option<u32>)>> = HashMap::new();
        for (object, op, args) in &sent {
            last.entry(*object)
                .or_default()
                .push((*op, args.first().copied()));
        }
        for piece in &shadow.surfaces {
            let surface = piece.surface.id().protocol_id();
            assert_eq!(last[&surface], [(ATTACH, Some(0)), (COMMIT, None)]);
        }
        shadow.destroy();
        recorded.sent();
    }
}
