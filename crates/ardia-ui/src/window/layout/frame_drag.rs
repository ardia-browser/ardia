use super::{ChromeLayout, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameDragStrip {
    pub id: &'static str,
    pub rect: Rect,
    pub zooms: bool,
}

fn push_strip(out: &mut Vec<FrameDragStrip>, id: &'static str, rect: Rect, zooms: bool) {
    if rect.w > 0.0 && rect.h > 0.0 {
        out.push(FrameDragStrip { id, rect, zooms });
    }
}

pub fn frame_drag_rects(
    layout: &ChromeLayout,
    full_screen: bool,
    page_full_screen: bool,
) -> Vec<FrameDragStrip> {
    if full_screen || page_full_screen {
        return Vec::new();
    }
    let inset = layout.frame.inset;
    let w = layout.width;
    let h = layout.height;
    if inset <= 0.0 || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let (top_span, bottom_span, has_left, has_right) = match layout.sidebar_clip.or(layout.sidebar)
    {
        Some(sb) if layout.trailing => {
            let x1 = sb.x.clamp(0.0, w);
            let bottom_x1 = layout.resize.map_or(x1, |r| r.x).min(x1).clamp(0.0, w);
            ((0.0, x1), (0.0, bottom_x1), true, false)
        }
        Some(sb) => {
            let x0 = sb.right().clamp(0.0, w);
            let bottom_x0 = layout
                .resize
                .map_or(x0, |r| r.right())
                .max(x0)
                .clamp(0.0, w);
            ((x0, w), (bottom_x0, w), false, true)
        }
        None => ((0.0, w), (0.0, w), true, true),
    };
    let top_y = layout.card.y.clamp(0.0, h);
    let bottom_y = layout.card.bottom().clamp(top_y, h);
    let side_h = (bottom_y - top_y).max(0.0);
    let mut out = Vec::with_capacity(4);
    if layout.strip.is_none() {
        push_strip(
            &mut out,
            "window-frame-drag-top",
            Rect::new(top_span.0, 0.0, (top_span.1 - top_span.0).max(0.0), top_y),
            layout.toolbar > 0.0,
        );
    }
    push_strip(
        &mut out,
        "window-frame-drag-bottom",
        Rect::new(
            bottom_span.0,
            bottom_y,
            (bottom_span.1 - bottom_span.0).max(0.0),
            (h - bottom_y).max(0.0),
        ),
        false,
    );
    if has_left {
        let left_w = layout.card.x.clamp(0.0, w);
        push_strip(
            &mut out,
            "window-frame-drag-left",
            Rect::new(0.0, top_y, left_w, side_h),
            false,
        );
    }
    if has_right {
        let right_w = inset.min(w);
        push_strip(
            &mut out,
            "window-frame-drag-right",
            Rect::new((w - right_w).max(0.0), top_y, right_w, side_h),
            false,
        );
    }
    out
}

pub fn little_ardia_frame_drag_rects(
    width: f32,
    height: f32,
    card: Rect,
    full_screen: bool,
) -> Vec<FrameDragStrip> {
    if full_screen || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let top_y = card.y.clamp(0.0, height);
    let bottom_y = card.bottom().clamp(top_y, height);
    let side_h = (bottom_y - top_y).max(0.0);
    let mut out = Vec::with_capacity(3);
    push_strip(
        &mut out,
        "window-frame-drag-bottom",
        Rect::new(0.0, bottom_y, width, (height - bottom_y).max(0.0)),
        false,
    );
    push_strip(
        &mut out,
        "window-frame-drag-left",
        Rect::new(0.0, top_y, card.x.clamp(0.0, width), side_h),
        false,
    );
    let right_x = card.right().clamp(0.0, width);
    push_strip(
        &mut out,
        "window-frame-drag-right",
        Rect::new(right_x, top_y, (width - right_x).max(0.0), side_h),
        false,
    );
    out
}
