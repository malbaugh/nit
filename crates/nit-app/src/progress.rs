//! Work done in steps, told as it goes: the page's loader shows each one under way, and what came
//! of the ones done.

use std::time::Instant;

use serde_json::{json, Value};

/// Who is told of the steps.
pub type Say = dyn Fn(Value) + Send + Sync;

/// For work nobody follows.
pub fn unsaid(_: Value) {}

/// One step: `start` with what is being done, then `done` with what came of it and how long it
/// took. Steps may overlap. One that fails is left as it is: the failure is the last thing said.
pub struct Step<'a> {
    say: &'a Say,
    label: String,
    started: Instant,
}

impl<'a> Step<'a> {
    pub fn start(say: &'a Say, label: impl Into<String>) -> Self {
        let label = label.into();
        say(json!({"start": label}));
        Self {
            say,
            label,
            started: Instant::now(),
        }
    }

    pub fn done(self, detail: &str) {
        let ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        (self.say)(json!({"done": self.label, "detail": detail, "ms": ms}));
    }
}
