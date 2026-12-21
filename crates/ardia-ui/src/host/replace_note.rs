pub const REPLACE_NOTE_MS: i64 = 2200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceNote {
    pub text: String,
    pub error: bool,
    pub at_ms: i64,
}

impl ReplaceNote {
    pub fn of(field: bool, count: u32, all: bool, at_ms: i64) -> Option<ReplaceNote> {
        if !field {
            return Some(ReplaceNote {
                text: "Not in a text field".to_owned(),
                error: true,
                at_ms,
            });
        }
        if !all && count > 0 {
            return None;
        }
        Some(ReplaceNote {
            text: if count > 0 {
                format!("{count} replaced")
            } else {
                "No matches".to_owned()
            },
            error: count == 0,
            at_ms,
        })
    }

    pub fn shown_at(&self, now_ms: i64) -> bool {
        now_ms >= self.at_ms && now_ms - self.at_ms < REPLACE_NOTE_MS
    }
}
