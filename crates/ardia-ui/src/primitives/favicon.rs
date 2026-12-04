use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::scale::px;
use ardia_state::ProfileId;
use base64::Engine as _;
use gpui::{
    AnyElement, FontWeight, Image, ImageCacheError, ImageFormat, ImageSource, IntoElement,
    ObjectFit, SharedString, div, img, prelude::*,
};

use crate::host::UiHost;
use crate::look::Palette;
use crate::pages::InternalPage;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::site_icons::{SiteIcon, site_icon};

const MAX_CACHED: usize = 384;
pub const MAX_DATA_URI: usize = 256 * 1024;
pub const DATA_URI_SIDE: u32 = 256;

thread_local! {
    static DECODED: RefCell<HashMap<u64, Option<Arc<Image>>>> = RefCell::new(HashMap::new());
}

pub type InkFn = dyn Fn([u8; 4]) -> Option<Arc<Image>> + Send + Sync;

#[derive(Clone)]
pub enum FaviconInker {
    Light(Arc<InkFn>),
    DarkClassic(Arc<Image>),
}

impl FaviconInker {
    pub fn new(ink: impl Fn([u8; 4]) -> Option<Arc<Image>> + Send + Sync + 'static) -> Self {
        Self::Light(Arc::new(ink))
    }

    pub fn ink(&self, color: [u8; 4]) -> Option<Arc<Image>> {
        match self {
            Self::Light(ink) => ink(color),
            Self::DarkClassic(_) => None,
        }
    }
}

impl std::fmt::Debug for FaviconInker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FaviconInker")
    }
}

impl PartialEq for FaviconInker {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Light(a), Self::Light(b)) => Arc::ptr_eq(a, b),
            (Self::DarkClassic(a), Self::DarkClassic(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

pub fn ink_rgba(color: gpui::Hsla) -> [u8; 4] {
    let rgba = gpui::Rgba::from(color);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(rgba.r), byte(rgba.g), byte(rgba.b), byte(rgba.a)]
}

pub fn template_ink(p: &Palette) -> Option<[u8; 4]> {
    (!p.dark).then(|| ink_rgba(p.text))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Favicon {
    Image(Arc<Image>),
    Template {
        image: Arc<Image>,
        inker: FaviconInker,
    },
    Remote {
        url: SharedString,
        letter: Option<char>,
        site: Option<SiteIcon>,
    },
    Emoji(SharedString),
    Symbol(SharedString),
    Letter(char),
    Glyph(Icon),
    Site(SiteIcon),
    NewTab,
}

fn format_of(mime: &str) -> Option<ImageFormat> {
    Some(match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/svg+xml" => ImageFormat::Svg,
        "image/bmp" => ImageFormat::Bmp,
        "image/x-icon" | "image/vnd.microsoft.icon" | "image/ico" => ImageFormat::Ico,
        _ => return None,
    })
}

pub fn decode_data_uri(uri: &str) -> Option<Arc<Image>> {
    if uri.len() > MAX_DATA_URI {
        return None;
    }
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mut parts = meta.split(';');
    let format = format_of(parts.next()?)?;
    let base64 = parts.any(|part| part.eq_ignore_ascii_case("base64"));
    let bytes = if base64 {
        base64::engine::general_purpose::STANDARD
            .decode(payload.trim().as_bytes())
            .ok()?
    } else {
        payload.as_bytes().to_vec()
    };
    if bytes.is_empty() {
        return None;
    }
    if format == ImageFormat::Svg {
        return Some(Arc::new(Image::from_bytes(format, bytes)));
    }
    let raster = super::web_image::thumbnail(&bytes, DATA_URI_SIDE)?;
    let mut png = std::io::Cursor::new(Vec::new());
    raster.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        png.into_inner(),
    )))
}

pub fn cached_data_uri(uri: &str) -> Option<Arc<Image>> {
    let mut hasher = DefaultHasher::new();
    uri.hash(&mut hasher);
    let key = hasher.finish();
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
        let decoded = decode_data_uri(uri);
        cache.insert(key, decoded.clone());
        decoded
    })
}

