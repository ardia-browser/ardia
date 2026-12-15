use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::Arc;

use ardia_engine::desktop::{DesktopEngine, DesktopTransport, Done, Sink};
use ardia_engine::mock::MockCall;
use ardia_engine::{
    Adoption, BrowserEngine, BrowsingDataKind, EngineBackend, EngineError, EngineProfileId,
    EngineTabId, EngineWindowId, EventSubscription, KEPT_ALREADY_ASLEEP, MockBrowserEngine,
    NativeWindowHandle, OpenTab, Rect, Reply, TabAction, TabCommand, WindowCommand,
    valid_container_id,
};
use futures::executor::block_on;
use parking_lot::Mutex;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 5.0;
const MAX_SLEEP_SECONDS: f64 = 86_400.0;
const DEFAULT_FRAME: Rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ContainerSlot {
    Work,
    Personal,
    Banking,
    Scratch,
}

impl ContainerSlot {
    const ALL: [Self; 4] = [Self::Work, Self::Personal, Self::Banking, Self::Scratch];

    fn as_id(self) -> &'static str {
        match self {
            Self::Work => "ctr-work",
            Self::Personal => "ctr-personal",
            Self::Banking => "ctr-banking",
            Self::Scratch => "ctr-scratch",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum WindowSlot {
    Primary,
    Secondary,
    Tertiary,
}

impl WindowSlot {
    fn index(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
            Self::Tertiary => 2,
        }
    }

    fn from_index(index: usize) -> Self {
        match index % 3 {
            0 => Self::Primary,
            1 => Self::Secondary,
            _ => Self::Tertiary,
        }
    }

    fn native_handle(self) -> NativeWindowHandle {
        let addr = match self {
            Self::Primary => 0x1001_0000usize,
            Self::Secondary => 0x1002_0000usize,
            Self::Tertiary => 0x1003_0000usize,
        };
        NativeWindowHandle(addr as *mut c_void)
    }

    fn frame(self) -> Rect {
        match self {
            Self::Primary => Rect::new(0.0, 0.0, 1280.0, 800.0),
            Self::Secondary => Rect::new(40.0, 40.0, 1440.0, 900.0),
            Self::Tertiary => Rect::new(80.0, 80.0, 1100.0, 720.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UrlKind {
    BareAboutBlank,
    AboutBlankWithQuery,
    AboutBlankWithFragment,
    HttpsAlpha,
    HttpsBeta,
    HttpsGamma,
}

impl UrlKind {
    fn as_url(self) -> &'static str {
        match self {
            Self::BareAboutBlank => "about:blank",
            Self::AboutBlankWithQuery => "about:blank?q=1",
            Self::AboutBlankWithFragment => "about:blank#top",
            Self::HttpsAlpha => "https://alpha.test/start",
            Self::HttpsBeta => "https://beta.test/dashboard",
            Self::HttpsGamma => "https://gamma.test/docs",
        }
    }

    fn origin(self) -> Option<&'static str> {
        match self {
            Self::BareAboutBlank | Self::AboutBlankWithQuery | Self::AboutBlankWithFragment => None,
            Self::HttpsAlpha => Some("https://alpha.test"),
            Self::HttpsBeta => Some("https://beta.test"),
            Self::HttpsGamma => Some("https://gamma.test"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum StoragePartition {
    Default,
    Container(String),
}

impl StoragePartition {
    fn from_container(container: Option<&str>) -> Self {
        match container {
            Some(id) => Self::Container(id.to_owned()),
            None => Self::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartitionLifecycle {
    Active,
    Deleting,
    Deleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdBlockMode {
    Enabled,
    Disabled,
}

impl AdBlockMode {
    fn from_bool(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContainerIsolation {
    Strict,
    Standard,
}

impl ContainerIsolation {
    fn from_bool(strict: bool) -> Self {
        if strict { Self::Strict } else { Self::Standard }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuntimeFeatureAttachment {
    Attached,
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
struct FeatureState {
    ad_block: AdBlockMode,
    container_isolation: ContainerIsolation,
    muted: bool,
    zoom_factor: f64,
    runtime_feature_state: RuntimeFeatureAttachment,
    child_frames_created_before_commit: usize,
}

impl Default for FeatureState {
    fn default() -> Self {
        Self {
            ad_block: AdBlockMode::Enabled,
            container_isolation: ContainerIsolation::Strict,
            muted: false,
            zoom_factor: 1.0,
            runtime_feature_state: RuntimeFeatureAttachment::Attached,
            child_frames_created_before_commit: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabLiveness {
    Live { shown: bool },
    Closed,
}

impl TabLiveness {
    fn is_closed(self) -> bool {
        matches!(self, Self::Closed)
    }

    fn is_shown(self) -> bool {
        matches!(self, Self::Live { shown: true })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitPhase {
    NeverCommitted,
    Committed { feature_mutated_after_commit: bool },
}

impl CommitPhase {
    fn has_committed(self) -> bool {
        matches!(self, Self::Committed { .. })
    }

    fn feature_mutated_after_commit(self) -> bool {
        matches!(
            self,
            Self::Committed {
                feature_mutated_after_commit: true
            }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SleepState {
    Awake,
    SleepRequested { shared_across_windows: bool },
    Sleeping { shared_across_windows: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingTabSwitch {
    target_tab_slot: usize,
    window: WindowSlot,
    completed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum DesktopTabOp {
    CreateTab {
        url: String,
        foreground: bool,
        blank: bool,
        container: Option<String>,
        window_index: u8,
    },
    CommitNavigation {
        url: String,
        user_initiated: bool,
    },
    ApplyFeatureState {
        ad_block: bool,
        container_isolation_strict: bool,
        pre_commit_script_frame: bool,
    },
    SetZoom {
        factor: f64,
    },
    SetMuted {
        muted: bool,
    },
    SleepTab {
        seconds: f64,
        shared_across_windows: bool,
        defer_discard: bool,
    },
    WakeTab {
        with_pending_switch: bool,
    },
    AttachToWindow {
        window_index: u8,
        frame: Rect,
    },
    MoveToWindow {
        target_window_index: u8,
    },
    CloseTab {
        immediate: bool,
    },
    BeginDeletePartition {
        container: String,
    },
    ClearPartitionData {
        container: Option<String>,
        kinds: Vec<BrowsingDataKind>,
        origin: Option<String>,
    },
    FinishDeletePartition {
        container: String,
    },
}

fn clamp_zoom(raw: f64) -> f64 {
    if raw.is_finite() {
        raw.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

fn clamp_sleep_seconds(raw: f64) -> f64 {
    if raw.is_finite() {
        raw.clamp(0.0, MAX_SLEEP_SECONDS)
    } else {
        0.0
    }
}

fn assert_json_numbers_finite(value: &Value, context: &str) -> Result<(), String> {
    match value {
        Value::Number(num) => {
            let as_f64 = num
                .as_f64()
                .ok_or_else(|| format!("{context}: non-representable JSON number {num}"))?;
            if !as_f64.is_finite() {
                return Err(format!("{context}: non-finite number {as_f64}"));
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                assert_json_numbers_finite(item, context)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                assert_json_numbers_finite(v, &format!("{context}.{k}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

impl DesktopTabOp {
    fn op_name(&self) -> &'static str {
        match self {
            Self::CreateTab { .. } => "createTab",
            Self::CommitNavigation { .. } => "commitNavigation",
            Self::ApplyFeatureState { .. } => "applyFeatureState",
            Self::SetZoom { .. } => "setZoom",
            Self::SetMuted { .. } => "setMuted",
            Self::SleepTab { .. } => "sleepTab",
            Self::WakeTab { .. } => "wakeTab",
            Self::AttachToWindow { .. } => "attachToWindow",
            Self::MoveToWindow { .. } => "moveToWindow",
            Self::CloseTab { .. } => "closeTab",
            Self::BeginDeletePartition { .. } => "beginDeletePartition",
            Self::ClearPartitionData { .. } => "clearPartitionData",
            Self::FinishDeletePartition { .. } => "finishDeletePartition",
        }
    }

    fn verify_wire_roundtrip(&self) -> Result<Value, String> {
        let value = serde_json::to_value(self)
            .map_err(|err| format!("DesktopTabOp serialize value failed: {err}"))?;
        let op_tag = value
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("DesktopTabOp missing string op field: {value}"))?;
        if op_tag.is_empty() || op_tag != self.op_name() {
            return Err(format!(
                "DesktopTabOp op tag mismatch: got {op_tag:?}, expected {:?}",
                self.op_name()
            ));
        }
        assert_json_numbers_finite(&value, op_tag)?;
        if let Self::SetZoom { factor } = self
            && (!(MIN_ZOOM..=MAX_ZOOM).contains(factor) || !factor.is_finite())
        {
            return Err(format!("DesktopTabOp zoom out of clamped range: {factor}"));
        }
        if let Self::SleepTab { seconds, .. } = self
            && (!seconds.is_finite() || *seconds < 0.0)
        {
            return Err(format!("DesktopTabOp sleep seconds invalid: {seconds}"));
        }
        let encoded = serde_json::to_string(self)
            .map_err(|err| format!("DesktopTabOp serialize string failed: {err}"))?;
        let decoded: Self = serde_json::from_str(&encoded)
            .map_err(|err| format!("DesktopTabOp round-trip deserialize failed: {err}"))?;
        if &decoded != self {
            return Err(format!(
                "DesktopTabOp round-trip mismatch: before={self:?}, after={decoded:?}"
            ));
        }
        if let Some(cmd) = self.to_tab_command() {
            cmd.validate()
                .map_err(|err| format!("TabCommand validation failed for {cmd:?}: {err}"))?;
            let cmd_val = serde_json::to_value(&cmd)
                .map_err(|err| format!("TabCommand serialize failed: {err}"))?;
            if cmd_val.get("op").and_then(Value::as_str) != Some(cmd.name()) {
                return Err(format!(
                    "TabCommand op mismatch: value={cmd_val}, name={}",
                    cmd.name()
                ));
            }
            assert_json_numbers_finite(&cmd_val, cmd.name())?;
            let roundtrip_cmd: TabCommand = serde_json::from_value(cmd_val)
                .map_err(|err| format!("TabCommand deserialize failed: {err}"))?;
            if roundtrip_cmd != cmd {
                return Err(format!(
                    "TabCommand round-trip mismatch: before={cmd:?}, after={roundtrip_cmd:?}"
                ));
            }
        }
        Ok(value)
    }

    fn to_tab_command(&self) -> Option<TabCommand> {
        match self {
            Self::CommitNavigation {
                url,
                user_initiated,
            } => Some(TabCommand::LoadUrl {
                url: url.clone(),
                user_initiated: *user_initiated,
            }),
            Self::SetZoom { factor } => Some(TabCommand::SetZoom { factor: *factor }),
            Self::SetMuted { muted } => Some(TabCommand::SetMuted { muted: *muted }),
            Self::CloseTab { immediate } => Some(if *immediate {
                TabCommand::CloseNow
            } else {
                TabCommand::Close
            }),
            Self::ApplyFeatureState {
                ad_block,
                container_isolation_strict,
                ..
            } => Some(TabCommand::CallPage {
                kind: "featureState".into(),
                json: json!({
                    "adBlock": ad_block,
                    "strictContainer": container_isolation_strict,
                })
                .to_string(),
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
enum LifecycleOp {
    CreateTab {
        container: Option<ContainerSlot>,
        blank: bool,
        foreground: bool,
        window: WindowSlot,
    },
    CommitNavigation {
        tab_pick: usize,
        url_kind: UrlKind,
    },
    ApplyFeatureState {
        tab_pick: usize,
        ad_block: bool,
        container_isolation_strict: bool,
        pre_commit_script_frame: bool,
    },
    SetZoom {
        tab_pick: usize,
        raw_zoom: f64,
    },
    SetMuted {
        tab_pick: usize,
        muted: bool,
    },
    SleepTab {
        tab_pick: usize,
        raw_seconds: f64,
        shared_across_windows: bool,
        defer_discard: bool,
    },
    WakeTab {
        tab_pick: usize,
        with_pending_switch: bool,
    },
    AttachToWindow {
        tab_pick: usize,
        window: WindowSlot,
    },
    MoveToWindow {
        tab_pick: usize,
        target_window: WindowSlot,
    },
    CloseTab {
        tab_pick: usize,
        immediate: bool,
    },
    BeginDeletePartition {
        container: ContainerSlot,
    },
    ClearPartitionData {
        container: Option<ContainerSlot>,
        kinds: Vec<BrowsingDataKind>,
        origin: Option<String>,
    },
    FinishDeletePartition {
        container: ContainerSlot,
    },
}

#[derive(Clone, Debug)]
struct HostTab {
    chrome_id: i32,
    window: u64,
    partition: StoragePartition,
    url: String,
    committed_documents: u64,
    feature_state: FeatureState,
    discarded: bool,
    shown: bool,
    closed: bool,
}

#[derive(Default)]
struct LifecycleHostState {
    next_chrome_tab: i32,
    calls: Vec<(String, Value, u64)>,
    sink: Option<Sink>,
    tabs_by_key: BTreeMap<String, HostTab>,
    last_created_key: Option<String>,
    obliterating: BTreeSet<String>,
    known_containers: BTreeSet<String>,
    pending_deletes: BTreeMap<String, Vec<Done>>,
    skipped_clears: Vec<String>,
    executed_clears: Vec<String>,
    executed_clears_while_obliterating: Vec<String>,
}

#[derive(Default)]
struct LifecycleHost {
    state: Mutex<LifecycleHostState>,
}

impl LifecycleHost {
    fn take_last_created_key(&self) -> Option<String> {
        self.state.lock().last_created_key.take()
    }

    fn finish_pending_deletes(&self, container: &str) -> usize {
        let callbacks = {
            let mut state = self.state.lock();
            state.obliterating.remove(container);
            state.known_containers.remove(container);
            state.pending_deletes.remove(container).unwrap_or_default()
        };
        let count = callbacks.len();
        for done in callbacks {
            done(Ok(json!({ "ok": true })));
        }
        count
    }
}

struct LifecycleTransport(Arc<LifecycleHost>);

impl DesktopTransport for LifecycleTransport {
    fn backend(&self) -> EngineBackend {
        EngineBackend::Linux
    }

    fn speaks_v2(&self) -> bool {
        true
    }

    fn has_host_calls(&self) -> bool {
        true
    }

    fn host_call(&self, verb: &str, args: &Value, window: u64, done: Done) {
        let mut state = self.state_lock();
        state.calls.push((verb.to_owned(), args.clone(), window));

        match verb {
            "host.info" => {
                drop(state);
                done(Ok(json!({
                    "chromiumVersion": "159.0.0.0-lifecycle",
                    "tabContainers": true
                })));
            }
            "tab.create" => {
                let key = args["key"].as_str().unwrap_or_default().to_owned();
                if args.get("url").is_some() {
                    let container = args
                        .get("container")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let url = args
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let partition = StoragePartition::from_container(container.as_deref());
                    if let Some(id) = &container {
                        state.known_containers.insert(id.clone());
                    }
                    state.next_chrome_tab += 1;
                    let chrome_id = state.next_chrome_tab;
                    state.tabs_by_key.insert(
                        key.clone(),
                        HostTab {
                            chrome_id,
                            window,
                            partition,
                            url,
                            committed_documents: 0,
                            feature_state: FeatureState::default(),
                            discarded: false,
                            shown: false,
                            closed: false,
                        },
                    );
                    state.last_created_key = Some(key);
                    drop(state);
                    done(Ok(json!({ "tab": chrome_id })));
                } else {
                    let chrome_id = state
                        .tabs_by_key
                        .get_mut(&key)
                        .filter(|tab| !tab.closed)
                        .map(|tab| {
                            tab.window = window;
                            tab.shown = false;
                            tab.chrome_id
                        });
                    drop(state);
                    match chrome_id {
                        Some(id) => done(Ok(json!({ "tab": id }))),
                        None => done(Err(EngineError::failed("no such live tab to move"))),
                    }
                }
            }
            "tab.show" => {
                let key = args["key"].as_str().unwrap_or_default();
                let visible = args
                    .get("visible")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if let Some(tab) = state.tabs_by_key.get_mut(key)
                    && !tab.closed
                {
                    tab.shown = visible;
                }
                drop(state);
                done(Ok(json!({ "ok": true })));
            }
            "tab.close" => {
                let key = args["key"].as_str().unwrap_or_default();
                if let Some(tab) = state.tabs_by_key.get_mut(key) {
                    tab.closed = true;
                    tab.shown = false;
                }
                drop(state);
                done(Ok(json!({ "ok": true })));
            }
            "tab.call" => {
                let key = args["key"].as_str().unwrap_or_default();
                let method = args["method"].as_str().unwrap_or_default();
                let response = match state.tabs_by_key.get_mut(key) {
                    Some(tab) if !tab.closed => match method {
                        "loadUrl" => {
                            let url = args["url"].as_str().unwrap_or_default().to_owned();
                            tab.url = url;
                            tab.committed_documents += 1;
                            tab.discarded = false;
                            Ok(json!({ "ok": true }))
                        }
                        "setMuted" => {
                            tab.feature_state.muted =
                                args["muted"].as_bool().unwrap_or(tab.feature_state.muted);
                            Ok(json!({ "ok": true }))
                        }
                        "sleepIfHidden" => {
                            let kept = if tab.discarded {
                                Vec::new()
                            } else if tab.shown {
                                vec![1]
                            } else {
                                Vec::new()
                            };
                            Ok(json!({ "keptBy": kept }))
                        }
                        _ => Ok(json!({ "ok": true })),
                    },
                    _ => Err(EngineError::failed("tab is closed")),
                };
                drop(state);
                done(response);
            }
            "tab.op" => {
                let key = args["key"].as_str().unwrap_or_default();
                let op = args["op"].as_str().unwrap_or_default();
                let response = match state.tabs_by_key.get_mut(key) {
                    Some(tab) if !tab.closed => match op {
                        "setZoom" => {
                            let factor = args["factor"].as_f64().unwrap_or(1.0);
                            tab.feature_state.zoom_factor = factor;
                            Ok(json!({ "ok": true }))
                        }
                        "sleepIfUnused" => {
                            if tab.discarded {
                                Ok(json!({ "keptBy": [KEPT_ALREADY_ASLEEP] }))
                            } else if tab.shown {
                                Ok(json!({ "keptBy": [1] }))
                            } else {
                                tab.discarded = true;
                                Ok(json!({ "keptBy": [] }))
                            }
                        }
                        "wakeIfSleeping" => {
                            let woke = std::mem::replace(&mut tab.discarded, false);
                            Ok(json!(woke))
                        }
                        "callPage" => {
                            if args.get("kind").and_then(Value::as_str) == Some("featureState")
                                && let Some(raw_json) = args.get("json").and_then(Value::as_str)
                                && let Ok(parsed) = serde_json::from_str::<Value>(raw_json)
                            {
                                if let Some(ad_block) =
                                    parsed.get("adBlock").and_then(Value::as_bool)
                                {
                                    tab.feature_state.ad_block = AdBlockMode::from_bool(ad_block);
                                }
                                if let Some(strict) =
                                    parsed.get("strictContainer").and_then(Value::as_bool)
                                {
                                    tab.feature_state.container_isolation =
                                        ContainerIsolation::from_bool(strict);
                                }
                            }
                            Ok(json!({ "ok": true }))
                        }
                        _ => Ok(json!({ "ok": true })),
                    },
                    _ => Err(EngineError::failed("tab is closed")),
                };
                drop(state);
                done(response);
            }
            "profile.op" => {
                let op = args["op"].as_str().unwrap_or_default();
                match op {
                    "container_delete" => {
                        let container = args["container"].as_str().unwrap_or_default().to_owned();
                        state.obliterating.insert(container.clone());
                        state
                            .pending_deletes
                            .entry(container)
                            .or_default()
                            .push(done);
                        drop(state);
                    }
                    "container_clear" => {
                        let container = args["container"].as_str().unwrap_or_default().to_owned();
                        if state.obliterating.contains(&container) {
                            state.skipped_clears.push(container);
                        } else {
                            state.executed_clears.push(container);
                        }
                        drop(state);
                        done(Ok(json!({ "ok": true })));
                    }
                    "clearBrowsingData" => {
                        let targets: Vec<String> = state.known_containers.iter().cloned().collect();
                        for container in targets {
                            if state.obliterating.contains(&container) {
                                state.skipped_clears.push(container);
                            } else {
                                state.executed_clears.push(container);
                            }
                        }
                        drop(state);
                        done(Ok(json!({ "ok": true })));
                    }
                    _ => {
                        drop(state);
                        done(Ok(json!({ "ok": true })));
                    }
                }
            }
            _ => {
                drop(state);
                done(Ok(json!({ "ok": true })));
            }
        }
    }

    fn install_sink(&self, sink: Sink) -> ardia_engine::EngineResult<()> {
        self.state_lock().sink = Some(sink);
        Ok(())
    }

    fn abandon_host_calls(&self) {}

    fn cancel_service_calls(&self) {}
}

impl LifecycleTransport {
    fn state_lock(&self) -> parking_lot::MutexGuard<'_, LifecycleHostState> {
        self.0.state.lock()
    }
}

#[derive(Clone, Debug)]
struct ModelTab {
    desktop_id: EngineTabId,
    mock_id: EngineTabId,
    key: String,
    container: Option<String>,
    expected_partition: StoragePartition,
    window: WindowSlot,
    liveness: TabLiveness,
    commit_phase: CommitPhase,
    committed_count: i32,
    feature_state: FeatureState,
    pre_commit_feature_snapshot: Option<FeatureState>,
    sleep_state: SleepState,
}

struct LifecycleHarness {
    desktop: DesktopEngine<LifecycleTransport>,
    host: Arc<LifecycleHost>,
    desktop_events: EventSubscription,
    desktop_profile: EngineProfileId,
    desktop_windows: [EngineWindowId; 3],
    mock: MockBrowserEngine,
    mock_events: EventSubscription,
    mock_profile: EngineProfileId,
    mock_windows: [EngineWindowId; 3],
    tabs: Vec<ModelTab>,
    partitions: BTreeMap<String, PartitionLifecycle>,
    pending_delete_replies: BTreeMap<String, Vec<Reply<()>>>,
    pending_switches: Vec<PendingTabSwitch>,
    clears_executed_while_deleting: Vec<String>,
    op_history: Vec<DesktopTabOp>,
}

impl LifecycleHarness {
    fn new() -> Self {
        let host = Arc::new(LifecycleHost::default());
        let desktop = DesktopEngine::new(LifecycleTransport(host.clone()))
            .expect("desktop engine initializes");
        let desktop_events = desktop.subscribe();
        desktop.run_with_args(&[]).expect("desktop engine starts");
        let desktop_profile = desktop.default_profile().expect("desktop default profile");
        let desktop_windows = [
            desktop
                .attach_app_window(WindowSlot::Primary.native_handle(), Some(DEFAULT_FRAME))
                .expect("primary window"),
            desktop
                .attach_app_window(
                    WindowSlot::Secondary.native_handle(),
                    Some(WindowSlot::Secondary.frame()),
                )
                .expect("secondary window"),
            desktop
                .attach_app_window(
                    WindowSlot::Tertiary.native_handle(),
                    Some(WindowSlot::Tertiary.frame()),
                )
                .expect("tertiary window"),
        ];

        let mock = MockBrowserEngine::started();
        let mock_events = mock.subscribe();
        let mock_profile = mock.default_profile().expect("mock default profile");
        let mock_windows = [
            mock.create_window(WindowSlot::Primary.frame())
                .expect("mock primary window"),
            mock.create_window(WindowSlot::Secondary.frame())
                .expect("mock secondary window"),
            mock.create_window(WindowSlot::Tertiary.frame())
                .expect("mock tertiary window"),
        ];

        let mut partitions = BTreeMap::new();
        for slot in ContainerSlot::ALL {
            partitions.insert(slot.as_id().to_owned(), PartitionLifecycle::Active);
        }

        Self {
            desktop,
            host,
            desktop_events,
            desktop_profile,
            desktop_windows,
            mock,
            mock_events,
            mock_profile,
            mock_windows,
            tabs: Vec::new(),
            partitions,
            pending_delete_replies: BTreeMap::new(),
            pending_switches: Vec::new(),
            clears_executed_while_deleting: Vec::new(),
            op_history: Vec::new(),
        }
    }

    fn hide_other_tabs_in_window(
        &mut self,
        window: WindowSlot,
        except_slot: Option<usize>,
    ) -> Result<(), String> {
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            if !tab.liveness.is_closed()
                && tab.window == window
                && Some(idx) != except_slot
                && tab.liveness.is_shown()
            {
                self.desktop
                    .tab_command(tab.desktop_id, TabCommand::NoteShown { shown: false })
                    .map_err(|err| format!("desktop hide previous tab failed: {err}"))?;
                self.mock
                    .tab_command(tab.mock_id, TabCommand::NoteShown { shown: false })
                    .map_err(|err| format!("mock hide previous tab failed: {err}"))?;
                tab.liveness = TabLiveness::Live { shown: false };
            }
        }
        Ok(())
    }

    fn record_op(&mut self, op: DesktopTabOp) -> Result<(), String> {
        op.verify_wire_roundtrip()?;
        self.op_history.push(op);
        Ok(())
    }

    fn close_tab_at(&mut self, slot: usize, immediate: bool) -> Result<(), String> {
        let (desktop_id, mock_id, already_closed) = {
            let tab = &self.tabs[slot];
            (tab.desktop_id, tab.mock_id, tab.liveness.is_closed())
        };
        let cmd = if immediate {
            TabCommand::CloseNow
        } else {
            TabCommand::Close
        };
        let desktop_res = self.desktop.tab_command(desktop_id, cmd.clone());
        let mock_res = self.mock.tab_command(mock_id, cmd);
        if already_closed {
            if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id) {
                return Err(format!(
                    "closing already-closed desktop tab returned {desktop_res:?}"
                ));
            }
            if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                return Err(format!(
                    "closing already-closed mock tab returned {mock_res:?}"
                ));
            }
            return Ok(());
        }
        desktop_res.map_err(|err| format!("desktop close failed: {err}"))?;
        mock_res.map_err(|err| format!("mock close failed: {err}"))?;
        let tab = &mut self.tabs[slot];
        tab.liveness = TabLiveness::Closed;
        tab.sleep_state = SleepState::Awake;
        Ok(())
    }

    fn apply(&mut self, op: LifecycleOp) -> Result<(), String> {
        match op {
            LifecycleOp::CreateTab {
                container,
                blank,
                foreground,
                window,
            } => {
                let container_id = container.map(|slot| slot.as_id().to_owned());
                let url = if blank {
                    String::new()
                } else {
                    UrlKind::HttpsAlpha.as_url().to_owned()
                };
                self.record_op(DesktopTabOp::CreateTab {
                    url: url.clone(),
                    foreground,
                    blank,
                    container: container_id.clone(),
                    window_index: window.index() as u8,
                })?;

                if let Some(id) = &container_id {
                    if !valid_container_id(id) {
                        return Err(format!("invalid container id {id:?}"));
                    }
                    if self.partitions.get(id) == Some(&PartitionLifecycle::Deleting) {
                        return self.check_invariants();
                    }
                    self.partitions
                        .insert(id.clone(), PartitionLifecycle::Active);
                }

                let desktop_win = self.desktop_windows[window.index()];
                let mock_win = self.mock_windows[window.index()];

                let desktop_id = self
                    .desktop
                    .open_tab(
                        desktop_win,
                        OpenTab {
                            url: url.clone(),
                            profile: self.desktop_profile,
                            foreground,
                            container: container_id.clone(),
                        },
                    )
                    .map_err(|err| format!("desktop open_tab failed: {err}"))?;
                let key = self
                    .host
                    .take_last_created_key()
                    .ok_or_else(|| "host did not record tab.create key".to_owned())?;
                let mock_id = self
                    .mock
                    .open_tab(
                        mock_win,
                        OpenTab {
                            url: url.clone(),
                            profile: self.mock_profile,
                            foreground,
                            container: container_id.clone(),
                        },
                    )
                    .map_err(|err| format!("mock open_tab failed: {err}"))?;

                let mut commit_phase = CommitPhase::NeverCommitted;
                let mut committed_count = 0;
                if !blank {
                    committed_count = 1;
                    commit_phase = CommitPhase::Committed {
                        feature_mutated_after_commit: false,
                    };
                    let nav = json!({
                        "key": key,
                        "name": "navigation",
                        "data": {
                            "url": url,
                            "committedUrl": url,
                            "committedOrigin": UrlKind::HttpsAlpha.origin(),
                            "documentCount": 1,
                            "title": "alpha.test",
                            "isLoading": false,
                            "canGoBack": false,
                            "canGoForward": false,
                            "httpStatus": 200
                        }
                    });
                    self.desktop.deliver("tab", &nav.to_string());
                }

                let new_slot = self.tabs.len();
                self.tabs.push(ModelTab {
                    desktop_id,
                    mock_id,
                    key,
                    expected_partition: StoragePartition::from_container(container_id.as_deref()),
                    container: container_id,
                    window,
                    liveness: TabLiveness::Live { shown: false },
                    commit_phase,
                    committed_count,
                    feature_state: FeatureState::default(),
                    pre_commit_feature_snapshot: None,
                    sleep_state: SleepState::Awake,
                });

                if foreground {
                    self.hide_other_tabs_in_window(window, Some(new_slot))?;
                    self.desktop
                        .show_tab(desktop_id, Some(window.frame()))
                        .map_err(|err| format!("desktop show_tab failed: {err}"))?;
                    self.mock
                        .tab_command(mock_id, TabCommand::NoteShown { shown: true })
                        .map_err(|err| format!("mock NoteShown failed: {err}"))?;
                    self.tabs[new_slot].liveness = TabLiveness::Live { shown: true };
                }
            }
            LifecycleOp::CommitNavigation { tab_pick, url_kind } => {
                let url = url_kind.as_url().to_owned();
                self.record_op(DesktopTabOp::CommitNavigation {
                    url: url.clone(),
                    user_initiated: true,
                })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, key, closed) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.key.clone(),
                        tab.liveness.is_closed(),
                    )
                };
                let cmd = TabCommand::LoadUrl {
                    url: url.clone(),
                    user_initiated: true,
                };
                let desktop_res = self.desktop.tab_command(desktop_id, cmd.clone());
                let mock_res = self.mock.tab_command(mock_id, cmd);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "commit navigation on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!(
                            "commit navigation on closed mock tab returned {mock_res:?}"
                        ));
                    }
                    return self.check_invariants();
                }
                desktop_res.map_err(|err| format!("desktop loadUrl failed: {err}"))?;
                mock_res.map_err(|err| format!("mock loadUrl failed: {err}"))?;

                let next_count = self.tabs[slot].committed_count + 1;
                if !self.tabs[slot].commit_phase.has_committed()
                    && self.tabs[slot].pre_commit_feature_snapshot.is_none()
                {
                    self.tabs[slot].pre_commit_feature_snapshot =
                        Some(self.tabs[slot].feature_state.clone());
                }
                let nav = json!({
                    "key": key,
                    "name": "navigation",
                    "data": {
                        "url": url,
                        "committedUrl": url,
                        "committedOrigin": url_kind.origin(),
                        "documentCount": next_count as u64,
                        "title": url,
                        "isLoading": false,
                        "canGoBack": next_count > 1,
                        "canGoForward": false,
                        "httpStatus": 200
                    }
                });
                self.desktop.deliver("tab", &nav.to_string());
                let was_sleeping =
                    matches!(self.tabs[slot].sleep_state, SleepState::Sleeping { .. });
                if was_sleeping {
                    let ready = json!({ "key": self.tabs[slot].key, "name": "ready", "data": {} });
                    self.desktop.deliver("tab", &ready.to_string());
                    self.tabs[slot].sleep_state = SleepState::Awake;
                }
                self.tabs[slot].committed_count = next_count;
                if !self.tabs[slot].commit_phase.has_committed() {
                    self.tabs[slot].commit_phase = CommitPhase::Committed {
                        feature_mutated_after_commit: false,
                    };
                }
            }
            LifecycleOp::ApplyFeatureState {
                tab_pick,
                ad_block,
                container_isolation_strict,
                pre_commit_script_frame,
            } => {
                let op = DesktopTabOp::ApplyFeatureState {
                    ad_block,
                    container_isolation_strict,
                    pre_commit_script_frame,
                };
                let tab_cmd = op
                    .to_tab_command()
                    .expect("ApplyFeatureState maps to TabCommand");
                self.record_op(op)?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, closed) = {
                    let tab = &self.tabs[slot];
                    (tab.desktop_id, tab.mock_id, tab.liveness.is_closed())
                };
                let desktop_res = self.desktop.tab_command(desktop_id, tab_cmd.clone());
                let mock_res = self.mock.tab_command(mock_id, tab_cmd);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "feature state on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!(
                            "feature state on closed mock tab returned {mock_res:?}"
                        ));
                    }
                    return self.check_invariants();
                }
                desktop_res.map_err(|err| format!("desktop apply feature state failed: {err}"))?;
                mock_res.map_err(|err| format!("mock apply feature state failed: {err}"))?;
                let tab = &mut self.tabs[slot];
                tab.feature_state.ad_block = AdBlockMode::from_bool(ad_block);
                tab.feature_state.container_isolation =
                    ContainerIsolation::from_bool(container_isolation_strict);
                if pre_commit_script_frame && !tab.commit_phase.has_committed() {
                    tab.feature_state.child_frames_created_before_commit += 1;
                    if let Some(host_tab) = self.host.state.lock().tabs_by_key.get_mut(&tab.key) {
                        host_tab.feature_state.child_frames_created_before_commit += 1;
                    }
                }
                if !tab.commit_phase.has_committed() {
                    tab.pre_commit_feature_snapshot = Some(tab.feature_state.clone());
                } else {
                    tab.commit_phase = CommitPhase::Committed {
                        feature_mutated_after_commit: true,
                    };
                }
            }
            LifecycleOp::SetZoom { tab_pick, raw_zoom } => {
                let factor = clamp_zoom(raw_zoom);
                self.record_op(DesktopTabOp::SetZoom { factor })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, key, closed) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.key.clone(),
                        tab.liveness.is_closed(),
                    )
                };
                let cmd = TabCommand::SetZoom { factor };
                let desktop_res = self.desktop.tab_command(desktop_id, cmd.clone());
                let mock_res = self.mock.tab_command(mock_id, cmd);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "setZoom on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("setZoom on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }
                desktop_res.map_err(|err| format!("desktop setZoom failed: {err}"))?;
                mock_res.map_err(|err| format!("mock setZoom failed: {err}"))?;
                let zoom_event = json!({
                    "key": key,
                    "name": "zoom",
                    "data": { "zoom": factor, "pinchScale": 1.0 }
                });
                self.desktop.deliver("tab", &zoom_event.to_string());
                let tab = &mut self.tabs[slot];
                tab.feature_state.zoom_factor = factor;
                if !tab.commit_phase.has_committed() {
                    tab.pre_commit_feature_snapshot = Some(tab.feature_state.clone());
                } else {
                    tab.commit_phase = CommitPhase::Committed {
                        feature_mutated_after_commit: true,
                    };
                }
            }
            LifecycleOp::SetMuted { tab_pick, muted } => {
                self.record_op(DesktopTabOp::SetMuted { muted })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, key, closed) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.key.clone(),
                        tab.liveness.is_closed(),
                    )
                };
                let cmd = TabCommand::SetMuted { muted };
                let desktop_res = self.desktop.tab_command(desktop_id, cmd.clone());
                let mock_res = self.mock.tab_command(mock_id, cmd);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "setMuted on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("setMuted on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }
                desktop_res.map_err(|err| format!("desktop setMuted failed: {err}"))?;
                mock_res.map_err(|err| format!("mock setMuted failed: {err}"))?;
                let media_event = json!({
                    "key": key,
                    "name": "media",
                    "data": { "audible": false, "muted": muted }
                });
                self.desktop.deliver("tab", &media_event.to_string());
                let tab = &mut self.tabs[slot];
                tab.feature_state.muted = muted;
                if !tab.commit_phase.has_committed() {
                    tab.pre_commit_feature_snapshot = Some(tab.feature_state.clone());
                } else {
                    tab.commit_phase = CommitPhase::Committed {
                        feature_mutated_after_commit: true,
                    };
                }
            }
            LifecycleOp::SleepTab {
                tab_pick,
                raw_seconds,
                shared_across_windows,
                defer_discard,
            } => {
                let seconds = clamp_sleep_seconds(raw_seconds);
                self.record_op(DesktopTabOp::SleepTab {
                    seconds,
                    shared_across_windows,
                    defer_discard,
                })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, key, closed, shown, current_sleep) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.key.clone(),
                        tab.liveness.is_closed(),
                        tab.liveness.is_shown(),
                        tab.sleep_state,
                    )
                };
                if defer_discard && !closed && !shown && matches!(current_sleep, SleepState::Awake)
                {
                    let desktop_kept = self
                        .desktop
                        .sleep_if_hidden(desktop_id, seconds)
                        .map_err(|err| format!("desktop sleep_if_hidden failed: {err}"))?;
                    let mock_kept = self
                        .mock
                        .sleep_if_hidden(mock_id, seconds)
                        .map_err(|err| format!("mock sleep_if_hidden failed: {err}"))?;
                    if desktop_kept != mock_kept {
                        return Err(format!(
                            "sleep_if_hidden diverged: desktop={desktop_kept:?}, mock={mock_kept:?}"
                        ));
                    }
                    self.tabs[slot].sleep_state = SleepState::SleepRequested {
                        shared_across_windows,
                    };
                    return self.check_invariants();
                }
                let desktop_res = self.desktop.sleep_if_unused(desktop_id, seconds);
                let mock_res = self.mock.sleep_if_unused(mock_id, seconds);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "sleep on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("sleep on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }
                let desktop_kept =
                    desktop_res.map_err(|err| format!("desktop sleep_if_unused failed: {err}"))?;
                let mock_kept =
                    mock_res.map_err(|err| format!("mock sleep_if_unused failed: {err}"))?;
                if desktop_kept != mock_kept {
                    return Err(format!(
                        "sleep_if_unused keptBy diverged: desktop={desktop_kept:?}, mock={mock_kept:?}"
                    ));
                }
                if shown {
                    if desktop_kept != vec![1] {
                        return Err(format!(
                            "shown tab was not kept alive during sleep: keptBy={desktop_kept:?}"
                        ));
                    }
                } else {
                    if desktop_kept.is_empty() {
                        let discarded_event = json!({
                            "key": key,
                            "name": "discarded",
                            "data": { "reason": "proactive" }
                        });
                        self.desktop.deliver("tab", &discarded_event.to_string());
                    }
                    let preserved_shared = shared_across_windows
                        || matches!(
                            self.tabs[slot].sleep_state,
                            SleepState::Sleeping {
                                shared_across_windows: true
                            } | SleepState::SleepRequested {
                                shared_across_windows: true
                            }
                        );
                    self.tabs[slot].sleep_state = SleepState::Sleeping {
                        shared_across_windows: preserved_shared,
                    };
                }
            }
            LifecycleOp::WakeTab {
                tab_pick,
                with_pending_switch,
            } => {
                self.record_op(DesktopTabOp::WakeTab {
                    with_pending_switch,
                })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, key, closed, window) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.key.clone(),
                        tab.liveness.is_closed(),
                        tab.window,
                    )
                };
                let desktop_res = self.desktop.wake_if_sleeping(desktop_id);
                let mock_res = self.mock.wake_if_sleeping(mock_id);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "wake on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("wake on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }
                let desktop_woke =
                    desktop_res.map_err(|err| format!("desktop wake_if_sleeping failed: {err}"))?;
                let mock_woke =
                    mock_res.map_err(|err| format!("mock wake_if_sleeping failed: {err}"))?;
                if desktop_woke != mock_woke {
                    return Err(format!(
                        "wake_if_sleeping diverged: desktop={desktop_woke}, mock={mock_woke}"
                    ));
                }
                if desktop_woke {
                    let ready = json!({ "key": key, "name": "ready", "data": {} });
                    self.desktop.deliver("tab", &ready.to_string());
                }
                self.tabs[slot].sleep_state = SleepState::Awake;

                if with_pending_switch {
                    let switch_index = self.pending_switches.len();
                    self.pending_switches.push(PendingTabSwitch {
                        target_tab_slot: slot,
                        window,
                        completed: false,
                    });
                    self.hide_other_tabs_in_window(window, Some(slot))?;
                    let desktop_win = self.desktop_windows[window.index()];
                    let mock_win = self.mock_windows[window.index()];
                    self.desktop
                        .window_command(desktop_win, WindowCommand::ActivateTab { tab: desktop_id })
                        .map_err(|err| format!("desktop activate after wake failed: {err}"))?;
                    self.mock
                        .window_command(mock_win, WindowCommand::ActivateTab { tab: mock_id })
                        .map_err(|err| format!("mock activate after wake failed: {err}"))?;
                    self.mock
                        .tab_command(mock_id, TabCommand::NoteShown { shown: true })
                        .map_err(|err| format!("mock NoteShown after wake failed: {err}"))?;
                    self.tabs[slot].liveness = TabLiveness::Live { shown: true };
                    self.pending_switches[switch_index].completed = true;
                }
            }
            LifecycleOp::AttachToWindow { tab_pick, window } => {
                self.record_op(DesktopTabOp::AttachToWindow {
                    window_index: window.index() as u8,
                    frame: window.frame(),
                })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, closed, current_window, sleep_state) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.liveness.is_closed(),
                        tab.window,
                        tab.sleep_state,
                    )
                };
                if closed {
                    let desktop_res = self
                        .desktop
                        .adopt_tab(self.desktop_windows[window.index()], desktop_id);
                    let mock_res = self
                        .mock
                        .adopt_tab(self.mock_windows[window.index()], mock_id);
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "attach on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("attach on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }

                if current_window != window {
                    let desktop_adopted = self
                        .desktop
                        .adopt_tab(self.desktop_windows[window.index()], desktop_id)
                        .map_err(|err| format!("desktop attach adopt_tab failed: {err}"))?;
                    let mock_adopted = self
                        .mock
                        .adopt_tab(self.mock_windows[window.index()], mock_id)
                        .map_err(|err| format!("mock attach adopt_tab failed: {err}"))?;
                    if desktop_adopted != Adoption::Adopted || mock_adopted != Adoption::Adopted {
                        return Err(format!(
                            "attach adopt_tab returned unexpected status: desktop={desktop_adopted:?}, mock={mock_adopted:?}"
                        ));
                    }
                    self.tabs[slot].window = window;
                    if self.tabs[slot].liveness.is_shown() {
                        self.mock
                            .tab_command(mock_id, TabCommand::NoteShown { shown: false })
                            .map_err(|err| format!("mock hide on attach move failed: {err}"))?;
                        self.tabs[slot].liveness = TabLiveness::Live { shown: false };
                    }
                }

                if matches!(sleep_state, SleepState::Awake) {
                    self.hide_other_tabs_in_window(window, Some(slot))?;
                    self.desktop
                        .show_tab(desktop_id, Some(window.frame()))
                        .map_err(|err| format!("desktop show_tab on attach failed: {err}"))?;
                    self.mock
                        .window_command(
                            self.mock_windows[window.index()],
                            WindowCommand::ActivateTab { tab: mock_id },
                        )
                        .map_err(|err| format!("mock activate on attach failed: {err}"))?;
                    self.mock
                        .tab_command(mock_id, TabCommand::NoteShown { shown: true })
                        .map_err(|err| format!("mock show on attach failed: {err}"))?;
                    self.tabs[slot].liveness = TabLiveness::Live { shown: true };
                }
            }
            LifecycleOp::MoveToWindow {
                tab_pick,
                target_window,
            } => {
                self.record_op(DesktopTabOp::MoveToWindow {
                    target_window_index: target_window.index() as u8,
                })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                let (desktop_id, mock_id, closed, current_window) = {
                    let tab = &self.tabs[slot];
                    (
                        tab.desktop_id,
                        tab.mock_id,
                        tab.liveness.is_closed(),
                        tab.window,
                    )
                };
                let target_desktop_win = self.desktop_windows[target_window.index()];
                let target_mock_win = self.mock_windows[target_window.index()];
                let desktop_res = self.desktop.adopt_tab(target_desktop_win, desktop_id);
                let mock_res = self.mock.adopt_tab(target_mock_win, mock_id);
                if closed {
                    if !matches!(desktop_res, Err(EngineError::UnknownTab(id)) if id == desktop_id)
                    {
                        return Err(format!(
                            "move on closed desktop tab returned {desktop_res:?}"
                        ));
                    }
                    if !matches!(mock_res, Err(EngineError::UnknownTab(id)) if id == mock_id) {
                        return Err(format!("move on closed mock tab returned {mock_res:?}"));
                    }
                    return self.check_invariants();
                }
                let desktop_adopted =
                    desktop_res.map_err(|err| format!("desktop move adopt_tab failed: {err}"))?;
                let mock_adopted =
                    mock_res.map_err(|err| format!("mock move adopt_tab failed: {err}"))?;
                if desktop_adopted != Adoption::Adopted || mock_adopted != Adoption::Adopted {
                    return Err(format!(
                        "move adopt_tab unexpected result: desktop={desktop_adopted:?}, mock={mock_adopted:?}"
                    ));
                }
                if current_window != target_window {
                    self.tabs[slot].window = target_window;
                    if self.tabs[slot].liveness.is_shown() {
                        self.mock
                            .tab_command(mock_id, TabCommand::NoteShown { shown: false })
                            .map_err(|err| format!("mock hide after move failed: {err}"))?;
                        self.tabs[slot].liveness = TabLiveness::Live { shown: false };
                    }
                }
                self.mock
                    .place_tab(target_mock_win, mock_id, 0, false)
                    .map_err(|err| format!("mock place_tab failed: {err}"))?;
                self.desktop
                    .place_tab(target_desktop_win, desktop_id, 0, false)
                    .map_err(|err| format!("desktop place_tab failed: {err}"))?;
            }
            LifecycleOp::CloseTab {
                tab_pick,
                immediate,
            } => {
                self.record_op(DesktopTabOp::CloseTab { immediate })?;
                if self.tabs.is_empty() {
                    return self.check_invariants();
                }
                let slot = tab_pick % self.tabs.len();
                self.close_tab_at(slot, immediate)?;
            }
            LifecycleOp::BeginDeletePartition { container } => {
                let id = container.as_id().to_owned();
                self.record_op(DesktopTabOp::BeginDeletePartition {
                    container: id.clone(),
                })?;
                if self.partitions.get(&id) == Some(&PartitionLifecycle::Deleting) {
                    return self.check_invariants();
                }
                let to_close: Vec<usize> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| {
                        !tab.liveness.is_closed() && tab.container.as_deref() == Some(id.as_str())
                    })
                    .map(|(idx, _)| idx)
                    .collect();
                for slot in to_close {
                    self.close_tab_at(slot, true)?;
                }
                self.partitions
                    .insert(id.clone(), PartitionLifecycle::Deleting);
                let reply = self.desktop.delete_container(self.desktop_profile, &id);
                self.pending_delete_replies
                    .entry(id)
                    .or_default()
                    .push(reply);
            }
            LifecycleOp::ClearPartitionData {
                container,
                kinds,
                origin,
            } => {
                let kinds = if kinds.is_empty() {
                    vec![BrowsingDataKind::SiteData]
                } else {
                    kinds
                };
                let container_id = container.map(|slot| slot.as_id().to_owned());
                self.record_op(DesktopTabOp::ClearPartitionData {
                    container: container_id.clone(),
                    kinds: kinds.clone(),
                    origin: origin.clone(),
                })?;

                match container_id {
                    Some(id) => {
                        let deleting =
                            self.partitions.get(&id) == Some(&PartitionLifecycle::Deleting);
                        let desktop_res = block_on(self.desktop.clear_container(
                            self.desktop_profile,
                            &id,
                            &kinds,
                            None,
                            origin.as_deref(),
                        ));
                        desktop_res
                            .map_err(|err| format!("desktop clear_container failed: {err}"))?;
                        if !deleting {
                            block_on(self.mock.clear_container(
                                self.mock_profile,
                                &id,
                                &kinds,
                                None,
                                origin.as_deref(),
                            ))
                            .map_err(|err| format!("mock clear_container failed: {err}"))?;
                        }
                    }
                    None => {
                        block_on(self.desktop.clear_browsing_data(
                            self.desktop_profile,
                            &kinds,
                            None,
                        ))
                        .map_err(|err| format!("desktop clear_browsing_data failed: {err}"))?;
                        block_on(
                            self.mock
                                .clear_browsing_data(self.mock_profile, &kinds, None),
                        )
                        .map_err(|err| format!("mock clear_browsing_data failed: {err}"))?;
                    }
                }
            }
            LifecycleOp::FinishDeletePartition { container } => {
                let id = container.as_id().to_owned();
                self.record_op(DesktopTabOp::FinishDeletePartition {
                    container: id.clone(),
                })?;
                if self.partitions.get(&id) != Some(&PartitionLifecycle::Deleting) {
                    return self.check_invariants();
                }
                self.host.finish_pending_deletes(&id);
                let replies = self.pending_delete_replies.remove(&id).unwrap_or_default();
                for reply in replies {
                    block_on(reply)
                        .map_err(|err| format!("desktop delete_container reply failed: {err}"))?;
                }
                block_on(self.mock.delete_container(self.mock_profile, &id))
                    .map_err(|err| format!("mock delete_container failed: {err}"))?;
                self.partitions.insert(id, PartitionLifecycle::Deleted);
            }
        }

        let _ = self.desktop_events.drain();
        let _ = self.mock_events.drain();
        self.check_invariants()
    }

    fn check_invariants(&self) -> Result<(), String> {
        let host_state = self.host.state.lock();

        if !self.clears_executed_while_deleting.is_empty()
            || !host_state.executed_clears_while_obliterating.is_empty()
        {
            return Err(format!(
                "clear-during-delete invariant violated: model={:?}, host={:?}",
                self.clears_executed_while_deleting, host_state.executed_clears_while_obliterating
            ));
        }

        for (container, lifecycle) in &self.partitions {
            let obliterating = host_state.obliterating.contains(container);
            match lifecycle {
                PartitionLifecycle::Deleting if !obliterating => {
                    return Err(format!(
                        "partition {container} is Deleting in model but missing from host obliterating set"
                    ));
                }
                PartitionLifecycle::Active | PartitionLifecycle::Deleted if obliterating => {
                    return Err(format!(
                        "partition {container} is {lifecycle:?} in model but still obliterating on host"
                    ));
                }
                _ => {}
            }
        }

        let mut live_mock_ids = BTreeSet::new();
        for (slot, tab) in self.tabs.iter().enumerate() {
            let host_tab = host_state
                .tabs_by_key
                .get(&tab.key)
                .ok_or_else(|| format!("tab slot {slot} missing from host map"))?;

            if tab.liveness.is_closed() {
                if !host_tab.closed {
                    return Err(format!("closed tab slot {slot} is still open on host"));
                }
                if self.desktop.tab_info(tab.desktop_id)
                    != Err(EngineError::UnknownTab(tab.desktop_id))
                {
                    return Err(format!(
                        "closed desktop tab slot {slot} unexpectedly returned live TabInfo"
                    ));
                }
                if self.mock.tab_info(tab.mock_id) != Err(EngineError::UnknownTab(tab.mock_id)) {
                    return Err(format!(
                        "closed mock tab slot {slot} unexpectedly returned live TabInfo"
                    ));
                }
                continue;
            }

            live_mock_ids.insert(tab.mock_id);

            let expected_partition = StoragePartition::from_container(tab.container.as_deref());
            if tab.expected_partition != expected_partition
                || host_tab.partition != expected_partition
            {
                return Err(format!(
                    "partition-isolation invariant violated for tab slot {slot}: container={:?}, model={:?}, host={:?}",
                    tab.container, tab.expected_partition, host_tab.partition
                ));
            }
            if tab.container.is_some() && host_tab.partition == StoragePartition::Default {
                return Err(format!(
                    "partition-isolation invariant violated: container tab slot {slot} leaked into Default partition"
                ));
            }

            if let Some(container_id) = &tab.container {
                let lifecycle = self
                    .partitions
                    .get(container_id)
                    .copied()
                    .unwrap_or(PartitionLifecycle::Active);
                if matches!(
                    lifecycle,
                    PartitionLifecycle::Deleting | PartitionLifecycle::Deleted
                ) {
                    return Err(format!(
                        "partition-lifecycle invariant violated: live tab slot {slot} references {lifecycle:?} partition {container_id}"
                    ));
                }
            }

            if tab.feature_state.runtime_feature_state != RuntimeFeatureAttachment::Attached
                || host_tab.feature_state.runtime_feature_state
                    != RuntimeFeatureAttachment::Attached
            {
                return Err(format!(
                    "pre-commit feature state invariant violated: runtime feature state missing on tab slot {slot}"
                ));
            }

            if tab.commit_phase.has_committed()
                && !tab.commit_phase.feature_mutated_after_commit()
                && let Some(pre) = &tab.pre_commit_feature_snapshot
            {
                if tab.feature_state.ad_block != pre.ad_block
                    || tab.feature_state.container_isolation != pre.container_isolation
                    || tab.feature_state.muted != pre.muted
                    || (tab.feature_state.zoom_factor - pre.zoom_factor).abs() > 1e-9
                {
                    return Err(format!(
                        "pre-commit feature state invariant violated on tab slot {slot}: pre={pre:?}, current={:?}",
                        tab.feature_state
                    ));
                }
                if host_tab.feature_state.ad_block != pre.ad_block
                    || host_tab.feature_state.container_isolation != pre.container_isolation
                    || host_tab.feature_state.muted != pre.muted
                    || (host_tab.feature_state.zoom_factor - pre.zoom_factor).abs() > 1e-9
                {
                    return Err(format!(
                        "pre-commit feature state invariant violated on host tab slot {slot}: pre={pre:?}, host={:?}",
                        host_tab.feature_state
                    ));
                }
            }

            let desktop_info = self
                .desktop
                .tab_info(tab.desktop_id)
                .map_err(|err| format!("live desktop tab slot {slot} missing TabInfo: {err}"))?;
            let mock_info = self
                .mock
                .tab_info(tab.mock_id)
                .map_err(|err| format!("live mock tab slot {slot} missing TabInfo: {err}"))?;

            if desktop_info.closed || mock_info.closed || host_tab.closed {
                return Err(format!("live tab slot {slot} unexpectedly marked closed"));
            }
            if !desktop_info.zoom_factor.is_finite()
                || !(MIN_ZOOM..=MAX_ZOOM).contains(&desktop_info.zoom_factor)
                || !mock_info.zoom_factor.is_finite()
                || !(MIN_ZOOM..=MAX_ZOOM).contains(&mock_info.zoom_factor)
            {
                return Err(format!(
                    "tab slot {slot} zoom out of bounds: desktop={}, mock={}",
                    desktop_info.zoom_factor, mock_info.zoom_factor
                ));
            }
            if desktop_info.muted != tab.feature_state.muted
                || mock_info.muted != tab.feature_state.muted
            {
                return Err(format!(
                    "tab slot {slot} mute mismatch: expected={}, desktop={}, mock={}",
                    tab.feature_state.muted, desktop_info.muted, mock_info.muted
                ));
            }
            if (desktop_info.zoom_factor - tab.feature_state.zoom_factor).abs() > 1e-9
                || (mock_info.zoom_factor - tab.feature_state.zoom_factor).abs() > 1e-9
            {
                return Err(format!(
                    "tab slot {slot} zoom mismatch: expected={}, desktop={}, mock={}",
                    tab.feature_state.zoom_factor, desktop_info.zoom_factor, mock_info.zoom_factor
                ));
            }

            match tab.sleep_state {
                SleepState::Sleeping { .. } => {
                    if tab.liveness.is_shown() {
                        return Err(format!("sleeping tab slot {slot} is also marked shown"));
                    }
                    if !desktop_info.discarded || !mock_info.discarded || !host_tab.discarded {
                        return Err(format!(
                            "sleeping tab slot {slot} lost discarded state: desktop={}, mock={}, host={}",
                            desktop_info.discarded, mock_info.discarded, host_tab.discarded
                        ));
                    }
                }
                SleepState::SleepRequested { .. } => {
                    if tab.liveness.is_shown() {
                        return Err(format!(
                            "tab slot {slot} has pending background sleep request while shown"
                        ));
                    }
                    if desktop_info.discarded || mock_info.discarded || host_tab.discarded {
                        return Err(format!(
                            "pending sleep-request tab slot {slot} already discarded before sleep commit"
                        ));
                    }
                }
                SleepState::Awake => {
                    if desktop_info.discarded || mock_info.discarded || host_tab.discarded {
                        return Err(format!(
                            "awake tab slot {slot} still marked discarded: desktop={}, mock={}, host={}",
                            desktop_info.discarded, mock_info.discarded, host_tab.discarded
                        ));
                    }
                }
            }
        }

        let actual_live_mock: BTreeSet<EngineTabId> = self.mock.live_tabs().into_iter().collect();
        if actual_live_mock != live_mock_ids {
            return Err(format!(
                "mock live_tabs diverged from model: actual={actual_live_mock:?}, expected={live_mock_ids:?}"
            ));
        }

        let mut seen_in_windows = BTreeSet::new();
        for win in self.mock_windows {
            for tab_id in self.mock.window_tabs(win) {
                if !live_mock_ids.contains(&tab_id) {
                    return Err(format!(
                        "closed or unknown tab {tab_id} still listed in mock window {win}"
                    ));
                }
                if !seen_in_windows.insert(tab_id) {
                    return Err(format!("tab {tab_id} duplicated across mock windows"));
                }
            }
        }
        if seen_in_windows != live_mock_ids {
            return Err(format!(
                "live tabs missing from window ownership: windows={seen_in_windows:?}, live={live_mock_ids:?}"
            ));
        }

        for pending in &self.pending_switches {
            if !pending.completed {
                return Err(format!("pending tab switch stalled: {pending:?}"));
            }
            if let Some(tab) = self.tabs.get(pending.target_tab_slot)
                && !tab.liveness.is_closed()
                && tab.window == pending.window
                && tab.liveness.is_shown()
                && matches!(tab.sleep_state, SleepState::Sleeping { .. })
            {
                return Err(format!(
                    "woken tab switch target slot {} is still sleeping",
                    pending.target_tab_slot
                ));
            }
        }

        for (verb, payload, _) in &host_state.calls {
            if verb.is_empty() {
                return Err("host_call recorded an empty verb".into());
            }
            assert_json_numbers_finite(payload, verb)?;
            if verb == "tab.create"
                && let Some(key) = payload.get("key").and_then(Value::as_str)
                && payload.get("url").is_some()
                && let Some(model_tab) = self.tabs.iter().find(|t| t.key == key)
            {
                let wire_container = payload
                    .get("container")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if wire_container != model_tab.container {
                    return Err(format!(
                        "tab.create wire container mismatch for {key}: wire={wire_container:?}, model={:?}",
                        model_tab.container
                    ));
                }
            }
        }

        for call in self.mock.calls() {
            if let MockCall::OpenContainerTab(_, container) = call
                && let Some(id) = container
                && !valid_container_id(&id)
            {
                return Err(format!("invalid container id recorded in MockCall: {id:?}"));
            }
        }

        Ok(())
    }
}

fn arb_container_slot() -> impl Strategy<Value = ContainerSlot> {
    prop_oneof![
        Just(ContainerSlot::Work),
        Just(ContainerSlot::Personal),
        Just(ContainerSlot::Banking),
        Just(ContainerSlot::Scratch),
    ]
}

fn arb_window_slot() -> impl Strategy<Value = WindowSlot> {
    prop_oneof![
        Just(WindowSlot::Primary),
        Just(WindowSlot::Secondary),
        Just(WindowSlot::Tertiary),
    ]
}

fn arb_url_kind() -> impl Strategy<Value = UrlKind> {
    prop_oneof![
        Just(UrlKind::BareAboutBlank),
        Just(UrlKind::AboutBlankWithQuery),
        Just(UrlKind::AboutBlankWithFragment),
        Just(UrlKind::HttpsAlpha),
        Just(UrlKind::HttpsBeta),
        Just(UrlKind::HttpsGamma),
    ]
}

fn arb_browsing_data_kinds() -> impl Strategy<Value = Vec<BrowsingDataKind>> {
    prop::collection::vec(
        prop_oneof![
            Just(BrowsingDataKind::Cache),
            Just(BrowsingDataKind::SiteData),
            Just(BrowsingDataKind::History),
            Just(BrowsingDataKind::Downloads),
        ],
        1..=4,
    )
}

fn arb_raw_zoom() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => 0.25f64..=5.0,
        1 => -10.0f64..=100.0,
        1 => Just(0.0),
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
    ]
}

