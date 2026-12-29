use super::*;
use glow_pixels::texels;
use ui::ntp::power_up::HALO_INSET;

fn request() -> PowerUpRequest {
    PowerUpRequest {
        key: "rays".into(),
        page: [1200.0, 800.0],
        halo: [274.0, 330.0, 652.0, 112.0],
        palette: vec![[0.9, 0.2, 0.1, 1.0], [0.1, 0.4, 0.9, 1.0]],
        dark: true,
        corner_radius: 22.0,
        speed: 1.0,
        origin: 0.5,
    }
}

#[test]
fn the_page_blends_stops_in_oklab_and_follows_the_origin() {
    let mut request = request();
    request.origin = 0.35;
    request.palette = vec![[0.0, 0.0, 0.0, 1.0], [1.0; 4]];
    let render = |r: &PowerUpRequest| {
        let (w, h, pixels) = metal::page_through_core_animation(
            r,
            0.6,
            objc2_metal::MTLPixelFormat::RGBA32Float,
            PAGE_SCALE,
        )
        .expect("the floating point wash renders");
        for p in &pixels {
            assert!(p.iter().all(|v| v.is_finite()));
            assert!(p[..3].iter().all(|&c| c >= 0.0 && c <= p[3] + 1e-5));
        }
        let at = |x: f32| pixels[(h / 12) * w + (x * w as f32) as usize];
        let center = at(r.origin);
        assert!(center[3] > 0.08 && at(0.8)[3] < center[3] * 0.2);
        let lightness = |p: [f32; 4]| oklab(p.map(|v| v / p[3]))[0];
        [at(r.origin - 0.13), center, at(r.origin + 0.13)].map(lightness)
    };
    let forward = render(&request);
    request.palette.reverse();
    let backward = render(&request);
    assert!(forward[2] - forward[0] > 0.4 && backward[0] - backward[2] > 0.4);
    assert!((forward[1] + backward[1] - 1.0).abs() < 0.04);
}

#[test]
fn the_halo_tapers_before_every_border_in_both_modes() {
    let mut request = request();
    let mut peaks = Vec::new();
    for dark in [false, true] {
        request.dark = dark;
        let image = metal::delivered_halo_image(&request, 0.6).expect("halo renders");
        let (w, h, pixels) = texels(&image);
        let pad = (HALO_INSET * HALO_SCALE) as usize;
        for (index, pixel) in pixels.iter().enumerate() {
            let (x, y) = (index % w, index / w);
            if x.min(w - 1 - x).min(y).min(h - 1 - y) < 4 {
                assert_eq!(*pixel, [0.0; 4], "border at {x},{y}");
            }
        }
        let at = |x: usize, y: usize| pixels[y * w + x];
        let rim = at(w / 2, pad - 1);
        let skirt = at(w / 2, pad / 2);
        assert!(rim[3] > 0.2 && skirt[3] > 0.0 && skirt[3] < rim[3] * 0.25);
        assert!(at(pad, pad)[3] < rim[3] * 0.7);
        assert!(rim[0] > at(w / 2, h - pad)[0] + 0.4);
        assert_eq!(at(w / 2, h / 2), [0.0; 4]);
        peaks.push(rim[3]);
    }
    assert!(peaks[1] > peaks[0]);
}

#[test]
fn straight_alpha_preserves_constant_color_with_and_without_blur() {
    let mut request = request();
    request.palette = vec![[0.25, 0.5, 1.0, 0.8]];
    for image in [
        metal::delivered_page_image(&request, 0.6).expect("blurred wash"),
        metal::delivered_halo_image(&request, 0.6).expect("unblurred halo"),
    ] {
        let (_, _, pixels) = texels(&image);
        let peak = pixels.iter().max_by(|a, b| a[3].total_cmp(&b[3])).unwrap();
        assert!(peak[3] > 0.06 && peak[3] < 0.5);
        for (actual, expected) in peak[..3].iter().zip(request.palette[0]) {
            assert!((actual - expected).abs() < 0.05, "{peak:?}");
        }
    }
}
