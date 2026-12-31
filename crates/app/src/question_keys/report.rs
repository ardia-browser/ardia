use std::cell::RefCell;
use std::collections::HashSet;

use serde_json::{Map, Value};
use telemetry::wire::Level;

const MESSAGE: &str = "Checks disagree: a key press reached a window behind an open question";
const RETURN: u16 = 36;
const ESCAPE: u16 = 53;
const KEYPAD_ENTER: u16 = 76;

#[derive(Clone, Copy)]
pub(crate) struct KeyBehindQuestion {
    pub(crate) question: isize,
    pub(crate) window_kind: &'static str,
    pub(crate) key_code: u16,
    pub(crate) app_active: bool,
}

#[derive(Default)]
pub(crate) struct Reported(RefCell<HashSet<isize>>);

impl Reported {
    pub(crate) fn report(&self, press: KeyBehindQuestion) {
        if !self.0.borrow_mut().insert(press.question) {
            return;
        }
        let Some(client) = telemetry::client() else {
            return;
        };
        let key = match press.key_code {
            RETURN | KEYPAD_ENTER => "return",
            ESCAPE => "escape",
            _ => "other",
        };
        let attributes = Map::from_iter([
            ("window_kind".to_owned(), Value::from(press.window_kind)),
            ("key".to_owned(), Value::from(key)),
            ("app_active".to_owned(), Value::from(press.app_active)),
        ]);
        client.log(
            Level::Warn,
            MESSAGE,
            &attributes,
            crate::counted::token().as_ref(),
        );
    }
}
