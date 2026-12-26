use std::sync::LazyLock;

use ardia_state::DataDir;
use ardia_state::boosts::{FontFace, is_google_family};
use base64::Engine as _;
use regex::Regex;
use serde_json::{Value, json};

use crate::net::Transport;

const CSS_URL: &str = "https://fonts.googleapis.com/css2?family=";
const CSS_QUERY: &str = ":wght@400;700";
const SAFARI_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
const WOFF2_MAGIC: [u8; 4] = [0x77, 0x4f, 0x46, 0x32];
const MAX_CSS_BYTES: usize = 256 * 1024;
const MAX_FONT_BYTES: usize = 400 * 1024;
const MAX_FACES: usize = 2;
const MAX_SAVED_BYTES: usize = 2 * 1024 * 1024;

static LATIN_FACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"/\* latin \*/\s*@font-face\s*\{([^}]*)\}").expect("latin face pattern")
});
static FACE_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"src:\s*url\((https://fonts\.gstatic\.com/[A-Za-z0-9._~/-]+\.woff2)\)\s*format\('woff2'\)",
    )
    .expect("face url pattern")
});
static FACE_WEIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"font-weight:\s*(\d{3});").expect("face weight pattern"));
static FACE_STYLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"font-style:\s*normal;").expect("face style pattern"));

struct FaceSource {
    url: String,
    weight: String,
}

fn latin_faces(css: &str) -> Vec<FaceSource> {
    let mut weights_by_url: Vec<(String, Vec<u32>)> = Vec::new();
    for body in LATIN_FACE
        .captures_iter(css)
        .filter_map(|found| found.get(1))
    {
        let body = body.as_str();
        let (Some(url), Some(weight)) = (FACE_URL.captures(body), FACE_WEIGHT.captures(body))
        else {
            continue;
        };
        let Ok(weight) = weight[1].parse::<u32>() else {
            continue;
        };
        if !FACE_STYLE.is_match(body) {
            continue;
        }
        let url = url[1].to_owned();
        match weights_by_url.iter_mut().find(|(known, _)| *known == url) {
            Some((_, weights)) => weights.push(weight),
            None => weights_by_url.push((url, vec![weight])),
        }
    }
    weights_by_url
        .into_iter()
        .take(MAX_FACES)
        .filter_map(|(url, weights)| {
            let low = weights.iter().min()?;
            let high = weights.iter().max()?;
            let weight = if low == high {
                low.to_string()
            } else {
                format!("{low} {high}")
            };
            Some(FaceSource { url, weight })
        })
        .collect()
}

fn get(transport: &dyn Transport, url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let reply = transport
        .send(
            "GET",
            url,
            &[("User-Agent", SAFARI_AGENT.to_owned())],
            None,
        )
        .map_err(|problem| format!("{problem:?}"))?;
    if !reply.ok() {
        return Err(format!("Google Fonts answered {}", reply.status));
    }
    if reply.body.len() > limit {
        return Err("Google Fonts sent too much".to_owned());
    }
    Ok(reply.body)
}

fn woff2_face(source: &FaceSource, bytes: &[u8]) -> Result<FontFace, String> {
    if !bytes.starts_with(&WOFF2_MAGIC) {
        return Err("not a WOFF2 font".to_owned());
    }
    Ok(FontFace {
        weight: source.weight.clone(),
        data: base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes),
    })
}

pub fn download(transport: &dyn Transport, family: &str) -> Result<Vec<FontFace>, String> {
    if !is_google_family(family) {
        return Err("not a Google font family".to_owned());
    }
    let url = format!("{CSS_URL}{}{CSS_QUERY}", family.replace(' ', "+"));
    let css = String::from_utf8_lossy(&get(transport, &url, MAX_CSS_BYTES)?).into_owned();
    let sources = latin_faces(&css);
    if sources.is_empty() {
        return Err("no Latin font".to_owned());
    }
    sources
        .iter()
        .map(|source| woff2_face(source, &get(transport, &source.url, MAX_FONT_BYTES)?))
        .collect()
}

fn document_name(family: &str) -> String {
    format!("google-font-{}.json", family.to_lowercase().replace(' ', "-"))
}

pub fn load_saved(dir: &DataDir, family: &str) -> Vec<FontFace> {
    let Ok(Some(bytes)) = dir.read(&document_name(family), MAX_SAVED_BYTES) else {
        return Vec::new();
    };
    let Ok(Value::Object(doc)) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    doc.get("faces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|face| {
            Some(FontFace {
                weight: face.get("weight")?.as_str()?.to_owned(),
                data: face.get("data")?.as_str()?.to_owned(),
            })
        })
        .filter(FontFace::is_saved_form)
        .collect()
}

