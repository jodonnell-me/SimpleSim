//! Autosave and crash recovery.
//!
//! While a project has unsaved changes, a recovery copy is written to the SimpleSim
//! settings folder (`recovery/<project name>-<hash>.ssim`) every two minutes and after a
//! run finishes. It is never written over the user's own file. A clean close removes the
//! copy. After a crash the copy is still there, and the next start offers to restore it.
//!
//! The writing uses the same crash-safe save as the project file. There is no change to
//! the project file format. All timing is passed in by the caller, so the tests do not
//! need to wait.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use simplesim_core::Project;
use simplesim_core::file;

use crate::document::Document;

/// How often a project with unsaved changes is autosaved.
pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(120);

/// Test-only override of the autosave interval, in seconds (for example `1` or `0.5`).
/// When it is not set, or is not a number above zero, the interval is two minutes.
pub const INTERVAL_ENV: &str = "SIMPLESIM_AUTOSAVE_SECONDS";

/// The autosave interval: [`AUTOSAVE_INTERVAL`], unless [`INTERVAL_ENV`] sets another one.
pub fn configured_interval() -> Duration {
    interval_from(std::env::var(INTERVAL_ENV).ok().as_deref())
}

/// The interval for the text of [`INTERVAL_ENV`] (`None` when it is not set).
fn interval_from(text: Option<&str>) -> Duration {
    text.and_then(|t| t.trim().parse::<f64>().ok())
        .filter(|secs| secs.is_finite() && *secs > 0.0 && *secs <= 86_400.0)
        .map(Duration::from_secs_f64)
        .unwrap_or(AUTOSAVE_INTERVAL)
}

/// Name of the recovery folder inside the settings folder.
const FOLDER: &str = "recovery";

/// The settings folder of SimpleSim, if this computer has one.
pub fn settings_dir() -> Option<PathBuf> {
    crate::user_materials::default_path().and_then(|file| file.parent().map(Path::to_path_buf))
}

/// The folder that holds the recovery copies, if this computer has a settings folder.
pub fn default_dir() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join(FOLDER))
}

/// A stable 64-bit hash of `text` (FNV-1a). The same text gives the same hash on every
/// run, so one project always uses one recovery file.
fn hash64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The file name of a recovery copy: the project name (made safe for a file name), a
/// dash and a hash of `key` (the project's file, or a number for an untitled project).
pub fn recovery_file_name(project_name: &str, key: &str) -> String {
    let safe: String = project_name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let safe = safe.trim().trim_matches('.').to_string();
    let safe = if safe.is_empty() {
        "Untitled".to_string()
    } else {
        safe
    };
    format!("{safe}-{:016x}.ssim", hash64(key))
}

/// `Name-<hash>.ssim` as `Name-<hash>-<number>.ssim`.
fn numbered(base: &str, number: u32) -> String {
    let stem = base.strip_suffix(".ssim").unwrap_or(base);
    format!("{stem}-{number}.ssim")
}

/// The project name part of a recovery file name (the name without the hash).
fn name_from_file(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match stem.rsplit_once('-') {
        Some((name, hash)) if hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) => {
            name.to_string()
        }
        _ => stem,
    }
}

/// Plain-English age: "a moment ago", "5 minutes ago", "2 hours ago", "3 days ago".
pub fn age_text(saved_at: SystemTime, now: SystemTime) -> String {
    let secs = now
        .duration_since(saved_at)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match secs {
        0..=59 => "a moment ago".to_string(),
        60..=3599 => plural(secs / 60, "minute"),
        3600..=86_399 => plural(secs / 3600, "hour"),
        _ => plural(secs / 86_400, "day"),
    }
}

/// Writes recovery copies of the open project and removes them again.
#[derive(Debug)]
pub struct Recovery {
    /// The recovery folder. `None` turns autosave off (no settings folder, or tests).
    dir: Option<PathBuf>,
    /// Names an untitled project, so its copy has its own file.
    token: String,
    interval: Duration,
    /// When the project last became changed, or was last autosaved.
    timer_start: Option<Instant>,
    /// Write at the next check, whatever the time (a run has finished).
    force: bool,
    /// The recovery file this session wrote (or took over), if any.
    written: Option<PathBuf>,
    /// When the last recovery copy was written, for the status bar.
    last_saved: Option<Instant>,
}

