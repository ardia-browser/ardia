#![cfg(target_os = "linux")]

use std::borrow::Cow;

use gpui::PlatformTextSystem;
use gpui_wgpu::CosmicTextSystem;

#[test]
fn old_os2_table_measures_cap_and_x_height_from_outlines() {
    let mut bytes = include_bytes!("../../gpui/resources/fonts/lilex/Lilex-Regular.ttf").to_vec();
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
    assert!(
        metrics.cap_height > 0.0,
        "cap_height was {}",
        metrics.cap_height
    );
    assert!(metrics.x_height > 0.0, "x_height was {}", metrics.x_height);
}
