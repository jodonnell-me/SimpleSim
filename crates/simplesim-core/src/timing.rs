//! Stage timings of a run, for measuring where the time goes (`simplesim-bench stages`).
//!
//! Off by default: [`Stage`] guards and [`add`] do nothing (one thread-local check) until
//! [`start`] is called on the same thread. A run meshes, assembles, solves and recovers
//! stresses on one thread, so the timings of one run are collected on the thread that
//! called [`start`]; [`finish`] returns them in the order the stages ended and turns
//! collection off again. Nothing here changes a result.

use std::cell::RefCell;
use std::time::Instant;

thread_local! {
    static TIMES: RefCell<Option<Vec<(&'static str, f64)>>> = const { RefCell::new(None) };
}

/// Starts collecting stage timings on this thread (any earlier ones are dropped).
pub fn start() {
    TIMES.with(|t| *t.borrow_mut() = Some(Vec::new()));
}

/// Stops collecting and returns the stage timings collected on this thread since
/// [`start`]: `(stage name, seconds)` in the order the stages ended. A name seen more
/// than once is summed into its first entry. Empty when collection was off.
pub fn finish() -> Vec<(&'static str, f64)> {
    let raw = TIMES.with(|t| t.borrow_mut().take()).unwrap_or_default();
    let mut out: Vec<(&'static str, f64)> = Vec::new();
    for (name, s) in raw {
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 += s,
            None => out.push((name, s)),
        }
    }
    out
}

/// Whether timings are being collected on this thread.
pub fn is_on() -> bool {
    TIMES.with(|t| t.borrow().is_some())
}

/// Adds `seconds` to the stage `name` (when collecting).
pub fn add(name: &'static str, seconds: f64) {
    TIMES.with(|t| {
        if let Some(list) = t.borrow_mut().as_mut() {
            list.push((name, seconds));
        }
    });
}

/// Times a stage from its creation until it is dropped (or [`Stage::end`]), when
/// collecting; otherwise does nothing.
#[must_use = "a stage is timed until it is dropped"]
pub struct Stage {
    name: &'static str,
    started: Option<Instant>,
}

impl Stage {
    /// Starts timing the stage `name`.
    pub fn begin(name: &'static str) -> Self {
        Self {
            name,
            started: is_on().then(Instant::now),
        }
    }

    /// Ends the stage now (the same as dropping it).
    pub fn end(self) {}
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(t0) = self.started.take() {
            add(self.name, t0.elapsed().as_secs_f64());
        }
    }
}

/// Runs `f` as the stage `name`.
pub fn time<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
    let _stage = Stage::begin(name);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_collected_unless_started() {
        let _ = finish();
        add("a", 1.0);
        time("b", || ());
        assert!(!is_on());
        assert!(finish().is_empty());
    }

    #[test]
    fn stages_are_listed_in_order_and_repeats_are_summed() {
        start();
        add("mesh", 1.0);
        add("solve", 2.0);
        add("mesh", 0.5);
        let x = time("recover", || 7);
        assert_eq!(x, 7);
        Stage::begin("draw").end();
        let t = finish();
        let names: Vec<&str> = t.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["mesh", "solve", "recover", "draw"]);
        assert_eq!(t[0].1, 1.5);
        assert_eq!(t[1].1, 2.0);
        assert!(t[2].1 >= 0.0 && t[3].1 >= 0.0);
        assert!(!is_on());
        assert!(finish().is_empty());
    }
}