pub fn initial_of(label: &str) -> char {
    label
        .trim_start_matches("www.")
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('•', |c| c.to_uppercase().next().unwrap_or(c))
}

fn looks_like_emoji(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    (!first.is_ascii() || text.contains('\u{20E3}')) && text.chars().count() <= 8
}

pub fn favicon_of(
    url: &str,
    favicon: Option<&str>,
    custom_icon: Option<&str>,
    label: &str,
) -> Favicon {
    if let Some(custom) = custom_icon.map(str::trim).filter(|c| !c.is_empty()) {
        if let Some(name) = crate::icon_picker::symbols::icon_symbol(Some(custom))
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            return Favicon::Symbol(SharedString::from(name.to_owned()));
        }
        if looks_like_emoji(custom) {
            return Favicon::Emoji(SharedString::from(custom.to_owned()));
        }
        if let Some(image) = custom
            .starts_with("data:")
            .then(|| cached_data_uri(custom))
            .flatten()
        {
            return Favicon::Image(image);
        }
    }
    let _ = label;
    if url.is_empty() || matches!(InternalPage::of(url), Some(InternalPage::NewTab)) {
        return Favicon::NewTab;
    }
    let letter = host_initial(url);
    let site = site_icon(url);
    let fallback = fallback_favicon(site, letter);
    match favicon.map(str::trim).filter(|f| !f.is_empty()) {
        Some(data) if data.starts_with("data:") => cached_data_uri(data)
            .map(Favicon::Image)
            .unwrap_or(fallback),
        Some(remote) if is_remote_icon(remote) => Favicon::Remote {
            url: SharedString::from(remote.to_owned()),
            letter,
            site,
        },
        _ => fallback,
    }
}

struct TabFaviconMemo {
    url: String,
    favicon: Option<String>,
    custom_icon: Option<String>,
    shown: Favicon,
}

const MAX_TAB_FAVICONS: usize = 4096;

thread_local! {
    static TAB_FAVICONS: RefCell<HashMap<ardia_state::TabId, TabFaviconMemo>> =
        RefCell::new(HashMap::new());
}

pub fn tab_favicon_of(tab: &ardia_state::tabs::Tab) -> Favicon {
    let favicon = tab.favicon.as_deref();
    let custom_icon = tab.custom_icon.as_deref();
    let hit = TAB_FAVICONS.with(|memo| {
        memo.borrow()
            .get(&tab.id)
            .filter(|memo| {
                memo.url == tab.url
                    && memo.favicon.as_deref() == favicon
                    && memo.custom_icon.as_deref() == custom_icon
            })
            .map(|memo| memo.shown.clone())
    });
    if let Some(shown) = hit {
        return shown;
    }
    let shown = favicon_of(&tab.url, favicon, custom_icon, "");
    TAB_FAVICONS.with(|memo| {
        let mut memo = memo.borrow_mut();
        if memo.len() >= MAX_TAB_FAVICONS {
            memo.clear();
        }
        memo.insert(
            tab.id.clone(),
            TabFaviconMemo {
                url: tab.url.clone(),
                favicon: tab.favicon.clone(),
                custom_icon: tab.custom_icon.clone(),
                shown: shown.clone(),
            },
        );
    });
    shown
}

fn fallback_favicon(site: Option<SiteIcon>, letter: Option<char>) -> Favicon {
    match (site, letter) {
        (Some(site), _) => Favicon::Site(site),
        (None, Some(letter)) => Favicon::Letter(letter),
        (None, None) => Favicon::Glyph(Icon::Globe),
    }
}

pub const FAVICON_HAIR_RADIUS: f32 = 2.0;
pub const FAVICON_CONTROL_RADIUS: f32 = 4.0;
pub const FAVICON_CONTROL_ABOVE: f32 = 18.0;

pub fn favicon_radius(side: f32) -> f32 {
    if side > FAVICON_CONTROL_ABOVE {
        FAVICON_CONTROL_RADIUS
    } else {
        FAVICON_HAIR_RADIUS
    }
}

pub fn white_glyph_pixels(source: &image::RgbaImage) -> image::RgbaImage {
    image::RgbaImage::from_fn(source.width(), source.height(), |x, y| {
        image::Rgba([255, 255, 255, source.get_pixel(x, y)[3]])
    })
}