impl Recovery {
    /// Autosave into `dir`, every `interval`.
    pub fn new(dir: Option<PathBuf>, interval: Duration) -> Self {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Self {
            dir,
            token: format!("untitled-{}-{nanos}", std::process::id()),
            interval,
            timer_start: None,
            force: false,
            written: None,
            last_saved: None,
        }
    }

    /// Autosave in the settings folder every two minutes (see [`INTERVAL_ENV`]).
    pub fn at_default_location() -> Self {
        Self::new(default_dir(), configured_interval())
    }

    /// No autosave at all.
    pub fn disabled() -> Self {
        Self::new(None, AUTOSAVE_INTERVAL)
    }

    /// How long a changed project waits before it is autosaved.
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// The recovery file this session wrote, if any.
    pub fn written_path(&self) -> Option<&Path> {
        self.written.as_deref()
    }

    /// Asks for a recovery copy at the next check (used after a run finishes).
    pub fn request_write(&mut self) {
        self.force = true;
    }

    /// Takes over a recovery file that was just restored: it stays on disk until a newer
    /// copy replaces it, so a second crash does not lose the work.
    pub fn adopt(&mut self, path: PathBuf) {
        self.written = Some(path);
        self.force = true;
    }

    /// Called often (once per frame). Writes a recovery copy if `doc` has unsaved changes
    /// and the interval has passed; removes the copy once `doc` has none. Returns `true`
    /// when a copy was written. Errors are plain English; the next check tries again.
    pub fn check(&mut self, doc: &Document, now: Instant) -> Result<bool, String> {
        if self.dir.is_none() {
            return Ok(false);
        }
        if !doc.is_modified() {
            self.timer_start = None;
            self.force = false;
            self.last_saved = None;
            self.remove_written();
            return Ok(false);
        }
        let start = *self.timer_start.get_or_insert(now);
        let due = now.saturating_duration_since(start) >= self.interval;
        if !(due || self.force) {
            return Ok(false);
        }
        let result = self.write(doc, now).map(|()| true);
        if result.is_err() {
            // Try again at the next interval, not at every check.
            self.timer_start = Some(now);
            self.force = false;
        }
        result
    }

    /// Writes the recovery copy now.
    fn write(&mut self, doc: &Document, now: Instant) -> Result<(), String> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        let key = match doc.path() {
            Some(path) => path.to_string_lossy().into_owned(),
            None => self.token.clone(),
        };
        let base = recovery_file_name(&doc.project().name, &key);
        // A copy this session did not write is still waiting for an answer from a crash
        // (Restore, Discard or Later). Never write over it: use a numbered name.
        let mut path = dir.join(&base);
        let mut number = 2;
        while path.exists() && self.written.as_deref() != Some(path.as_path()) {
            path = dir.join(numbered(&base, number));
            number += 1;
        }
        fs::create_dir_all(&dir).map_err(|e| {
            format!(
                "Could not autosave: the folder '{}' could not be made ({e}).",
                dir.display()
            )
        })?;
        file::save(doc.project(), &path).map_err(|e| format!("Could not autosave. {e}"))?;
        if let Some(old) = self.written.take()
            && old != path
        {
            let _ = fs::remove_file(old);
        }
        self.written = Some(path);
        self.timer_start = Some(now);
        self.force = false;
        self.last_saved = Some(now);
        Ok(())
    }

    /// Removes the recovery copy this session wrote. Called on a clean close, and when the
    /// project has no unsaved changes any more.
    pub fn close(&mut self) {
        self.remove_written();
    }

    fn remove_written(&mut self) {
        if let Some(path) = self.written.take() {
            let _ = fs::remove_file(path);
        }
    }

    /// The note for the status bar ("Autosaved just now"), or `None` when nothing was
    /// autosaved since the last save. The clock time is not shown, because the standard
    /// library has no local time; the age is always correct.
    pub fn status_text(&self, now: Instant) -> Option<String> {
        let saved = self.last_saved?;
        let minutes = now.saturating_duration_since(saved).as_secs() / 60;
        Some(match minutes {
            0 => "Autosaved just now".to_string(),
            1 => "Autosaved 1 minute ago".to_string(),
            n => format!("Autosaved {n} minutes ago"),
        })
    }
}

