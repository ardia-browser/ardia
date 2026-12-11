use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_telemetry::schema::{self, ANY_KEY, Status};
use ardia_telemetry::{AppInfo, Config, Poster, counts};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .to_path_buf()
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn item_span(text: &str, start: usize, indent: &str, close: &str) -> Range<usize> {
    let line_end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    let line = text[start..line_end].trim_end();
    if line.ends_with('}') || line.ends_with(';') {
        return start..line_end;
    }
    let close = format!("\n{indent}{close}");
    start
        ..text[start..]
            .find(&close)
            .map_or(text.len(), |at| start + at)
}

fn function_span(code: &str, start: usize, indent: &str) -> Range<usize> {
    let mut depth = 0usize;
    for (at, byte) in code.bytes().enumerate().skip(start) {
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b';' if depth == 0 => return start..at + 1,
            b'{' if depth == 0 => break,
            _ => {}
        }
    }
    item_span(code, start, indent, "}")
}

fn spans(pattern: &regex::Regex, text: &str, close: &str) -> Vec<Range<usize>> {
    pattern
        .captures_iter(text)
        .map(|found| item_span(text, found.get(0).expect("item").start(), &found[1], close))
        .collect()
}

fn quoted_end(bytes: &[u8], at: usize) -> Option<usize> {
    let word = |at: usize| bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_';
    let prefix_ends_word =
        at == 0 || !word(at - 1) || (bytes[at - 1] == b'b' && (at == 1 || !word(at - 2)));
    match bytes[at] {
        b'r' if prefix_ends_word => {
            let hashes = bytes[at + 1..].iter().take_while(|b| **b == b'#').count();
            let open = at + 1 + hashes;
            if bytes.get(open) != Some(&b'"') {
                return None;
            }
            let close = format!("\"{}", "#".repeat(hashes));
            let rest = std::str::from_utf8(&bytes[open + 1..]).ok()?;
            Some(
                rest.find(&close)
                    .map_or(bytes.len(), |end| open + 1 + end + close.len()),
            )
        }
        b'"' => {
            let mut end = at + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            Some((end + 1).min(bytes.len()))
        }
        b'\'' if bytes.get(at + 1) == Some(&b'\\') => bytes
            .get(at + 3..)?
            .iter()
            .position(|b| *b == b'\'')
            .map(|end| at + 4 + end),
        b'\'' => {
            let width = std::str::from_utf8(&bytes[at + 1..(at + 5).min(bytes.len())])
                .or_else(|error| std::str::from_utf8(&bytes[at + 1..at + 1 + error.valid_up_to()]))
                .ok()?
                .chars()
                .next()?
                .len_utf8();
            (bytes.get(at + 1 + width) == Some(&b'\'')).then_some(at + 2 + width)
        }
        _ => None,
    }
}

fn quoted_spans(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut quoted = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match quoted_end(bytes, at) {
            Some(end) => {
                quoted.push(at..end);
                at = end;
            }
            None => at += 1,
        }
    }
    quoted
}

fn blanked(text: &str, spans: &[Range<usize>]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for span in spans {
        for byte in &mut bytes[span.clone()] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes).expect("spans end on ASCII")
}

fn names_in_port_sources() -> BTreeSet<String> {
    let mut files = Vec::new();
    for krate in std::fs::read_dir(crates_dir()).expect("crates").flatten() {
        rust_sources(&krate.path().join("src"), &mut files);
    }
    let sources: Vec<String> = files
        .iter()
        .filter(|file| !file.ends_with("ardia-telemetry/src/schema.rs"))
        .map(|file| std::fs::read_to_string(file).unwrap_or_default())
        .collect();
    names_sent_from(&sources)
}