pub fn downscaled(raster: &image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    let premultiplied = image::Rgba32FImage::from_fn(raster.width(), raster.height(), |x, y| {
        let [r, g, b, a] = raster.get_pixel(x, y).0.map(|v| f32::from(v) / 255.0);
        image::Rgba([r * a, g * a, b * a, a])
    });
    let resized = image::imageops::resize(
        &premultiplied,
        width,
        height,
        image::imageops::FilterType::Lanczos3,
    );
    image::RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = resized.get_pixel(x, y).0;
        let alpha = a.clamp(0.0, 1.0);
        let channel = |value: f32| {
            let straight = if alpha > 0.0 { value / alpha } else { 0.0 };
            (straight.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        image::Rgba([
            channel(r),
            channel(g),
            channel(b),
            (alpha * 255.0).round() as u8,
        ])
    })
}

pub fn fit_within(raster: image::RgbaImage, side: u32) -> image::RgbaImage {
    let (width, height) = raster.dimensions();
    if width <= side && height <= side {
        return raster;
    }
    let scale = side as f32 / width.max(height) as f32;
    let fit = |extent: u32| ((extent as f32 * scale).round() as u32).clamp(1, side);
    downscaled(&raster, fit(width), fit(height))
}

pub const MAX_DEVICE_ICON_SOURCE: u32 = 1024;

fn shrinkable(image: &Image, white: bool) -> bool {
    match image.format {
        ImageFormat::Png => true,
        ImageFormat::Jpeg | ImageFormat::Webp => white,
        _ => false,
    }
}

pub fn device_icon(bytes: &[u8], device_side: u32, white: bool) -> Option<Arc<gpui::RenderImage>> {
    let decoded = super::web_image::thumbnail(bytes, MAX_DEVICE_ICON_SOURCE)?;
    let mut pixels = fit_within(decoded, device_side.max(1));
    if white {
        pixels = white_glyph_pixels(&pixels);
    } else {
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
    }
    Some(Arc::new(gpui::RenderImage::new([image::Frame::new(
        pixels,
    )])))
}

enum DeviceIcon {}

impl gpui::Asset for DeviceIcon {
    type Source = (Arc<Image>, u32);
    type Output = Result<Arc<gpui::RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        _: &mut gpui::App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let (image, device_side) = source;
        async move {
            device_icon(&image.bytes, device_side, false).ok_or_else(|| {
                ImageCacheError::Io(Arc::new(std::io::Error::other("the icon didn't decode")))
            })
        }
    }
}

pub const WHITE_GLYPHS_KEPT: usize = 64;

type WhiteGlyphs = HashMap<(u64, u32), Option<Arc<gpui::RenderImage>>>;

thread_local! {
    static WHITE_GLYPHS: RefCell<WhiteGlyphs> = RefCell::new(HashMap::new());
}

fn white_glyph_image(source: &Image, device_side: u32) -> Option<Arc<gpui::RenderImage>> {
    WHITE_GLYPHS.with(|glyphs| {
        let mut glyphs = glyphs.borrow_mut();
        if glyphs.len() >= WHITE_GLYPHS_KEPT && !glyphs.contains_key(&(source.id, device_side)) {
            glyphs.clear();
        }
        glyphs
            .entry((source.id, device_side))
            .or_insert_with(|| {
                let made = device_icon(&source.bytes, device_side, true);
                if made.is_some() {
                    ardia_telemetry::counts::count("tile_white_glyphs");
                }
                made
            })
            .clone()
    })
}

pub fn white_glyph(favicon: &Favicon, side: f32) -> Option<AnyElement> {
    let source = match favicon {
        Favicon::Image(image) | Favicon::Template { image, .. } => Arc::clone(image),
        _ => return None,
    };
    if !shrinkable(&source, true) {
        return None;
    }
    let glyph = ImageSource::Custom(Arc::new(move |window, _| {
        let device_side = (f32::from(px(side)) * window.scale_factor()).round() as u32;
        white_glyph_image(&source, device_side).map(Ok)
    }));
    Some(
        div()
            .debug_selector(|| "tile-white-glyph".into())
            .flex_none()
            .size(px(side))
            .child(img(glyph).size_full().object_fit(ObjectFit::Contain))
            .into_any_element(),
    )
}

