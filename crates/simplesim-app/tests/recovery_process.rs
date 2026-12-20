//! Autosave and crash recovery, checked with real processes (issue #248).
//!
//! The test program starts itself again as a child process that runs the real app
//! (`SimpleSimApp`, no window) with the same start-up, autosave and close code as the
//! window. The parent makes the child "crash" by killing it (`Child::kill`: SIGKILL on
//! Linux, TerminateProcess on Windows), then looks at the recovery folder and starts a
//! second child that answers the restore question. Both children use a temporary
//! settings folder (`SIMPLESIM_SETTINGS_DIR`) and a short autosave interval
//! (`SIMPLESIM_AUTOSAVE_SECONDS`); both are for tests only. This runs on Windows and Linux.
//!
//! The window itself is not opened here (CI machines have no screen). The hand-check list
//! in `docs/RECOVERY_CHECKS.md` covers the real window.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use simplesim_app::app::SimpleSimApp;
use simplesim_app::settings::UiSettings;
use simplesim_core::{Command, Project, file};

const MODE: &str = "SIMPLESIM_RECOVERY_CHILD";
const PROJECT: &str = "SIMPLESIM_RECOVERY_PROJECT";
const OUT: &str = "SIMPLESIM_RECOVERY_OUT";
const ACTION: &str = "SIMPLESIM_RECOVERY_ACTION";
const EDITED_NAME: &str = "Edited by test";

// ---------------------------------------------------------------- the child program

/// The child. Without `SIMPLESIM_RECOVERY_CHILD` this test does nothing.
#[test]
fn child_program() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let ctx = egui::Context::default();
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.start_recovery();
    if mode == "startup" {
        child_startup(&mut app, &ctx);
        return;
    }
    if let Ok(project) = std::env::var(PROJECT) {
        app.open_path(Path::new(&project));
        assert_eq!(app.doc.path(), Some(Path::new(&project)));
    }
    if mode != "idle" {
        app.doc
            .apply(Command::SetProjectName {
                name: EDITED_NAME.into(),
            })
            .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    let frame = |app: &mut SimpleSimApp| {
        app.autosave(&ctx);
        std::thread::sleep(Duration::from_millis(20));
    };
    if mode == "idle" {
        // Five intervals with nothing changed.
        let end = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < end {
            frame(&mut app);
        }
        say("DONE");
    } else {
        while app.recovery.written_path().is_none() {
            assert!(Instant::now() < deadline, "no recovery copy was written");
            frame(&mut app);
        }
        say("READY");
        match mode.as_str() {
            "edit" => {} // wait to be killed
            "edit-close" => {
                let path = app.recovery.written_path().unwrap().to_path_buf();
                assert!(path.exists(), "the copy exists before the close");
                eframe::App::on_exit(&mut app);
                say("CLOSED");
                return;
            }
            "edit-save" => {
                if app.doc.path().is_none() {
                    let out = std::env::var(OUT).unwrap();
                    assert!(app.save_to(Path::new(&out)));
                } else {
                    assert!(app.doc.save().unwrap());
                }
                frame(&mut app);
                say("SAVED");
            }
            other => panic!("unknown mode {other}"),
        }
    }
    // Keep running like an open window until the parent kills this process.
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        frame(&mut app);
    }
}

/// The second start after a crash: how many copies are offered, and what the user answers.
fn child_startup(app: &mut SimpleSimApp, ctx: &egui::Context) {
    say(&format!("FOUND {}", app.recovered.len()));
    let action = std::env::var(ACTION).unwrap();
    match action.as_str() {
        "restore" => {
            app.restore_recovered(0);
            assert!(app.doc.is_modified(), "a restored project needs saving");
            assert!(app.doc.path().is_none(), "the user's file is not reused");
            let out = std::env::var(OUT).unwrap();
            let json = serde_json::to_string(app.doc.project()).unwrap();
            std::fs::write(out, json).unwrap();
            // A few frames: the restored copy must stay until the user saves or closes.
            for _ in 0..30 {
                app.autosave(ctx);
                std::thread::sleep(Duration::from_millis(20));
            }
            say("RESTORED");
            eframe::App::on_exit(app); // a normal close
        }
        "discard" => app.discard_recovered(0),
        "ignore" => {}
        other => panic!("unknown action {other}"),
    }
    say("DONE");
}

