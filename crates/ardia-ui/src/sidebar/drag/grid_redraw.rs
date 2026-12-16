use super::{App, DropSpot, Window, disarm_edge_over_tiles, note_drop_aim, with_drag};

pub(super) fn set_spot(
    window: &str,
    spot: Option<DropSpot>,
    over_tiles: bool,
    redraw: crate::window::panes::Redraw,
    win: &mut Window,
    cx: &mut App,
) {
    let changed = with_drag(window, |s| {
        let changed = s.aim.spot != spot || s.aim.over_tiles != over_tiles;
        s.aim.spot = spot;
        s.aim.over_tiles = over_tiles;
        disarm_edge_over_tiles(s) || changed
    });
    note_drop_aim(window);
    if changed {
        redraw.run(win, cx);
    }
}