fn rounded_image(image: Arc<Image>, side: f32) -> AnyElement {
    let source = if shrinkable(&image, false) {
        ImageSource::Custom(Arc::new(move |window, cx| {
            let device_side = (f32::from(px(side)) * window.scale_factor()).round() as u32;
            window.use_asset::<DeviceIcon>(&(Arc::clone(&image), device_side), cx)
        }))
    } else {
        ImageSource::Image(image)
    };
    img(source)
        .flex_none()
        .size(px(side))
        .rounded(px(favicon_radius(side)))
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

pub fn host_initial(url: &str) -> Option<char> {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https" | "ftp")) {
        return None;
    }
    let host = ardia_state::omnibox::url::host_of(url);
    let numeric = !host.is_empty() && host.chars().all(|c| c.is_ascii_digit() || c == '.');
    if host.is_empty() || numeric || host.starts_with('[') {
        return None;
    }
    let shown = ardia_state::omnibox::url::display_host(&host);
    let first = shown.chars().next()?;
    first.to_uppercase().next()
}

pub fn is_remote_icon(url: &str) -> bool {
    let scheme = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    scheme.starts_with("https://") || scheme.starts_with("http://")
}

pub fn resolve_favicon(favicon: Favicon, host: &dyn UiHost, profile: &ProfileId) -> Favicon {
    match favicon {
        Favicon::Remote { url, letter, site } => match host.favicon_image(profile, &url) {
            Some(image) => match host.favicon_inker(&url) {
                Some(inker) => Favicon::Template { image, inker },
                None => Favicon::Image(image),
            },
            None => fallback_favicon(site, letter),
        },
        other => other,
    }
}

pub fn page_favicon_of(host: &dyn UiHost, profile: &ProfileId, page: &str) -> Option<Favicon> {
    let image = host.page_favicon(profile, page)?;
    Some(match host.page_favicon_inker(profile, page) {
        Some(inker) => Favicon::Template { image, inker },
        None => Favicon::Image(image),
    })
}

fn shows_page_icon(favicon: &Favicon) -> bool {
    matches!(
        favicon,
        Favicon::Remote { .. } | Favicon::Site(_) | Favicon::Letter(_) | Favicon::Glyph(_)
    )
}

pub fn resolve_tab_favicon(
    favicon: Favicon,
    page: &str,
    live: bool,
    host: &dyn UiHost,
    profile: &ProfileId,
) -> Favicon {
    if !shows_page_icon(&favicon) {
        return resolve_favicon(favicon, host, profile);
    }
    if live && matches!(favicon, Favicon::Remote { .. }) {
        let downloaded = resolve_favicon(favicon.clone(), host, profile);
        if matches!(downloaded, Favicon::Image(_) | Favicon::Template { .. }) {
            return downloaded;
        }
    }
    page_favicon_of(host, profile, page).unwrap_or_else(|| resolve_favicon(favicon, host, profile))
}

pub fn resolve_page_favicon(
    favicon: Favicon,
    page: &str,
    host: &dyn UiHost,
    profile: &ProfileId,
) -> Favicon {
    resolve_tab_favicon(favicon, page, false, host, profile)
}

pub const LETTER_TILE_RATIO: f32 = 14.0 / 16.0;
pub const LETTER_TILE_RADIUS: f32 = 0.32;
pub const LETTER_GLYPH_SCALE: f32 = 0.64;

pub fn letter_tile(letter: char, side: f32, p: &Palette) -> AnyElement {
    let tile = (side * LETTER_TILE_RATIO).round();
    let glyph = crate::primitives::cap_letter::initial_glyph(
        tile,
        crate::primitives::cap_letter::RETINA_PIXELS_PER_POINT,
    );
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(tile))
                .rounded(px(tile * LETTER_TILE_RADIUS))
                .bg(p.favicon_tile)
                .child(crate::primitives::cap_letter::cap_centered_letter(
                    letter.to_string(),
                    tile,
                    glyph,
                    FontWeight::SEMIBOLD,
                    p.text_secondary,
                )),
        )
        .into_any_element()
}

