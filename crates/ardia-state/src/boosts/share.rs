use super::appearance::BoostAppearance;
use super::boost::{BOOST_FONTS, BOOST_SIZES, Boost};
use super::colors::BoostColors;
use super::font_face::is_google_family;
use super::matching::{EVERY_SITE, boost_domain};
use super::share_codec::{compress, decompress, from_base64_url, to_base64_url};
use super::text::{has_control, is_js_space, js_trim, utf16_len};
use super::text_case::BoostCase;
use super::valid::{boostable_domain, importable_css, safe_selector, share_domain};
use serde_json::{Map, Value, json};

pub const BOOST_SHARED: &str = "boost_shared";
pub const SHARE_VERSION: u32 = 1;
pub const SHARE_PREFIX: &str = "ardia-boost:1:";
pub const SHARE_LINK_BASE: &str = "https://ardia.dev/boost#";
pub const MAX_SHARE_CODE_LENGTH: usize = 150_000;
pub const MAX_SHARE_NAME: usize = 100;
pub const MAX_SHARE_CSS: usize = 50_000;
pub const MAX_SHARE_ZAPS: usize = 100;
pub const MAX_SHARE_SELECTOR: usize = 500;

const NOT_A_CODE: &str = "That doesn't look like a Boost code. It starts with ardia-boost:";
const DAMAGED: &str = "That Boost code looks cut off or mistyped. Copy it again.";
const SHARED_KEYS: [&str; 10] = [
    "name",
    "author",
    "domain",
    "subdomains",
    "colors",
    "font",
    "size",
    "textCase",
    "zaps",
    "css",
];
const COLOR_KEYS: [&str; 8] = [
    "hue",
    "saturation",
    "offset",
    "invert",
    "originalSaturation",
    "contrast",
    "brightness",
    "appearance",
];

pub fn share_link(code: &str) -> String {
    format!("{SHARE_LINK_BASE}{code}")
}

pub fn boost_code_from_link(url: &str) -> Option<&str> {
    url.strip_prefix(SHARE_LINK_BASE)
}

pub fn encode_boost(boost: &Boost) -> Option<String> {
    if !js_trim(&boost.js).is_empty() {
        return None;
    }
    let shared = json!({
        "name": boost.name,
        "author": boost.author,
        "domain": boost.domain,
        "subdomains": boost.subdomains,
        "colors": boost.colors.as_ref().map_or(Value::Null, BoostColors::to_value),
        "font": boost.font,
        "size": boost.size,
        "textCase": boost.text_case.as_str(),
        "zaps": boost.zaps,
        "css": boost.css,
    });
    let code = format!(
        "{SHARE_PREFIX}{}",
        to_base64_url(&compress(shared.to_string().as_bytes()))
    );
    decode_boost(&code).ok().map(|_| code)
}

fn has_exact_keys(value: &Map<String, Value>, keys: &[&str]) -> bool {
    value.len() == keys.len() && keys.iter().all(|key| value.contains_key(*key))
}

fn in_range(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= min && *n <= max)
}

fn short_text(value: Option<&Value>, max: usize) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| utf16_len(text) <= max && !has_control(text))
}

fn read_colors(value: &Value) -> Option<Option<BoostColors>> {
    if value.is_null() {
        return Some(None);
    }
    let fields = value.as_object()?;
    if !has_exact_keys(fields, &COLOR_KEYS) {
        return None;
    }
    let appearance = match fields.get("appearance")? {
        Value::Null => None,
        Value::String(text) => Some(BoostAppearance::parse(text)?),
        _ => return None,
    };
    Some(Some(BoostColors {
        hue: in_range(fields.get("hue"), 0.0, 360.0)?,
        saturation: in_range(fields.get("saturation"), 0.0, 1.0)?,
        offset: in_range(fields.get("offset"), -360.0, 360.0)?,
        invert: fields.get("invert")?.as_bool()?,
        original_saturation: in_range(fields.get("originalSaturation"), 0.0, 1.0)?,
        contrast: in_range(fields.get("contrast"), 0.0, 1.0)?,
        brightness: in_range(fields.get("brightness"), -1.0, 1.0)?,
        appearance,
    }))
}

fn unusable(what: &str) -> String {
    format!("That Boost has {what} Ardia can't use.")
}

fn version_of(text: &str) -> Option<(u32, usize)> {
    let rest = text.strip_prefix("ardia-boost:")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) || rest.as_bytes().get(digits) != Some(&b':') {
        return None;
    }
    let version = rest[..digits].parse().ok()?;
    Some((version, "ardia-boost:".len() + digits + 1))
}

