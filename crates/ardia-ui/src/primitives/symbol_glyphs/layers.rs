use super::*;

pub type SymbolLayerRenderer = fn(&SymbolRaster<'_>, u8) -> Option<SymbolMask>;

pub const MAX_SYMBOL_LAYER: u8 = 7;

static LAYER_RENDERER: OnceLock<SymbolLayerRenderer> = OnceLock::new();

type LayerCache = HashMap<(MaskKey, u8), Option<Arc<SymbolMask>>>;

fn layer_masks() -> &'static Mutex<LayerCache> {
    static LAYERS: OnceLock<Mutex<LayerCache>> = OnceLock::new();
    LAYERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_symbol_layer_renderer(renderer: SymbolLayerRenderer) -> bool {
    LAYER_RENDERER.set(renderer).is_ok()
}

pub fn cached_symbol_layer_mask(raster: &SymbolRaster<'_>, layer: u8) -> Option<Arc<SymbolMask>> {
    let renderer = *LAYER_RENDERER.get()?;
    if layer > MAX_SYMBOL_LAYER {
        return None;
    }
    let key = (MaskKey::new(raster)?, layer);
    if let Some(found) = layer_masks().lock().get(&key) {
        return found.clone();
    }
    let rendered = renderer(raster, layer)
        .filter(SymbolMask::is_well_formed)
        .filter(|mask| mask.alpha.iter().any(|value| *value > 0))
        .map(Arc::new);
    let mut cache = layer_masks().lock();
    if cache.len() >= MASK_LIMIT {
        cache.clear();
    }
    cache.insert(key, rendered.clone());
    rendered
}