fn arb_raw_seconds() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => 0.0f64..=7200.0,
        1 => -50.0f64..=200_000.0,
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
    ]
}

fn arb_lifecycle_op() -> impl Strategy<Value = LifecycleOp> {
    prop_oneof![
        4 => (prop::option::of(arb_container_slot()), any::<bool>(), any::<bool>(), arb_window_slot())
            .prop_map(|(container, blank, foreground, window)| LifecycleOp::CreateTab {
                container,
                blank,
                foreground,
                window,
            }),
        3 => (0usize..12, arb_url_kind())
            .prop_map(|(tab_pick, url_kind)| LifecycleOp::CommitNavigation { tab_pick, url_kind }),
        3 => (0usize..12, any::<bool>(), any::<bool>(), any::<bool>())
            .prop_map(|(tab_pick, ad_block, container_isolation_strict, pre_commit_script_frame)| {
                LifecycleOp::ApplyFeatureState {
                    tab_pick,
                    ad_block,
                    container_isolation_strict,
                    pre_commit_script_frame,
                }
            }),
        2 => (0usize..12, arb_raw_zoom())
            .prop_map(|(tab_pick, raw_zoom)| LifecycleOp::SetZoom { tab_pick, raw_zoom }),
        2 => (0usize..12, any::<bool>())
            .prop_map(|(tab_pick, muted)| LifecycleOp::SetMuted { tab_pick, muted }),
        3 => (0usize..12, arb_raw_seconds(), any::<bool>(), any::<bool>())
            .prop_map(|(tab_pick, raw_seconds, shared_across_windows, defer_discard)| {
                LifecycleOp::SleepTab {
                    tab_pick,
                    raw_seconds,
                    shared_across_windows,
                    defer_discard,
                }
            }),
        3 => (0usize..12, any::<bool>())
            .prop_map(|(tab_pick, with_pending_switch)| LifecycleOp::WakeTab {
                tab_pick,
                with_pending_switch,
            }),
        2 => (0usize..12, arb_window_slot())
            .prop_map(|(tab_pick, window)| LifecycleOp::AttachToWindow { tab_pick, window }),
        3 => (0usize..12, arb_window_slot())
            .prop_map(|(tab_pick, target_window)| LifecycleOp::MoveToWindow {
                tab_pick,
                target_window,
            }),
        2 => (0usize..12, any::<bool>())
            .prop_map(|(tab_pick, immediate)| LifecycleOp::CloseTab { tab_pick, immediate }),
        2 => arb_container_slot()
            .prop_map(|container| LifecycleOp::BeginDeletePartition { container }),
        3 => (
            prop::option::of(arb_container_slot()),
            arb_browsing_data_kinds(),
            prop::option::of(prop_oneof![
                Just("https://alpha.test".to_owned()),
                Just("https://beta.test".to_owned()),
            ]),
        )
            .prop_map(|(container, kinds, origin)| LifecycleOp::ClearPartitionData {
                container,
                kinds,
                origin,
            }),
        2 => arb_container_slot()
            .prop_map(|container| LifecycleOp::FinishDeletePartition { container }),
    ]
}

