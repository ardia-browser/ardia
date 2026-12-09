use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use ardia_engine::{BrowserEngine, EngineError};
use ardia_state::TabId;
use futures::future::Either;
use serde_json::{Value, json};

use super::devtools::{forget_inspection, inspection_events, watch_inspection};
use super::kit::{now, tab_of};
use super::tab_engine::engine_tab;
use super::table::{Done, Run, SocketMethod};
use super::targets::{STOPPED, Serving, timer};
use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;

pub const BUDGET: Duration = Duration::from_millis(1400);
pub const WATCH_EVERY: Duration = Duration::from_secs(2);
const SETTLE: Duration = Duration::from_millis(150);
const STEP_MS: u64 = 700;
const MAX_FRAMES: usize = 16;
const WORLD: &str = "ardia-challenge";
const POLICY_OFF: &str = "DevTools is turned off for this tab by your administrator";
const OWN_PAGE: &str = "Ardia's own and chrome:// pages can't be read";
const OWN_SCHEMES: &[&str] = &[
    "chrome:",
    "chrome-untrusted:",
    "chrome-search:",
    "devtools:",
    "ardia:",
];
pub const SHOWN: &str = "challenge.shown";
pub const CLEARED: &str = "challenge.cleared";

pub struct Provider {
    pub provider: &'static str,
    pub kind: &'static str,
    pub widgets: &'static [&'static str],
    pub frames: &'static [&'static str],
    pub tokens: &'static [&'static str],
    pub solved: &'static [&'static str],
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        provider: "cloudflare",
        kind: "interstitial",
        widgets: &[
            "#challenge-form",
            "#challenge-stage",
            "#challenge-running",
            "#cf-challenge-running",
            ".cf-browser-verification",
        ],
        frames: &[],
        tokens: &[],
        solved: &["#challenge-success-text"],
    },
    Provider {
        provider: "recaptcha",
        kind: "image",
        widgets: &[
            "iframe[src*=\"/recaptcha/api2/bframe\"]",
            "iframe[src*=\"/recaptcha/enterprise/bframe\"]",
        ],
        frames: &[],
        tokens: &[
            "textarea[name=\"g-recaptcha-response\"]",
            "#g-recaptcha-response",
        ],
        solved: &[],
    },
    Provider {
        provider: "recaptcha",
        kind: "checkbox",
        widgets: &[
            "iframe[src*=\"/recaptcha/api2/anchor\"]:not([src*=\"size=invisible\"])",
            "iframe[src*=\"/recaptcha/enterprise/anchor\"]:not([src*=\"size=invisible\"])",
            ".g-recaptcha:not([data-size=\"invisible\"]):not(button):not(input)",
        ],
        frames: &["/recaptcha/api2/anchor", "/recaptcha/enterprise/anchor"],
        tokens: &[
            "textarea[name=\"g-recaptcha-response\"]",
            "#g-recaptcha-response",
        ],
        solved: &["#recaptcha-anchor[aria-checked=\"true\"]"],
    },
    Provider {
        provider: "hcaptcha",
        kind: "image",
        widgets: &["iframe[src*=\"hcaptcha.com\"][src*=\"frame=challenge\"]"],
        frames: &[],
        tokens: &["textarea[name=\"h-captcha-response\"]"],
        solved: &[],
    },
    Provider {
        provider: "hcaptcha",
        kind: "checkbox",
        widgets: &[
            "iframe[src*=\"hcaptcha.com\"][src*=\"frame=checkbox\"]:not([src*=\"checkbox-invisible\"])",
            ".h-captcha:not([data-size=\"invisible\"]):not(button):not(input)",
        ],
        frames: &["hcaptcha.html#frame=checkbox"],
        tokens: &["textarea[name=\"h-captcha-response\"]"],
        solved: &["#checkbox[aria-checked=\"true\"]"],
    },
    Provider {
        provider: "turnstile",
        kind: "checkbox",
        widgets: &[
            ".cf-turnstile",
            "iframe[src*=\"challenges.cloudflare.com\"]",
        ],
        frames: &["challenges.cloudflare.com/cdn-cgi/challenge-platform"],
        tokens: &["input[name=\"cf-turnstile-response\"]"],
        solved: &[],
    },
    Provider {
        provider: "geetest",
        kind: "slider",
        widgets: &[
            ".geetest_holder",
            ".geetest_captcha",
            ".geetest_panel_box",
            ".geetest_box_wrap",
            ".geetest_radar_btn",
        ],
        frames: &[],
        tokens: &[
            "input[name=\"geetest_validate\"]",
            "input[name=\"captcha_output\"]",
        ],
        solved: &[".geetest_success", ".geetest_lock_success"],
    },
    Provider {
        provider: "arkose",
        kind: "puzzle",
        widgets: &[
            "iframe[src*=\"arkoselabs.com\"]",
            "iframe[src*=\"funcaptcha.com\"]",
            "#FunCaptcha",
        ],
        frames: &["arkoselabs.com", "funcaptcha.com"],
        tokens: &["input[name=\"fc-token\"]", "#FunCaptcha-Token"],
        solved: &[],
    },
];

