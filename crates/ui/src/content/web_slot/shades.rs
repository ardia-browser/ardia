use std::rc::Rc;

use engine::Rect;
use gpui::{Bounds, DevicePixels, ForeignWindowShade, ForeignWindowShadow, Pixels, Window};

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
    bounds: Bounds<Pixels>,
    radius: f32,
    shadows: &[gpui::BoxShadow],
) {
    let window_id = window.window_handle().window_id();
    let scale = window.scale_factor();
    let radius = hole_radius(radius, crate::scale::current(), window.paint_scale(), scale) as f32;
    let Some(caster) = covering_frame(bounds, scale) else {
        return;
    };
    let Some(mask) = covering_frame(window.content_mask().bounds, scale) else {
        return;
    };
    let opacity = window.element_opacity();
    if opacity <= 0.0 {
        return;
    }
    for shadow in shadows.iter().filter(|shadow| !shadow.inset) {
        let shape = (bounds + shadow.offset).dilate(shadow.spread_radius);
        let Some(frame) = covering_frame(shape, scale) else {
            continue;
        };
        let spread = gpui::spread_corner_radius(gpui::px(radius / scale), shadow.spread_radius);
        let cast = ForeignWindowShadow {
            bounds: device_bounds(frame),
            caster: device_bounds(caster),
            mask: device_bounds(mask),
            radius: f32::from(spread) * scale,
            caster_radius: radius,
            blur: f32::from(shadow.blur_radius) * scale,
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
