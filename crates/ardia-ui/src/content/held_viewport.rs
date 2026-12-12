use std::sync::Arc;

use ardia_state::TabId;
use ardia_state::model::{EffectiveLayout, Orientation};
use ardia_state::splits::{SplitSlot, SplitView};
use gpui::{AnyElement, Corners, IntoElement, ParentElement, Pixels, Styled, Window, div};

use crate::content::split_view::{Divider, build_split_geometry, cut, pane_rects, split_geometry};
use crate::window::browser_window::BrowserWindowView;
use crate::window::chrome::Chrome;
use crate::window::layout::{ChromeLayout, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raster {
    pub interface: f32,
    pub device: f32,
}

impl Raster {
    pub fn new(device: f32) -> Self {
        Raster {
            interface: crate::scale::current(),
            device,
        }
    }

    pub fn of(c: &Chrome) -> Self {
        Self::new(f32::from_bits(c.ui.scale_bits))
    }

    fn sane(self) -> Self {
        let usable = |s: f32| if s.is_finite() && s > 0.0 { s } else { 1.0 };
        Raster {
            interface: usable(self.interface),
            device: usable(self.device),
        }
    }

    pub fn dots_per_point(self) -> f32 {
        let sane = self.sane();
        sane.interface * sane.device
    }

    pub fn device_scale(self) -> f32 {
        self.sane().device
    }

    pub fn interface_scale(self) -> f32 {
        self.sane().interface
    }

    pub fn device_dots(self, points: f32) -> f32 {
        let sane = self.sane();
        let dots = points * sane.interface * sane.device;
        (dots.abs() - 0.5).ceil().copysign(dots)
    }

    pub fn points(self, dots: f32) -> f32 {
        let sane = self.sane();
        dots / sane.device / sane.interface
    }

    pub fn snap_pane(self, base_x: f32, local_x: f32, w: f32) -> (f32, f32) {
        let left = self.device_dots(base_x) + self.device_dots(local_x);
        (left, left + self.device_dots(w).max(0.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedSpan {
    pub vis_left: f32,
    pub vis_right: f32,
    pub vp_width: f32,
    pub placed_left: f32,
    pub clipped: bool,
}

pub fn place_held_pane(
    page_x: f32,
    visible: Rect,
    held_x: f32,
    viewport: Rect,
    raster: Raster,
) -> PlacedSpan {
    let (vis_left, vis_right) = raster.snap_pane(page_x, visible.x, visible.w);
    let (vp_left, vp_right) = raster.snap_pane(held_x, viewport.x, viewport.w);
    let vp_width = vp_right - vp_left;
    let clipped = vp_width > vis_right - vis_left;
    let placed_left = if clipped {
        vp_left.clamp(vis_right - vp_width, vis_left)
    } else {
        vis_left
    };
    PlacedSpan {
        vis_left,
        vis_right,
        vp_width,
        placed_left,
        clipped,
    }
}

pub fn quantize_held_card(
    card: Rect,
    native_page: Rect,
    split: Option<&SplitView>,
    gap: f32,
    raster: Raster,
) -> Rect {
    let (mut left, mut right) = raster.snap_pane(card.x, 0.0, card.w);
    let full = raster.snap_pane(native_page.x, 0.0, native_page.w);
    let cut_span = |sizes: &[f64]| {
        let held = cut(native_page.w, sizes, gap);
        match (held.first(), held.last()) {
            (Some(&(a, aw)), Some(&(b, bw))) => {
                let (l, _) = raster.snap_pane(native_page.x, a, aw);
                let (_, r) = raster.snap_pane(native_page.x, b, bw);
                (l, r.max(l))
            }
            _ => full,
        }
    };
    let (held_left, held_right) = match split {
        Some(split) if split.orientation == Orientation::Horizontal => {
            let sizes: Vec<f64> = split.slots.iter().map(SplitSlot::size).collect();
            cut_span(&sizes)
        }
        Some(split) => split
            .slots
            .iter()
            .filter_map(|slot| match slot {
                SplitSlot::Stack { stack_sizes, .. } => Some(cut_span(stack_sizes)),
                SplitSlot::Pane { .. } => None,
            })
            .fold(full, |best, cand| {
                if cand.1 - cand.0 < best.1 - best.0 {
                    cand
                } else {
                    best
                }
            }),
        None => full,
    };
    let excess = (right - left) - (held_right - held_left);
    if excess > 0.0 {
        let trim_left = (held_left - left).max(0.0).min(excess);
        left += trim_left;
        right = (right - (excess - trim_left)).max(left);
    }
    Rect::new(
        raster.points(left),
        card.y,
        raster.points(right - left),
        card.h,
    )
}

fn cut_within(
    page: Rect,
    native_page: Rect,
    sizes: &[f64],
    gap: f32,
    raster: Raster,
) -> Vec<(f32, f32)> {
    let spans: Vec<(f32, f32)> = cut(native_page.w, sizes, gap)
        .into_iter()
        .map(|(at, w)| raster.snap_pane(native_page.x, at, w))
        .collect();
    let gap_after = |i: usize| {
        spans
            .get(i)
            .zip(spans.get(i + 1))
            .map_or(0.0, |(&(_, a), &(b, _))| (b - a).max(0.0))
    };
    let (vis_left, vis_right) = raster.snap_pane(page.x, 0.0, page.w);
    let gap_total: f32 = (0..spans.len().saturating_sub(1)).map(gap_after).sum();
    let free_dev = (vis_right - vis_left - gap_total).max(0.0);
    let mut cursor = vis_left;
    let mut used = 0.0;
    sizes
        .iter()
        .enumerate()
        .map(|(index, share)| {
            let left = (free_dev - used).max(0.0);
            let cap = spans.get(index).map_or(left, |&(l, r)| r - l);
            let dev_w = if index + 1 == sizes.len() {
                left.min(cap)
            } else {
                let tail_cap: f32 = spans.iter().skip(index + 1).map(|&(l, r)| r - l).sum();
                let max_w = cap.min(left);
                let min_w = (left - tail_cap).max(0.0).min(max_w);
                (free_dev * *share as f32).round().clamp(min_w, max_w)
            };
            let out = (raster.points(cursor - vis_left), raster.points(dev_w));
            cursor += dev_w + gap_after(index);
            used += dev_w;
            out
        })
        .collect()
}

pub struct HeldSplit {
    pub panes: Vec<(TabId, Rect)>,
    pub dividers: Vec<Divider>,
    pub viewports: Vec<(TabId, Rect)>,
}

pub fn held_split_geometry(
    split: &SplitView,
    page: Rect,
    held_page: Option<Rect>,
    gap: f32,
    raster: Raster,
) -> HeldSplit {
    let Some(native_page) = held_page else {
        let (panes, dividers) = split_geometry(split, page.w, page.h, gap);
        return HeldSplit {
            panes,
            dividers,
            viewports: Vec::new(),
        };
    };
    let viewports = pane_rects(split, native_page.w, native_page.h, gap);
    let (panes, dividers) = build_split_geometry(split, page.w, page.h, gap, &|sizes| {
        cut_within(page, native_page, sizes, gap, raster)
    });
    HeldSplit {
        panes,
        dividers,
        viewports,
    }
}

pub fn visible_pane_rects(c: &Chrome, split: &SplitView, page: Rect) -> Vec<(TabId, Rect)> {
    held_split_geometry(
        split,
        page,
        c.ui.native_page,
        c.layout.frame.split_gap,
        Raster::of(c),
    )
    .panes
}

pub fn docked_corners_in(
    shape: Corners<Pixels>,
    rect: ardia_engine::Rect,
    visible: ardia_engine::Rect,
) -> Corners<Pixels> {
    let zero = gpui::px(0.0);
    let left = rect.x <= visible.x + 0.5;
    let top = rect.y <= visible.y + 0.5;
    let right = rect.x + rect.width >= visible.x + visible.width - 0.5;
    let bottom = rect.y + rect.height >= visible.y + visible.height - 0.5;
    let pick = |keep, radius| if keep { radius } else { zero };
    Corners {
        top_left: pick(left && top, shape.top_left),
        top_right: pick(right && top, shape.top_right),
        bottom_right: pick(right && bottom, shape.bottom_right),
        bottom_left: pick(left && bottom, shape.bottom_left),
    }
}

pub fn visible_devtools_rect(
    dt_size: [f32; 2],
    placed: PlacedSpan,
    clipped_height: Option<f32>,
    raster: Raster,
) -> ardia_engine::Rect {
    let dt_w = f64::from(dt_size[0].max(0.0).trunc());
    let dt_h = f64::from(dt_size[1].max(0.0).trunc());
    let (vis_x, vis_w) = if placed.clipped {
        let dev = raster.device_scale();
        let left = f64::from((placed.vis_left - placed.placed_left) / dev).clamp(0.0, dt_w);
        let right = f64::from((placed.vis_right - placed.placed_left) / dev).clamp(left, dt_w);
        (left, right - left)
    } else {
        (0.0, dt_w)
    };
    let vis_h = clipped_height.map_or(dt_h, |h| {
        f64::from((h.max(0.0) * raster.interface_scale()).trunc()).min(dt_h)
    });
    ardia_engine::Rect::new(vis_x, 0.0, vis_w, vis_h)
}

pub fn wrap_clipped_slot(
    element: AnyElement,
    page_x: f32,
    rect: Rect,
    held_x: f32,
    viewport: Rect,
    raster: Raster,
) -> AnyElement {
    let placed = place_held_pane(page_x, rect, held_x, viewport, raster);
    if !placed.clipped {
        return element;
    }
    let scale = raster.device_scale();
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(gpui::px((placed.placed_left - placed.vis_left) / scale))
                .w(gpui::px(placed.vp_width / scale))
                .child(element),
        )
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeldPageSpans {
    undocked: (f32, f32),
    unpaneled: (f32, f32),
    both: (f32, f32),
}

impl HeldPageSpans {
    pub(crate) fn new(card: Rect, undocked_width: f32) -> Self {
        HeldPageSpans {
            undocked: (0.0, undocked_width),
            unpaneled: (card.x, card.w),
            both: (0.0, undocked_width),
        }
    }

    pub(crate) fn undocked_width(&self) -> f32 {
        self.undocked.1
    }

    pub(crate) fn reserve_side_panel(&mut self, undocked_room: f32) {
        self.undocked.1 = (self.undocked.1 - undocked_room).max(0.0);
    }

    pub(crate) fn reserve_docks(&mut self, side: f32, clamp: impl Fn(f32) -> [f32; 2]) {
        for (span, reserve) in [
            (&mut self.undocked, side),
            (&mut self.unpaneled, 0.0),
            (&mut self.both, 0.0),
        ] {
            let [left, right] = clamp((span.1 - reserve).max(0.0));
            span.0 += left;
            span.1 = (span.1 - left - right).max(0.0);
        }
    }

    pub(crate) fn native_page(
        &self,
        page: Rect,
        layout: EffectiveLayout,
        inset: f32,
        dock_sliding: bool,
        panel_sliding: bool,
    ) -> Rect {
        let hold_dock = dock_sliding && layout != EffectiveLayout::TopStrip;
        let (x, width) = match (hold_dock, panel_sliding) {
            (true, true) => (inset + self.both.0, self.both.1),
            (true, false) => (inset + self.undocked.0, self.undocked.1),
            (false, true) => self.unpaneled,
            (false, false) => return page,
        };
        if width > page.w {
            Rect::new(x, page.y, width, page.h)
        } else {
            page
        }
    }
}

pub(crate) struct AttachPane {
    pub vp: Rect,
    pub placed: PlacedSpan,
    pub clipped_height: Option<f32>,
    pub clipped: bool,
}

pub(crate) fn held_attach_pane(
    live_page: Rect,
    held_origin: Rect,
    split_held: Option<&HeldSplit>,
    tab: &TabId,
    page_overhang: f32,
    raster: Raster,
) -> AttachPane {
    let find = |rects: &[(TabId, Rect)]| rects.iter().find_map(|(id, r)| (id == tab).then_some(*r));
    let split_pane = split_held.and_then(|s| {
        let vis = find(&s.panes)?;
        Some((vis, find(&s.viewports).unwrap_or(vis)))
    });
    let split = split_pane.is_some();
    let (vis, vp) = split_pane.unwrap_or_else(|| {
        (
            Rect::new(0.0, 0.0, live_page.w, live_page.h),
            crate::content::auto_hide::held_page(
                Rect::new(0.0, 0.0, held_origin.w, held_origin.h),
                page_overhang,
            ),
        )
    });
    let placed = place_held_pane(live_page.x, vis, held_origin.x, vp, raster);
    let overhang = page_overhang > 0.0 && !split;
    AttachPane {
        vp,
        placed,
        clipped_height: overhang.then_some(vis.h.min(vp.h)),
        clipped: placed.clipped || overhang,
    }
}

impl BrowserWindowView {
    pub(crate) fn prepare_held_page(
        &mut self,
        layout: &mut ChromeLayout,
        active_id: Option<&TabId>,
        dock_sliding: bool,
        panel_sliding: bool,
        window: &Window,
    ) -> Option<Rect> {
        let native_page = layout.native_page(dock_sliding, panel_sliding);
        let held_page = (native_page.w > layout.page().w).then_some(native_page);
        let scale = window.scale_factor();
        self.ui.scale_bits = scale.to_bits();
        self.ui.native_page = held_page;
        if let Some(held) = held_page {
            let split = active_id
                .and_then(|tab| self.state.split_of(tab.as_str()))
                .map(Arc::as_ref);
            layout.card = quantize_held_card(
                layout.card,
                held,
                split,
                layout.frame.split_gap,
                Raster::new(scale),
            );
        }
        self.layout = Some(*layout);
        held_page
    }

    pub(crate) fn held_split(
        &self,
        layout: &ChromeLayout,
        held_page: Option<Rect>,
        full_screen: bool,
        raster: Raster,
    ) -> Option<HeldSplit> {
        let tab = (!full_screen).then(|| self.state.active_tab(self.window_id.as_str()))??;
        let split = self.state.split_of(tab.id.as_str())?;
        Some(held_split_geometry(
            split,
            layout.page(),
            held_page,
            layout.frame.split_gap,
            raster,
        ))
    }

    pub(crate) fn active_pane(&self, page: Rect, tab: &TabId) -> Rect {
        let Some(split) = self.state.split_of(tab.as_str()) else {
            return page;
        };
        let gap = self.layout.map_or(0.0, |l| l.frame.split_gap);
        let raster = Raster::new(f32::from_bits(self.ui.scale_bits));
        held_split_geometry(split, page, self.ui.native_page, gap, raster)
            .panes
            .into_iter()
            .find(|(id, _)| id == tab)
            .map_or(page, |(_, r)| {
                Rect::new(page.x + r.x, page.y + r.y, r.w, r.h)
            })
    }
}
