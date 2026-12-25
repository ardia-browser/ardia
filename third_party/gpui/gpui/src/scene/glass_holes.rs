#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoleRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub radii: [f32; 4],
}

pub fn clip_hole(bounds: [f32; 4], mask: [f32; 4], radii: [f32; 4]) -> Option<HoleRect> {
    if !bounds.iter().all(|v| v.is_finite()) || !mask.iter().all(|v| v.is_finite()) {
        return None;
    }
    let left = bounds[0].max(mask[0]);
    let top = bounds[1].max(mask[1]);
    let right = bounds[2].min(mask[2]);
    let bottom = bounds[3].min(mask[3]);
    if !(right > left && bottom > top) {
        return None;
    }
    let width = right - left;
    let height = bottom - top;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let max_r = (width.min(height) * 0.5).max(0.0);
    let clip_l = left > bounds[0];
    let clip_t = top > bounds[1];
    let clip_r = right < bounds[2];
    let clip_b = bottom < bounds[3];
    let clamp = |r: f32, clipped: bool| {
        if clipped || !r.is_finite() || r <= 0.0 {
            0.0
        } else {
            r.min(max_r)
        }
    };
    Some(HoleRect {
        left,
        top,
        right,
        bottom,
        radii: [
            clamp(radii[0], clip_l || clip_t),
            clamp(radii[1], clip_r || clip_t),
            clamp(radii[2], clip_r || clip_b),
            clamp(radii[3], clip_l || clip_b),
        ],
    })
}

pub fn point_in_rounded_rect(x: f32, y: f32, hole: HoleRect) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    if !(x >= hole.left && x <= hole.right && y >= hole.top && y <= hole.bottom) {
        return false;
    }
    let in_corner = |dx: f32, dy: f32, r: f32| {
        if dx > r || dy > r {
            return false;
        }
        if r > 1e15 {
            let sx = dx / r;
            let sy = dy / r;
            sx * sx + sy * sy <= 1.0
        } else {
            dx * dx + dy * dy <= r * r
        }
    };
    let tl = hole.radii[0];
    if tl > 0.0
        && x < hole.left + tl
        && y < hole.top + tl
        && !in_corner(hole.left + tl - x, hole.top + tl - y, tl)
    {
        return false;
    }
    let tr = hole.radii[1];
    if tr > 0.0
        && x > hole.right - tr
        && y < hole.top + tr
        && !in_corner(x - (hole.right - tr), hole.top + tr - y, tr)
    {
        return false;
    }
    let br = hole.radii[2];
    if br > 0.0
        && x > hole.right - br
        && y > hole.bottom - br
        && !in_corner(x - (hole.right - br), y - (hole.bottom - br), br)
    {
        return false;
    }
    let bl = hole.radii[3];
    if bl > 0.0
        && x < hole.left + bl
        && y > hole.bottom - bl
        && !in_corner(hole.left + bl - x, y - (hole.bottom - bl), bl)
    {
        return false;
    }
    true
}

pub fn inscribed_bands(hole: HoleRect) -> [[f32; 4]; 2] {
    let [tl, tr, br, bl] = hole.radii;
    [
        [
            hole.left,
            hole.top + tl.max(tr),
            hole.right,
            hole.bottom - bl.max(br),
        ],
        [
            hole.left + tl.max(bl),
            hole.top,
            hole.right - tr.max(br),
            hole.bottom,
        ],
    ]
}

#[cfg(kani)]
const MAX_PIECES: usize = 8;
#[cfg(not(kani))]
const MAX_PIECES: usize = 64;

pub fn rect_fully_covered(surface: [f32; 4], holes: &[HoleRect]) -> bool {
    if !surface.iter().all(|v| v.is_finite())
        || !(surface[2] > surface[0] && surface[3] > surface[1])
    {
        return true;
    }
    if holes.is_empty() {
        return false;
    }
    for &hole in holes {
        if point_in_rounded_rect(surface[0], surface[1], hole)
            && point_in_rounded_rect(surface[2], surface[1], hole)
            && point_in_rounded_rect(surface[2], surface[3], hole)
            && point_in_rounded_rect(surface[0], surface[3], hole)
        {
            return true;
        }
    }
    let mut pieces = [[0.0f32; 4]; MAX_PIECES];
    pieces[0] = surface;
    let mut count = 1usize;
    let mut next = [[0.0f32; 4]; MAX_PIECES];
    for &hole in holes {
        for band in inscribed_bands(hole) {
            if !(band[2] > band[0] && band[3] > band[1]) {
                continue;
            }
            let mut next_count = 0usize;
            for piece in &pieces[..count] {
                let [x0, y0, x1, y1] = *piece;
                let [hx0, hy0, hx1, hy1] = band;
                if hx1 <= x0 || x1 <= hx0 || hy1 <= y0 || y1 <= hy0 {
                    if next_count >= MAX_PIECES {
                        return false;
                    }
                    next[next_count] = *piece;
                    next_count += 1;
                    continue;
                }
                let mid0 = y0.max(hy0);
                let mid1 = y1.min(hy1);
                let candidates = [
                    [x0, y0, x1, hy0],
                    [x0, hy1, x1, y1],
                    [x0, mid0, hx0, mid1],
                    [hx1, mid0, x1, mid1],
                ];
                for candidate in candidates {
                    if candidate[2] > candidate[0] && candidate[3] > candidate[1] {
                        if next_count >= MAX_PIECES {
                            return false;
                        }
                        next[next_count] = candidate;
                        next_count += 1;
                    }
                }
            }
            if next_count == 0 {
                return true;
            }
            pieces[..next_count].copy_from_slice(&next[..next_count]);
            count = next_count;
        }
    }
    count == 0
}
