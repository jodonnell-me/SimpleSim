//! "Print key list" (issue #279): a plain HTML page of the current keys and mouse controls,
//! written to the temp folder and opened in the default browser. The page is one file with
//! its own style and no links, scripts or pictures, so nothing is fetched from anywhere.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::{ActionId, ActionKind, Bindings, FIXED_CONTROLS};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn cell(bindings: &Bindings, action: ActionId, slot: usize) -> String {
    bindings
        .slots(action)
        .get(slot)
        .copied()
        .flatten()
        .map_or_else(String::new, |c| escape(&c.label(action.kind())))
}

/// The whole page for the current `bindings`: every action with its main and second key,
/// the mouse extras and the fixed controls.
pub fn html(bindings: &Bindings) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>SimpleSim key list</title>\n<style>\n\
         body{font-family:Arial,Helvetica,sans-serif;margin:24px;color:#111}\n\
         table{border-collapse:collapse;margin-bottom:24px}\n\
         th,td{border:1px solid #999;padding:3px 10px;text-align:left;font-size:13px}\n\
         th{background:#e6e6e6}\n.tag{color:#777;font-size:11px}\n\
         @media print{body{margin:8mm}}\n</style>\n</head>\n<body>\n\
         <h1>SimpleSim key list</h1>\n",
    );
    for (title, kind_is_key) in [("Mouse", false), ("Keyboard", true)] {
        let _ = writeln!(
            out,
            "<h2>{title}</h2>\n<table>\n<tr><th>Action</th><th>Main</th><th>Second</th></tr>"
        );
        for &action in ActionId::ordered() {
            if (action.kind() == ActionKind::Key) != kind_is_key {
                continue;
            }
            let tag = if action.is_advanced() {
                " <span class=\"tag\">(Advanced)</span>"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "<tr><td>{}{}</td><td>{}</td><td>{}</td></tr>",
                escape(&action.label()),
                tag,
                cell(bindings, action, 0),
                cell(bindings, action, 1)
            );
        }
        out.push_str("</table>\n");
        if !kind_is_key {
            mouse_settings(&mut out, bindings);
        }
    }
    out.push_str("<h2>Fixed (cannot be changed)</h2>\n<table>\n");
    for (control, what) in FIXED_CONTROLS {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td></tr>",
            escape(control),
            escape(what)
        );
    }
    out.push_str("</table>\n</body>\n</html>\n");
    out
}

fn mouse_settings(out: &mut String, bindings: &Bindings) {
    let x = bindings.extras();
    let on = |b: bool| if b { "on" } else { "off" };
    let _ = writeln!(
        out,
        "<h2>Mouse settings</h2>\n<table>\n\
         <tr><td>Reverse wheel zoom</td><td>{}</td></tr>\n\
         <tr><td>Zoom at cursor</td><td>{}</td></tr>\n\
         <tr><td>Rotate speed</td><td>{:.2}</td></tr>\n\
         <tr><td>Pan speed</td><td>{:.2}</td></tr>\n\
         <tr><td>Zoom speed</td><td>{:.2}</td></tr>\n</table>",
        on(x.reverse_wheel),
        on(x.zoom_at_cursor),
        x.rotate_speed,
        x.pan_speed,
        x.zoom_speed
    );
}

/// Where the page is written.
pub fn page_path() -> PathBuf {
    std::env::temp_dir().join("SimpleSim-key-list.html")
}

/// Writes the page for `bindings` to `path`.
pub fn write(bindings: &Bindings, path: &Path) -> Result<(), String> {
    std::fs::write(path, html(bindings))
        .map_err(|e| format!("Could not write the key list to '{}': {e}", path.display()))
}

/// Opens a file with the computer's default program (no new dependency: the system's own
/// opener).
pub fn open_file(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open '{}': {e}", path.display()))
}

/// Writes the key list and opens it. The plain message to show when it fails.
pub fn print(bindings: &Bindings) -> Result<(), String> {
    let path = page_path();
    write(bindings, &path)?;
    open_file(&path)
}
