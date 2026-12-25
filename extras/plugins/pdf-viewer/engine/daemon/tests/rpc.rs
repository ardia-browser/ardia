use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

struct Daemon {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Value>,
    events: Vec<Value>,
    early: std::collections::HashMap<u64, Value>,
    next: u64,
}

impl Daemon {
    fn spawn(cache: &Path) -> Daemon {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ardia-darkline"))
            .arg("--cache-dir")
            .arg(cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn ardia-darkline");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let v: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {line}"));
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        Daemon {
            child,
            stdin,
            lines: rx,
            events: Vec::new(),
            early: std::collections::HashMap::new(),
            next: 1,
        }
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next;
        self.next += 1;
        let line = serde_json::to_string(&json!({ "id": id, "method": method, "params": params }))
            .unwrap();
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        id
    }

    fn wait(&mut self, id: u64) -> Value {
        if let Some(v) = self.early.remove(&id) {
            return v;
        }
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(v) if v.get("event").is_some() => self.events.push(v),
                Ok(v) if v.get("id").and_then(Value::as_u64) == Some(id) => return v,
                Ok(v) => match v.get("id").and_then(Value::as_u64) {
                    Some(other) if other < self.next => {
                        self.early.insert(other, v);
                    }
                    _ => panic!("unexpected line {v}"),
                },
                Err(RecvTimeoutError::Timeout) => panic!("no reply to request {id}"),
                Err(RecvTimeoutError::Disconnected) => panic!("daemon exited"),
            }
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let reply = self.wait(id);
        if let Some(e) = reply.get("error") {
            panic!("{method} failed: {e}");
        }
        reply["result"].clone()
    }

    fn call_err(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let reply = self.wait(id);
        reply
            .get("error")
            .cloned()
            .unwrap_or_else(|| panic!("{method} should fail, got {reply}"))
    }

    fn event_until(&mut self, mut done: impl FnMut(&[Value]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done(&self.events) {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(v) if v.get("event").is_some() => self.events.push(v),
                Ok(v) => panic!("unexpected reply {v}"),
                Err(_) => panic!(
                    "timed out waiting for events; have {} events",
                    self.events.len()
                ),
            }
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("ardia-darkline-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn sample_pdf() -> Vec<u8> {
    let pages: [(&str, &[&str]); 3] = [
        (
            "Introduction",
            &[
                "Ardia reads documents quickly.",
                "The darkline engine renders every page.",
                "Search finds the word zebra here.",
            ],
        ),
        (
            "Methods",
            &[
                "Tiles are drawn in parallel.",
                "Each tile is encoded as a bitmap.",
                "Another zebra appears on page two.",
            ],
        ),
        (
            "Results",
            &[
                "Editing previews without saving.",
                "Undo and redo rebuild the history.",
                "The final zebra closes the document.",
            ],
        ),
    ];
    let mut objs: Vec<String> = Vec::new();
    let n = pages.len();
    let font = 3 + n * 2;
    let outline = font + 1;
    let first_item = outline + 1;
    let link = first_item + n;
    objs.push(
        "<< /Type /Catalog /Pages 2 0 R /Outlines OUTLINE 0 R /PageMode /UseOutlines >>"
            .replace("OUTLINE", &outline.to_string()),
    );
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {n} >>",
        kids.join(" ")
    ));
    for (i, (title, lines)) in pages.iter().enumerate() {
        let annots = if i == 0 {
            format!(" /Annots [{link} 0 R]")
        } else {
            String::new()
        };
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font} 0 R >> >> /Contents {} 0 R{annots} >>", 4 + i * 2));
        let mut content = format!("BT /F1 28 Tf 72 700 Td ({}) Tj ET\n", escape(title));
        for (k, l) in lines.iter().enumerate() {
            content.push_str(&format!(
                "BT /F1 14 Tf 72 {} Td ({}) Tj ET\n",
                640 - k as i32 * 28,
                escape(l)
            ));
        }
        content.push_str("0.2 0.4 0.8 rg 72 300 200 120 re f\n");
        objs.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    objs.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    );
    objs.push(format!(
        "<< /Type /Outlines /First {first_item} 0 R /Last {} 0 R /Count {n} >>",
        first_item + n - 1
    ));
    for (i, (title, _)) in pages.iter().enumerate() {
        let prev = if i > 0 {
            format!(" /Prev {} 0 R", first_item + i - 1)
        } else {
            String::new()
        };
        let next = if i + 1 < n {
            format!(" /Next {} 0 R", first_item + i + 1)
        } else {
            String::new()
        };
        objs.push(format!(
            "<< /Title ({title}) /Parent {outline} 0 R /Dest [{} 0 R /XYZ 0 792 0]{prev}{next} >>",
            3 + i * 2
        ));
    }
    objs.push("<< /Type /Annot /Subtype /Link /Rect [72 600 400 620] /Border [0 0 0] /A << /S /GoTo /D [5 0 R /XYZ 0 792 0] >> >>".to_string());
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f\r\n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info << /Title (Darkline Sample) /Author (Ardia) >> >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn check_bmp(path: &str, w: u64, h: u64) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(&bytes[..2], b"BM", "{path} is not a BMP");
    let size = u32::from_le_bytes(bytes[2..6].try_into().unwrap()) as usize;
    assert_eq!(size, bytes.len());
    let bw = i32::from_le_bytes(bytes[18..22].try_into().unwrap());
    let bh = i32::from_le_bytes(bytes[22..26].try_into().unwrap());
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap());
    assert_eq!(bw as u64, w);
    assert_eq!((-bh) as u64, h);
    assert_eq!(bpp, 24);
    let row = (w as usize * 3).div_ceil(4) * 4;
    assert_eq!(bytes.len(), 54 + row * h as usize);
}

fn tile_events(events: &[Value], generation: u64) -> Vec<&Value> {
    events
        .iter()
        .filter(|e| e["event"] == "tile" && e["params"]["generation"] == generation)
        .collect()
}

