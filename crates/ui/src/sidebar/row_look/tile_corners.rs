use gpui::Styled;

use crate::scale::px;

pub const TILE_STATUS_SPEAKER: f32 = 9.5;
pub const TILE_STATUS_PIP: f32 = 8.0;
pub const TILE_STATUS_BOX: (f32, f32) = (14.0, 12.0);
pub const TILE_STATUS_INSET: (f32, f32) = (5.0, 4.0);
pub const TILE_JOINED_SHIFT: f32 = 3.0;
pub const TILE_JOINED_TRIM: f32 = 1.0;
pub const TILE_STATUS_RADIUS: f32 = theme::tokens::radius::BADGE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileCorner {
    TopLeft,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileStatusCorners {
    pub speaker: TileCorner,
    pub pip: TileCorner,
}

pub const fn tile_status_corners(under_folder_badge: bool) -> TileStatusCorners {
    if under_folder_badge {
        TileStatusCorners {
            speaker: TileCorner::BottomLeft,
            pip: TileCorner::TopLeft,
        }
    } else {
        TileStatusCorners {
            speaker: TileCorner::BottomRight,
            pip: TileCorner::BottomLeft,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakerSeat {
    pub joined: bool,
    pub presence: f32,
}

pub fn speaker_seat(pip_presence: f32) -> SpeakerSeat {
    SpeakerSeat {
        joined: pip_presence >= 0.5,
        presence: (2.0 * pip_presence - 1.0).abs(),
    }
}

pub fn at_tile_corner<E: Styled>(element: E, corner: TileCorner) -> E {
    offset_from_corner(element, corner, 0.0, 0.0)
}

pub fn joined_tile_wash<E: Styled>(element: E, corner: TileCorner, shift: f32) -> E {
    let (w, h) = TILE_STATUS_BOX;
    let x = TILE_JOINED_TRIM - TILE_JOINED_SHIFT * shift;
    offset_from_corner(element, corner, x, 0.0)
        .w(px(w - 2.0 * TILE_JOINED_TRIM))
        .h(px(h * 2.0))
}

pub fn joined_tile_half<E: Styled>(
    element: E,
    corner: TileCorner,
    shift: f32,
    from_corner: usize,
) -> E {
    offset_from_corner(
        element,
        corner,
        -TILE_JOINED_SHIFT * shift,
        TILE_STATUS_BOX.1 * from_corner as f32,
    )
}

fn offset_from_corner<E: Styled>(element: E, corner: TileCorner, x: f32, y: f32) -> E {
    let (inset_x, inset_y) = TILE_STATUS_INSET;
    let (x, y) = (px(inset_x + x), px(inset_y + y));
    match corner {
        TileCorner::TopLeft => element.top(y).left(x),
        TileCorner::BottomLeft => element.bottom(y).left(x),
        TileCorner::BottomRight => element.bottom(y).right(x),
    }
}