fn unpack(text: &str) -> Option<Value> {
    let bytes = decompress(&from_base64_url(&text[SHARE_PREFIX.len()..])?)?;
    let json = String::from_utf8(bytes).ok()?;
    serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(&json)).ok()
}

pub fn decode_boost(code: &str) -> Result<Boost, String> {
    let input: String = js_trim(code).chars().filter(|c| !is_js_space(*c)).collect();
    if utf16_len(&input) > MAX_SHARE_CODE_LENGTH {
        return Err("That code is too long to be a Boost.".into());
    }
    let text = boost_code_from_link(&input).unwrap_or(&input);
    if text.is_empty() {
        return Err("Paste a Boost code first.".into());
    }
    let Some((version, length)) = version_of(text) else {
        return Err(NOT_A_CODE.into());
    };
    if version > SHARE_VERSION {
        return Err("That Boost is from a newer Ardia. Update Ardia, then paste it again.".into());
    }
    if length != SHARE_PREFIX.len() || version != SHARE_VERSION {
        return Err(NOT_A_CODE.into());
    }
    let Some(data) = unpack(text) else {
        return Err(DAMAGED.into());
    };
    let Some(data) = data.as_object() else {
        return Err(DAMAGED.into());
    };
    if data.contains_key("js") {
        return Err("Boosts with JavaScript can't be imported.".into());
    }
    if !has_exact_keys(data, &SHARED_KEYS) {
        return Err(DAMAGED.into());
    }
    read_fields(data)
}

fn read_fields(data: &Map<String, Value>) -> Result<Boost, String> {
    let name = short_text(data.get("name"), MAX_SHARE_NAME).ok_or_else(|| unusable("a name"))?;
    let author =
        short_text(data.get("author"), MAX_SHARE_NAME).ok_or_else(|| unusable("an author name"))?;
    let domain = data
        .get("domain")
        .and_then(Value::as_str)
        .filter(|domain| {
            (*domain == EVERY_SITE || share_domain(domain)) && boostable_domain(domain)
        })
        .ok_or_else(|| unusable("a site"))?;
    let subdomains = data
        .get("subdomains")
        .and_then(Value::as_bool)
        .ok_or_else(|| unusable("a subdomains setting"))?;
    let colors = data
        .get("colors")
        .and_then(read_colors)
        .ok_or_else(|| unusable("colours"))?;
    let font = match data.get("font") {
        Some(Value::Null) => None,
        Some(Value::String(font))
            if BOOST_FONTS.contains(&font.as_str()) || is_google_family(font) =>
        {
            Some(font.clone())
        }
        _ => return Err(unusable("a font")),
    };
    let size = in_range(data.get("size"), 0.0, f64::MAX)
        .and_then(|size| BOOST_SIZES.into_iter().find(|s| f64::from(*s) == size))
        .ok_or_else(|| unusable("a size"))?;
    let text_case = data
        .get("textCase")
        .and_then(Value::as_str)
        .and_then(BoostCase::parse)
        .ok_or_else(|| unusable("a text case"))?;
    let zaps = read_zaps(data.get("zaps")).ok_or_else(|| unusable("hidden elements"))?;
    let css = data
        .get("css")
        .and_then(Value::as_str)
        .filter(|css| utf16_len(css) <= MAX_SHARE_CSS)
        .ok_or_else(|| unusable("CSS"))?;
    if !importable_css(css) {
        return Err(
            "That Boost loads files from the web (@import or url()), which Ardia doesn't import."
                .into(),
        );
    }
    Ok(Boost {
        id: String::new(),
        name: name.to_owned(),
        author: author.to_owned(),
        domain: boost_domain(domain),
        subdomains,
        enabled: true,
        colors,
        font,
        size,
        text_case,
        zaps,
        css: css.to_owned(),
        js: String::new(),
        modified: 0.0,
    })
}

fn read_zaps(value: Option<&Value>) -> Option<Vec<String>> {
    let zaps = value?.as_array()?;
    if zaps.len() > MAX_SHARE_ZAPS {
        return None;
    }
    zaps.iter()
        .map(|zap| {
            zap.as_str()
                .filter(|zap| {
                    !zap.is_empty()
                        && utf16_len(zap) <= MAX_SHARE_SELECTOR
                        && !has_control(zap)
                        && safe_selector(zap)
                })
                .map(str::to_owned)
        })
        .collect()
}