/// A recovery copy found on disk at start.
#[derive(Debug)]
pub struct Found {
    /// The recovery file.
    pub path: PathBuf,
    /// The project name, from the file name.
    pub name: String,
    /// When the copy was written.
    pub saved_at: Option<SystemTime>,
    /// The project, or a plain-English reason why the file cannot be used.
    pub project: Result<Box<Project>, String>,
}

impl Found {
    /// The question shown to the user, in plain English.
    pub fn question(&self, now: SystemTime) -> String {
        let when = self
            .saved_at
            .map(|t| age_text(t, now))
            .unwrap_or_else(|| "earlier".to_string());
        match &self.project {
            Ok(_) => format!(
                "SimpleSim closed unexpectedly. Restore your work on \"{}\" from {when}?",
                self.name
            ),
            Err(reason) => format!(
                "SimpleSim closed unexpectedly, but the saved copy of \"{}\" from {when} \
                 cannot be used. {reason}",
                self.name
            ),
        }
    }
}

/// How old a leftover temporary file must be before the start deletes it. A younger one may
/// belong to another SimpleSim that is writing right now.
pub const LEFTOVER_MIN_AGE: Duration = Duration::from_secs(600);

/// True for the temporary file of a crash-safe save (`.<name>.tmp-<process id>`, see
/// `simplesim_core::file::save`). If the program is killed in the middle of an autosave,
/// this half-written file stays next to the recovery copy. It is never a recovery copy:
/// [`find`] skips it, and [`remove_leftovers`] deletes it once it is old enough.
pub fn is_leftover_temp(path: &Path) -> bool {
    path.file_name()
        .map(|n| n.to_string_lossy())
        .is_some_and(|n| n.starts_with('.') && n.contains(".tmp-"))
}

/// Deletes leftover temporary files in `dir` that are at least `min_age` old. Returns how
/// many were deleted. Errors are ignored: a file that stays is skipped by [`find`] anyway.
pub fn remove_leftovers(dir: &Path, min_age: Duration, now: SystemTime) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_leftover_temp(p))
        .filter(|p| {
            let modified = fs::metadata(p).and_then(|m| m.modified()).ok();
            modified.is_none_or(|m| now.duration_since(m).unwrap_or_default() >= min_age)
        })
        .filter(|p| fs::remove_file(p).is_ok())
        .count()
}

/// Lists the recovery copies in `dir`, newest first. Files that cannot be read are listed
/// with the reason, so the user can discard them. A missing folder gives an empty list.
pub fn find(dir: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Found> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| !is_leftover_temp(p))
        .filter(|p| p.extension().is_some_and(|x| x == "ssim"))
        .map(|path| {
            let saved_at = fs::metadata(&path).and_then(|m| m.modified()).ok();
            let project = file::open(&path).map(Box::new).map_err(|e| e.to_string());
            // The project's own name reads better than the file name, where "(" and ")"
            // were replaced by "_".
            let name = match &project {
                Ok(p) if !p.name.trim().is_empty() => p.name.clone(),
                _ => name_from_file(&path),
            };
            Found {
                name,
                path,
                saved_at,
                project,
            }
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.saved_at));
    found
}

/// Lists the recovery copies in the settings folder.
pub fn find_default() -> Vec<Found> {
    default_dir()
        .map(|dir| {
            remove_leftovers(&dir, LEFTOVER_MIN_AGE, SystemTime::now());
            find(&dir)
        })
        .unwrap_or_default()
}

