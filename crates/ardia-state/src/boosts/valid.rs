use super::appearance::BoostAppearance;
use super::boost::{BOOST_SIZES, Boost};
use super::colors::BoostColors;
use super::matching::{EVERY_SITE, bare_host};
use super::text::{is_js_space, utf16_len};
use super::text_case::BoostCase;
use serde_json::{Map, Value};

pub const MAX_ID: usize = 128;
pub const MAX_DOMAIN: usize = 253;
pub const MAX_SOURCE: usize = 1024 * 1024;

fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn clamp(n: f64, low: f64, high: f64) -> f64 {
    high.min(low.max(n))
}

pub fn valid_colors(raw: &Value) -> Option<BoostColors> {
    let fields = raw.as_object()?;
    let hue = number(fields.get("hue"))?;
    let saturation = number(fields.get("saturation"))?;
    let offset = number(fields.get("offset"))?;
    let original_saturation = number(fields.get("originalSaturation"))?;
    let contrast = number(fields.get("contrast"))?;
    let brightness = number(fields.get("brightness"))?;
    let invert = fields.get("invert")?.as_bool()?;
    let appearance = match fields.get("appearance")? {
        Value::Null => None,
        Value::String(text) => Some(BoostAppearance::parse(text)?),
        _ => return None,
    };
    Some(BoostColors {
        hue: ((hue % 360.0) + 360.0) % 360.0,
        saturation: clamp(saturation, 0.0, 1.0),
        offset,
        invert,
        original_saturation: clamp(original_saturation, 0.0, 1.0),
        contrast: clamp(contrast, 0.0, 1.0),
        brightness: clamp(brightness, -1.0, 1.0),
        appearance,
    })
}

fn text<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    fields.get(key)?.as_str()
}

pub fn valid_boost(id: &str, raw: &Value) -> Option<Boost> {
    let fields = raw.as_object()?;
    let name = text(fields, "name")?;
    let author = text(fields, "author")?;
    let domain = text(fields, "domain")?;
    let css = text(fields, "css")?;
    let js = text(fields, "js")?;
    let subdomains = fields.get("subdomains")?.as_bool()?;
    let enabled = fields.get("enabled")?.as_bool()?;
    let modified = number(fields.get("modified"))?;
    if !boostable_domain(domain) {
        return None;
    }
    let font = match fields.get("font")? {
        Value::Null => None,
        Value::String(font) => Some(font.clone()),
        _ => return None,
    };
    let size = number(fields.get("size"))?;
    let size = BOOST_SIZES.into_iter().find(|s| f64::from(*s) == size)?;
    let text_case = BoostCase::parse(text(fields, "textCase")?)?;
    let zaps = fields
        .get("zaps")?
        .as_array()?
        .iter()
        .map(|zap| zap.as_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()?;
    let colors = match fields.get("colors")? {
        Value::Null => None,
        raw => Some(valid_colors(raw)?),
    };
    if utf16_len(id) > MAX_ID || utf16_len(domain) > MAX_DOMAIN || !within_source_limit(css, js) {
        return None;
    }
    Some(Boost {
        id: id.to_owned(),
        name: name.to_owned(),
        author: author.to_owned(),
        domain: domain.to_owned(),
        subdomains,
        enabled,
        colors,
        font,
        size,
        text_case,
        zaps,
        css: css.to_owned(),
        js: js.to_owned(),
        modified,
    })
}

pub fn within_source_limit(css: &str, js: &str) -> bool {
    utf16_len(css) <= MAX_SOURCE && utf16_len(js) <= MAX_SOURCE
}

pub fn safe_selector(selector: &str) -> bool {
    let trailing = selector.chars().rev().take_while(|c| *c == '\\').count();
    !selector.trim_matches(is_js_space).is_empty()
        && !selector.contains(['{', '}', ';', '@', '<'])
        && !selector.contains("/*")
        && trailing % 2 == 0
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn is_data_url_after_quote(rest: &str) -> bool {
    let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
    starts_with_ignore_case(rest.trim_start_matches(is_js_space), "data:")
}

fn fetches_through_url(css: &str) -> bool {
    let lower = css.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("url(") {
        let after = from + found + 4;
        let rest = &css[after..];
        let spaced = rest.trim_start_matches(is_js_space);
        let leading = rest.len() - spaced.len();
        let allowed = if leading == 0 {
            is_data_url_after_quote(spaced)
        } else {
            starts_with_ignore_case(spaced, "data:")
        };
        if !allowed {
            return true;
        }
        from = after;
    }
    false
}

pub fn importable_css(css: &str) -> bool {
    let lower = css.to_ascii_lowercase();
    let fetching = [
        "@import",
        "image-set(",
        "image(",
        "cross-fade(",
        "src(",
        "\\",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    !fetching && !fetches_through_url(css)
}

fn hostname(host: &str) -> bool {
    host.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

fn generic_second_level(host: &str) -> bool {
    let Some((first, second)) = host.split_once('.') else {
        return false;
    };
    [
        "co", "com", "org", "net", "gov", "edu", "ac", "or", "ne", "go",
    ]
    .contains(&first)
        && second.len() == 2
        && second.bytes().all(|b| b.is_ascii_lowercase())
}

pub fn boostable_domain(domain: &str) -> bool {
    let host = bare_host(domain);
    if host == EVERY_SITE {
        return true;
    }
    let numeric = host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    hostname(&host)
        && !numeric
        && (host == "localhost" || (host.contains('.') && !generic_second_level(&host)))
}

pub fn share_domain(domain: &str) -> bool {
    (1..=MAX_DOMAIN).contains(&utf16_len(domain)) && hostname(domain)
}