fn arb_desktop_tab_op() -> impl Strategy<Value = DesktopTabOp> {
    prop_oneof![
        (
            arb_url_kind(),
            any::<bool>(),
            any::<bool>(),
            prop::option::of(arb_container_slot()),
            0u8..3,
        )
            .prop_map(|(url_kind, foreground, blank, container, window_index)| {
                DesktopTabOp::CreateTab {
                    url: if blank {
                        String::new()
                    } else {
                        url_kind.as_url().to_owned()
                    },
                    foreground,
                    blank,
                    container: container.map(|c| c.as_id().to_owned()),
                    window_index,
                }
            }),
        (arb_url_kind(), any::<bool>()).prop_map(|(url_kind, user_initiated)| {
            DesktopTabOp::CommitNavigation {
                url: url_kind.as_url().to_owned(),
                user_initiated,
            }
        }),
        (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
            |(ad_block, container_isolation_strict, pre_commit_script_frame)| {
                DesktopTabOp::ApplyFeatureState {
                    ad_block,
                    container_isolation_strict,
                    pre_commit_script_frame,
                }
            }
        ),
        arb_raw_zoom().prop_map(|raw| DesktopTabOp::SetZoom {
            factor: clamp_zoom(raw),
        }),
        any::<bool>().prop_map(|muted| DesktopTabOp::SetMuted { muted }),
        (arb_raw_seconds(), any::<bool>(), any::<bool>()).prop_map(
            |(raw, shared_across_windows, defer_discard)| DesktopTabOp::SleepTab {
                seconds: clamp_sleep_seconds(raw),
                shared_across_windows,
                defer_discard,
            },
        ),
        any::<bool>().prop_map(|with_pending_switch| DesktopTabOp::WakeTab {
            with_pending_switch,
        }),
        (0u8..3).prop_map(|window_index| DesktopTabOp::AttachToWindow {
            window_index,
            frame: WindowSlot::from_index(window_index as usize).frame(),
        }),
        (0u8..3).prop_map(|target_window_index| DesktopTabOp::MoveToWindow {
            target_window_index,
        }),
        any::<bool>().prop_map(|immediate| DesktopTabOp::CloseTab { immediate }),
        arb_container_slot().prop_map(|c| DesktopTabOp::BeginDeletePartition {
            container: c.as_id().to_owned(),
        }),
        (
            prop::option::of(arb_container_slot()),
            arb_browsing_data_kinds(),
            prop::option::of(Just("https://alpha.test".to_owned())),
        )
            .prop_map(
                |(container, kinds, origin)| DesktopTabOp::ClearPartitionData {
                    container: container.map(|c| c.as_id().to_owned()),
                    kinds,
                    origin,
                }
            ),
        arb_container_slot().prop_map(|c| DesktopTabOp::FinishDeletePartition {
            container: c.as_id().to_owned(),
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 300,
        max_shrink_iters: 1000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn desktop_lifecycle_state_machine_preserves_all_invariants(
        ops in prop::collection::vec(arb_lifecycle_op(), 1..=40),
    ) {
        let mut harness = LifecycleHarness::new();
        for (step, op) in ops.into_iter().enumerate() {
            let outcome = harness.apply(op.clone());
            prop_assert!(
                outcome.is_ok(),
                "invariant failed at step {step} after {op:?}: {:?}",
                outcome.err()
            );
        }
        for slot in ContainerSlot::ALL {
            let outcome = harness.apply(LifecycleOp::FinishDeletePartition { container: slot });
            prop_assert!(
                outcome.is_ok(),
                "cleanup FinishDeletePartition failed for {slot:?}: {:?}",
                outcome.err()
            );
        }
    }

    #[test]
    fn desktop_tab_op_serialization_roundtrip_and_finite_numeric_payloads(
        ops in prop::collection::vec(arb_desktop_tab_op(), 1..=25),
        raw_tab_id in 1u64..10_000,
        raw_window_id in 1u64..10_000,
    ) {
        for op in ops {
            let verified = op.verify_wire_roundtrip();
            prop_assert!(verified.is_ok(), "op roundtrip failed for {op:?}: {:?}", verified.err());
        }

        let tab_id = EngineTabId::from_raw(raw_tab_id).unwrap();
        let window_id = EngineWindowId::from_raw(raw_window_id).unwrap();
        let tab_actions = [
            TabAction::Discard,
            TabAction::UnloadKeepingHistory,
            TabAction::ShareThisTabInsteadFor { capturer: tab_id },
            TabAction::OpenPopupWindow {
                home: window_id,
                opener: Some(tab_id),
            },
        ];
        for action in tab_actions {
            let val = serde_json::to_value(&action).unwrap();
            prop_assert!(
                val.get("op").and_then(Value::as_str).is_some_and(|name| !name.is_empty()),
                "TabAction missing op name: {val}"
            );
            prop_assert!(assert_json_numbers_finite(&val, "tabAction").is_ok());
            let decoded: TabAction = serde_json::from_value(val).unwrap();
            prop_assert_eq!(decoded, action);
        }

        let win_commands = [
            WindowCommand::ActivateTab { tab: tab_id },
            WindowCommand::PlaceTab {
                tab: tab_id,
                index: 0,
                pinned: false,
            },
            WindowCommand::ShowInactive,
        ];
        for command in win_commands {
            let val = serde_json::to_value(&command).unwrap();
            prop_assert!(
                val.get("op").and_then(Value::as_str).is_some_and(|name| !name.is_empty()),
                "WindowCommand missing op name: {val}"
            );
            prop_assert!(assert_json_numbers_finite(&val, "windowCommand").is_ok());
            let decoded: WindowCommand = serde_json::from_value(val).unwrap();
            prop_assert_eq!(decoded, command);
        }

        for invalid_zoom in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0] {
            let validation = TabCommand::SetZoom { factor: invalid_zoom }.validate();
            prop_assert!(
                validation.is_err(),
                "invalid zoom {invalid_zoom} unexpectedly passed validation"
            );
        }
    }

    #[test]
    fn container_tab_blank_and_early_commit_interleavings_preserve_isolation_and_features(
        container in arb_container_slot(),
        ad_block in any::<bool>(),
        strict in any::<bool>(),
        muted in any::<bool>(),
        raw_zoom in arb_raw_zoom(),
        pre_commit_script_frame in any::<bool>(),
        blank_navs in prop::collection::vec(
            prop_oneof![
                Just(UrlKind::BareAboutBlank),
                Just(UrlKind::AboutBlankWithQuery),
                Just(UrlKind::AboutBlankWithFragment),
            ],
            0..=3,
        ),
        final_url in prop_oneof![
            Just(UrlKind::HttpsAlpha),
            Just(UrlKind::HttpsBeta),
            Just(UrlKind::HttpsGamma),
        ],
    ) {
        let mut harness = LifecycleHarness::new();
        let steps = [
            LifecycleOp::CreateTab {
                container: Some(container),
                blank: true,
                foreground: true,
                window: WindowSlot::Primary,
            },
            LifecycleOp::ApplyFeatureState {
                tab_pick: 0,
                ad_block,
                container_isolation_strict: strict,
                pre_commit_script_frame,
            },
            LifecycleOp::SetMuted { tab_pick: 0, muted },
            LifecycleOp::SetZoom {
                tab_pick: 0,
                raw_zoom,
            },
        ];
        for step in steps {
            let outcome = harness.apply(step);
            prop_assert!(outcome.is_ok(), "setup step failed: {:?}", outcome.err());
        }
        for blank_url in blank_navs {
            let outcome = harness.apply(LifecycleOp::CommitNavigation {
                tab_pick: 0,
                url_kind: blank_url,
            });
            prop_assert!(outcome.is_ok(), "blank navigation failed: {:?}", outcome.err());
        }
        let outcome = harness.apply(LifecycleOp::CommitNavigation {
            tab_pick: 0,
            url_kind: final_url,
        });
        prop_assert!(outcome.is_ok(), "final navigation failed: {:?}", outcome.err());

        let expected_zoom = clamp_zoom(raw_zoom);
        let tab = &harness.tabs[0];
        prop_assert_eq!(
            &tab.expected_partition,
            &StoragePartition::Container(container.as_id().to_owned())
        );
        prop_assert_eq!(tab.feature_state.ad_block, AdBlockMode::from_bool(ad_block));
        prop_assert_eq!(
            tab.feature_state.container_isolation,
            ContainerIsolation::from_bool(strict)
        );
        prop_assert_eq!(tab.feature_state.muted, muted);
        prop_assert!((tab.feature_state.zoom_factor - expected_zoom).abs() <= 1e-9);
    }

    #[test]
    fn partition_delete_and_clear_interleavings_never_clear_obliterating_partitions(
        target in arb_container_slot(),
        other in arb_container_slot(),
        kinds in arb_browsing_data_kinds(),
        interleaved_clears in 1usize..=5,
        profile_wide_clear in any::<bool>(),
    ) {
        let mut harness = LifecycleHarness::new();
        let setup_steps = [
            LifecycleOp::CreateTab {
                container: Some(target),
                blank: true,
                foreground: false,
                window: WindowSlot::Primary,
            },
            LifecycleOp::CreateTab {
                container: Some(other),
                blank: false,
                foreground: true,
                window: WindowSlot::Secondary,
            },
            LifecycleOp::BeginDeletePartition { container: target },
        ];
        for step in setup_steps {
            let outcome = harness.apply(step);
            prop_assert!(outcome.is_ok(), "delete setup failed: {:?}", outcome.err());
        }

        for _ in 0..interleaved_clears {
            let clear_target = if profile_wide_clear {
                None
            } else {
                Some(target)
            };
            let outcome = harness.apply(LifecycleOp::ClearPartitionData {
                container: clear_target,
                kinds: kinds.clone(),
                origin: None,
            });
            prop_assert!(outcome.is_ok(), "interleaved clear failed: {:?}", outcome.err());
        }

        let skipped = harness.host.state.lock().skipped_clears.clone();
        prop_assert!(
            skipped.iter().any(|id| id == target.as_id()),
            "expected clear during deletion to skip {}, skipped={skipped:?}",
            target.as_id()
        );
        let finish_outcome = harness.apply(LifecycleOp::FinishDeletePartition { container: target });
        prop_assert!(
            finish_outcome.is_ok(),
            "finish delete failed: {:?}",
            finish_outcome.err()
        );
        prop_assert!(
            harness
                .tabs
                .iter()
                .filter(|tab| !tab.liveness.is_closed())
                .all(|tab| tab.container.as_deref() != Some(target.as_id()))
        );
    }

    #[test]
    fn cross_window_sleep_wake_and_closed_tab_commands_remain_stable(
        container in prop::option::of(arb_container_slot()),
        raw_seconds in arb_raw_seconds(),
        target_window in arb_window_slot(),
        close_immediate in any::<bool>(),
    ) {
        let mut harness = LifecycleHarness::new();
        let pre_wake_steps = [
            LifecycleOp::CreateTab {
                container,
                blank: false,
                foreground: true,
                window: WindowSlot::Primary,
            },
            LifecycleOp::CreateTab {
                container,
                blank: false,
                foreground: false,
                window: WindowSlot::Primary,
            },
            LifecycleOp::SleepTab {
                tab_pick: 1,
                raw_seconds,
                shared_across_windows: true,
                defer_discard: true,
            },
            LifecycleOp::MoveToWindow {
                tab_pick: 1,
                target_window,
            },
        ];
        for step in pre_wake_steps {
            let outcome = harness.apply(step);
            prop_assert!(outcome.is_ok(), "pre-wake step failed: {:?}", outcome.err());
        }
        let retained_pending_sleep = matches!(
            harness.tabs[1].sleep_state,
            SleepState::SleepRequested {
                shared_across_windows: true
            }
        );
        prop_assert!(
            retained_pending_sleep,
            "background sleep request lost after move: {:?}",
            harness.tabs[1].sleep_state
        );
        let commit_sleep = harness.apply(LifecycleOp::SleepTab {
            tab_pick: 1,
            raw_seconds,
            shared_across_windows: true,
            defer_discard: false,
        });
        prop_assert!(commit_sleep.is_ok(), "commit sleep failed: {:?}", commit_sleep.err());
        let retained_shared_sleep = matches!(
            harness.tabs[1].sleep_state,
            SleepState::Sleeping {
                shared_across_windows: true
            }
        );
        prop_assert!(
            retained_shared_sleep,
            "background sleep state lost after discard: {:?}",
            harness.tabs[1].sleep_state
        );
        let wake_outcome = harness.apply(LifecycleOp::WakeTab {
            tab_pick: 1,
            with_pending_switch: true,
        });
        prop_assert!(wake_outcome.is_ok(), "wake failed: {:?}", wake_outcome.err());
        prop_assert_eq!(harness.tabs[1].sleep_state, SleepState::Awake);
        let close_outcome = harness.apply(LifecycleOp::CloseTab {
            tab_pick: 1,
            immediate: close_immediate,
        });
        prop_assert!(close_outcome.is_ok(), "close failed: {:?}", close_outcome.err());
        for stale_op in [
            LifecycleOp::SetMuted {
                tab_pick: 1,
                muted: true,
            },
            LifecycleOp::SetZoom {
                tab_pick: 1,
                raw_zoom: 1.5,
            },
            LifecycleOp::CommitNavigation {
                tab_pick: 1,
                url_kind: UrlKind::HttpsBeta,
            },
            LifecycleOp::SleepTab {
                tab_pick: 1,
                raw_seconds: 60.0,
                shared_across_windows: true,
                defer_discard: false,
            },
            LifecycleOp::WakeTab {
                tab_pick: 1,
                with_pending_switch: true,
            },
            LifecycleOp::MoveToWindow {
                tab_pick: 1,
                target_window: WindowSlot::Tertiary,
            },
            LifecycleOp::CloseTab {
                tab_pick: 1,
                immediate: true,
            },
        ] {
            let outcome = harness.apply(stale_op);
            prop_assert!(outcome.is_ok(), "stale closed-tab op failed: {:?}", outcome.err());
        }
    }
}

#[test]
fn negative_sanity_partition_isolation_violation_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Work),
            blank: true,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("initial container blank tab is valid");

    let key = harness.tabs[0].key.clone();
    harness
        .host
        .state
        .lock()
        .tabs_by_key
        .get_mut(&key)
        .expect("host tab exists")
        .partition = StoragePartition::Default;

    let error = harness
        .check_invariants()
        .expect_err("leaking container tab to Default partition must trip invariant");
    assert!(
        error.contains("partition-isolation"),
        "unexpected error: {error}"
    );
}