/// Deletes a recovery file the user chose to discard. A file that is already gone is fine.
pub fn discard(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!(
            "Could not delete the saved copy '{}'. {e}",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Command;

    /// A fresh, empty folder for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("simplesim-recovery-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn changed_doc() -> Document {
        let mut doc = Document::new();
        doc.apply(Command::SetProjectName {
            name: "Bracket test".into(),
        })
        .unwrap();
        doc
    }

    fn files_in(dir: &Path) -> usize {
        fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
    }

    #[test]
    fn a_leftover_temporary_file_is_not_offered_and_is_cleaned_up() {
        let dir = test_dir("leftover");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(120));
        let doc = changed_doc();
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        // A kill in the middle of an autosave leaves this next to the real copy, even
        // with a name that ends in ".ssim"-like text.
        let name = recovery_file_name("Bracket test", "x");
        let half = dir.join(format!(".{name}.tmp-4242"));
        fs::write(&half, b"PK half written").unwrap();
        assert!(is_leftover_temp(&half));
        assert!(!is_leftover_temp(rec.written_path().unwrap()));
        let found = find(&dir);
        assert_eq!(found.len(), 1, "only the real copy is offered");
        assert!(found[0].project.is_ok());
        // A young one may belong to another running SimpleSim: kept, still not offered.
        assert_eq!(
            remove_leftovers(&dir, Duration::from_secs(600), SystemTime::now()),
            0
        );
        assert!(half.exists());
        // An old one is deleted; the real copy stays.
        let later = SystemTime::now() + Duration::from_secs(1200);
        assert_eq!(remove_leftovers(&dir, Duration::from_secs(600), later), 1);
        assert!(!half.exists());
        assert_eq!(find(&dir).len(), 1);
        rec.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_project_autosaves_after_the_interval() {
        let dir = test_dir("interval");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(120));
        let doc = changed_doc();
        let t0 = Instant::now();
        assert!(
            !rec.check(&doc, t0).unwrap(),
            "the timer starts at the first change"
        );
        assert!(!rec.check(&doc, t0 + Duration::from_secs(119)).unwrap());
        assert_eq!(files_in(&dir), 0);
        assert!(rec.check(&doc, t0 + Duration::from_secs(121)).unwrap());
        assert_eq!(files_in(&dir), 1);
        // The next copy waits another interval.
        assert!(!rec.check(&doc, t0 + Duration::from_secs(150)).unwrap());
        assert!(rec.check(&doc, t0 + Duration::from_secs(250)).unwrap());
        assert_eq!(files_in(&dir), 1, "the same file is rewritten");
        rec.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_without_changes_is_never_autosaved() {
        let dir = test_dir("clean");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(120));
        let doc = Document::new();
        let t0 = Instant::now();
        assert!(!rec.check(&doc, t0).unwrap());
        assert!(!rec.check(&doc, t0 + Duration::from_secs(600)).unwrap());
        rec.request_write();
        assert!(!rec.check(&doc, t0 + Duration::from_secs(601)).unwrap());
        assert!(!dir.exists());
    }

    #[test]
    fn a_finished_run_asks_for_a_copy_at_once() {
        let dir = test_dir("run");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(120));
        let doc = changed_doc();
        let t0 = Instant::now();
        rec.request_write();
        assert!(rec.check(&doc, t0).unwrap());
        assert_eq!(files_in(&dir), 1);
        rec.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_recovery_file_opens_and_equals_the_session_project() {
        let dir = test_dir("equal");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let doc = changed_doc();
        let t0 = Instant::now();
        rec.request_write();
        assert!(rec.check(&doc, t0).unwrap());
        let path = rec.written_path().unwrap().to_path_buf();
        assert_eq!(file::open(&path).unwrap(), *doc.project());
        assert_eq!(path.parent().unwrap(), dir);
        rec.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_users_own_file_is_never_written() {
        let dir = test_dir("own");
        let own = std::env::temp_dir().join(format!(
            "simplesim-recovery-{}-own.ssim",
            std::process::id()
        ));
        let mut doc = Document::new();
        doc.save_to(&own).unwrap();
        let saved_bytes = fs::read(&own).unwrap();
        doc.apply(Command::SetProjectName {
            name: "Edited".into(),
        })
        .unwrap();
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(fs::read(&own).unwrap(), saved_bytes);
        rec.close();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(&own);
    }

    #[test]
    fn saving_or_closing_cleanly_removes_the_copy() {
        let dir = test_dir("clean-close");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let mut doc = changed_doc();
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(files_in(&dir), 1);

        // Saving makes the project clean: the copy goes at the next check.
        let own = std::env::temp_dir().join(format!(
            "simplesim-recovery-{}-saved.ssim",
            std::process::id()
        ));
        doc.save_to(&own).unwrap();
        assert!(!rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(files_in(&dir), 0);
        assert!(rec.status_text(Instant::now()).is_none());

        // "Don't save" and close: `close` removes the copy of a changed project.
        let doc = changed_doc();
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(files_in(&dir), 1);
        rec.close();
        assert_eq!(files_in(&dir), 0);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(&own);
    }

    #[test]
    fn a_crash_leaves_a_copy_that_the_next_start_finds() {
        let dir = test_dir("crash");
        {
            let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
            let doc = changed_doc();
            rec.request_write();
            assert!(rec.check(&doc, Instant::now()).unwrap());
            // The session is dropped without `close`, as in a crash.
        }
        let found = find(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Bracket test");
        let project = found[0].project.as_ref().unwrap();
        assert_eq!(project.name, "Bracket test");
        let question = found[0].question(SystemTime::now());
        assert!(
            question.starts_with("SimpleSim closed unexpectedly. Restore your work"),
            "{question}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_interval_is_two_minutes_unless_a_test_sets_it() {
        assert_eq!(interval_from(None), AUTOSAVE_INTERVAL);
        assert_eq!(interval_from(Some("abc")), AUTOSAVE_INTERVAL);
        assert_eq!(interval_from(Some("0")), AUTOSAVE_INTERVAL);
        assert_eq!(interval_from(Some("-3")), AUTOSAVE_INTERVAL);
        assert_eq!(interval_from(Some("NaN")), AUTOSAVE_INTERVAL);
        assert_eq!(interval_from(Some("0.5")), Duration::from_millis(500));
        assert_eq!(interval_from(Some(" 2 ")), Duration::from_secs(2));
    }

    #[test]
    fn a_new_copy_never_overwrites_a_copy_that_waits_for_an_answer() {
        let dir = test_dir("no-overwrite");
        fs::create_dir_all(&dir).unwrap();
        // The same saved project (same file) in two sessions has the same copy name.
        let file = dir.join("My part.ssim");
        // Same project name (so the same copy name), different content.
        let edited = |study: &str| {
            let mut doc = Document::new();
            doc.save_to(&file).unwrap();
            doc.apply(Command::NewStudy {
                name: study.into(),
                dimension: simplesim_core::Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
            doc
        };
        let copies = dir.join("copies");
        // A crash leaves a copy.
        {
            let mut rec = Recovery::new(Some(copies.clone()), Duration::from_secs(1));
            rec.request_write();
            assert!(rec.check(&edited("Crashed study"), Instant::now()).unwrap());
        }
        let old = find(&copies);
        assert_eq!(old.len(), 1);
        let old_bytes = fs::read(&old[0].path).unwrap();
        // The next session opens the same file and edits it; the old copy is unanswered.
        let mut rec = Recovery::new(Some(copies.clone()), Duration::from_secs(1));
        let doc = edited("New study");
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(
            fs::read(&old[0].path).unwrap(),
            old_bytes,
            "old copy intact"
        );
        assert_eq!(find(&copies).len(), 2);
        // Further autosaves replace only the new copy.
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        assert_eq!(find(&copies).len(), 2);
        // Discarding the old copy leaves the new one; a clean close removes the new one.
        discard(&old[0].path).unwrap();
        assert_eq!(find(&copies).len(), 1);
        rec.close();
        assert_eq!(find(&copies).len(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_question_uses_the_project_name_with_brackets_intact() {
        let dir = test_dir("brackets");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let mut doc = Document::new();
        doc.apply(Command::SetProjectName {
            name: "Plate with a hole (flat)".into(),
        })
        .unwrap();
        rec.request_write();
        assert!(rec.check(&doc, Instant::now()).unwrap());
        let found = find(&dir);
        assert_eq!(found[0].name, "Plate with a hole (flat)");
        assert!(found[0].question(SystemTime::now()).contains("(flat)"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_copy_is_reported_in_plain_english_and_can_be_discarded() {
        let dir = test_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        let bad = dir.join(recovery_file_name("Broken", "key"));
        fs::write(&bad, b"this is not a project").unwrap();
        let found = find(&dir);
        assert_eq!(found.len(), 1);
        let reason = found[0].project.as_ref().unwrap_err();
        assert!(!reason.is_empty());
        assert!(
            found[0]
                .question(SystemTime::now())
                .contains("cannot be used")
        );
        discard(&found[0].path).unwrap();
        assert!(find(&dir).is_empty());
        // Discarding a file that is already gone is fine.
        discard(&bad).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_has_no_copies() {
        assert!(find(&test_dir("missing")).is_empty());
    }

    #[test]
    fn untitled_projects_have_their_own_copy() {
        let dir = test_dir("untitled");
        let mut a = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let mut b = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let doc = changed_doc();
        a.request_write();
        b.request_write();
        a.check(&doc, Instant::now()).unwrap();
        b.check(&doc, Instant::now()).unwrap();
        assert_eq!(files_in(&dir), 2);
        a.close();
        b.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_names_are_safe_and_stable() {
        let name = recovery_file_name("a/b:c*", "key");
        assert!(name.starts_with("a_b_c_-"), "{name}");
        assert!(name.ends_with(".ssim"));
        assert_eq!(name, recovery_file_name("a/b:c*", "key"));
        assert_ne!(name, recovery_file_name("a/b:c*", "other"));
        assert!(recovery_file_name("", "k").starts_with("Untitled-"));
        assert_eq!(name_from_file(Path::new(&name)), "a_b_c_");
    }

    #[test]
    fn ages_are_plain_english() {
        let now = SystemTime::now();
        let ago = |s: u64| now - Duration::from_secs(s);
        assert_eq!(age_text(ago(5), now), "a moment ago");
        assert_eq!(age_text(ago(60), now), "1 minute ago");
        assert_eq!(age_text(ago(5 * 60), now), "5 minutes ago");
        assert_eq!(age_text(ago(2 * 3600), now), "2 hours ago");
        assert_eq!(age_text(ago(3 * 86_400), now), "3 days ago");
    }

    #[test]
    fn the_status_text_follows_the_last_copy() {
        let dir = test_dir("status");
        let mut rec = Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        let doc = changed_doc();
        let t0 = Instant::now();
        assert!(rec.status_text(t0).is_none());
        rec.request_write();
        rec.check(&doc, t0).unwrap();
        assert_eq!(rec.status_text(t0).unwrap(), "Autosaved just now");
        assert_eq!(
            rec.status_text(t0 + Duration::from_secs(190)).unwrap(),
            "Autosaved 3 minutes ago"
        );
        rec.close();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_waits_for_the_next_interval() {
        // The "folder" is under a file, so it can never be made.
        let blocker =
            std::env::temp_dir().join(format!("simplesim-recovery-{}-blocker", std::process::id()));
        fs::write(&blocker, b"x").unwrap();
        let mut rec = Recovery::new(Some(blocker.join("recovery")), Duration::from_secs(120));
        let doc = changed_doc();
        let t0 = Instant::now();
        rec.request_write();
        let message = rec.check(&doc, t0).unwrap_err();
        assert!(message.starts_with("Could not autosave"), "{message}");
        // Not again at the next checks, only after the interval.
        assert!(!rec.check(&doc, t0 + Duration::from_millis(16)).unwrap());
        assert!(!rec.check(&doc, t0 + Duration::from_secs(119)).unwrap());
        assert!(rec.check(&doc, t0 + Duration::from_secs(121)).is_err());
        // A failed run-finished request does not retry at every check either.
        rec.request_write();
        let t1 = t0 + Duration::from_secs(200);
        assert!(rec.check(&doc, t1).is_err());
        assert!(!rec.check(&doc, t1 + Duration::from_secs(1)).unwrap());
        let _ = fs::remove_file(&blocker);
    }

    #[test]
    fn a_disabled_recovery_does_nothing() {
        let mut rec = Recovery::disabled();
        rec.request_write();
        assert!(!rec.check(&changed_doc(), Instant::now()).unwrap());
    }
}