const NEW_TAB_MARK_PNG: &[u8] = include_bytes!("../../assets/new-tab-mark.png");

pub fn new_tab_mark_png() -> &'static [u8] {
    NEW_TAB_MARK_PNG
}

pub fn new_tab_mark(side: f32, color: gpui::Hsla) -> AnyElement {
    crate::primitives::symbol_glyphs::tinted_png_mask(NEW_TAB_MARK_PNG, side, color)
}

pub const NEW_TAB_MARK_ALPHA: f32 = 0.28;
pub const NEW_TAB_MARK_ALPHA_LIGHT: f32 = 0.3;

pub fn render_favicon(favicon: &Favicon, side: f32, p: &Palette) -> AnyElement {
    match favicon {
        Favicon::Image(image) => rounded_image(Arc::clone(image), side),
        Favicon::Template { image, inker } => {
            let shown = template_ink(p)
                .and_then(|ink| inker.ink(ink))
                .unwrap_or_else(|| Arc::clone(image));
            rounded_image(shown, side)
        }
        Favicon::Site(site) => rounded_image(site.image(p.dark), side),
        Favicon::Remote { letter, site, .. } => {
            render_favicon(&fallback_favicon(*site, *letter), side, p)
        }
        Favicon::Glyph(glyph) => div()
            .flex_none()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(*glyph, (side - 2.0).max(1.0), p.text_secondary).fit_within(side, side))
            .into_any_element(),
        Favicon::Emoji(emoji) => div()
            .flex_none()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(side - 2.0))
            .line_height(px(side))
            .child(emoji.clone())
            .into_any_element(),
        Favicon::Symbol(name) => div()
            .flex_none()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .child(
                crate::primitives::icons::symbol_icon(
                    name.clone(),
                    Icon::Globe,
                    (side - 3.0).max(1.0),
                    p.icon,
                )
                .weight(crate::icon_picker::symbols::SymbolWeight::Medium),
            )
            .into_any_element(),
        Favicon::Letter(letter) => letter_tile(*letter, side, p),
        Favicon::NewTab => new_tab_mark(
            side,
            p.mark.opacity(if p.dark {
                NEW_TAB_MARK_ALPHA
            } else {
                NEW_TAB_MARK_ALPHA_LIGHT
            }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_white_glyph_cache_keeps_at_most_its_bound() {
        for shade in 0..=(WHITE_GLYPHS_KEPT * 2) as u8 {
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(4, 4, image::Rgba([shade, 0, 0, 255]))
                .write_to(&mut png, image::ImageFormat::Png)
                .expect("encodes");
            let source = Image::from_bytes(ImageFormat::Png, png.into_inner());
            assert!(white_glyph_image(&source, 16).is_some());
            assert!(WHITE_GLYPHS.with(|glyphs| glyphs.borrow().len()) <= WHITE_GLYPHS_KEPT);
        }
    }

    #[test]
    fn icons_shrink_to_the_device_pixels_they_fill_in_gpui_channel_order() {
        let big = image::RgbaImage::from_pixel(64, 48, image::Rgba([200, 10, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        big.write_to(&mut png, image::ImageFormat::Png)
            .expect("encodes");
        let png = png.into_inner();
        let side = |image: &gpui::RenderImage| {
            let size = image.size(0);
            (size.width.0, size.height.0)
        };
        let at_1x = device_icon(&png, 16, false).expect("decodes");
        assert_eq!(side(&at_1x), (16, 12));
        assert_eq!(at_1x.as_bytes(0).expect("pixels")[..4], [30, 10, 200, 255]);
        assert_eq!(
            side(&device_icon(&png, 32, false).expect("decodes")),
            (32, 24)
        );
        assert_eq!(
            side(&device_icon(&png, 128, false).expect("decodes")),
            (64, 48)
        );
        let white = device_icon(&png, 16, true).expect("decodes");
        assert_eq!(
            white.as_bytes(0).expect("pixels")[..4],
            [255, 255, 255, 255]
        );
        assert!(device_icon(&[1, 2, 3], 16, false).is_none());
        let mut wide = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(
            MAX_DEVICE_ICON_SOURCE * 2,
            MAX_DEVICE_ICON_SOURCE / 2,
            image::Rgba([200, 10, 30, 255]),
        )
        .write_to(&mut wide, image::ImageFormat::Png)
        .expect("encodes");
        let fitted = device_icon(&wide.into_inner(), 16, false).expect("decodes");
        assert_eq!(side(&fitted), (16, 4));
    }

    #[test]
    fn downscaling_keeps_edges_free_of_dark_fringes() {
        let big = image::RgbaImage::from_fn(144, 144, |x, y| {
            let inside = (24..120).contains(&x) && (40..104).contains(&y);
            if inside {
                image::Rgba([234, 51, 35, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let small = downscaled(&big, 32, 32);
        assert_eq!(small.dimensions(), (32, 32));
        for pixel in small.pixels() {
            let [r, g, b, a] = pixel.0;
            if a >= 16 {
                assert!(r >= 220, "a dark fringe crept in: {:?}", pixel.0);
                assert!(g <= 70 && b <= 55, "{:?}", pixel.0);
            }
        }
        assert_eq!(small.get_pixel(0, 0).0[3], 0);
        assert_eq!(small.get_pixel(16, 16).0, [234, 51, 35, 255]);
    }

    const DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn an_inline_icon_reaches_the_ui_as_a_small_png_of_our_own() {
        use base64::Engine as _;
        let uri_of = |width: u32, height: u32| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(width, height, image::Rgb([9, 9, 9]))
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(out.into_inner())
            )
        };
        let image = decode_data_uri(&uri_of(1200, 600)).expect("decoded");
        assert_eq!(image.format, ImageFormat::Png);
        let shown = image::load_from_memory(&image.bytes).unwrap();
        assert_eq!(
            (shown.width(), shown.height()),
            (DATA_URI_SIDE, DATA_URI_SIDE / 2)
        );
        assert!(
            decode_data_uri(&uri_of(super::super::web_image::MAX_SOURCE_SIDE + 1, 1)).is_none(),
            "an inline icon past the source budget never reaches the UI"
        );
    }

    #[test]
    fn data_uris_decode_once_and_reject_garbage() {
        let image = decode_data_uri(DOT).expect("a png");
        assert_eq!(image.format, ImageFormat::Png);
        assert!(decode_data_uri("data:image/png;base64,@@@").is_none());
        assert!(decode_data_uri("data:text/html,<b>").is_none());
        assert!(decode_data_uri("https://example.com").is_none());
        let huge = format!("data:image/png;base64,{}", "A".repeat(MAX_DATA_URI));
        assert!(decode_data_uri(&huge).is_none());
        let first = cached_data_uri(DOT);
        let second = cached_data_uri(DOT);
        assert!(Arc::ptr_eq(
            &first.expect("cached"),
            &second.expect("cached")
        ));
    }

    #[test]
    fn favicons_pick_the_best_source() {
        assert_eq!(
            favicon_of("https://example.com", None, None, "example.com"),
            Favicon::Letter('E')
        );
        assert_eq!(favicon_of("", None, None, "New Tab"), Favicon::NewTab);
        assert_eq!(
            favicon_of(
                "https://x.com",
                Some("https://abs.twimg.com/favicons/twitter.3.ico"),
                None,
                "x.com"
            ),
            Favicon::Remote {
                url: "https://abs.twimg.com/favicons/twitter.3.ico".into(),
                letter: Some('X'),
                site: None,
            },
            "the letter comes from the page, not the icon's host"
        );
        assert_eq!(
            favicon_of("https://x.com", Some("file:///etc/icon.png"), None, "x.com"),
            Favicon::Letter('X')
        );
        assert_eq!(
            favicon_of("ardia://history", None, None, "History"),
            Favicon::Glyph(Icon::Globe),
            "pages without a web host get the globe, as in the old app"
        );
        assert_eq!(
            favicon_of("http://192.168.1.4/", None, None, "router"),
            Favicon::Glyph(Icon::Globe)
        );
        assert_eq!(
            favicon_of("https://www.gitlab.com/", None, None, "Custom Name"),
            Favicon::Letter('G'),
            "the letter follows the host, not a custom title"
        );
        assert_eq!(
            favicon_of("https://www.github.com/", None, None, "github.com"),
            Favicon::Site(SiteIcon::Github),
            "a bundled site icon comes before the letter"
        );
        assert_eq!(
            favicon_of("https://mail.google.com/", Some("data:bad"), None, "gmail"),
            Favicon::Site(SiteIcon::Gmail)
        );
        assert_eq!(
            favicon_of("ardia://newtab", None, None, "New Tab"),
            Favicon::NewTab
        );
        assert!(matches!(
            favicon_of("https://x.com", Some(DOT), None, "x.com"),
            Favicon::Image(_)
        ));
        assert_eq!(
            favicon_of("https://x.com", None, Some("🚀"), "x.com"),
            Favicon::Emoji("🚀".into())
        );
        assert_eq!(
            favicon_of("https://x.com", None, Some("symbol:book"), "x.com"),
            Favicon::Symbol("book".into()),
            "a tab's symbol icon replaces its site icon"
        );
        assert_eq!(
            favicon_of("", None, Some("symbol:laptopcomputer"), ""),
            Favicon::Symbol("laptopcomputer".into()),
            "a group's symbol icon is drawn, not the New Tab mark"
        );
        assert_eq!(favicon_of("", None, Some("symbol:"), ""), Favicon::NewTab);
        assert_eq!(initial_of("www.github.com"), 'G');
        assert_eq!(initial_of("  "), '•');
    }

    #[test]
    fn remote_icons_resolve_through_the_host() {
        let host = crate::mock::MockUiHost::fresh();
        let profile = ProfileId::default_profile();
        let remote = favicon_of(
            "https://github.com",
            Some("https://github.githubassets.com/favicons/favicon-dark.svg"),
            None,
            "github.com",
        );
        assert_eq!(
            resolve_favicon(remote.clone(), host.as_ref(), &profile),
            Favicon::Site(SiteIcon::Github),
            "until the fetched icon arrives the bundled one shows"
        );
        let unknown = favicon_of(
            "https://gitlab.com",
            Some("https://gitlab.com/favicon.ico"),
            None,
            "gitlab.com",
        );
        assert_eq!(
            resolve_favicon(unknown, host.as_ref(), &profile),
            Favicon::Letter('G')
        );
        let image = decode_data_uri(DOT).unwrap();
        host.set_favicon_image(
            "https://github.githubassets.com/favicons/favicon-dark.svg",
            Arc::clone(&image),
        );
        assert_eq!(
            resolve_favicon(remote, host.as_ref(), &profile),
            Favicon::Image(image)
        );
    }

    #[test]
    fn page_rows_without_an_icon_url_show_the_stored_site_icon() {
        let host = crate::mock::MockUiHost::fresh();
        let profile = ProfileId::default_profile();
        let page = "https://x.com/?lang=en";
        let bare = favicon_of(page, None, None, "");
        assert_eq!(
            resolve_page_favicon(bare.clone(), page, host.as_ref(), &profile),
            Favicon::Letter('X')
        );
        let stored = Arc::new(Image::from_bytes(ImageFormat::Png, vec![4, 5, 6]));
        host.set_page_favicon(page, Arc::clone(&stored));
        assert_eq!(
            resolve_page_favicon(bare, page, host.as_ref(), &profile),
            Favicon::Image(stored)
        );
    }

    #[test]
    fn tab_icons_follow_the_old_download_then_page_order() {
        let host = crate::mock::MockUiHost::fresh();
        let profile = ProfileId::default_profile();
        let page = "https://ardia.dev/";
        let src = "https://ardia.dev/favicon.svg";
        let remote = favicon_of(page, Some(src), None, "ardia.dev");
        let downloaded = decode_data_uri(DOT).unwrap();
        let stored = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        assert_eq!(
            resolve_tab_favicon(remote.clone(), page, false, host.as_ref(), &profile),
            Favicon::Letter('A')
        );
        host.set_page_favicon(page, Arc::clone(&stored));
        host.set_favicon_image(src, Arc::clone(&downloaded));
        assert_eq!(
            resolve_tab_favicon(remote.clone(), page, false, host.as_ref(), &profile),
            Favicon::Image(Arc::clone(&stored)),
            "a tab that hasn't loaded shows Chromium's stored page icon"
        );
        assert_eq!(
            resolve_tab_favicon(remote, page, true, host.as_ref(), &profile),
            Favicon::Image(downloaded),
            "a live tab shows the icon it downloaded"
        );
        let bare = favicon_of(page, None, None, "ardia.dev");
        assert_eq!(
            resolve_tab_favicon(bare, page, true, host.as_ref(), &profile),
            Favicon::Image(stored),
            "the page icon still stands in before the download"
        );
        assert_eq!(
            resolve_tab_favicon(Favicon::NewTab, "", false, host.as_ref(), &profile),
            Favicon::NewTab
        );
    }

    #[test]
    fn favicon_corners_follow_the_old_app() {
        assert_eq!(favicon_radius(16.), FAVICON_HAIR_RADIUS);
        assert_eq!(favicon_radius(18.), FAVICON_HAIR_RADIUS);
        assert_eq!(favicon_radius(20.), FAVICON_CONTROL_RADIUS);
        assert_eq!(favicon_radius(32.), FAVICON_CONTROL_RADIUS);
    }

    #[test]
    fn near_white_templates_take_the_light_theme_ink() {
        let state = crate::mock::fresh_state();
        let light = crate::look::Look::new(&state, "missing", gpui::WindowAppearance::Light);
        let dark = crate::look::Look::new(&state, "missing", gpui::WindowAppearance::Dark);
        assert_eq!(template_ink(&light.p), Some(ink_rgba(light.p.text)));
        assert_eq!(
            template_ink(&dark.p),
            None,
            "dark themes skip the ink, as in the old app"
        );

        let host = crate::mock::MockUiHost::fresh();
        let profile = ProfileId::default_profile();
        let url = "https://github.githubassets.com/favicons/favicon-dark.png";
        let plain = decode_data_uri(DOT).unwrap();
        let inked = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        host.set_favicon_image(url, Arc::clone(&plain));
        let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        let answer = Arc::clone(&inked);
        host.set_favicon_inker(
            url,
            FaviconInker::new(move |color| {
                seen.lock().push(color);
                Some(Arc::clone(&answer))
            }),
        );
        let remote = favicon_of("https://github.com", Some(url), None, "github.com");
        let resolved = resolve_favicon(remote, host.as_ref(), &profile);
        let Favicon::Template { image, inker } = &resolved else {
            panic!("a white template keeps its inker, got {resolved:?}");
        };
        assert!(Arc::ptr_eq(image, &plain));
        let ink = template_ink(&light.p).unwrap();
        assert!(Arc::ptr_eq(&inker.ink(ink).unwrap(), &inked));
        assert_eq!(asked.lock().as_slice(), &[ink]);

        let other = "https://cdn.example/colour.png";
        host.set_favicon_image(other, Arc::clone(&plain));
        let remote = favicon_of("https://example.com", Some(other), None, "example.com");
        assert_eq!(
            resolve_favicon(remote, host.as_ref(), &profile),
            Favicon::Image(plain),
            "ordinary icons are never inked"
        );
    }

    #[test]
    fn keycap_emoji_icons_draw_as_emoji() {
        for keycap in ["1\u{FE0F}\u{20E3}", "#\u{FE0F}\u{20E3}", "7\u{20E3}"] {
            assert_eq!(
                favicon_of("", None, Some(keycap), ""),
                Favicon::Emoji(keycap.into()),
                "a keycap emoji starts with an ASCII digit or sign and is still an emoji"
            );
        }
        assert_eq!(favicon_of("", None, Some("1"), ""), Favicon::NewTab);
    }

    #[test]
    fn new_tab_mark_renders_as_a_tinted_png_mask() {
        let image = crate::primitives::symbol_glyphs::tinted_png_image(
            new_tab_mark_png(),
            gpui::hsla(0.0, 0.0, 1.0, 1.0),
        )
        .expect("new tab mark PNG decodes");
        let bytes = image.as_bytes(0).expect("frame bytes");
        assert!(bytes.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));
    }
}