const PROBE: &str = "((rows) => {\
const faded = (el) => { for (let up = el; up; up = up.parentElement) { if (Number(getComputedStyle(up).opacity) <= 0) { return true; } } return false; };\
const seen = (el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el); \
return r.width > 1 && r.height > 1 && r.bottom > 0 && r.right > 0 && s.visibility !== 'hidden' && s.display !== 'none' && !faded(el); };\
const full = (el) => typeof el.value === 'string' && el.value.trim().length > 0;\
const all = (scope, sels) => { const out = []; sels.forEach((sel) => scope.querySelectorAll(sel).forEach((el) => { if (!out.includes(el)) { out.push(el); } })); return out; };\
const roots = (sels) => { const found = all(document, sels); return found.filter((el) => !found.some((other) => other !== el && other.contains(el))); };\
const marked = (row) => row.solved.some((sel) => document.querySelector(sel) !== null);\
const near = (row, el) => { for (let up = el.parentElement; up; up = up.parentElement) { const tokens = all(up, row.tokens); \
if (tokens.length > 0) { return roots(row.widgets).filter((w) => up.contains(w) || w.contains(up)).length === 1 && tokens.some(full); } } return false; };\
const here = location.href;\
const INVISIBLE = ['size=invisible', 'frame=checkbox-invisible'];\
const roomy = innerWidth > 1 && innerHeight > 1;\
const hits = [];\
const solved = [];\
rows.forEach((row, index) => {\
const tokens = all(document, row.tokens);\
const alone = roots(row.widgets).length <= 1 && tokens.length <= 1;\
const here_solved = (alone && tokens.some(full)) || marked(row);\
if (here_solved) { solved.push(index); }\
let box = null; let frame = null; let mine = false;\
for (const sel of row.widgets) {\
const el = Array.from(document.querySelectorAll(sel)).find(seen);\
if (el) { const r = el.getBoundingClientRect(); box = { x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height) }; \
frame = el.tagName === 'IFRAME' && el.src ? el.src : here; mine = near(row, el); break; }\
}\
const framed = roomy && !INVISIBLE.some((part) => here.includes(part)) && row.frames.some((part) => here.includes(part));\
if (box || framed) { hits.push({ row: index, box, frame: frame || here, solved: mine || here_solved }); }\
});\
return { url: here, hits, solved };\
})";

fn probe_expression() -> String {
    let rows: Vec<Value> = PROVIDERS
        .iter()
        .map(|row| {
            json!({
                "widgets": row.widgets,
                "frames": row.frames,
                "tokens": row.tokens,
                "solved": row.solved,
            })
        })
        .collect();
    format!("{PROBE}({})", Value::Array(rows))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub row: Option<usize>,
    pub solved: bool,
    pub frame: Option<String>,
    pub area: Option<Value>,
    pub skipped: Vec<&'static str>,
    pub stale: bool,
    pub reason: Option<&'static str>,
    pub frames: usize,
}

impl Found {
    fn because(reason: &'static str) -> Self {
        Self {
            reason: Some(reason),
            ..Self::default()
        }
    }

    fn own_page() -> Self {
        Self {
            reason: Some("webui"),
            skipped: vec!["webui"],
            ..Self::default()
        }
    }

    pub fn provider(&self) -> Option<&'static Provider> {
        self.row.and_then(|row| PROVIDERS.get(row))
    }

    pub fn present(&self) -> bool {
        self.provider().is_some()
    }

    pub fn state(&self) -> Option<&'static str> {
        self.provider()
            .map(|_| if self.solved { "solved" } else { "open" })
    }

    pub fn answer(&self, tab: &TabId, took: Duration) -> Value {
        let row = self.provider();
        json!({
            "tab": tab.as_str(),
            "present": self.present(),
            "provider": row.map(|r| r.provider),
            "kind": row.map(|r| r.kind),
            "state": self.state(),
            "frame": self.frame,
            "box": self.area,
            "frames": self.frames,
            "skipped": self.skipped,
            "stale": self.stale,
            "reason": self.reason,
            "tookMs": took.as_millis() as u64,
        })
    }

    fn settles(&self) -> bool {
        !self.stale && matches!(self.reason, None | Some("webui") | Some("policy"))
    }
}

