use serde_json::{Map, Value};

use super::kinds::Category;

pub const ROWS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlatformFocus {
    pub key: bool,
    pub main: bool,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presenting {
    pub display_link_attached: bool,
    pub drawables_parked: bool,
    pub pending_presents: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppFocus {
    pub gpui_active: bool,
    pub ardia_focused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub platform: PlatformFocus,
    pub presenting: Presenting,
    pub focus: AppFocus,
    pub queued_keys: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frames {
    pub count: u64,
    pub last_ns: u64,
}

#[derive(Clone, Copy, Debug)]
struct Row {
    window: u64,
    category: Category,
    health: Health,
    frames: Frames,
}

pub struct Table {
    rows: [Option<Row>; ROWS],
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

impl Table {
    pub const fn new() -> Self {
        Self { rows: [None; ROWS] }
    }

    pub fn opened(&mut self, window: u64, category: Category) {
        let row = Row {
            window,
            category,
            health: Health::default(),
            frames: Frames::default(),
        };
        if let Some(slot) = self.slot(window) {
            *slot = Some(row);
        } else if let Some(slot) = self.rows.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(row);
        }
    }

    pub fn closed(&mut self, window: u64) {
        if let Some(slot) = self.slot(window) {
            *slot = None;
        }
    }

    pub fn update(&mut self, window: u64, change: impl FnOnce(&mut Health)) -> bool {
        match self.slot(window).and_then(Option::as_mut) {
            Some(row) => {
                change(&mut row.health);
                true
            }
            None => false,
        }
    }

    pub fn set_focused(&mut self, focused: Option<u64>) {
        for row in self.rows.iter_mut().flatten() {
            row.health.focus.ardia_focused = Some(row.window) == focused;
        }
    }

    pub fn presented(&mut self, window: u64, at_ns: u64) {
        if let Some(row) = self.slot(window).and_then(Option::as_mut) {
            row.frames.count = row.frames.count.saturating_add(1);
            row.frames.last_ns = at_ns;
        }
    }

    pub fn category(&self, window: u64) -> Option<Category> {
        self.rows
            .iter()
            .flatten()
            .find(|row| row.window == window)
            .map(|row| row.category)
    }

    pub fn snapshot(&self, window: u64, now_ns: u64) -> Option<Map<String, Value>> {
        self.rows
            .iter()
            .flatten()
            .find(|row| row.window == window)
            .map(|row| describe(row, now_ns))
    }

    pub fn all(&self, now_ns: u64) -> Vec<Map<String, Value>> {
        let mut rows: Vec<&Row> = self.rows.iter().flatten().collect();
        rows.sort_by_key(|row| {
            Category::ALL
                .iter()
                .position(|category| *category == row.category)
        });
        rows.into_iter().map(|row| describe(row, now_ns)).collect()
    }

    fn slot(&mut self, window: u64) -> Option<&mut Option<Row>> {
        self.rows
            .iter_mut()
            .find(|slot| slot.is_some_and(|row| row.window == window))
    }
}

fn describe(row: &Row, now_ns: u64) -> Map<String, Value> {
    let Health {
        platform,
        presenting,
        focus,
        queued_keys,
    } = row.health;
    let drawn = row.frames.count > 0;
    let last_frame_age_ms = drawn.then(|| now_ns.saturating_sub(row.frames.last_ns) / 1_000_000);
    Map::from_iter([
        ("category".into(), row.category.name().into()),
        ("platform_key".into(), platform.key.into()),
        ("platform_main".into(), platform.main.into()),
        ("gpui_active".into(), focus.gpui_active.into()),
        ("ardia_focused".into(), focus.ardia_focused.into()),
        ("visible".into(), platform.visible.into()),
        (
            "display_link_attached".into(),
            presenting.display_link_attached.into(),
        ),
        (
            "drawables_parked".into(),
            presenting.drawables_parked.into(),
        ),
        (
            "pending_presents".into(),
            presenting.pending_presents.into(),
        ),
        ("first_frame_drawn".into(), drawn.into()),
        ("frame_count".into(), row.frames.count.into()),
        ("last_frame_age_ms".into(), last_frame_age_ms.into()),
        ("queued_keys".into(), queued_keys.into()),
    ])
}
