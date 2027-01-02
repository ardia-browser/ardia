use browsing::history_index::{IndexRules, PageText};
use serde::Deserialize;

pub(super) const MAX_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGES: usize = 64;
const MAX_ITEMS: usize = 4096;
const COLLECTOR: &str = include_str!("collector.js");
const OBJECT: &str = "globalThis[Symbol.for(\"ardia.historyIndex\")]";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Order {
    Pause,
    Stop,
}

impl Order {
    pub fn chromium(self) -> String {
        format!("{OBJECT}?.{}(); null", self.name())
    }

    pub fn webkit(self) -> String {
        format!("{OBJECT}?.{}(); post(\"result\", \"{{}}\");", self.name())
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Stop => "stop",
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub pages: Vec<CapturedPage>,
    pub items: Vec<CapturedItem>,
    pub revoked: Vec<String>,
    pub since: i64,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CapturedPage {
    pub url: String,
    pub title: String,
    pub keep: bool,
    runs: Vec<Run>,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CapturedItem {
    pub url: String,
    pub source: String,
    pub title: String,
    runs: Vec<Run>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
enum Run {
    Plain((String,)),
    Linked((String, String)),
}

#[must_use]
pub fn chromium_script(wait_ms: u64, deletions: u64) -> String {
    format!(
        "(() => {{\n{COLLECTOR}\nreturn {OBJECT}.next({wait_ms}, {deletions}).then(JSON.stringify);\n}})()"
    )
}

#[must_use]
pub fn webkit_script(wait_ms: u64, deletions: u64) -> String {
    format!(
        "{COLLECTOR}\n{OBJECT}.next({wait_ms}, {deletions}).then((found) => post(\"result\", JSON.stringify(found)));"
    )
}

#[must_use]
pub fn parse_capture(raw: &str) -> Option<Capture> {
    if raw.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let mut capture: Capture = serde_json::from_str(raw).ok()?;
    capture.pages.truncate(MAX_PAGES);
    capture.items.truncate(MAX_ITEMS);
    capture.revoked.truncate(MAX_PAGES);
    Some(capture)
}

fn text_of(runs: &[Run], rules: &IndexRules) -> PageText {
    let mut page = PageText::default();
    for run in runs {
        let (text, href) = match run {
            Run::Plain((text,)) => (text, None),
            Run::Linked((text, href)) => (text, Some(href.as_str())),
        };
        page.push(text, href.filter(|href| rules.permits(href)));
    }
    page
}

impl CapturedPage {
    pub fn text(&self, rules: &IndexRules) -> PageText {
        text_of(&self.runs, rules)
    }
}

impl CapturedItem {
    pub fn text(&self, rules: &IndexRules) -> PageText {
        text_of(&self.runs, rules)
    }
}