pub fn merged(frames: &[Value]) -> Found {
    let mut found = Found {
        frames: frames.len(),
        ..Found::default()
    };
    let mut solved: HashSet<(&'static str, String)> = HashSet::new();
    let mut inside: HashMap<(&'static str, String), usize> = HashMap::new();
    let mut open_inside: HashSet<(&'static str, String)> = HashSet::new();
    let mut best: Option<(usize, Option<String>, Option<Value>)> = None;
    for facts in frames {
        let here: HashSet<usize> = facts["solved"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|index| index.as_u64().map(|i| i as usize))
            .collect();
        for hit in facts["hits"].as_array().into_iter().flatten() {
            let Some(row) = hit["row"]
                .as_u64()
                .map(|i| i as usize)
                .filter(|i| *i < PROVIDERS.len())
            else {
                continue;
            };
            let frame = hit["frame"].as_str().map(str::to_owned);
            let marked = hit["solved"].as_bool() == Some(true) || here.contains(&row);
            if let Some(frame) = frame.as_ref() {
                let key = (PROVIDERS[row].provider, frame.clone());
                if facts["url"].as_str() == Some(frame.as_str()) {
                    *inside.entry(key.clone()).or_default() += 1;
                    if !marked {
                        open_inside.insert(key.clone());
                    }
                }
                if marked {
                    solved.insert(key);
                }
            }
            let area = hit.get("box").filter(|b| b.is_object()).cloned();
            best = match best {
                Some((kept, kept_frame, kept_area)) if kept < row => {
                    let fill = PROVIDERS[kept].provider == PROVIDERS[row].provider;
                    Some((
                        kept,
                        kept_frame,
                        kept_area.or(if fill { area } else { None }),
                    ))
                }
                Some((kept, kept_frame, kept_area)) if kept == row => {
                    let same_widget = kept_frame.is_none() || kept_frame == frame;
                    let area = kept_area.or(if same_widget { area } else { None });
                    Some((kept, kept_frame.or(frame), area))
                }
                Some((kept, _, kept_area)) => {
                    let fill = PROVIDERS[kept].provider == PROVIDERS[row].provider;
                    Some((row, frame, area.or(if fill { kept_area } else { None })))
                }
                None => Some((row, frame, area)),
            };
        }
    }
    if let Some((row, frame, area)) = best {
        found.row = Some(row);
        found.solved = frame.as_ref().is_some_and(|frame| {
            let key = (PROVIDERS[row].provider, frame.clone());
            let shared = inside.get(&key).is_some_and(|count| *count > 1);
            solved.contains(&key) && !(shared && open_inside.contains(&key))
        });
        found.frame = frame;
        found.area = area;
    }
    found
}

fn own_page(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    OWN_SCHEMES.iter().any(|scheme| lower.starts_with(scheme))
}

fn fresh_owner() -> String {
    with_book(|book| {
        book.owners += 1;
        format!("challenge-{}", book.owners)
    })
}

enum Refusal {
    Policy,
    OwnPage,
    Other,
}

fn refusal(problem: &EngineError) -> Refusal {
    match problem {
        EngineError::Service { message, .. } if message == POLICY_OFF => Refusal::Policy,
        EngineError::Service { message, .. } if message == OWN_PAGE => Refusal::OwnPage,
        _ => Refusal::Other,
    }
}

struct Session {
    engine: std::sync::Arc<dyn BrowserEngine>,
    profile: String,
    owner: String,
    session: i64,
}

impl Session {
    async fn open(c: &AppCoordinator, tab: &TabId, deadline: Instant) -> Result<Self, Box<Found>> {
        let (Some(engine), Some(target)) = (c.engine(), engine_tab(c, tab)) else {
            return Err(Box::new(Found::because("nopage")));
        };
        let owner = fresh_owner();
        let losses_seen = super::devtools::losses();
        let open = json!({ "tab": target.chrome_tab, "owner": owner, "scope": "full" });
        let opening =
            engine.call_service("ac_cli_devtools_open", &target.profile, &open.to_string());
        let left = deadline.saturating_duration_since(Instant::now());
        let opened = match futures::future::select(opening, timer(left)).await {
            Either::Left((Ok(opened), _)) => opened,
            Either::Left((Err(problem), _)) => {
                return Err(Box::new(match refusal(&problem) {
                    Refusal::Policy => Found::because("policy"),
                    Refusal::OwnPage => Found::own_page(),
                    Refusal::Other => Found::because("failed"),
                }));
            }
            Either::Right((_, opening)) => {
                let late_owner = owner.clone();
                let profile = target.profile.clone();
                c.spawn(async move {
                    let Ok(opened) = opening.await else {
                        return;
                    };
                    if let Some(session) = opened.get("session").and_then(Value::as_i64) {
                        let close = json!({ "session": session, "owner": late_owner });
                        drop(engine.call_service(
                            "ac_cli_devtools_close",
                            &profile,
                            &close.to_string(),
                        ));
                    }
                });
                return Err(Box::new(Found::because("timeout")));
            }
        };
        let session = opened.get("session").and_then(Value::as_i64).unwrap_or(0);
        watch_inspection(session, &target.profile, &owner);
        let held = Self {
            engine,
            profile: target.profile,
            owner,
            session,
        };
        let alive = Box::pin(super::devtools::opened_alive(
            held.engine.as_ref(),
            session,
            &held.owner,
            &held.profile,
            losses_seen,
        ));
        let left = deadline.saturating_duration_since(Instant::now());
        let lost = match futures::future::select(alive, timer(left)).await {
            Either::Left((true, _)) => None,
            Either::Left((false, _)) => Some("closed"),
            Either::Right(_) => Some("timeout"),
        };
        if let Some(reason) = lost {
            held.close();
            return Err(Box::new(Found::because(reason)));
        }
        Ok(held)
    }

    async fn send(
        &self,
        method: &str,
        params: Value,
        child: Option<&str>,
    ) -> Result<Value, EngineError> {
        let mut args = json!({
            "session": self.session,
            "owner": self.owner,
            "method": method,
            "params": params,
            "timeoutMs": STEP_MS,
        });
        if let Some(child) = child {
            args["sessionId"] = json!(child);
        }
        let reply = self
            .engine
            .call_service("ac_cli_devtools_send", &self.profile, &args.to_string())
            .await?;
        Ok(reply.get("result").cloned().unwrap_or(json!({})))
    }

    fn close(&self) {
        forget_inspection(self.session);
        let close = json!({ "session": self.session, "owner": self.owner });
        drop(
            self.engine
                .call_service("ac_cli_devtools_close", &self.profile, &close.to_string()),
        );
    }
}

struct FrameRef {
    id: String,
    url: String,
}

fn frames_of(tree: &Value, out: &mut Vec<FrameRef>) {
    let frame = &tree["frame"];
    if let Some(id) = frame["id"].as_str() {
        out.push(FrameRef {
            id: id.to_owned(),
            url: frame["url"].as_str().unwrap_or_default().to_owned(),
        });
    }
    for child in tree["childFrames"].as_array().into_iter().flatten() {
        frames_of(child, out);
    }
}

fn loader_of(tree: &Value) -> Option<String> {
    tree.pointer("/frameTree/frame/loaderId")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[derive(Default)]
struct Read {
    facts: Vec<Value>,
    skipped: Vec<&'static str>,
    policy: bool,
    blind: bool,
}

impl Read {
    fn skip(&mut self, why: &'static str) {
        if !self.skipped.contains(&why) {
            self.skipped.push(why);
        }
    }

    fn note(&mut self, problem: &EngineError) {
        match refusal(problem) {
            Refusal::Policy => self.policy = true,
            Refusal::OwnPage => self.skip("webui"),
            Refusal::Other => {}
        }
    }
}

async fn read_session(
    session: &Session,
    child: Option<&str>,
    expression: &str,
    read: &mut Read,
) -> Option<String> {
    let tree = match session.send("Page.getFrameTree", json!({}), child).await {
        Ok(tree) => tree,
        Err(problem) => {
            if child.is_none() && matches!(refusal(&problem), Refusal::Other) {
                read.blind = true;
            }
            read.note(&problem);
            return None;
        }
    };
    let loader = loader_of(&tree);
    let mut frames = Vec::new();
    frames_of(&tree["frameTree"], &mut frames);
    for (index, frame) in frames.into_iter().enumerate() {
        if read.facts.len() >= MAX_FRAMES {
            read.skip("frames");
            break;
        }
        if own_page(&frame.url) {
            read.skip("webui");
            continue;
        }
        let top = child.is_none() && index == 0;
        if !read_frame(session, child, expression, &frame, read).await && top {
            read.blind = true;
        }
    }
    loader
}

async fn read_frame(
    session: &Session,
    child: Option<&str>,
    expression: &str,
    frame: &FrameRef,
    read: &mut Read,
) -> bool {
    let world = session
        .send(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame.id, "worldName": WORLD, "grantUniveralAccess": false }),
            child,
        )
        .await;
    let context = match world {
        Ok(world) => world["executionContextId"].as_i64(),
        Err(problem) => {
            read.note(&problem);
            None
        }
    };
    let Some(context) = context else {
        return false;
    };
    let evaluated = session
        .send(
            "Runtime.evaluate",
            json!({ "expression": expression, "contextId": context, "returnByValue": true }),
            child,
        )
        .await;
    match evaluated {
        Ok(answer) if answer.get("exceptionDetails").is_none() => {
            match answer.pointer("/result/value").filter(|v| v.is_object()) {
                Some(facts) => {
                    read.facts.push(facts.clone());
                    true
                }
                None => false,
            }
        }
        Ok(_) => false,
        Err(problem) => {
            read.note(&problem);
            false
        }
    }
}

fn attached_children(session: i64) -> Vec<(String, String)> {
    let mut children = Vec::new();
    for (method, params) in inspection_events(session).unwrap_or_default() {
        if method != "Target.attachedToTarget" {
            continue;
        }
        let info = &params["targetInfo"];
        if info["type"].as_str() != Some("iframe") {
            continue;
        }
        if let Some(child) = params["sessionId"].as_str() {
            children.push((
                child.to_owned(),
                info["url"].as_str().unwrap_or_default().to_owned(),
            ));
        }
    }
    children
}

async fn read_all(session: &Session, expression: &str) -> Found {
    let mut read = Read::default();
    let auto = session
        .send(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true }),
            None,
        )
        .await;
    if let Err(problem) = &auto {
        read.note(problem);
    }
    if read.policy {
        return Found::because("policy");
    }
    let (before, _) = futures::join!(
        read_session(session, None, expression, &mut read),
        timer(SETTLE)
    );
    for (child, url) in attached_children(session.session) {
        if own_page(&url) {
            read.skip("webui");
            continue;
        }
        read_session(session, Some(&child), expression, &mut read).await;
    }
    if read.policy {
        return Found::because("policy");
    }
    let after = session
        .send("Page.getFrameTree", json!({}), None)
        .await
        .ok()
        .and_then(|tree| loader_of(&tree));
    let mut found = merged(&read.facts);
    found.skipped = read.skipped;
    if read.blind && !found.present() {
        return Found {
            skipped: found.skipped,
            frames: found.frames,
            ..Found::because("failed")
        };
    }
    if before.is_some() && after.is_some() && before != after {
        return Found {
            stale: true,
            reason: Some("navigated"),
            frames: found.frames,
            ..Found::default()
        };
    }
    found
}