fn say(text: &str) {
    println!("RECOVERY:{text}");
}

// ---------------------------------------------------------------- the parent

struct Scene {
    root: PathBuf,
}

impl Scene {
    fn new(tag: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("simplesim-recovery-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn settings(&self) -> PathBuf {
        self.root.join("settings")
    }

    /// The recovery copies the app would offer. A killed autosave can leave its half-written
    /// temporary file in the folder; the app never offers that, so it is not a copy.
    fn copies(&self) -> Vec<PathBuf> {
        let dir = self.settings().join("recovery");
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| !simplesim_app::recovery::is_leftover_temp(p))
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        found
    }

    /// A user's project file with the name "My part".
    fn user_file(&self) -> PathBuf {
        let path = self.root.join("My part.ssim");
        file::save(&Project::new("My part"), &path).unwrap();
        path
    }

    fn start(&self, mode: &str, extra: &[(&str, &Path)], action: Option<&str>) -> Running {
        let mut cmd = Process::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "child_program",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(MODE, mode)
        .env("SIMPLESIM_SETTINGS_DIR", self.settings())
        .env("SIMPLESIM_AUTOSAVE_SECONDS", "0.3")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
        for (key, value) in extra {
            cmd.env(key, value);
        }
        if let Some(action) = action {
            cmd.env(ACTION, action);
        }
        let mut child = cmd.spawn().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                // The test harness may print "test child_program ... " before our text.
                if let Some((_, text)) = line.split_once("RECOVERY:") {
                    let _ = tx.send(text.trim().to_string());
                }
            }
        });
        Running {
            child,
            lines: rx,
            seen: Vec::new(),
        }
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Running {
    child: Child,
    lines: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Running {
    /// Waits for the child to say `text`; fails after 60 s or when the child ends first.
    fn wait_for(&mut self, text: &str) {
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if line == text {
                        return;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        panic!("the child never said {text}; it said {:?}", self.seen);
    }

    /// The crash: the process is stopped at once, with no chance to clean up.
    fn crash(mut self) {
        self.child.kill().unwrap();
        let status = self.child.wait().unwrap();
        assert!(!status.success(), "a killed process does not end well");
    }

    /// Waits for a normal end.
    fn finish(mut self) {
        let status = self.child.wait().unwrap();
        assert!(status.success(), "the child failed: {:?}", self.seen);
    }
}

fn name_in(copy: &Path) -> String {
    file::open(copy).unwrap().name
}

// 1. A project that was never saved.
#[test]
fn crash_of_a_never_saved_project_leaves_a_copy_that_restores() {
    let scene = Scene::new("untitled");
    let mut child = scene.start("edit", &[], None);
    child.wait_for("READY");
    child.crash();

    let copies = scene.copies();
    assert_eq!(copies.len(), 1, "a crash leaves one recovery copy");
    assert_eq!(name_in(&copies[0]), EDITED_NAME);

    let copy = serde_json::to_value(file::open(&copies[0]).unwrap()).unwrap();
    // Next start: the copy is offered, Restore gives the same project.
    let out = scene.root.join("restored.json");
    let mut next = scene.start("startup", &[(OUT, &out)], Some("restore"));
    next.wait_for("FOUND 1");
    next.wait_for("RESTORED");
    next.wait_for("DONE");
    next.finish();
    let restored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(restored, copy, "Restore gives the project that was saved");
    assert_eq!(restored["name"], EDITED_NAME);
    // The restored project was closed normally, so the copy is gone.
    assert!(scene.copies().is_empty());
}

// 2. A saved project: the user's own file is never written by autosave.
#[test]
fn crash_of_a_saved_project_keeps_the_users_file_and_restores_the_copy() {
    let scene = Scene::new("saved");
    let user = scene.user_file();
    let before = std::fs::read(&user).unwrap();
    let modified_before = std::fs::metadata(&user).unwrap().modified().unwrap();

    let mut child = scene.start("edit", &[(PROJECT, &user)], None);
    child.wait_for("READY");
    // Let several more autosaves happen, so a bad write over the file would show.
    std::thread::sleep(Duration::from_millis(1000));
    child.crash();

    assert_eq!(
        std::fs::read(&user).unwrap(),
        before,
        "your file is untouched"
    );
    assert_eq!(
        std::fs::metadata(&user).unwrap().modified().unwrap(),
        modified_before
    );
    let copies = scene.copies();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], user);
    assert_eq!(name_in(&copies[0]), EDITED_NAME);
    assert_eq!(name_in(&user), "My part");

    let out = scene.root.join("restored.json");
    let mut next = scene.start("startup", &[(OUT, &out)], Some("restore"));
    next.wait_for("FOUND 1");
    next.wait_for("DONE");
    next.finish();
    let restored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(restored["name"], EDITED_NAME);
    assert_eq!(std::fs::read(&user).unwrap(), before, "still untouched");
    assert!(scene.copies().is_empty());
}