#[test]
fn negative_sanity_clear_during_delete_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Banking),
            blank: false,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("create container tab");
    harness
        .apply(LifecycleOp::BeginDeletePartition {
            container: ContainerSlot::Banking,
        })
        .expect("begin delete partition");

    harness
        .host
        .state
        .lock()
        .executed_clears_while_obliterating
        .push(ContainerSlot::Banking.as_id().to_owned());

    let error = harness
        .check_invariants()
        .expect_err("clearing an obliterating partition must trip invariant");
    assert!(
        error.contains("clear-during-delete"),
        "unexpected error: {error}"
    );
}

#[test]
fn negative_sanity_live_tab_referencing_deleted_partition_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Personal),
            blank: false,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("create container tab");

    harness.partitions.insert(
        ContainerSlot::Personal.as_id().to_owned(),
        PartitionLifecycle::Deleted,
    );

    let error = harness
        .check_invariants()
        .expect_err("live tab referencing a deleted partition must trip invariant");
    assert!(
        error.contains("partition-lifecycle"),
        "unexpected error: {error}"
    );
}

#[test]
fn negative_sanity_dropped_pre_commit_feature_state_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Work),
            blank: true,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("create blank container tab");
    harness
        .apply(LifecycleOp::ApplyFeatureState {
            tab_pick: 0,
            ad_block: false,
            container_isolation_strict: true,
            pre_commit_script_frame: true,
        })
        .expect("apply pre-commit feature state");
    harness
        .apply(LifecycleOp::CommitNavigation {
            tab_pick: 0,
            url_kind: UrlKind::HttpsAlpha,
        })
        .expect("commit first navigation");

    harness.tabs[0].feature_state.ad_block = AdBlockMode::Enabled;

    let error = harness
        .check_invariants()
        .expect_err("dropping pre-commit feature state on commit must trip invariant");
    assert!(
        error.contains("pre-commit feature state"),
        "unexpected error: {error}"
    );
}

