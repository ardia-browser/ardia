use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, Default)]
pub struct Turns {
    taken: u64,
    newest: Arc<Mutex<u64>>,
}

#[derive(Debug)]
pub struct Turn {
    turn: u64,
    newest: Arc<Mutex<u64>>,
}

impl Turns {
    pub fn take(&mut self) -> Turn {
        self.taken += 1;
        Turn {
            turn: self.taken,
            newest: self.newest.clone(),
        }
    }
}

impl Turn {
    pub fn run(self, work: impl FnOnce()) -> bool {
        let mut newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        if self.turn < *newest {
            return false;
        }
        *newest = self.turn;
        work();
        true
    }
}

pub(crate) fn replace_file(base: &Path, name: &str, data: Option<Vec<u8>>) {
    let file = base.join(name);
    let Some(data) = data else {
        let _ = std::fs::remove_file(file);
        return;
    };
    let _ = std::fs::create_dir_all(base);
    let partial = base.join(format!(".{name}.partial"));
    if std::fs::write(&partial, data).is_ok() && std::fs::rename(&partial, file).is_err() {
        let _ = std::fs::remove_file(&partial);
    }
}

#[cfg(test)]
#[path = "turns/tests.rs"]
mod tests;