pub fn save(dir: &DataDir, family: &str, faces: &[FontFace]) {
    let doc = json!({
        "faces": faces
            .iter()
            .map(|face| json!({ "weight": face.weight, "data": face.data }))
            .collect::<Vec<_>>(),
    });
    if let Err(problem) = dir.write_atomic(&document_name(family), doc.to_string().as_bytes()) {
        log::warn!("[boosts] couldn't keep a downloaded font: {problem}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::stub::StubTransport;
    use crate::net::Reply;
    use std::collections::HashMap;

    const FONT_URL: &str = "https://fonts.gstatic.com/s/inter/v20/latin.woff2";
    const WOFF2: [u8; 7] = [0x77, 0x4f, 0x46, 0x32, 0, 1, 2];

    fn face(subset: &str, weight: u32, url: &str) -> String {
        format!(
            "/* {subset} */\n@font-face {{\n  font-family: 'Inter';\n  font-style: normal;\n  font-weight: {weight};\n  font-display: swap;\n  src: url({url}) format('woff2');\n  unicode-range: U+0000-00FF;\n}}\n"
        )
    }

    fn css() -> String {
        face("latin-ext", 400, "https://fonts.gstatic.com/s/inter/v20/ext.woff2")
            + &face("latin", 400, FONT_URL)
            + &face("latin", 700, FONT_URL)
    }

    fn answering(css: String, font: Vec<u8>) -> std::sync::Arc<StubTransport> {
        StubTransport::new(Box::new(move |_, url, _| Reply {
            status: 200,
            headers: HashMap::new(),
            body: if url.starts_with(CSS_URL) {
                css.clone().into_bytes()
            } else {
                font.clone()
            },
        }))
    }

    #[test]
    fn a_google_font_downloads_latin_only_with_one_request_per_file() {
        let transport = answering(css(), WOFF2.to_vec());
        let faces = download(transport.as_ref(), "Inter").unwrap();
        assert_eq!(
            faces,
            vec![FontFace {
                weight: "400 700".into(),
                data: "d09GMgABAg".into()
            }]
        );
        let calls = transport.calls.lock();
        assert_eq!(
            calls.iter().map(|call| call.1.as_str()).collect::<Vec<_>>(),
            vec![
                "https://fonts.googleapis.com/css2?family=Inter:wght@400;700",
                FONT_URL
            ]
        );
        assert!(calls.iter().all(|call| call.3.is_none()));
        assert!(
            calls
                .iter()
                .flat_map(|call| &call.2)
                .all(|(name, _)| name == "User-Agent")
        );
    }

    #[test]
    fn a_family_with_spaces_goes_in_the_url_with_plus_signs() {
        let transport = answering(css(), WOFF2.to_vec());
        download(transport.as_ref(), "Playfair Display").unwrap();
        assert_eq!(
            transport.calls.lock()[0].1,
            "https://fonts.googleapis.com/css2?family=Playfair+Display:wght@400;700"
        );
    }

    #[test]
    fn what_isnt_a_woff2_font_or_is_too_big_fails() {
        let html = answering(css(), b"<html>".to_vec());
        assert!(download(html.as_ref(), "Lobster").is_err());
        let huge = answering(css(), vec![0x77; MAX_FONT_BYTES + 1]);
        assert!(download(huge.as_ref(), "Lobster").is_err());
        let wide = answering("x".repeat(MAX_CSS_BYTES + 1), WOFF2.to_vec());
        assert!(download(wide.as_ref(), "Lobster").is_err());
        let no_latin = answering(
            face("latin-ext", 400, FONT_URL),
            WOFF2.to_vec(),
        );
        assert!(download(no_latin.as_ref(), "Lobster").is_err());
    }

    #[test]
    fn a_refused_request_fails() {
        let refused = StubTransport::new(Box::new(|_, _, _| Reply {
            status: 400,
            ..Reply::default()
        }));
        assert!(download(refused.as_ref(), "Lora").is_err());
    }

    #[test]
    fn built_in_and_unsafe_names_never_reach_the_network() {
        let transport = answering(css(), WOFF2.to_vec());
        for name in ["Charter", "Bad\"Name", "a;}b", &"x".repeat(61), ""] {
            assert!(download(transport.as_ref(), name).is_err(), "{name}");
        }
        assert!(transport.calls.lock().is_empty());
    }

    #[test]
    fn faces_from_an_origin_other_than_gstatic_are_ignored() {
        let elsewhere = face("latin", 400, "https://evil.example/s/latin.woff2");
        assert!(latin_faces(&elsewhere).is_empty());
        assert_eq!(latin_faces(&css()).len(), 1);
    }

    #[test]
    fn a_kept_font_reads_back_and_a_damaged_one_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let faces = vec![FontFace {
            weight: "400".into(),
            data: "d09GMgAB".into(),
        }];
        assert!(load_saved(&data, "Playfair Display").is_empty());
        save(&data, "Playfair Display", &faces);
        assert!(data.exists("google-font-playfair-display.json"));
        assert_eq!(load_saved(&data, "Playfair Display"), faces);
        data.write_atomic(
            "google-font-lora.json",
            br#"{"faces":[{"weight":"4","data":"x"},{"weight":"400","data":"a\"b"},{"weight":"700","data":"AAAA"}]}"#,
        )
        .unwrap();
        assert_eq!(
            load_saved(&data, "Lora"),
            vec![FontFace {
                weight: "700".into(),
                data: "AAAA".into()
            }]
        );
    }
}
