use super::*;

fn snap(value: f32, scale: f32) -> f32 {
    (value * scale).round() / scale
}

fn origin_of(frame: Bounds<Pixels>, piece: &Piece, scale: f32) -> (f32, f32) {
    let center = frame.center();
    (
        snap(f32::from(center.x) - piece.mask.0 / 2.0, scale),
        snap(f32::from(center.y) - piece.mask.1 / 2.0, scale),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ink {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
}

impl Ink {
    fn of(piece: &Piece, origin: (f32, f32)) -> Option<Ink> {
        let (left, top, right, bottom) = piece.ink?;
        let down = origin.1 + piece.top;
        Some(Ink {
            left: origin.0 + left,
            top: down + top,
            right: origin.0 + right,
            bottom: down + bottom,
        })
    }

    fn union(self, other: Ink) -> Ink {
        Ink {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn ring_centre(self) -> (f32, f32) {
        let radius = (self.bottom - self.top) / 2.0;
        (self.right - radius, (self.top + self.bottom) / 2.0)
    }

    fn centre(self) -> (f32, f32) {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }

    fn base(self) -> (f32, f32) {
        ((self.left + self.right) / 2.0, self.bottom)
    }

    pub(super) fn anchor(self, pivot: Pivot) -> (f32, f32) {
        match pivot {
            Pivot::Centre => self.centre(),
            Pivot::Base => self.base(),
        }
    }
}

fn paint_piece(
    frame: Bounds<Pixels>,
    piece: &Piece,
    pose: Pose,
    pivot: (f32, f32),
    color: Hsla,
    window: &mut gpui::Window,
) {
    let scale = window.scale_factor();
    let (left, top) = origin_of(frame, piece, scale);
    let at = Bounds {
        origin: point(
            gpui::px(left + pose.shift.0),
            gpui::px(top + piece.top + pose.shift.1),
        ),
        size: size(gpui::px(piece.size.0), gpui::px(piece.size.1)),
    };
    let pivot = point(
        gpui::px(pivot.0 + pose.shift.0),
        gpui::px(pivot.1 + pose.shift.1),
    );
    window.with_transform(
        pivot,
        pose.scale.max(0.01),
        radians(pose.turn.to_radians()),
        |window| {
            let painted = window.paint_image_mask(
                at,
                piece.image.clone(),
                0,
                TransformationMatrix::unit(),
                color,
            );
            if let Err(error) = painted {
                log::debug!("library glyph failed to paint: {error}");
            }
        },
    );
}

const MOST_LAYERS: usize = 4;

fn paint(frame: Bounds<Pixels>, shown: &Shown, window: &mut gpui::Window) {
    let Shown {
        mark,
        point: point_size,
        weight,
        color,
        bounce,
        lid,
        family,
    } = *shown;
    let opacity = family.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || family.scale <= 0.0 || color.a <= 0.0 {
        return;
    }
    let color = color.opacity(opacity);
    let scale = window.scale_factor();
    let middle = frame.center();
    let middle = (f32::from(middle.x), f32::from(middle.y));
    let count = mark.layers.len().min(MOST_LAYERS);
    let pieces: [Option<Piece>; MOST_LAYERS] = std::array::from_fn(|index| {
        (index < count)
            .then(|| piece_of(mark, index as u8, point_size, weight, scale))
            .flatten()
    });
    let layered = count > 0 && pieces[..count].iter().all(Option::is_some);
    if !layered {
        let Some(piece) = piece_of(mark, WHOLE, point_size, weight, scale) else {
            return;
        };
        let ink = Ink::of(&piece, origin_of(frame, &piece, scale));
        let centre = ink.map_or(middle, Ink::centre);
        let anchor = ink.map_or(middle, |ink| ink.anchor(mark.pivot));
        let pose = Pose {
            scale: bounce.map_or(1.0, |kick| kick.scale(0)),
            ..Pose::REST
        };
        with_family(window, centre, family.scale, |window| {
            paint_piece(frame, &piece, pose, anchor, color, window);
        });
        return;
    }
    let ink = pieces
        .iter()
        .flatten()
        .filter_map(|piece| Ink::of(piece, origin_of(frame, piece, scale)))
        .reduce(Ink::union);
    let centre = ink.map_or(middle, Ink::centre);
    let anchor = ink.map_or(middle, |ink| ink.anchor(mark.pivot));
    let lead_top = mark
        .layers
        .iter()
        .zip(pieces.iter().flatten())
        .find(|(layer, _)| layer.motion.bounces() && layer.order == 0)
        .and_then(|(_, piece)| Ink::of(piece, origin_of(frame, piece, scale)))
        .map_or(anchor.1, |ink| ink.top);
    let lead_scale = bounce.map_or(1.0, |kick| kick.scale(0));
    let anchor = mark
        .layers
        .iter()
        .zip(pieces.iter().flatten())
        .find(|(layer, _)| layer.motion == Motion::BounceSpin)
        .and_then(|(_, piece)| Ink::of(piece, origin_of(frame, piece, scale)))
        .map_or(anchor, Ink::ring_centre);
    with_family(window, centre, family.scale, |window| {
        for (layer, piece) in mark.layers.iter().zip(pieces.iter().flatten()) {
            let own = Ink::of(piece, origin_of(frame, piece, scale));
            let mut pose = pose_of(layer, bounce, lid);
            let pivot = match (layer.motion, mark.pivot) {
                (Motion::Lid, _) => own.map_or(anchor, Ink::base),
                (Motion::Bounce, Pivot::Base) if layer.order > 0 => {
                    pose.shift.1 += ride(lead_top, anchor.1, lead_scale);
                    own.map_or(anchor, Ink::base)
                }
                (Motion::Still | Motion::Bounce | Motion::BounceSpin | Motion::BounceDrop, _) => {
                    anchor
                }
            };
            paint_piece(frame, piece, pose, pivot, color, window);
        }
    });
}

pub(super) fn ride(lead_top: f32, base: f32, lead_scale: f32) -> f32 {
    (lead_top - base) * (lead_scale - 1.0)
}

fn with_family(
    window: &mut gpui::Window,
    centre: (f32, f32),
    scale: f32,
    paint: impl FnOnce(&mut gpui::Window),
) {
    let centre = point(gpui::px(centre.0), gpui::px(centre.1));
    window.with_transform(centre, scale, radians(0.0), paint);
}

pub fn layered(frame: f32, shown: Shown) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(bounds, &shown, window),
    )
    .absolute()
    .left_0()
    .top_0()
    .size(px(frame))
    .into_any_element()
}

pub fn glyph(frame: f32, shown: Shown) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(bounds, &shown, window),
    )
    .flex_none()
    .size(px(frame))
    .into_any_element()
}