fn names_sent_from(sources: &[String]) -> BTreeSet<String> {
    let literal = regex::Regex::new(r#""([$a-z][a-z0-9_$]*)""#).expect("regex");
    let test_module = regex::Regex::new(
        r"(?m)^( *)#\[cfg\(test\)\]\n *(?:pub(?:\([a-z]+\))? )?mod [a-z_0-9]+ \{",
    )
    .expect("regex");
    let name_list =
        regex::Regex::new(r"(?m)^( *)(?:pub(?:\([a-z]+\))? )?const [A-Z_0-9]+: &\[&str\] = &\[")
            .expect("regex");
    let function = regex::Regex::new(
        r"(?m)^( *)(?:pub(?:\([a-z]+\))? )?(?:const |async |unsafe )*fn ([a-z_][a-z0-9_]*)",
    )
    .expect("regex");
    let word = regex::Regex::new(r"[A-Za-z_][A-Za-z0-9_]*").expect("regex");
    let mut shipped = Vec::new();
    let mut code = Vec::new();
    for text in sources {
        let masked = blanked(text, &quoted_spans(text));
        let tests = spans(&test_module, &masked, "}");
        shipped.push(blanked(text, &tests));
        code.push(blanked(&masked, &tests));
    }
    let mut mentions: HashMap<&str, usize> = HashMap::new();
    let mut definitions: HashMap<&str, usize> = HashMap::new();
    for code in &code {
        for found in word.find_iter(code) {
            *mentions.entry(found.as_str()).or_default() += 1;
        }
        for found in function.captures_iter(code) {
            *definitions
                .entry(found.get(2).expect("name").as_str())
                .or_default() += 1;
        }
    }
    let mut names = BTreeSet::new();
    for (text, code) in shipped.iter().zip(&code) {
        let mut unsent = spans(&name_list, code, "];");
        unsent.extend(
            function
                .captures_iter(code)
                .filter(|found| mentions.get(&found[2]) == definitions.get(&found[2]))
                .map(|found| function_span(code, found.get(0).expect("fn").start(), &found[1])),
        );
        names.extend(
            literal
                .captures_iter(text)
                .filter(|found| {
                    let at = found.get(0).expect("literal").start();
                    !unsent.iter().any(|span| span.contains(&at))
                })
                .map(|found| found[1].to_owned()),
        );
    }
    names
}

#[test]
fn a_name_counts_as_sent_only_from_code_that_runs() {
    let sources = [concat!(
        "pub fn note_called() {\n    add(\"called\");\n}\n\n",
        "pub fn note_uncalled() {\n    add(\"uncalled\");\n}\n\n",
        "pub fn note_quoted() {\n    add(\"quoted\");\n}\n\n",
        "pub const FIELDS: &[&str] = &[\n    \"listed\",\n];\n\n",
        "pub fn note_hashed() {\n    add(\"hashed\");\n}\n\n",
        "pub fn note_continued() {\n    add(\"continued\");\n}\n\n",
        "fn run() {\n    note_called();\n    println!(\"note_quoted\");\n",
        "    println!(r###\"say \"note_hashed\" \"##\"###);\n",
        "    println!(\"say \\\n        note_continued \\\"\");\n",
        "    let _: (&'static str, char) = (\"x\", '\"');\n",
        "    let _ = (b\"note_bytes \\\"\", br#\"note_bytes\"#, 'é', '\"', r#type);\n}\n\n",
        "pub fn note_bytes() {\n    add(\"bytes\");\n}\n\n",
        "pub fn r#type() {\n    add(\"raw_identifier\");\n}\n\n",
        "const EXAMPLE: &str = r#\"\nfn sample() {\n\"#;\n",
        "pub fn note_after_quoted_fn() {\n    add(\"after_quoted_fn\");\n}\n\n",
        "#[cfg(test)]\npub(crate) mod helpers {\n    fn tested() {\n        add(\"tested\");\n    }\n}\n\n",
        "pub trait Counter {\n    fn note_declared(\n        &self,\n    ) -> [u8; 2];\n",
        "    fn note_defaulted(&self) {\n        add(\"defaulted\");\n    }\n}\n\n",
        "fn main() {\n    run();\n    note_after_quoted_fn();\n    COUNTER.note_defaulted();\n",
        "    helpers::tested();\n}\n",
    )
    .to_owned()];
    let named = names_sent_from(&sources);
    assert!(named.contains("called"));
    assert!(named.contains("raw_identifier"));
    assert!(named.contains("after_quoted_fn"));
    assert!(named.contains("defaulted"));
    for unsent in [
        "uncalled",
        "quoted",
        "hashed",
        "continued",
        "bytes",
        "listed",
        "tested",
    ] {
        assert!(!named.contains(unsent), "{unsent}");
    }
}

#[test]
fn every_old_event_and_field_is_sent_not_applicable_or_listed_as_not_yet() {
    let named = names_in_port_sources();
    let mut unaccounted = Vec::new();
    let mut now_sent = Vec::new();
    for (event, old) in schema::old_events() {
        let event_named = named.contains(event);
        match schema::event_status(event) {
            Status::NotApplicable => continue,
            Status::NotYet => {
                if event_named {
                    now_sent.push(event.clone());
                }
                continue;
            }
            Status::Sent if !event_named => unaccounted.push(event.clone()),
            Status::Sent => {}
        }
        for field in old.fields.iter().filter(|field| *field != ANY_KEY) {
            let key = format!("{event}.{field}");
            match schema::status(event, field) {
                Status::Sent if !named.contains(field) => unaccounted.push(key),
                Status::NotYet if named.contains(field) => now_sent.push(key),
                _ => {}
            }
        }
    }
    assert!(
        unaccounted.is_empty(),
        "the old app sends these but nothing in crates/ names them; send them under the old name, or add each to not_applicable (holding the reason) or not_yet in crates/ardia-telemetry/port-fields.json: {unaccounted:?}"
    );
    assert!(
        now_sent.is_empty(),
        "these are named in crates/ now; remove them from not_yet in crates/ardia-telemetry/port-fields.json: {now_sent:?}"
    );
}

#[test]
fn every_port_only_field_is_named_in_crates_and_never_shadows_an_old_one() {
    let named = names_in_port_sources();
    for (key, meaning) in &schema::port_fields().port_only {
        let (event, field) = key.split_once('.').expect("event.field");
        assert!(
            named.contains(field),
            "{key} is listed but nothing counts it"
        );
        assert!(
            schema::old_events()
                .get(event)
                .is_none_or(|old| !old.fields.iter().any(|f| f == field)),
            "{key} is an old field; it belongs to the old schema, not port_only"
        );
        assert!(meaning.len() > 20, "{key}: say what it counts");
    }
}

#[test]
fn every_not_applicable_entry_says_why() {
    for (key, reason) in &schema::port_fields().not_applicable {
        assert!(
            reason.len() > 40,
            "{key}: say why it does not apply to GPUI"
        );
        assert!(
            !schema::port_fields().not_yet.contains(key),
            "{key} is in both lists"
        );
    }
}

#[derive(Default)]
struct Capture {
    bodies: Mutex<Vec<String>>,
}

impl Poster for Capture {
    fn post(&self, _url: &str, _headers: &[(&str, &str)], body: &[u8]) -> u16 {
        self.bodies
            .lock()
            .push(String::from_utf8_lossy(body).into_owned());
        200
    }
}

impl Capture {
    fn event(&self, name: &str) -> Option<BTreeSet<String>> {
        for body in self.bodies.lock().iter() {
            let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            for scope in parsed["resourceLogs"][0]["scopeLogs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                for record in scope["logRecords"].as_array().into_iter().flatten() {
                    if record["body"]["stringValue"] == name {
                        return Some(
                            record["attributes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|a| a["key"].as_str().map(str::to_owned))
                                .collect(),
                        );
                    }
                }
            }
        }
        None
    }
}

#[test]
fn a_full_usage_snapshot_carries_every_old_key_the_port_measures() {
    let _scope = ardia_telemetry::scope::isolated();
    let dir = tempfile::tempdir().expect("dir");
    std::fs::write(
        dir.path().join("telemetry.json"),
        json!({"version": 2, "sharing": true, "installId": "11111111-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "lastVersion": "9.9.9", "lastBuild": "gpui"}).to_string(),
    )
    .expect("doc");
    let poster = Arc::new(Capture::default());
    ardia_telemetry::start(Config {
        data_dir: dir.path().to_path_buf(),
        info: AppInfo {
            app_version: "9.9.9".into(),
            app_build: Some("gpui".into()),
            isolated: true,
            ..AppInfo::default()
        },
        url: Some("http://127.0.0.1:9/otel/v1/logs".into()),
        poster: Some(poster.clone()),
        continuing: false,
        launch_props: Map::new(),
    });
    counts::count("tabs_opened");
    ardia_telemetry::emit_usage(ardia_telemetry::consent_now().as_ref());
    ardia_telemetry::flush();
    let until = Instant::now() + Duration::from_secs(60);
    let keys = loop {
        if let Some(keys) = poster.event("usage_counts") {
            break keys;
        }
        assert!(Instant::now() < until, "usage_counts was never posted");
        std::thread::sleep(Duration::from_millis(20));
    };
    let old: BTreeSet<String> = schema::old_events()["usage_counts"]
        .fields
        .iter()
        .cloned()
        .collect();
    let measured: BTreeSet<String> = schema::sent_fields("usage_counts")
        .iter()
        .map(|field| (*field).to_owned())
        .collect();
    let missing: Vec<&String> = measured
        .difference(&keys)
        .filter(|field| {
            !schema::SENT_ONLY_WHEN_SET.contains(&format!("usage_counts.{field}").as_str())
        })
        .collect();
    assert!(missing.is_empty(), "missing from the payload: {missing:?}");
    let unmeasured_sent: Vec<&String> = old
        .difference(&measured)
        .filter(|field| keys.contains(*field))
        .collect();
    assert!(
        unmeasured_sent.is_empty(),
        "sent though listed as not measured: {unmeasured_sent:?}"
    );
    ardia_telemetry::client::stop();
}
