#![cfg(target_os = "linux")]

use std::borrow::Cow;

use gpui::PlatformTextSystem;
use gpui_wgpu::CosmicTextSystem;

#[test]
fn old_os2_table_measures_cap_and_x_height_from_outlines() {
    let original = include_bytes!("../../gpui/resources/fonts/lilex/Lilex-Regular.ttf").to_vec();
    let reference = CosmicTextSystem::new_without_system_fonts("Lilex");
    reference
        .add_fonts(vec![Cow::Owned(original.clone())])
        .unwrap();
    let expected_id = reference.font_id(&gpui::font("Lilex")).unwrap();
    let expected = reference.font_metrics(expected_id);

    let mut bytes = original;
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut patched = false;
    for i in 0..num_tables {
        let entry = 12 + i * 16;
        if &bytes[entry..entry + 4] == b"OS/2" {
            let offset = u32::from_be_bytes([
                bytes[entry + 8],
                bytes[entry + 9],
                bytes[entry + 10],
                bytes[entry + 11],
            ]) as usize;
            bytes[offset] = 0;
            bytes[offset + 1] = 1;
            bytes[entry + 12..entry + 16].copy_from_slice(&86u32.to_be_bytes());
            patched = true;
            break;
        }
    }
    assert!(patched);
    let system = CosmicTextSystem::new_without_system_fonts("Lilex");
    system.add_fonts(vec![Cow::Owned(bytes)]).unwrap();
    let font_id = system.font_id(&gpui::font("Lilex")).unwrap();
    let metrics = system.font_metrics(font_id);
    assert_eq!(metrics.units_per_em, expected.units_per_em);
    assert!(
        metrics.x_height > 0.0
            && metrics.x_height < metrics.cap_height
            && metrics.cap_height <= metrics.ascent
    );
    let tolerance = 0.05 * metrics.units_per_em as f32;
    assert!(
        (metrics.cap_height - expected.cap_height).abs() <= tolerance,
        "cap_height {} vs expected {}",
        metrics.cap_height,
        expected.cap_height
    );
    assert!(
        (metrics.x_height - expected.x_height).abs() <= tolerance,
        "x_height {} vs expected {}",
        metrics.x_height,
        expected.x_height
    );
}