// 3. "Don't restore" removes the copy.
#[test]
fn dont_restore_removes_the_copy() {
    let scene = Scene::new("discard");
    let mut child = scene.start("edit", &[], None);
    child.wait_for("READY");
    child.crash();
    assert_eq!(scene.copies().len(), 1);

    let mut next = scene.start("startup", &[], Some("discard"));
    next.wait_for("FOUND 1");
    next.wait_for("DONE");
    next.finish();
    assert!(scene.copies().is_empty(), "the copy was removed");

    // And the start after that finds nothing to offer.
    let mut again = scene.start("startup", &[], Some("ignore"));
    again.wait_for("FOUND 0");
    again.wait_for("DONE");
    again.finish();
}

// 4. "Decide later": the copy stays for the next start.
#[test]
fn a_copy_that_is_not_answered_stays_for_the_next_start() {
    let scene = Scene::new("later");
    let mut child = scene.start("edit", &[], None);
    child.wait_for("READY");
    child.crash();
    for _ in 0..2 {
        let mut next = scene.start("startup", &[], Some("ignore"));
        next.wait_for("FOUND 1");
        next.wait_for("DONE");
        next.finish();
        assert_eq!(scene.copies().len(), 1);
    }
}

// 5. A normal close removes the copy.
#[test]
fn a_normal_close_removes_the_copy() {
    for (tag, saved) in [("close-untitled", false), ("close-saved", true)] {
        let scene = Scene::new(tag);
        let user = scene.user_file();
        let extra: Vec<(&str, &Path)> = if saved {
            vec![(PROJECT, &user)]
        } else {
            vec![]
        };
        let mut child = scene.start("edit-close", &extra, None);
        child.wait_for("READY");
        child.wait_for("CLOSED");
        child.finish();
        assert!(scene.copies().is_empty(), "{tag}: the copy is removed");
    }
}

// 6. Saving removes the copy too (the project has no unsaved changes any more).
#[test]
fn saving_the_project_removes_the_copy() {
    for (tag, saved) in [("save-untitled", false), ("save-saved", true)] {
        let scene = Scene::new(tag);
        let user = scene.user_file();
        let out = scene.root.join("new project.ssim");
        let mut extra: Vec<(&str, &Path)> = vec![(OUT, &out)];
        if saved {
            extra.push((PROJECT, &user));
        }
        let mut child = scene.start("edit-save", &extra, None);
        child.wait_for("READY");
        child.wait_for("SAVED");
        child.crash();
        assert!(scene.copies().is_empty(), "{tag}: the copy is removed");
        let saved_file = if saved { &user } else { &out };
        assert_eq!(name_in(saved_file), EDITED_NAME);
    }
}

// 7. A project with no changes leaves no copy, even when the process is killed.
#[test]
fn a_project_with_no_changes_leaves_no_copy() {
    for (tag, saved) in [("idle-untitled", false), ("idle-saved", true)] {
        let scene = Scene::new(tag);
        let user = scene.user_file();
        let extra: Vec<(&str, &Path)> = if saved {
            vec![(PROJECT, &user)]
        } else {
            vec![]
        };
        let mut child = scene.start("idle", &extra, None);
        child.wait_for("DONE");
        assert!(scene.copies().is_empty(), "{tag}: no copy while running");
        child.crash();
        assert!(scene.copies().is_empty(), "{tag}: no copy after a crash");
        let mut next = scene.start("startup", &[], Some("ignore"));
        next.wait_for("FOUND 0");
        next.wait_for("DONE");
        next.finish();
    }
}
