use super::*;

pub const RAIL_MARKS: [Mark; 4] = [MEDIA, DOWNLOADS, PROFILES, HISTORY];
pub const FOOTER_MARKS: [Mark; 4] = [DOWNLOADS, ARCHIVE, FINISHED, BLOCKED];

pub fn warm_masks(marks: &[Mark], point: f32, weights: &[SymbolWeight], scale: f32) -> usize {
    let mut drawn = 0;
    for mark in marks {
        for weight in weights {
            let name = drawn_symbol_name(mark.symbol);
            let raster = SymbolRaster {
                name: &name,
                point_size: point,
                weight: *weight,
                scale,
            };
            if cached_symbol_mask(&raster, 1.0).is_none() {
                continue;
            }
            drawn += 1;
            for layer in mark.layers {
                if let Cut::Layer(index) = layer.symbol
                    && cached_symbol_layer_mask(&raster, index).is_some()
                {
                    drawn += 1;
                }
            }
        }
    }
    drawn
}

static WARMED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

pub fn warm_library(scale: f32, rail_point: f32, footer_point: f32) {
    let key = hundredths(scale);
    {
        let Ok(mut warmed) = WARMED.lock() else {
            return;
        };
        if warmed.contains(&key) {
            return;
        }
        warmed.push(key);
    }
    let _ = std::thread::Builder::new()
        .name("ardia-library-warm".into())
        .spawn(move || {
            warm_masks(&FOOTER_MARKS, footer_point, &[SymbolWeight::Regular], scale);
            warm_masks(
                &RAIL_MARKS,
                rail_point,
                &[SymbolWeight::Regular, SymbolWeight::Semibold],
                scale,
            );
        });
}

#[derive(IntoElement)]
pub struct Warm {
    pub rail_point: f32,
    pub footer_point: f32,
}

impl RenderOnce for Warm {
    fn render(self, window: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        warm_library(window.scale_factor(), self.rail_point, self.footer_point);
        gpui::div().absolute()
    }
}