async fn look_with(c: &AppCoordinator, tab: &TabId, deadline: Instant) -> Found {
    let state = now(c);
    let Some(listed) = state.tab(tab.as_str()) else {
        return Found::because("closed");
    };
    if own_page(&listed.url) {
        return Found::own_page();
    }
    let url_before = listed.url.clone();
    let session = match Session::open(c, tab, deadline).await {
        Ok(session) => session,
        Err(found) => return *found,
    };
    let left = deadline.saturating_duration_since(Instant::now());
    let expression = probe_expression();
    let reading = Box::pin(read_all(&session, &expression));
    let mut found = match futures::future::select(reading, timer(left)).await {
        Either::Left((found, _)) => found,
        Either::Right(_) => Found::because("timeout"),
    };
    session.close();
    let Some(url_after) = now(c).tab(tab.as_str()).map(|t| t.url.clone()) else {
        return Found::because("closed");
    };
    let moved = url_after != url_before || committed_while_probing(tab);
    if moved && !found.stale {
        found = Found {
            stale: true,
            reason: Some("navigated"),
            frames: found.frames,
            ..Found::default()
        };
    }
    found
}

fn count_explicit(found: &Found) {
    ardia_telemetry::counts::count("cli_challenge_probes");
    if found.present() {
        ardia_telemetry::counts::count("cli_challenge_found");
    }
    if found.reason == Some("policy") {
        ardia_telemetry::counts::count("cli_challenge_policy");
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub provider: &'static str,
    pub kind: &'static str,
    pub state: &'static str,
    pub at: i64,
}

#[derive(Default)]
struct Book {
    seen: HashMap<TabId, Seen>,
    open: HashMap<TabId, usize>,
    watching: bool,
    probing: HashSet<TabId>,
    committed: HashSet<TabId>,
    owners: u64,
}

static BOOK: PerScope<Book> = PerScope::new();

fn with_book<R>(run: impl FnOnce(&mut Book) -> R) -> R {
    BOOK.with(run)
}

pub fn seen(tab: &str) -> Option<Seen> {
    with_book(|book| book.seen.get(&TabId::new(tab)).cloned())
}

pub fn seen_row(tab: &str) -> Value {
    match seen(tab) {
        Some(seen) => json!({
            "provider": seen.provider,
            "kind": seen.kind,
            "state": seen.state,
            "seenAt": seen.at,
        }),
        None => Value::Null,
    }
}

pub fn navigated(tab: &TabId) {
    with_book(|book| {
        book.seen.remove(tab);
        if book.probing.contains(tab) {
            book.committed.insert(tab.clone());
        }
    });
}

fn committed_while_probing(tab: &TabId) -> bool {
    with_book(|book| book.committed.contains(tab))
}

pub fn record(tab: &TabId, found: &Found) {
    if !found.settles() {
        return;
    }
    let row = found.provider();
    let transition = with_book(|book| {
        match row {
            Some(row) => {
                book.seen.insert(
                    tab.clone(),
                    Seen {
                        provider: row.provider,
                        kind: row.kind,
                        state: found.state().unwrap_or("open"),
                        at: ardia_state::store::now_ms(),
                    },
                );
            }
            None => {
                book.seen.remove(tab);
            }
        }
        let open = found.row.filter(|_| !found.solved);
        let was = book.open.get(tab).copied();
        match (open, was) {
            (Some(now), was) if was != Some(now) => {
                book.open.insert(tab.clone(), now);
                Some(SHOWN)
            }
            (None, Some(_)) => {
                book.open.remove(tab);
                Some(CLEARED)
            }
            _ => None,
        }
    });
    let Some(name) = transition else {
        return;
    };
    let mut extra = json!({ "provider": Value::Null, "kind": Value::Null, "state": Value::Null });
    if let Some(row) = row {
        extra = json!({ "provider": row.provider, "kind": row.kind, "state": found.state() });
    }
    ardia_telemetry::counts::count(if name == SHOWN {
        "cli_challenge_shown"
    } else {
        "cli_challenge_cleared"
    });
    crate::control_events::note_challenge(tab, name, extra);
}

pub fn forget_closed(state: &ardia_state::BrowserState) {
    with_book(|book| {
        book.seen.retain(|tab, _| state.tab(tab.as_str()).is_some());
        book.open.retain(|tab, _| state.tab(tab.as_str()).is_some());
    });
}

fn watching_wanted() -> bool {
    crate::control_events::wanted(SHOWN) || crate::control_events::wanted(CLEARED)
}

fn watched_tabs(c: &AppCoordinator) -> Vec<TabId> {
    let state = now(c);
    let mut tabs: Vec<TabId> = crate::control_tabs::holds_left()
        .into_iter()
        .map(|held| held.tab)
        .collect();
    for tab in super::devtools::attached_tabs() {
        let tab = TabId::new(tab);
        if !tabs.contains(&tab) {
            tabs.push(tab);
        }
    }
    tabs.retain(|tab| crate::control_methods::eligible_tab(&state, tab.as_str()));
    tabs
}

struct WatchGuard;

impl Drop for WatchGuard {
    fn drop(&mut self) {
        with_book(|book| book.watching = false);
    }
}

struct ProbeGuard(TabId);

impl Drop for ProbeGuard {
    fn drop(&mut self) {
        with_book(|book| {
            book.probing.remove(&self.0);
            book.committed.remove(&self.0);
        });
    }
}

fn try_claim_probe(tab: &TabId) -> Option<ProbeGuard> {
    with_book(|book| {
        let claimed = book.probing.insert(tab.clone());
        if claimed {
            book.committed.remove(tab);
        }
        claimed
    })
    .then(|| ProbeGuard(tab.clone()))
}

pub fn watch(c: &AppCoordinator) {
    if !watching_wanted() {
        return;
    }
    let running = with_book(|book| {
        let running = std::mem::replace(&mut book.watching, true);
        if !running {
            book.open.clear();
        }
        running
    });
    if running {
        return;
    }
    let weak = c.weak();
    c.spawn(async move {
        let _watching = WatchGuard;
        loop {
            let _ = timer(WATCH_EVERY).await;
            let Some(c) = weak.upgrade() else {
                break;
            };
            if !watching_wanted() {
                break;
            }
            forget_closed(&now(&c));
            for tab in watched_tabs(&c) {
                if !watched_tabs(&c).contains(&tab) {
                    continue;
                }
                if c.handoff_card(&tab).is_some_and(|card| !card.collapsed) {
                    continue;
                }
                let Some(_probe) = try_claim_probe(&tab) else {
                    continue;
                };
                let found = look_with(&c, &tab, Instant::now() + BUDGET).await;
                drop(_probe);
                record(&tab, &found);
            }
        }
    });
}

fn challenge(c: &AppCoordinator, connection: u64, params: Value, done: Done) {
    let state = now(c);
    let tab = match tab_of(&state, params.get("tab")) {
        Ok(tab) => tab.id.clone(),
        Err(problem) => return done(Err(problem)),
    };
    let serving = Serving::new(c, connection, "tabs.challenge");
    let weak = c.weak();
    c.spawn(async move {
        let started = Instant::now();
        let deadline = started + BUDGET;
        let probe = loop {
            if let Some(guard) = try_claim_probe(&tab) {
                break Some(guard);
            }
            if Instant::now() >= deadline {
                break None;
            }
            let _ = timer(Duration::from_millis(50)).await;
            if let Err(problem) = serving.still() {
                return done(Err(problem));
            }
        };
        let Some(_probe) = probe else {
            let found = Found::because("timeout");
            count_explicit(&found);
            return done(Ok(found.answer(&tab, started.elapsed())));
        };
        let Some(coordinator) = weak.upgrade() else {
            return done(Err(ControlError::new("failed", STOPPED)));
        };
        let found = look_with(&coordinator, &tab, deadline).await;
        drop(_probe);
        count_explicit(&found);
        record(&tab, &found);
        forget_closed(&now(&coordinator));
        drop(coordinator);
        if let Err(problem) = serving.still() {
            return done(Err(problem));
        }
        done(Ok(found.answer(&tab, started.elapsed())))
    });
}

pub const METHODS: &[SocketMethod] = &[SocketMethod {
    name: "tabs.challenge",
    mutates: false,
    description: "Whether a known bot challenge is on a tab: reCAPTCHA, hCaptcha, Cloudflare Turnstile, Cloudflare's managed interstitial, GeeTest or Arkose, in the page or its iframes. Ardia looks in an isolated world the page can't see and changes nothing; it never solves one. present: false when none is known, with reason policy when an administrator turned DevTools off, webui for Ardia's own and chrome:// pages, nopage for a tab with no page, closed when the tab closed, timeout or failed. stale: true with reason navigated when the tab navigated while Ardia looked. state is open, or solved once the provider's answer token is filled. Hand an open one to the person with tabs.handoff",
    params: || {
        json!({ "type": "object", "properties": {
            "tab": { "type": "string", "description": "A tab id from windows or tabs.list" }
        }, "required": ["tab"], "additionalProperties": false })
    },
    result: "{tab, present, provider, kind, state, frame, box, frames, skipped, stale, reason, tookMs}",
    run: Run::Later(challenge),
    wait: Some(Duration::from_secs(10)),
}];

#[cfg(test)]
mod tests {
    use super::*;

    fn row_of(provider: &str, kind: &str) -> usize {
        PROVIDERS
            .iter()
            .position(|row| row.provider == provider && row.kind == kind)
            .expect("a row")
    }

    #[test]
    fn every_provider_is_in_the_table_and_every_row_is_plain_data() {
        let providers: HashSet<&str> = PROVIDERS.iter().map(|row| row.provider).collect();
        for wanted in [
            "recaptcha",
            "hcaptcha",
            "turnstile",
            "cloudflare",
            "geetest",
            "arkose",
        ] {
            assert!(providers.contains(wanted), "{wanted} has no row");
        }
        for row in PROVIDERS {
            assert!(!row.widgets.is_empty(), "{} has no widget", row.provider);
            for text in row
                .widgets
                .iter()
                .chain(row.frames)
                .chain(row.tokens)
                .chain(row.solved)
            {
                assert!(!text.contains('`') && !text.contains("${"), "{text}");
            }
        }
        let expression = probe_expression();
        assert!(expression.starts_with("((rows) =>"));
        assert!(expression.contains("g-recaptcha-response"));
    }

    #[test]
    fn the_first_row_wins_and_a_token_alone_decides_only_the_state() {
        let checkbox = row_of("recaptcha", "checkbox");
        let found = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 1, "y": 2, "width": 300, "height": 70 }, "frame": "https://www.google.com/recaptcha/api2/anchor?k=1" }], "solved": [] }),
        ]);
        assert!(found.present());
        assert_eq!(found.state(), Some("open"));
        assert_eq!(
            found.frame.as_deref(),
            Some("https://www.google.com/recaptcha/api2/anchor?k=1")
        );
        let spoofed =
            merged(&[json!({ "url": "https://a.test/", "hits": [], "solved": [checkbox] })]);
        assert!(
            !spoofed.present(),
            "a filled token without a widget is no challenge"
        );
        let solved = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": null, "frame": "https://a.test/" }], "solved": [checkbox] }),
        ]);
        assert_eq!(solved.state(), Some("solved"));
        let interstitial = row_of("cloudflare", "interstitial");
        let turnstile = row_of("turnstile", "checkbox");
        let both = merged(&[
            json!({ "url": "https://cf.test/", "hits": [{ "row": turnstile, "frame": "https://challenges.cloudflare.com/x" }, { "row": interstitial, "frame": "https://cf.test/" }], "solved": [] }),
        ]);
        assert_eq!(both.provider().map(|r| r.provider), Some("cloudflare"));
        assert_eq!(both.provider().map(|r| r.kind), Some("interstitial"));
    }

    #[test]
    fn a_solved_signal_counts_only_for_the_widget_it_belongs_to() {
        let checkbox = row_of("recaptcha", "checkbox");
        let other = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 400, "width": 304, "height": 78 }, "frame": "https://www.google.com/recaptcha/api2/anchor?k=2", "solved": false }], "solved": [] }),
            json!({ "url": "https://www.google.com/recaptcha/api2/anchor?k=1", "hits": [{ "row": checkbox, "box": null, "frame": "https://www.google.com/recaptcha/api2/anchor?k=1", "solved": true }], "solved": [checkbox] }),
        ]);
        assert_eq!(
            other.frame.as_deref(),
            Some("https://www.google.com/recaptcha/api2/anchor?k=2")
        );
        assert_eq!(
            other.state(),
            Some("open"),
            "another widget's token leaves the reported one open"
        );
        let own = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 0, "width": 304, "height": 78 }, "frame": "https://www.google.com/recaptcha/api2/anchor?k=1", "solved": false }], "solved": [] }),
            json!({ "url": "https://www.google.com/recaptcha/api2/anchor?k=1", "hits": [{ "row": checkbox, "box": null, "frame": "https://www.google.com/recaptcha/api2/anchor?k=1", "solved": true }], "solved": [checkbox] }),
        ]);
        assert_eq!(
            own.state(),
            Some("solved"),
            "the widget's own frame can mark it solved"
        );
        let scoped = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 0, "width": 304, "height": 78 }, "frame": "https://www.google.com/recaptcha/api2/anchor?k=1", "solved": true }], "solved": [] }),
        ]);
        assert_eq!(scoped.state(), Some("solved"));
        let anchor = "https://www.google.com/recaptcha/api2/anchor?k=1";
        let twins = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 0, "width": 304, "height": 78 }, "frame": anchor, "solved": false }], "solved": [] }),
            json!({ "url": anchor, "hits": [{ "row": checkbox, "box": null, "frame": anchor, "solved": true }], "solved": [checkbox] }),
            json!({ "url": anchor, "hits": [{ "row": checkbox, "box": null, "frame": anchor, "solved": false }], "solved": [] }),
        ]);
        assert_eq!(
            twins.state(),
            Some("open"),
            "two widgets behind the same frame address, one still open, can't be told apart"
        );
        let both_done = merged(&[
            json!({ "url": anchor, "hits": [{ "row": checkbox, "box": null, "frame": anchor, "solved": true }], "solved": [checkbox] }),
            json!({ "url": anchor, "hits": [{ "row": checkbox, "box": null, "frame": anchor, "solved": true }], "solved": [checkbox] }),
        ]);
        assert_eq!(both_done.state(), Some("solved"));
    }

    #[test]
    fn a_widget_found_in_a_child_frame_keeps_the_hosts_box() {
        let checkbox = row_of("recaptcha", "checkbox");
        let found = merged(&[
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 0, "width": 304, "height": 78 }, "frame": "https://a.test/" }], "solved": [] }),
            json!({ "url": "https://www.google.com/recaptcha/api2/anchor", "hits": [{ "row": checkbox, "box": null, "frame": "https://www.google.com/recaptcha/api2/anchor" }], "solved": [] }),
        ]);
        assert_eq!(found.frames, 2);
        assert_eq!(
            found.area.as_ref().map(|b| b["width"].clone()),
            Some(json!(304))
        );
    }

    #[test]
    fn a_frame_without_a_box_never_borrows_another_widgets_box() {
        let checkbox = row_of("recaptcha", "checkbox");
        let first = "https://www.google.com/recaptcha/api2/anchor?k=1";
        let second = "https://www.google.com/recaptcha/api2/anchor?k=2";
        let found = merged(&[
            json!({ "url": first, "hits": [{ "row": checkbox, "box": null, "frame": first }], "solved": [] }),
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 400, "width": 304, "height": 78 }, "frame": second }], "solved": [] }),
        ]);
        assert_eq!(found.frame.as_deref(), Some(first));
        assert_eq!(
            found.area, None,
            "the second widget's box isn't the first one's"
        );
        let same = merged(&[
            json!({ "url": first, "hits": [{ "row": checkbox, "box": null, "frame": first }], "solved": [] }),
            json!({ "url": "https://a.test/", "hits": [{ "row": checkbox, "box": { "x": 0, "y": 0, "width": 304, "height": 78 }, "frame": first }], "solved": [] }),
        ]);
        assert_eq!(
            same.area.as_ref().map(|b| b["width"].clone()),
            Some(json!(304)),
            "the host's box for the same frame fills it"
        );
    }

    #[test]
    fn a_commit_counts_only_while_its_tab_is_being_probed() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let tab = TabId::new("t-commit");
        navigated(&tab);
        let probe = try_claim_probe(&tab).expect("a free tab");
        assert!(
            !committed_while_probing(&tab),
            "a commit before the probe began isn't one during it"
        );
        navigated(&tab);
        assert!(committed_while_probing(&tab));
        drop(probe);
        assert!(!committed_while_probing(&tab));
        assert!(
            with_book(|book| book.committed.is_empty()),
            "nothing is kept once the probe ends"
        );
    }

    #[test]
    fn invisible_recaptcha_and_hcaptcha_are_never_a_widget() {
        let expression = probe_expression();
        for row in PROVIDERS.iter().filter(|row| {
            matches!(row.provider, "recaptcha" | "hcaptcha") && row.kind == "checkbox"
        }) {
            for widget in row.widgets {
                assert!(
                    widget.contains(":not("),
                    "{} {widget} must leave out its invisible variant",
                    row.provider
                );
            }
        }
        assert!(
            expression.contains("size=invisible")
                && expression.contains("frame=checkbox-invisible")
        );
    }

    #[test]
    fn own_pages_are_never_probed() {
        assert!(own_page("chrome://settings"));
        assert!(own_page("ardia://newtab"));
        assert!(own_page("DEVTOOLS://x"));
        assert!(!own_page("https://chrome.example/"));
    }

    #[test]
    fn a_challenge_is_announced_once_and_cleared_once() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let tab = TabId::new("t-challenge");
        let open = Found {
            row: Some(row_of("hcaptcha", "checkbox")),
            ..Found::default()
        };
        let shown = |tab: &TabId| with_book(|book| book.open.contains_key(tab));
        record(&tab, &open);
        assert!(shown(&tab));
        assert_eq!(seen(tab.as_str()).map(|s| s.provider), Some("hcaptcha"));
        record(&tab, &open);
        assert!(shown(&tab));
        navigated(&tab);
        assert_eq!(
            seen(tab.as_str()),
            None,
            "a navigation forgets the challenge"
        );
        assert!(
            shown(&tab),
            "but it stays announced until a probe clears it"
        );
        record(&tab, &Found::because("timeout"));
        assert!(shown(&tab), "a probe that didn't finish changes nothing");
        record(&tab, &Found::because("failed"));
        assert!(
            shown(&tab),
            "a read that couldn't see the page changes nothing"
        );
        record(&tab, &Found::default());
        assert!(!shown(&tab));
        assert_eq!(seen_row(tab.as_str()), Value::Null);
    }

    #[test]
    fn a_different_challenge_on_the_next_page_is_announced_again() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let tab = TabId::new("t-next-challenge");
        let recaptcha = Found {
            row: Some(row_of("recaptcha", "checkbox")),
            ..Found::default()
        };
        let hcaptcha = Found {
            row: Some(row_of("hcaptcha", "checkbox")),
            ..Found::default()
        };
        let announced = |tab: &TabId| with_book(|book| book.open.get(tab).copied());
        record(&tab, &recaptcha);
        assert_eq!(announced(&tab), recaptcha.row);
        navigated(&tab);
        record(&tab, &hcaptcha);
        assert_eq!(
            announced(&tab),
            hcaptcha.row,
            "the new challenge is the announced one"
        );
        record(&tab, &hcaptcha);
        assert_eq!(announced(&tab), hcaptcha.row);
    }
}