#[test]
fn negative_sanity_missing_runtime_feature_state_before_commit_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Work),
            blank: true,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("create blank container tab");

    harness.tabs[0].feature_state.runtime_feature_state = RuntimeFeatureAttachment::Missing;

    let error = harness
        .check_invariants()
        .expect_err("missing runtime feature state before commit must trip invariant");
    assert!(
        error.contains("runtime feature state missing"),
        "unexpected error: {error}"
    );
}

#[test]
fn negative_sanity_dropped_background_sleep_on_move_trips_invariant() {
    let mut harness = LifecycleHarness::new();
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Scratch),
            blank: false,
            foreground: true,
            window: WindowSlot::Primary,
        })
        .expect("create foreground tab");
    harness
        .apply(LifecycleOp::CreateTab {
            container: Some(ContainerSlot::Scratch),
            blank: false,
            foreground: false,
            window: WindowSlot::Primary,
        })
        .expect("create background tab");
    harness
        .apply(LifecycleOp::SleepTab {
            tab_pick: 1,
            raw_seconds: 120.0,
            shared_across_windows: true,
            defer_discard: false,
        })
        .expect("sleep background tab");
    harness
        .apply(LifecycleOp::MoveToWindow {
            tab_pick: 1,
            target_window: WindowSlot::Secondary,
        })
        .expect("move sleeping background tab across windows");

    harness.tabs[1].sleep_state = SleepState::Awake;

    let error = harness
        .check_invariants()
        .expect_err("losing background sleep state across window move must trip invariant");
    assert!(
        error.contains("still marked discarded"),
        "unexpected error: {error}"
    );
}
