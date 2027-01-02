use std::rc::Rc;

use engine::Rect;
use gpui::{Bounds, DevicePixels, ForeignWindowShade, ForeignWindowShadow, Window};

use super::{Measured, OPEN_SLOTS, covering_frame, hole_radius};
use crate::content::page_cuts::shade_id;

pub(super) fn page_shades(measured: &Measured) -> Vec<ForeignWindowShade> {
    let mut shades: Vec<ForeignWindowShade> = Vec::new();
    for (below, opacity) in &measured.shades {
        for (tab, slot) in measured.frames.iter().take(*below) {
            let id = shade_id(tab);
            match shades.iter_mut().find(|shade| shade.id == id) {
                Some(shade) => shade.opacity = shade.opacity.max(*opacity),
                None => shades.push(ForeignWindowShade {
                    id,
                    bounds: device_bounds(slot.frame),
                    opacity: *opacity,
                    shadows: Vec::new(),
                }),
            }
        }
    }
    for (below, shadow) in &measured.shadows {
        for (tab, slot) in measured.frames.iter().take(*below) {
            let id = shade_id(tab);
            match shades.iter_mut().find(|shade| shade.id == id) {
                Some(shade) if shade.opacity > 0.0 => {}
                Some(shade) => shade.shadows.push(*shadow),
                None => shades.push(ForeignWindowShade {
                    id,
                    bounds: device_bounds(slot.frame),
                    opacity: 0.0,
                    shadows: vec![*shadow],
                }),
            }
        }
    }
    shades
}

fn device_bounds(frame: Rect) -> Bounds<DevicePixels> {
    let device = |value: f64| DevicePixels(value.round() as i32);
    Bounds {
        origin: gpui::point(device(frame.x), device(frame.y)),
        size: gpui::size(device(frame.width), device(frame.height)),
    }
}

pub(super) fn record_shadows(
    window: &Window,
    drawn: &gpui::Hitbox,
    radius: f32,
    shadows: &[gpui::BoxShadow],
) {
    let window_id = window.window_handle().window_id();
    let scale = window.scale_factor();
    let (across, down) = window.paint_scale_xy();
    let shrink = across.min(down);
    let rounded =
        |paint_scale: f32| hole_radius(radius, crate::scale::current(), paint_scale, scale) as f32;
    let Some(caster) = covering_frame(drawn.bounds, scale) else {
        return;
    };
    let Some(mask) = covering_frame(drawn.content_mask.bounds, scale) else {
        return;
    };
    let opacity = window.element_opacity();
    if opacity <= 0.0 {
        return;
    }
    for shadow in shadows.iter().filter(|shadow| !shadow.inset) {
        let (wider, taller) = (shadow.spread_radius * across, shadow.spread_radius * down);
        let shape = Bounds {
            origin: drawn.bounds.origin
                + gpui::point(
                    shadow.offset.x * across - wider,
                    shadow.offset.y * down - taller,
                ),
            size: drawn.bounds.size + gpui::size(wider * 2.0, taller * 2.0),
        };
        let Some(frame) = covering_frame(shape, scale) else {
            continue;
        };
        let spread = gpui::spread_corner_radius(
            gpui::px(rounded(shrink) / scale),
            shadow.spread_radius * shrink,
        );
        let cast = ForeignWindowShadow {
            bounds: device_bounds(frame),
            caster: device_bounds(caster),
            mask: device_bounds(mask),
            radius: f32::from(spread) * scale,
            caster_radius: rounded(window.paint_scale()),
            blur: f32::from(shadow.blur_radius) * shrink * scale,
            color: shadow.color.opacity(opacity),
        };
        let push = move || {
            if let Some(measured) = OPEN_SLOTS.with_borrow(|open| open.get(&window_id).cloned()) {
                let mut measured = measured.borrow_mut();
                let below = measured.frames.len();
                measured.shadows.push((below, cast));
            }
        };
        push();
        crate::window::parts::on_reuse(|| {
            Rc::new(move |_: &mut gpui::Window, _: &mut gpui::App| push())
        });
    }
}