#[test]
fn darkline_daemon_end_to_end() {
    let dir = scratch("e2e");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let mut d = Daemon::spawn(&cache);

    let ping = d.call("ping", json!({}));
    assert_eq!(ping["ok"], true);
    assert_eq!(ping["engine"], "darkline-ardia");
    assert_eq!(ping["version"], env!("CARGO_PKG_VERSION"));

    let missing = d.call_err("open", json!({ "path": dir.join("nope.pdf") }));
    assert_eq!(missing["code"], 1006);
    assert_eq!(d.call_err("frobnicate", json!({}))["code"], -32601);

    let opened = d.call("open", json!({ "path": pdf }));
    let doc = opened["docId"].as_str().unwrap().to_string();
    assert_eq!(opened["pageCount"], 3);
    assert_eq!(opened["title"], "Darkline Sample");
    assert_eq!(opened["pages"][0]["width"], 612.0);
    assert_eq!(opened["pages"][0]["label"], "1");
    assert_eq!(opened["revision"], 0);

    let started = Instant::now();
    let queued = d.call(
        "renderTiles",
        json!({ "docId": doc, "generation": 1, "jobs": [
        { "page": 0, "scale": 1.0, "col": 0, "row": 0 },
        { "page": 0, "scale": 1.0, "col": 1, "row": 1 },
        { "page": 0, "scale": 0.25, "preview": true, "theme": "dark" },
        { "page": 1, "scale": 2.0, "col": 0, "row": 0, "theme": "sepia" },
        { "page": 2, "scale": 1.0, "col": 0, "row": 0, "theme": "invert" }
    ] }),
    );
    assert_eq!(queued["queued"], 5);
    d.event_until(|ev| tile_events(ev, 1).len() >= 5);
    let tile_ms = started.elapsed().as_millis();
    let tiles = tile_events(&d.events, 1)
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut bmp_count = 0;
    for t in &tiles {
        let p = &t["params"];
        assert_eq!(p["docId"], doc.as_str());
        match p["path"].as_str() {
            Some(path) => {
                check_bmp(path, p["w"].as_u64().unwrap(), p["h"].as_u64().unwrap());
                bmp_count += 1;
            }
            None => assert!(p["solid"].as_str().unwrap().starts_with('#')),
        }
    }
    assert!(bmp_count >= 3, "expected real BMP tiles, got {tiles:?}");
    let dark = tiles
        .iter()
        .find(|t| t["params"]["theme"] == "dark")
        .unwrap();
    assert_eq!(dark["params"]["preview"], true);
    assert_eq!(dark["params"]["w"], 153);
    let dark_bmp = std::fs::read(dark["params"]["path"].as_str().unwrap()).unwrap();
    assert_eq!(
        &dark_bmp[54..57],
        &[0x1a, 0x18, 0x18],
        "dark theme draws white paper as #18181a"
    );
    let blank = tiles.iter().find(|t| t["params"]["col"] == 1).unwrap();
    assert_eq!(blank["params"]["solid"], "#ffffff");
    assert!(blank["params"]["path"].is_null());
    eprintln!("tiles: {} events in {tile_ms} ms", tiles.len());

    d.events.clear();
    let again = d.call("renderTiles", json!({ "docId": doc, "generation": 2, "jobs": [{ "page": 0, "scale": 1.0, "col": 0, "row": 0 }] }));
    assert_eq!(again["queued"], 1);
    d.event_until(|ev| !tile_events(ev, 2).is_empty());

    let thumb = d.call(
        "renderThumbnail",
        json!({ "docId": doc, "page": 1, "maxPx": 128 }),
    );
    check_bmp(
        thumb["path"].as_str().unwrap(),
        thumb["w"].as_u64().unwrap(),
        thumb["h"].as_u64().unwrap(),
    );
    assert_eq!(thumb["h"], 128);

    let text = d.call("textPage", json!({ "docId": doc, "page": 0 }));
    assert_eq!(text["source"], "pdf");
    assert!(
        text["text"]
            .as_str()
            .unwrap()
            .contains("Search finds the word zebra")
    );
    assert!(text["words"].as_array().unwrap().len() > 10);
    let first_line = &text["lines"][0];
    assert_eq!(first_line["text"], "Introduction");
    let r = first_line["rect"].as_array().unwrap();
    assert!(
        r[1].as_f64().unwrap() > 60.0 && r[1].as_f64().unwrap() < 100.0,
        "page space is top-down: {r:?}"
    );

    let sel = d.call("selectText", json!({ "docId": doc, "startPage": 0, "startPt": [70.0, 75.0], "endPage": 0, "endPt": [400.0, 160.0], "granularity": "word" }));
    let sel_text = sel["text"].as_str().unwrap();
    assert!(sel_text.starts_with("Introduction"), "{sel_text}");
    assert!(sel_text.contains("Ardia reads documents"));
    assert!(!sel["markdown"].as_str().unwrap().is_empty());
    assert!(!sel["rectsByPage"]["0"].as_array().unwrap().is_empty());

    d.events.clear();
    let found = d.call(
        "find",
        json!({ "docId": doc, "searchId": 7, "query": "zebra" }),
    );
    assert_eq!(found["searchId"], 7);
    d.event_until(|ev| {
        ev.iter()
            .any(|e| e["event"] == "findProgress" && e["params"]["done"] == true)
    });
    let matches: Vec<Value> = d
        .events
        .iter()
        .filter(|e| e["event"] == "findProgress")
        .flat_map(|e| {
            e["params"]["matches"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(matches.len(), 3, "{matches:?}");
    assert!(
        matches
            .iter()
            .all(|m| m["snippet"].as_str().unwrap().contains("zebra"))
    );
    assert_eq!(matches[0]["rects"][0].as_array().unwrap().len(), 4);

    let outline = d.call("outline", json!({ "docId": doc }));
    let items = outline["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[1]["title"], "Methods");
    assert_eq!(items[1]["page"], 1);
    let generated = d.call("outline", json!({ "docId": doc, "generate": true }));
    assert_eq!(generated["generated"], true);

    let links = d.call("links", json!({ "docId": doc, "page": 0 }));
    assert_eq!(links["links"][0]["kind"], "page");
    assert_eq!(links["links"][0]["page"], 1);

    let flow = d.call("flow", json!({ "docId": doc }));
    let blocks = flow["blocks"].as_array().unwrap();
    assert!(
        blocks
            .iter()
            .any(|b| b["kind"] == "heading" || b["kind"] == "title"),
        "{blocks:?}"
    );
    assert!(blocks.iter().any(|b| {
        b["text"]
            .as_str()
            .unwrap()
            .contains("Tiles are drawn in parallel")
    }));

    let hl = d.call("edit", json!({ "docId": doc, "op": { "type": "highlight", "page": 0, "rects": [[72, 140, 250, 18]], "color": [1, 0.9, 0], "contents": "important" } }));
    assert_eq!(hl["dirty"], true);
    assert_eq!(hl["canUndo"], true);
    assert_eq!(hl["revision"], 1);
    let note = d.call("edit", json!({ "docId": doc, "op": { "type": "note", "page": 1, "rect": [500, 60, 20, 20], "contents": "Check this", "author": "Tester" } }));
    assert_eq!(note["revision"], 2);
    let annots = d.call("annots", json!({ "docId": doc }));
    let list = annots["annots"].as_array().unwrap();
    assert!(
        list.iter()
            .any(|a| a["subtype"] == "Highlight" && a["page"] == 0),
        "{list:?}"
    );
    assert!(
        list.iter().any(|a| a["subtype"] == "Text"
            && a["contents"] == "Check this"
            && a["author"] == "Tester"),
        "{list:?}"
    );

    let rotated = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "rotatePages", "pages": [2], "delta": 90 } }),
    );
    assert_eq!(rotated["pages"][2]["width"], 792.0);
    assert_eq!(rotated["pages"][2]["rotation"], 90);
    let undone = d.call("undo", json!({ "docId": doc }));
    assert_eq!(undone["pages"][2]["width"], 612.0);
    assert_eq!(undone["canRedo"], true);
    let redone = d.call("redo", json!({ "docId": doc }));
    assert_eq!(redone["pages"][2]["width"], 792.0);
    assert_eq!(redone["canRedo"], false);
    assert_eq!(redone["revision"], 5);

    d.events.clear();
    d.call("renderTiles", json!({ "docId": doc, "generation": 3, "jobs": [{ "page": 0, "scale": 1.0, "col": 0, "row": 0 }] }));
    d.event_until(|ev| !tile_events(ev, 3).is_empty());
    let edited_tile = tile_events(&d.events, 3)[0]["params"].clone();
    assert!(edited_tile["key"].as_str().unwrap().contains("-r5-"));

    let blank = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "insertBlank", "afterPage": 2 } }),
    );
    assert_eq!(blank["pageCount"], 4);
    let reordered = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "reorderPages", "order": [3, 0, 1, 2] } }),
    );
    assert_eq!(reordered["pageCount"], 4);
    let deleted = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "deletePages", "pages": [0] } }),
    );
    assert_eq!(deleted["pageCount"], 3);
    assert_eq!(deleted["pages"][2]["width"], 792.0);
    for op in [
        json!({ "type": "underline", "page": 0, "rects": [[72, 160, 200, 16]] }),
        json!({ "type": "freetext", "page": 1, "rect": [300, 400, 200, 40], "text": "Free text box", "fontSize": 14 }),
        json!({ "type": "ink", "page": 1, "strokes": [[[100, 500], [150, 520], [200, 500]]], "width": 3 }),
        json!({ "type": "shape", "page": 1, "kind": "rect", "rect": [80, 550, 100, 60] }),
        json!({ "type": "shape", "page": 1, "kind": "arrow", "start": [300, 600], "end": [400, 650] }),
        json!({ "type": "signature", "page": 1, "rect": [380, 700, 150, 50], "strokes": [[[0, 0], [10, 8], [20, 0], [30, 8]]] }),
    ] {
        d.call("edit", json!({ "docId": doc, "op": op }));
    }
    let page1 = d.call("annots", json!({ "docId": doc, "page": 1 }));
    let count = page1["annots"].as_array().unwrap().len();
    assert!(count >= 4, "{page1}");
    let square = page1["annots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["subtype"] == "Square")
        .unwrap()["index"]
        .clone();
    let removed = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "deleteAnnot", "page": 1, "index": square } }),
    );
    assert_eq!(removed["dirty"], true);
    let after = d.call("annots", json!({ "docId": doc, "page": 1 }));
    assert_eq!(after["annots"].as_array().unwrap().len(), count - 1);
    assert!(
        !after["annots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["subtype"] == "Square")
    );
    let redacted = d.call("edit", json!({ "docId": doc, "op": { "type": "redact", "page": 0, "rects": [[60, 120, 500, 40]] } }));
    assert_eq!(redacted["dirty"], true);
    let red_text = d.call("textPage", json!({ "docId": doc, "page": 0 }));
    assert!(
        !red_text["text"]
            .as_str()
            .unwrap()
            .contains("Ardia reads documents"),
        "{}",
        red_text["text"]
    );

    let saved_path = dir.join("saved.pdf");
    let saved = d.call("save", json!({ "docId": doc, "path": saved_path }));
    assert_eq!(saved["dirty"], false);
    assert!(saved["bytes"].as_u64().unwrap() > 1000);
    let reopened = d.call("open", json!({ "path": saved_path }));
    assert_eq!(reopened["pageCount"], 3);
    assert_eq!(reopened["pages"][2]["rotation"], 90);
    let doc2 = reopened["docId"].as_str().unwrap().to_string();
    let saved_annots = d.call("annots", json!({ "docId": doc2 }));
    assert!(
        saved_annots["annots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["contents"] == "Check this"),
        "{saved_annots}"
    );

    let md_path = dir.join("out.md");
    let md = d.call(
        "export",
        json!({ "docId": doc2, "format": "markdown", "destPath": md_path }),
    );
    assert!(md["bytes"].as_u64().unwrap() > 20);
    let md_text = std::fs::read_to_string(&md_path).unwrap();
    assert!(md_text.contains("Tiles are drawn in parallel"), "{md_text}");
    let docx_path = dir.join("out.docx");
    let docx = d.call(
        "export",
        json!({ "docId": doc2, "format": "docx", "destPath": docx_path }),
    );
    let docx_bytes = std::fs::read(&docx_path).unwrap();
    assert_eq!(docx_bytes.len() as u64, docx["bytes"].as_u64().unwrap());
    assert_eq!(&docx_bytes[..2], b"PK");
    let txt_path = dir.join("out.txt");
    d.call(
        "export",
        json!({ "docId": doc2, "format": "text", "destPath": txt_path, "pages": [1] }),
    );
    assert!(
        std::fs::read_to_string(&txt_path)
            .unwrap()
            .contains("Another zebra appears")
    );
    let xlsx_path = dir.join("out.xlsx");
    d.call(
        "export",
        json!({ "docId": doc2, "format": "xlsx", "destPath": xlsx_path }),
    );
    assert_eq!(&std::fs::read(&xlsx_path).unwrap()[..2], b"PK");
    let png_path = dir.join("page.png");
    d.call(
        "export",
        json!({ "docId": doc2, "format": "png", "destPath": png_path, "pages": [0], "dpi": 72 }),
    );
    assert_eq!(&std::fs::read(&png_path).unwrap()[1..4], b"PNG");

    let layers = d.call("layers", json!({ "docId": doc2 }));
    assert!(layers["layers"].as_array().unwrap().is_empty());
    let attachments = d.call("attachments", json!({ "docId": doc2 }));
    assert!(attachments["attachments"].as_array().unwrap().is_empty());
    let forms = d.call("forms", json!({ "docId": doc2 }));
    assert!(forms["fields"].as_array().unwrap().is_empty());

    let bmp_files = || {
        std::fs::read_dir(&cache)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{doc}-"))
            })
            .count()
    };
    assert!(bmp_files() > 0);
    assert_eq!(d.call("close", json!({ "docId": doc }))["ok"], true);
    assert_eq!(bmp_files(), 0);
    assert_eq!(
        d.call_err("textPage", json!({ "docId": doc, "page": 0 }))["code"],
        1003
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encrypted_documents_need_their_password() {
    let dir = scratch("crypt");
    let plain = dir.join("plain.pdf");
    std::fs::write(&plain, sample_pdf()).unwrap();
    let locked = encrypt(&plain, &dir.join("locked.pdf"));
    let mut d = Daemon::spawn(&dir);
    assert_eq!(d.call_err("open", json!({ "path": locked }))["code"], 1001);
    assert_eq!(
        d.call_err("open", json!({ "path": locked, "password": "wrong" }))["code"],
        1002
    );
    let ok = d.call("open", json!({ "path": locked, "password": "secret" }));
    assert_eq!(ok["pageCount"], 3);
    assert_eq!(ok["encrypted"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

fn encrypt(src: &Path, dest: &Path) -> PathBuf {
    let bytes = std::sync::Arc::new(reader_ops::Bytes::open(src).unwrap());
    let doc = reader_ops::edit::open(bytes, None, Some(src)).unwrap();
    let encrypt = reader_ops::edit::EncryptOptions {
        user_password: "secret".into(),
        owner_password: "owner".into(),
        print: true,
        print_high_quality: true,
        modify: true,
        copy: true,
        annotate: true,
        fill_forms: true,
        accessibility: true,
        assemble: true,
        encrypt_metadata: true,
    };
    let options = reader_ops::edit::SaveOptions {
        encrypt: Some(encrypt),
        new_file: true,
        mode: reader_ops::edit::SaveMode::Rewrite,
        ..Default::default()
    };
    doc.save(dest, false, &options).unwrap();
    dest.to_path_buf()
}

#[test]
fn ocr_page_reads_rendered_text() {
    let dir = scratch("ocr");
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let mut d = Daemon::spawn(&dir);
    let doc = d.call("open", json!({ "path": pdf }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    let id = d.send("ocrPage", json!({ "docId": doc, "page": 1, "embed": true }));
    let reply = d.wait(id);
    if cfg!(target_vendor = "apple") {
        let r = &reply["result"];
        assert!(r["words"].as_u64() > Some(5), "{reply}");
        assert!(
            r["text"].as_str().unwrap().to_lowercase().contains("zebra"),
            "{reply}"
        );
        assert_eq!(r["revision"], 1);
        assert_eq!(r["status"]["dirty"], true);
    } else {
        assert!(
            reply.get("result").is_some() || reply["error"]["code"] == 1007,
            "{reply}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn newer_generation_supersedes_older_tiles() {
    let dir = scratch("gen");
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let mut d = Daemon::spawn(&dir);
    let doc = d.call("open", json!({ "path": pdf }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    let mut heavy = Vec::new();
    for page in 0..3 {
        for col in 0..4 {
            for row in 0..5 {
                heavy.push(json!({ "page": page, "scale": 3.0, "col": col, "row": row }));
            }
        }
    }
    let first = d.send(
        "renderTiles",
        json!({ "docId": doc, "generation": 1, "jobs": heavy }),
    );
    let second = d.send(
        "renderTiles",
        json!({ "docId": doc, "generation": 2, "jobs": [
        { "page": 2, "scale": 1.5, "col": 0, "row": 0, "theme": "dark" },
        { "page": 2, "scale": 1.5, "col": 1, "row": 0, "theme": "dark" }
    ] }),
    );
    let stale = d.send(
        "renderTiles",
        json!({ "docId": doc, "generation": 1, "jobs": [{ "page": 0, "scale": 1.0 }] }),
    );
    assert_eq!(d.wait(first)["result"]["queued"], 60);
    assert_eq!(d.wait(second)["result"]["queued"], 2);
    assert_eq!(d.wait(stale)["result"]["queued"], 0);
    d.event_until(|ev| tile_events(ev, 2).len() >= 2);
    let names: std::collections::HashSet<String> = d
        .events
        .iter()
        .map(|e| e["params"]["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names.len(), d.events.len(), "a tile was announced twice");
    assert!(
        tile_events(&d.events, 2)
            .iter()
            .all(|t| t["params"]["theme"] == "dark")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_while_tiles_render_leaves_no_files_or_late_tiles() {
    let dir = scratch("close-race");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let mut d = Daemon::spawn(&cache);
    let doc = d.call("open", json!({ "path": pdf }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    let mut heavy = Vec::new();
    for page in 0..3 {
        heavy.push(json!({ "page": page, "scale": 0.5, "preview": true }));
        for col in 0..4 {
            for row in 0..5 {
                heavy.push(json!({ "page": page, "scale": 3.0, "col": col, "row": row }));
            }
        }
    }
    let rendering = d.send(
        "renderTiles",
        json!({ "docId": doc, "generation": 1, "jobs": heavy }),
    );
    let thumb = d.send(
        "renderThumbnail",
        json!({ "docId": doc, "page": 1, "maxPx": 900 }),
    );
    let closing = d.send("close", json!({ "docId": doc }));
    let _ = d.wait(rendering);
    let _ = d.wait(thumb);
    assert_eq!(d.wait(closing)["result"]["ok"], true);
    let before = d.events.len();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(50));
        d.call("ping", json!({}));
    }
    let late: Vec<&Value> = d.events[before..]
        .iter()
        .filter(|e| e["params"]["docId"] == doc.as_str())
        .collect();
    assert!(late.is_empty(), "tiles announced after close: {late:?}");
    let left: Vec<String> = std::fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&format!("{doc}-")))
        .collect();
    assert!(left.is_empty(), "closed document left {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ocr_never_embeds_into_a_document_that_changed_underneath_it() {
    let dir = scratch("ocr-race");
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let mut d = Daemon::spawn(&dir);
    let doc = d.call("open", json!({ "path": pdf }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    let ocr = d.send("ocrPage", json!({ "docId": doc, "page": 1, "embed": true }));
    let moved = d.call(
        "edit",
        json!({ "docId": doc, "op": { "type": "reorderPages", "order": [1, 0, 2] } }),
    );
    let reorder_revision = moved["revision"].as_u64().unwrap();
    let reply = d.wait(ocr);
    let status = d.call("undo", json!({ "docId": doc }));
    match reply.get("error") {
        Some(error) if error["code"] == 1005 => {
            assert_eq!(error["message"], "Document changed during OCR");
            assert_eq!(reorder_revision, 1);
            assert_eq!(status["canUndo"], false, "only the reorder was applied");
        }
        Some(error) => assert_eq!(error["code"], 1007, "{reply}"),
        None => {
            let text = reply["result"]["text"].as_str().unwrap().to_lowercase();
            assert!(
                !text.contains("methods") && !text.contains("page two"),
                "OCR embedded the old page 1 onto the reordered page: {reply}"
            );
            assert!(reply["result"]["revision"].as_u64().unwrap() > reorder_revision);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn photo_pdf() -> Vec<u8> {
    let mut pixels = String::new();
    for y in 0..32 {
        for x in 0..32 {
            pixels.push_str(&format!("{:02x}{:02x}{:02x}", 150 + x * 2, 90 + y, 60));
        }
    }
    pixels.push('>');
    let content = "q 100 0 0 100 50 50 cm /Im0 Do Q\n";
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        format!("<< /Type /XObject /Subtype /Image /Width 32 /Height 32 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /ASCIIHexDecode /Length {} >>\nstream\n{pixels}\nendstream", pixels.len()),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f\r\n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn bmp_pixel(path: &str, x: usize, y: usize) -> [u8; 3] {
    let bytes = std::fs::read(path).unwrap();
    let width = i32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
    let at = 54 + y * (width * 3).div_ceil(4) * 4 + x * 3;
    [bytes[at + 2], bytes[at + 1], bytes[at]]
}

#[test]
fn photos_keep_their_colors_on_a_dark_page() {
    let dir = scratch("dark-photo");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let pdf = dir.join("photo.pdf");
    std::fs::write(&pdf, photo_pdf()).unwrap();
    let mut d = Daemon::spawn(&cache);
    let doc = d.call("open", json!({ "path": pdf }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    let draw = |d: &mut Daemon, theme: &str| {
        let thumb = d.call(
            "renderThumbnail",
            json!({ "docId": doc, "page": 0, "maxPx": 200, "theme": theme }),
        );
        thumb["path"].as_str().unwrap().to_string()
    };
    let paper = draw(&mut d, "paper");
    let dark = draw(&mut d, "dark");
    assert_eq!(bmp_pixel(&paper, 10, 10), [255, 255, 255]);
    assert_eq!(bmp_pixel(&dark, 10, 10), [24, 24, 26]);
    for (x, y) in [(70, 70), (100, 100), (130, 130)] {
        let (a, b) = (bmp_pixel(&paper, x, y), bmp_pixel(&dark, x, y));
        for c in 0..3 {
            assert!(
                a[c].abs_diff(b[c]) <= 2,
                "photo pixel {x},{y} changed from {a:?} to {b:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn png_of(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&color.repeat((width * height) as usize))
        .unwrap();
    writer.finish().unwrap();
    out
}

struct Open {
    daemon: Daemon,
    doc: String,
    dir: PathBuf,
}

impl Open {
    fn sample(name: &str) -> Open {
        let dir = scratch(name);
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let pdf = dir.join("sample.pdf");
        std::fs::write(&pdf, sample_pdf()).unwrap();
        let mut daemon = Daemon::spawn(&cache);
        let doc = daemon.call("open", json!({ "path": pdf }))["docId"]
            .as_str()
            .unwrap()
            .to_string();
        Open { daemon, doc, dir }
    }

    fn call(&mut self, method: &str, mut params: Value) -> Value {
        params["docId"] = json!(self.doc);
        self.daemon.call(method, params)
    }

    fn refused(&mut self, method: &str, mut params: Value) -> Value {
        params["docId"] = json!(self.doc);
        self.daemon.call_err(method, params)
    }

    fn edit(&mut self, op: Value) -> Value {
        self.call("edit", json!({ "op": op }))
    }

    fn pixel(&mut self, page: usize, x: usize, y: usize) -> [u8; 3] {
        let thumb = self.call("renderThumbnail", json!({ "page": page, "maxPx": 792 }));
        match thumb["path"].as_str() {
            Some(path) => bmp_pixel(path, x, y),
            None => [255; 3],
        }
    }

    fn text(&mut self, page: usize) -> String {
        self.call("textPage", json!({ "page": page }))["text"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_dropped_picture_can_be_placed_moved_removed_and_undone() {
    let mut open = Open::sample("picture");
    let picture = open.dir.join("red.png");
    std::fs::write(&picture, png_of(80, 40, [220, 20, 20])).unwrap();
    let placed = open.call(
        "insertImage",
        json!({ "page": 1, "imagePath": picture, "at": [300.0, 600.0] }),
    );
    let id = placed["imageId"].as_str().unwrap().to_string();
    assert_eq!(placed["rect"], json!([270.0, 585.0, 60.0, 30.0]));
    let red = [220, 20, 20];
    assert_eq!(open.pixel(1, 300, 600), red);
    let listed = open.call("placed", json!({ "page": 1 }));
    assert_eq!(listed["images"][0]["id"], id.as_str());
    let to = json!([100.0, 650.0, 120.0, 60.0]);
    open.edit(json!({ "type": "moveImage", "page": 1, "imageId": id, "rect": to }));
    assert_eq!(open.pixel(1, 300, 600), [255; 3]);
    assert_eq!(open.pixel(1, 160, 680), red);
    open.edit(json!({ "type": "deleteImage", "page": 1, "imageId": id }));
    assert_eq!(open.pixel(1, 160, 680), [255; 3]);
    open.call("undo", json!({}));
    assert_eq!(open.pixel(1, 160, 680), red);
    open.call("undo", json!({}));
    assert_eq!(open.pixel(1, 300, 600), red);
    open.call("undo", json!({}));
    assert_eq!(open.pixel(1, 300, 600), [255; 3]);
    let again = open.call("redo", json!({}));
    assert_eq!(again["canRedo"], true);
    assert_eq!(open.pixel(1, 300, 600), red);
    let text = open.dir.join("notes.png");
    std::fs::write(&text, b"not a picture").unwrap();
    let refused = open.refused(
        "insertImage",
        json!({ "page": 0, "imagePath": text, "at": [10.0, 10.0] }),
    );
    assert_eq!(refused["code"], 1007);
}

#[test]
fn a_redaction_can_be_taken_away_with_later_edits_kept() {
    let mut open = Open::sample("drop-redaction");
    let zebra = json!([[60.0, 185.0, 420.0, 30.0]]);
    assert!(open.text(0).contains("zebra"));
    open.edit(json!({ "type": "note", "page": 0, "at": [500.0, 100.0], "contents": "first" }));
    open.edit(json!({ "type": "redact", "page": 0, "rects": zebra }));
    assert!(!open.text(0).contains("zebra"));
    open.edit(json!({ "type": "note", "page": 0, "at": [500.0, 300.0], "contents": "second" }));
    let second = open.call("annots", json!({ "page": 0 }))["annots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["contents"] == "second")
        .unwrap()["index"]
        .clone();
    open.edit(json!({ "type": "note", "page": 0, "index": second, "contents": "second, edited" }));
    let found = open.call("placed", json!({ "page": 0 }));
    assert_eq!(found["redactions"].as_array().unwrap().len(), 1);
    let step = found["redactions"][0]["step"].clone();
    let after = open.call("dropRedaction", json!({ "step": step }));
    assert_eq!(after["changed"], json!([0]));
    assert_eq!(after["canUndo"], true);
    assert!(open.text(0).contains("zebra"));
    let notes = |open: &mut Open| -> Vec<String> {
        open.call("annots", json!({ "page": 0 }))["annots"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["contents"].as_str())
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .collect()
    };
    assert_eq!(notes(&mut open), ["first", "second, edited"]);
    open.call("undo", json!({}));
    assert!(!open.text(0).contains("zebra"), "undo redacts it again");
    assert_eq!(notes(&mut open), ["first", "second, edited"]);
    open.call("redo", json!({}));
    assert!(open.text(0).contains("zebra"));
    open.call("undo", json!({}));
    open.call("undo", json!({}));
    assert_eq!(notes(&mut open), ["first", "second"]);
    open.call("undo", json!({}));
    open.call("undo", json!({}));
    assert!(open.text(0).contains("zebra"));
    assert_eq!(
        open.refused("dropRedaction", json!({ "step": step }))["code"],
        1007
    );
}

#[test]
fn a_picture_that_is_not_saved_yet_is_never_half_redacted() {
    let mut open = Open::sample("redact-picture");
    let picture = open.dir.join("red.png");
    std::fs::write(&picture, png_of(80, 40, [220, 20, 20])).unwrap();
    open.call(
        "insertImage",
        json!({ "page": 1, "imagePath": picture, "at": [300.0, 600.0] }),
    );
    let over = json!({ "type": "redact", "page": 1, "rects": [[290.0, 590.0, 20.0, 20.0]] });
    assert_eq!(open.refused("edit", json!({ "op": over }))["code"], 1007);
    let beside = json!({ "type": "redact", "page": 1, "rects": [[60.0, 60.0, 200.0, 40.0]] });
    open.edit(beside);
    let saved = open.dir.join("saved.pdf");
    open.call("save", json!({ "path": saved }));
    open.edit(over);
    assert_eq!(open.pixel(1, 300, 600), [0, 0, 0]);
}

#[test]
fn another_pdf_goes_in_where_it_was_dropped_and_undo_takes_it_out() {
    let mut open = Open::sample("insert-pdf");
    let other = open.dir.join("photo.pdf");
    std::fs::write(&other, photo_pdf()).unwrap();
    let after = open.call("insertPdf", json!({ "path": other, "at": 1 }));
    assert_eq!(after["pageCount"], 4);
    assert_eq!(after["insertedAt"], 1);
    assert_eq!(after["insertedCount"], 1);
    assert_eq!(after["pages"][1]["width"], 200.0);
    assert!(open.text(2).contains("Methods"));
    let back = open.call("undo", json!({}));
    assert_eq!(back["pageCount"], 3);
    let end = open.call("insertPdf", json!({ "path": other }));
    assert_eq!(end["insertedAt"], 3);
    let refused = open.refused("insertPdf", json!({ "path": other, "at": 9 }));
    assert_eq!(refused["code"], 1004);
}

#[test]
fn a_shape_can_be_filled_recolored_and_deleted_like_any_markup() {
    let mut open = Open::sample("shape");
    let made = open.edit(json!({
        "type": "shape", "kind": "rect", "page": 1, "rect": [300.0, 560.0, 100.0, 80.0],
        "color": "#e5484d", "fillColor": "#2563eb", "width": 4.0
    }));
    let id = made["annotId"].as_str().unwrap().to_string();
    assert_eq!(open.pixel(1, 350, 600), [0x25, 0x63, 0xeb]);
    open.edit(json!({ "type": "note", "page": 1, "id": id, "color": "#16a34a" }));
    let annot = open.call("annots", json!({ "page": 1 }))["annots"][0].clone();
    assert_eq!(annot["subtype"], "Square");
    assert_eq!(annot["color"][1], 0.64);
    open.edit(json!({ "type": "deleteAnnot", "page": 1, "id": id }));
    assert_eq!(open.pixel(1, 350, 600), [255; 3]);
}

#[test]
fn a_new_pdf_opens_takes_marks_and_saves_somewhere_else() {
    for (paper, width, height) in [("letter", 612.0, 792.0), ("a4", 595.28, 841.89)] {
        let mut open = Open::sample(&format!("new-{paper}"));
        let path = open.dir.join("Untitled.pdf");
        let params = json!({ "destPath": path, "pageSize": paper });
        assert_eq!(open.daemon.call("newPdf", params.clone())["pageCount"], 1);
        open.daemon.call_err("newPdf", params);
        let made = open.daemon.call("open", json!({ "path": path }));
        assert_eq!(made["pageCount"], 1);
        let near = |value: &Value, to: f64| (value.as_f64().unwrap() - to).abs() < 0.1;
        assert!(near(&made["pages"][0]["width"], width), "{made}");
        assert!(near(&made["pages"][0]["height"], height), "{made}");
        open.doc = made["docId"].as_str().unwrap().to_string();
        assert_eq!(open.text(0), "");
        open.edit(json!({
            "type": "shape", "kind": "rect", "page": 0, "rect": [100, 100, 200, 200],
            "color": "#dc1414", "fillColor": "#dc1414"
        }));
        let kept = open.dir.join("Kept.pdf");
        open.call("save", json!({ "path": kept }));
        let again = open.daemon.call("open", json!({ "path": kept }));
        assert_eq!(again["pageCount"], 1);
        open.doc = again["docId"].as_str().unwrap().to_string();
        assert_eq!(
            open.call("annots", json!({ "page": 0 }))["annots"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn a_blank_page_goes_anywhere_and_undo_takes_it_out() {
    let mut open = Open::sample("blank-anywhere");
    let texts = |open: &mut Open, count: usize| -> Vec<bool> {
        (0..count).map(|page| open.text(page).is_empty()).collect()
    };
    for at in 0..=3 {
        let made = open.edit(json!({ "type": "insertBlank", "afterPage": at as i64 - 1 }));
        assert_eq!(made["pageCount"], 4);
        let wanted: Vec<bool> = (0..4).map(|page| page == at).collect();
        assert_eq!(texts(&mut open, 4), wanted);
        open.call("undo", json!({}));
        assert_eq!(texts(&mut open, 3), [false; 3]);
    }
}

#[test]
fn undo_keeps_page_order_after_pages_came_from_somewhere_else() {
    let mut open = Open::sample("page-order");
    let other = open.dir.join("photo.pdf");
    std::fs::write(&other, photo_pdf()).unwrap();
    let headings = |open: &mut Open, count: usize| -> Vec<String> {
        (0..count)
            .map(|page| open.text(page).lines().next().unwrap_or("").to_string())
            .collect()
    };
    open.edit(json!({ "type": "insertBlank", "afterPage": 0, "width": 612.0, "height": 792.0 }));
    open.edit(json!({ "type": "reorderPages", "order": [1, 0, 2, 3] }));
    let before = headings(&mut open, 4);
    assert_eq!(before, ["", "Introduction", "Methods", "Results"]);
    open.call(
        "organizePages",
        json!({ "items": [{ "page": 2 }, { "page": null }, { "page": 1 }] }),
    );
    open.call("undo", json!({}));
    assert_eq!(headings(&mut open, 4), before);
    open.call("insertPdf", json!({ "path": other, "at": 2 }));
    open.call("undo", json!({}));
    assert_eq!(headings(&mut open, 4), before);
    open.call("undo", json!({}));
    let two = headings(&mut open, 4);
    assert_eq!(two, ["Introduction", "", "Methods", "Results"]);
}

fn first_annot(open: &mut Open, page: usize) -> Value {
    open.call("annots", json!({ "page": page }))["annots"][0].clone()
}

#[test]
fn a_drawn_shape_keeps_its_style_and_takes_a_new_one_in_place() {
    let mut open = Open::sample("restyle");
    open.edit(json!({
        "type": "shape", "kind": "polygon", "page": 1, "subject": "Diamond",
        "points": [[350.0, 560.0], [400.0, 600.0], [350.0, 640.0], [300.0, 600.0]],
        "color": "#e5484d", "fillColor": "#2563eb", "width": 4.0, "dash": [12.0, 8.0], "opacity": 1.0
    }));
    let at = json!({ "page": 1, "index": 0 });
    let style = open.call("annotStyle", at.clone());
    assert_eq!(style["kind"], "polygon");
    assert_eq!(style["subject"], "Diamond");
    assert_eq!(style["color"], "#e5484d");
    assert_eq!(style["fillColor"], "#2563eb");
    assert_eq!(style["dash"], json!([12.0, 8.0]));
    assert_eq!(style["strokes"][0].as_array().unwrap().len(), 4);
    assert_eq!(open.pixel(1, 350, 600), [0x25, 0x63, 0xeb]);
    open.edit(json!({
        "type": "restyle", "page": 1, "index": 0, "color": "#16a34a", "fillColor": null, "dash": [], "width": 2.0
    }));
    let changed = open.call("annotStyle", at.clone());
    assert_eq!(changed["color"], "#16a34a");
    assert_eq!(changed["fillColor"], Value::Null);
    assert_eq!(changed["dash"], json!([]));
    assert_eq!(changed["subject"], "Diamond");
    assert_eq!(open.pixel(1, 350, 600), [255; 3]);
    open.call("undo", json!({}));
    assert_eq!(open.call("annotStyle", at), style);
}

#[test]
fn moving_a_line_moves_its_ends_and_restyling_can_drag_one() {
    let mut open = Open::sample("ends");
    open.edit(json!({
        "type": "shape", "kind": "arrow", "page": 1, "start": [100.0, 600.0], "end": [200.0, 640.0],
        "color": "#1e1e1e", "width": 2.0
    }));
    let at = json!({ "page": 1, "index": 0 });
    let rect = first_annot(&mut open, 1)["rect"].clone();
    let side = |i: usize| rect[i].as_f64().unwrap();
    open.edit(json!({
        "type": "moveAnnot", "page": 1, "index": 0,
        "rect": [side(0) + 50.0, side(1) - 20.0, side(2), side(3)]
    }));
    let ends = open.call("annotStyle", at.clone())["strokes"][0].clone();
    let near = |value: &Value, want: f64| (value.as_f64().unwrap() - want).abs() < 0.6;
    assert!(
        near(&ends[0][0], 150.0) && near(&ends[0][1], 580.0),
        "{ends}"
    );
    assert!(
        near(&ends[1][0], 250.0) && near(&ends[1][1], 620.0),
        "{ends}"
    );
    open.edit(json!({
        "type": "restyle", "page": 1, "index": 0, "start": [150.0, 580.0], "end": [300.0, 700.0]
    }));
    let ends = open.call("annotStyle", at)["strokes"][0].clone();
    assert!(
        near(&ends[1][0], 300.0) && near(&ends[1][1], 700.0),
        "{ends}"
    );
}

#[test]
fn erasing_several_marks_is_one_step_back() {
    let mut open = Open::sample("erase");
    for y in [560.0, 600.0, 640.0] {
        open.edit(json!({
            "type": "shape", "kind": "rect", "page": 1, "rect": [300.0, y, 60.0, 20.0], "color": "#e5484d"
        }));
    }
    let count = |open: &mut Open| {
        open.call("annots", json!({ "page": 1 }))["annots"]
            .as_array()
            .unwrap()
            .len()
    };
    open.edit(json!({ "type": "deleteAnnots", "page": 1, "indexes": [0, 2] }));
    assert_eq!(count(&mut open), 1);
    open.call("undo", json!({}));
    assert_eq!(count(&mut open), 3);
    let refused = open.refused(
        "edit",
        json!({ "op": { "type": "deleteAnnots", "page": 1, "indexes": [0, 9] } }),
    );
    assert_eq!(refused["code"], -32602);
    assert_eq!(count(&mut open), 3);
}

#[test]
fn a_resolved_note_says_so_and_can_be_reopened() {
    let mut open = Open::sample("resolve");
    open.edit(json!({ "type": "note", "page": 1, "at": [500.0, 90.0], "contents": "check" }));
    let last = |open: &mut Open| {
        open.call("annots", json!({ "page": 1 }))["annots"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    };
    open.edit(json!({ "type": "resolve", "page": 1, "index": 0, "resolved": true }));
    let reply = last(&mut open);
    assert_eq!(reply["replyTo"], 0);
    assert_eq!(reply["state"], "Completed");
    open.edit(json!({ "type": "resolve", "page": 1, "index": 0, "resolved": false }));
    assert_eq!(last(&mut open)["state"], "None");
    open.call("undo", json!({}));
    assert_eq!(last(&mut open)["state"], "Completed");
}

#[test]
fn a_picture_dropped_in_a_frame_keeps_its_shape() {
    let mut open = Open::sample("contain");
    let picture = open.dir.join("wide.png");
    std::fs::write(&picture, png_of(40, 20, [10, 200, 30])).unwrap();
    let placed = open.call(
        "insertImage",
        json!({ "page": 1, "imagePath": picture, "rect": [300.0, 500.0, 100.0, 100.0], "contain": true }),
    );
    assert_eq!(placed["rect"], json!([300.0, 525.0, 100.0, 50.0]));
}

fn noisy_png(side: u32) -> Vec<u8> {
    let mut seed = 0x9e37_79b9_u32;
    let pixels: Vec<u8> = (0..side * side * 3)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        })
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn compressing_to_a_target_fits_it_or_says_how_close_it_came() {
    let mut open = Open::sample("target");
    let picture = open.dir.join("noise.png");
    std::fs::write(&picture, noisy_png(700)).unwrap();
    open.call(
        "insertImage",
        json!({ "page": 1, "imagePath": picture, "rect": [72.0, 300.0, 400.0, 400.0] }),
    );
    let sizes: Vec<u64> = ["low", "recommended", "extreme"]
        .iter()
        .map(|level| {
            let guess = open.call("estimateCompression", json!({ "level": level }));
            assert!(guess["originalBytes"].as_u64().unwrap() > 0);
            guess["compressedBytes"].as_u64().unwrap()
        })
        .collect();
    assert!(sizes[2] <= sizes[1] && sizes[1] <= sizes[0], "{sizes:?}");
    let dest = open.dir.join("small.pdf");
    let budget = 200 * 1024;
    let fitted = open.call(
        "compressPdf",
        json!({ "destPath": dest, "targetBytes": budget }),
    );
    let written = std::fs::metadata(&dest).unwrap().len();
    assert_eq!(fitted["compressedBytes"].as_u64(), Some(written));
    assert_eq!(fitted["met"], true);
    assert!(written <= budget, "{written}");
    let missed = open.call(
        "compressPdf",
        json!({ "destPath": dest, "targetBytes": 1024 }),
    );
    assert_eq!(missed["met"], false);
    assert_eq!(
        missed["compressedBytes"].as_u64(),
        Some(std::fs::metadata(&dest).unwrap().len())
    );
    let refused = open.refused(
        "compressPdf",
        json!({ "destPath": dest, "targetBytes": 12 }),
    );
    assert_eq!(refused["code"], -32602);
}

#[test]
fn a_page_is_drawn_on_the_paper_the_viewer_asks_for() {
    let mut open = opened("on-paper", &[prose(72.0, 700.0)]);
    let corner = |open: &mut Open, params: Value| {
        let drawn = open.call("renderThumbnail", params);
        let bytes = std::fs::read(drawn["path"].as_str().unwrap()).unwrap();
        [bytes[56], bytes[55], bytes[54]]
    };
    let ask = json!({ "page": 0, "maxPx": 200, "theme": "dark", "paper": "#2e2628" });
    assert_eq!(corner(&mut open, ask), [0x2e, 0x26, 0x28]);
    let plain = json!({ "page": 0, "maxPx": 200, "theme": "dark" });
    assert_eq!(corner(&mut open, plain), [24, 24, 26]);
}

#[test]
fn a_copy_never_replaces_the_pdf_that_is_open() {
    let mut open = opened("onto-itself", &[prose(72.0, 700.0)]);
    let source = open.dir.join("made.pdf");
    let before = std::fs::read(&source).unwrap();
    for (method, extra) in [
        ("compressPdf", json!({ "level": "low" })),
        ("repairPdf", json!({})),
        ("protectPdf", json!({ "userPassword": "secret" })),
        ("unlockPdf", json!({})),
    ] {
        let mut params = extra;
        params["destPath"] = json!(source);
        let refused = open.refused(method, params.clone());
        assert_eq!(refused["code"], -32602, "{method}");
        params["destPath"] = json!(open.dir.join(format!("{method}.pdf")));
        open.call(method, params);
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

const PROSE: &str = "the value of the mapping is given in the text";

fn helvetica(text: &str, size: f64) -> f64 {
    let units: u32 = text
        .chars()
        .map(|c| match c {
            ' ' | 't' | 'f' => 278,
            'i' | 'l' => 222,
            '(' | ')' => 333,
            'v' | 's' | 'x' => 500,
            'm' => 833,
            _ => 556,
        })
        .sum();
    f64::from(units) * size / 1000.0
}

fn show(x: f64, y: f64, size: f64, text: &str) -> String {
    format!("BT /F1 {size} Tf {x} {y} Td ({}) Tj ET\n", escape(text))
}

fn prose(x: f64, top: f64) -> String {
    (0..4)
        .map(|k| {
            let end = if k == 3 { "." } else { "" };
            show(x, top - 13.0 * f64::from(k), 11.0, &format!("{PROSE}{end}"))
        })
        .collect()
}

fn pdf_of(contents: &[String]) -> Vec<u8> {
    let n = contents.len();
    let font = 3 + n * 2;
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
    ];
    for (i, content) in contents.iter().enumerate() {
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font} 0 R /F2 {} 0 R >> >> /Contents {} 0 R >>", font + 1, 4 + i * 2));
        objs.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    for face in ["Helvetica", "Helvetica-Bold"] {
        objs.push(format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{face} /Encoding /WinAnsiEncoding >>"
        ));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f\r\n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn opened(name: &str, contents: &[String]) -> Open {
    let mut open = Open::sample(name);
    let path = open.dir.join("made.pdf");
    std::fs::write(&path, pdf_of(contents)).unwrap();
    open.doc = open.daemon.call("open", json!({ "path": path }))["docId"]
        .as_str()
        .unwrap()
        .to_string();
    open
}

fn flow_blocks(open: &mut Open) -> Vec<Value> {
    open.call("flow", json!({}))["blocks"]
        .as_array()
        .unwrap()
        .clone()
}

fn equation(x: f64, y: f64, number: &str) -> String {
    let edge = x + helvetica(PROSE, 11.0);
    [
        show(x, y, 11.0, "A ="),
        show(x + 30.0, y + 8.0, 11.0, "x + 1"),
        show(x + 36.0, y - 8.0, 11.0, "y"),
        format!("{} {} 30 0.6 re f\n", x + 28.0, y + 3.0),
        show(edge - helvetica(number, 11.0), y, 11.0, number),
    ]
    .concat()
}

#[test]
fn a_display_equation_is_one_block_between_whole_paragraphs_in_both_columns() {
    let page = [
        prose(50.0, 700.0),
        equation(50.0, 620.0, "(1)"),
        prose(50.0, 580.0),
        prose(320.0, 700.0),
        equation(320.0, 620.0, "(2)"),
        prose(320.0, 580.0),
    ]
    .concat();
    let mut open = opened("equations", &[page]);
    let blocks = flow_blocks(&mut open);
    let kinds: Vec<&str> = blocks.iter().map(|b| b["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "paragraph",
            "formula",
            "paragraph",
            "paragraph",
            "formula",
            "paragraph"
        ],
        "{blocks:?}"
    );
    assert_eq!(blocks[1]["number"], "(1)");
    assert_eq!(blocks[4]["number"], "(2)");
    let whole = format!("{}.", [PROSE; 4].join(" "));
    for k in [0, 2, 3, 5] {
        assert_eq!(blocks[k]["text"], whole.as_str(), "paragraph {k}");
    }
    let rect = &blocks[1]["region"]["rect"];
    let side = |i: usize| rect[i].as_f64().unwrap();
    let edge = 50.0 + helvetica(PROSE, 11.0);
    assert!(
        side(0) + side(2) < edge - helvetica("(1)", 11.0),
        "the number is not in the picture: {rect}"
    );
    let crop = open.call(
        "renderRegion",
        json!({ "page": 0, "rect": rect, "scale": 3.0, "ink": "#e6e6e8" }),
    );
    let file = std::fs::File::open(crop["path"].as_str().unwrap()).unwrap();
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let (mut clear, mut solid) = (0, 0);
    for px in pixels[..info.buffer_size()].as_chunks::<4>().0 {
        clear += usize::from(px[3] == 0);
        solid += usize::from(*px == [0xe6, 0xe6, 0xe8, 255]);
    }
    assert!(clear > solid && solid > 100, "{clear} clear, {solid} solid");
}

#[test]
fn a_sentence_goes_on_into_the_next_column_even_at_a_capital() {
    let column = |x: f64, first: &str, last: &str| {
        [
            show(x, 700.0, 11.0, first),
            show(x, 687.0, 11.0, PROSE),
            show(x, 674.0, 11.0, PROSE),
            show(x, 661.0, 11.0, last),
        ]
        .concat()
    };
    let capital = "The value of the mapping is given in the text";
    let page = [
        column(50.0, PROSE, PROSE),
        column(320.0, capital, "is given in the text."),
    ]
    .concat();
    let mut open = opened("carry", &[page]);
    let blocks = flow_blocks(&mut open);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert!(
        blocks[0]["text"]
            .as_str()
            .unwrap()
            .contains("in the text The value")
    );
}

#[test]
fn small_raised_and_lowered_characters_are_marked() {
    let x = 72.0 + helvetica("the value of x", 11.0);
    let page = [
        prose(72.0, 700.0),
        show(72.0, 600.0, 11.0, "the value of x"),
        show(x, 598.0, 7.0, "0"),
        show(x + 4.5, 600.0, 11.0, " is given in the text of x"),
        show(
            x + 4.5 + helvetica(" is given in the text of x", 11.0),
            604.0,
            7.0,
            "2",
        ),
    ]
    .concat();
    let mut open = opened("scripts", &[page]);
    let blocks = flow_blocks(&mut open);
    let spans = blocks
        .iter()
        .find_map(|b| b.get("spans"))
        .expect("scripts are reported");
    assert_eq!(
        *spans,
        json!([
            ["the value of x", 0],
            ["0", -1],
            [" is given in the text of x", 0],
            ["2", 1]
        ])
    );
}

#[test]
fn a_running_head_numbered_with_its_page_is_not_text() {
    let pages: Vec<String> = (1..=8)
        .map(|n| {
            [
                show(480.0, 760.0, 11.0, &format!("Report {n}")),
                prose(72.0, 700.0),
            ]
            .concat()
        })
        .collect();
    let mut open = opened("head", &pages);
    let blocks = flow_blocks(&mut open);
    assert!(
        blocks
            .iter()
            .all(|b| !b["text"].as_str().unwrap().contains("Report")),
        "{blocks:?}"
    );
}

#[test]
fn references_set_with_a_hanging_indent_stay_apart() {
    let entry = |y: f64, name: &str| {
        [
            show(
                72.0,
                y,
                11.0,
                &format!("{name} the value of the mapping is given in"),
            ),
            show(84.0, y - 13.0, 11.0, "the text et al."),
        ]
        .concat()
    };
    let page = [
        prose(72.0, 740.0),
        "BT /F2 13 Tf 72 660 Td (REFERENCES) Tj ET\n".to_string(),
        entry(630.0, "Abell"),
        entry(604.0, "Bertin"),
        entry(578.0, "Clowe"),
    ]
    .concat();
    let mut open = opened("references", &[page]);
    let entries: Vec<String> = flow_blocks(&mut open)
        .iter()
        .filter(|b| b["kind"] == "paragraph")
        .skip(1)
        .map(|b| b["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        entries,
        ["Abell", "Bertin", "Clowe"]
            .map(|name| format!("{name} the value of the mapping is given in the text et al."))
    );
}

#[test]
fn a_region_off_the_page_is_refused() {
    let mut open = Open::sample("region");
    let refused = open.refused(
        "renderRegion",
        json!({ "page": 0, "rect": [700.0, 10.0, 50.0, 50.0] }),
    );
    assert_eq!(refused["code"], -32602);
}

#[test]
fn files_the_viewer_lets_go_of_are_deleted_and_drawn_again_when_asked() {
    let mut open = Open::sample("drop");
    let thumb = |open: &mut Open| {
        open.call("renderThumbnail", json!({ "page": 0, "maxPx": 296 }))["path"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let path = thumb(&mut open);
    let name = Path::new(&path)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let gone = format!("{}-gone.bmp", open.doc);
    let dropped = open.call("dropTiles", json!({ "names": [name, gone] }));
    assert_eq!(dropped["dropped"], 1);
    assert!(!Path::new(&path).exists());
    assert_eq!(thumb(&mut open), path);
    assert!(Path::new(&path).exists());
    for name in [
        "other-r0.bmp".to_string(),
        "../sample.pdf".to_string(),
        format!("{}-/../../sample.pdf", open.doc),
    ] {
        let refused = open.refused("dropTiles", json!({ "names": [name] }));
        assert_eq!(refused["code"], -32602);
    }
    assert!(open.dir.join("sample.pdf").exists());
}

#[test]
fn a_common_word_is_found_on_every_page_in_order() {
    let pages: Vec<String> = (0..240).map(|_| prose(72.0, 700.0)).collect();
    let mut open = opened("many", &pages);
    let once = PROSE.matches("the").count();
    open.call("find", json!({ "searchId": 1, "query": "the" }));
    open.daemon.event_until(|events| {
        events
            .iter()
            .any(|e| e["event"] == "findProgress" && e["params"]["done"] == true)
    });
    let found: Vec<u64> = open
        .daemon
        .events
        .iter()
        .filter(|e| e["event"] == "findProgress")
        .flat_map(|e| e["params"]["matches"].as_array().unwrap().clone())
        .map(|m| m["page"].as_u64().unwrap())
        .collect();
    assert!(found.is_sorted());
    let each = found.len() / 240;
    assert!(each >= once.min(1));
    for page in 0..240 {
        assert_eq!(
            found.iter().filter(|at| **at == page).count(),
            each,
            "{page}"
        );
    }
}

fn png_pixels(path: &str) -> (usize, Vec<[u8; 4]>) {
    let bytes = std::fs::read(path).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (
        info.width as usize,
        data[..info.buffer_size()].as_chunks::<4>().0.to_vec(),
    )
}

#[test]
fn a_region_can_be_drawn_without_one_object_and_the_object_alone() {
    let mut open = opened("without", &[prose(72.0, 700.0)]);
    let clean = open.call(
        "renderRegion",
        json!({ "page": 0, "rect": [50.0, 50.0, 100.0, 80.0], "scale": 2.0, "pixels": [100, 100, 200, 160], "theme": "light" }),
    );
    let (_, clean) = png_pixels(clean["path"].as_str().unwrap());
    open.edit(json!({
        "type": "shape", "kind": "rect", "page": 0, "rect": [60.0, 60.0, 80.0, 60.0],
        "color": "#e5484d", "fillColor": "#2563eb", "width": 4.0
    }));
    let before = open.call("annots", json!({ "page": 0 }));
    let ask = |object: bool| {
        json!({
            "page": 0, "rect": [50.0, 50.0, 100.0, 80.0], "scale": 2.0, "pixels": [100, 100, 200, 160], "theme": "light",
            "without": { "type": "deleteAnnot", "page": 0, "index": 0 }, "object": object
        })
    };
    let whole = open.call(
        "renderRegion",
        json!({ "page": 0, "rect": [50.0, 50.0, 100.0, 80.0], "scale": 2.0, "pixels": [100, 100, 200, 160], "theme": "light" }),
    );
    let bare = open.call("renderRegion", ask(false));
    assert!(bare.get("object").is_none());
    let both = open.call("renderRegion", ask(true));
    let (width, drawn) = png_pixels(whole["path"].as_str().unwrap());
    let (_, under) = png_pixels(both["path"].as_str().unwrap());
    let (_, object) = png_pixels(both["object"].as_str().unwrap());
    assert_eq!((width, drawn.len()), (200, 200 * 160));
    assert_eq!(&drawn[80 * 200 + 100][..3], &[0x25, 0x63, 0xeb]);
    assert!(under == clean, "the page under the shape changed");
    assert!(
        clean.iter().any(|px| px[0] < 128),
        "words lie under the shape"
    );
    assert_eq!(object[0][3], 0);
    for ((px, whole), under) in object.iter().zip(&drawn).zip(&under) {
        for c in 0..3 {
            let share = f32::from(px[3]) / 255.0;
            let seen = f32::from(px[c]) * share + f32::from(under[c]) * (1.0 - share);
            assert!(
                (seen - f32::from(whole[c])).abs() <= 2.0,
                "{px:?} over {under:?} is not {whole:?}"
            );
        }
    }
    assert_eq!(open.call("annots", json!({ "page": 0 })), before);
    open.refused(
        "renderRegion",
        json!({ "page": 0, "rect": [50.0, 50.0, 100.0, 80.0], "without": { "type": "deletePages", "pages": [0] } }),
    );
}

#[test]
fn a_text_box_is_always_tall_enough_for_its_text() {
    let mut open = Open::sample("text-box");
    let words = "Several words that take more than one line in a narrow box";
    let drawn = open.call("glyphs", json!({ "text": words }))["glyphs"].clone();
    let wide = |line: &str| {
        line.chars()
            .map(|c| drawn[c.to_string()][0].as_f64().unwrap())
            .sum::<f64>()
    };
    let rows = |size: f64, room: f64| {
        let mut rows = vec![String::new()];
        for word in words.split(' ') {
            let line = rows.last_mut().unwrap();
            let longer = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if wide(&longer) * size / 1000.0 <= room {
                *line = longer
            } else {
                rows.push(word.to_string())
            }
        }
        rows.len() as f64
    };
    let height = |open: &mut Open| {
        let rect = first_annot(open, 1)["rect"].clone();
        (rect[2].as_f64().unwrap(), rect[3].as_f64().unwrap())
    };
    let fits = |open: &mut Open, size: f64| {
        let (w, h) = height(open);
        let want = rows(size, w - 4.0) * size * 1.2 + 4.0;
        assert!(
            (h - want).abs() < 0.1,
            "{h} high for {want} of text at {size}"
        );
    };
    open.edit(json!({ "type": "freetext", "page": 1, "rect": [60, 500, 160, 10], "text": words, "fontSize": 16 }));
    fits(&mut open, 16.0);
    open.edit(json!({ "type": "restyle", "page": 1, "index": 0, "fontSize": 24, "rect": [60, 500, 160, 10] }));
    fits(&mut open, 24.0);
    open.edit(json!({ "type": "moveAnnot", "page": 1, "index": 0, "rect": [60, 500, 110, 10] }));
    fits(&mut open, 24.0);
    assert_eq!(
        open.call("annotStyle", json!({ "page": 1, "index": 0 }))["fontSize"],
        24.0
    );
    open.edit(json!({ "type": "restyle", "page": 1, "index": 0, "contents": "Hi", "rect": [60, 500, 110, 10] }));
    assert_eq!(first_annot(&mut open, 1)["contents"], "Hi");
    assert!((height(&mut open).1 - 32.8).abs() < 0.1);
}

#[test]
fn a_circle_given_a_new_box_stays_a_circle() {
    let mut open = Open::sample("circle-box");
    open.edit(json!({ "type": "shape", "kind": "circle", "page": 1, "rect": [100, 100, 80, 80], "color": "#1e1e1e", "width": 2.0 }));
    open.edit(json!({ "type": "restyle", "page": 1, "index": 0, "rect": [100, 100, 160, 60] }));
    assert_eq!(
        open.call("annotStyle", json!({ "page": 1, "index": 0 }))["kind"],
        "ellipse"
    );
}

#[test]
fn a_dotted_arrow_has_a_whole_head() {
    let mut open = Open::sample("dotted-arrow");
    let head = |open: &mut Open, dash: Value| {
        open.edit(json!({ "type": "shape", "kind": "arrow", "page": 1, "start": [100, 300], "end": [300, 300], "color": "#1e1e1e", "width": 4.0, "dash": dash }));
        let drawn = open.call(
            "renderRegion",
            json!({ "page": 1, "rect": [282, 285, 24, 30], "scale": 4.0, "theme": "light" }),
        );
        open.call("undo", json!({}));
        let (width, pixels) = png_pixels(drawn["path"].as_str().unwrap());
        pixels
            .iter()
            .enumerate()
            .filter(|(at, px)| px[0] < 100 && (at / width).abs_diff(60) > 12)
            .count()
    };
    let solid = head(&mut open, json!([]));
    let dotted = head(&mut open, json!([4.0, 8.0]));
    assert!(
        solid > 300 && dotted.abs_diff(solid) < 20,
        "{dotted} of {solid}"
    );
}

#[test]
fn glyphs_are_outlines_on_the_baseline() {
    let mut open = Open::sample("glyphs");
    let glyphs = open.call("glyphs", json!({ "text": "Hg é\u{10ffff}" }))["glyphs"].clone();
    assert_eq!(glyphs["H"][0], 722.0);
    assert_eq!(glyphs[" "], json!([278.0, []]));
    assert!(glyphs.get("\u{10ffff}").is_none());
    let ys = |c: &str| {
        let line = glyphs[c][1].as_array().unwrap();
        assert!(line.len() > 8 && line.len() < 1024, "{c}: {}", line.len());
        line.iter()
            .skip(1)
            .step_by(2)
            .map(|y| y.as_f64().unwrap())
            .fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)))
    };
    let (top, bottom) = ys("H");
    assert!(top < -650.0 && bottom.abs() < 5.0, "{top} {bottom}");
    assert!(ys("g").1 > 150.0);
    assert!(ys("é").0 < ys("g").0);
}

fn contract() -> Value {
    serde_json::from_str(include_str!("../contract.json")).unwrap()
}

fn names(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn every_method_edit_and_shape_the_viewer_can_send_is_known() {
    let contract = contract();
    let mut open = Open::sample("contract");
    let accepts = open.daemon.call("ping", json!({}))["accepts"].clone();
    for list in ["methods", "edits", "shapes", "looks"] {
        assert_eq!(accepts[list], contract[list], "{list}");
    }
    let doc = open.doc.clone();
    for method in names(&contract["methods"]) {
        let id = open.daemon.send(&method, json!({}));
        let reply = open.daemon.wait(id);
        assert_ne!(reply["error"]["code"], -32601, "{method}: {reply}");
    }
    let mut said = |op: Value| {
        let id = open.daemon.send("edit", json!({ "docId": doc, "op": op }));
        let reply = open.daemon.wait(id);
        reply["error"]["message"].as_str().unwrap_or("").to_string()
    };
    for edit in names(&contract["edits"]) {
        let message = said(json!({ "type": edit }));
        assert!(!message.starts_with("unknown edit"), "{edit}: {message}");
    }
    for kind in names(&contract["shapes"]) {
        let message = said(json!({ "type": "shape", "page": 0, "kind": kind }));
        assert!(!message.starts_with("unknown shape"), "{kind}: {message}");
    }
}

#[test]
fn every_option_the_viewer_can_pick_is_known() {
    let contract = contract();
    let mut open = Open::sample("options");
    let doc = open.doc.clone();
    let dest = open.dir.join("out").to_string_lossy().to_string();
    for (key, values) in contract["options"].as_object().unwrap() {
        let (method, option) = key.split_once('.').unwrap();
        for value in names(values) {
            let mut params = json!({
                "docId": doc, "page": 0, "pages": [0], "destPath": dest, "destDir": dest, "text": "x",
                "startPage": 0, "endPage": 0, "startPt": [80, 100], "endPt": [200, 100],
                "paths": [], "every": 1, "ranges": "1", "top": 1, "maxPx": 40,
                "format": if method == "pdfToImages" { "jpg" } else { "{n}" }
            });
            params[option] = json!(value);
            let id = open.daemon.send(method, params);
            let reply = open.daemon.wait(id);
            let message = reply["error"]["message"].as_str().unwrap_or("");
            assert!(!message.starts_with("unknown "), "{key} {value}: {message}");
        }
    }
}
