//! The picture tool (issue #195): the window screenshot is asked for through egui's
//! `ViewportCommand::Screenshot`, answered here by a synthetic image (no GPU), the view is
//! cut out and scaled, and the PNG reaches the program over the real pipe.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, Pos2, Rect, ViewportCommand, ViewportId, pos2};
use serde_json::json;
use simplesim_mcp::live::LiveSession;

use super::picture::{self, MAX_SIDE, NO_ANSWER, NOT_ON_SCREEN, scale_down};
use super::pipe_tests::{Client, app, unique};
use crate::app::SimpleSimApp;
use crate::settings::UiSettings;

/// The synthetic window: every pixel has its own colour, so a wrong rectangle shows.
fn pattern(x: usize, y: usize) -> Color32 {
    Color32::from_rgb(
        (x % 251) as u8,
        (y % 241) as u8,
        ((x / 251) * 40 + (y / 241) * 80) as u8,
    )
}

fn window(w: usize, h: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            pixels.push(pattern(x, y));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// Width, height and RGB bytes of a PNG made by `png_bytes` (stored blocks).
fn read_png(bytes: &[u8]) -> (usize, usize, Vec<u8>) {
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
    let (mut pos, mut w, mut h, mut idat) = (8, 0, 0, Vec::new());
    while pos < bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let data = &bytes[pos + 8..pos + 8 + len];
        match &bytes[pos + 4..pos + 8] {
            b"IHDR" => {
                w = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
                h = u32::from_be_bytes(data[4..8].try_into().unwrap()) as usize;
            }
            b"IDAT" => idat.extend_from_slice(data),
            _ => {}
        }
        pos += 12 + len;
    }
    let (mut raw, mut p) = (Vec::new(), 2);
    loop {
        let last = idat[p] == 1;
        let n = u16::from_le_bytes([idat[p + 1], idat[p + 2]]) as usize;
        raw.extend_from_slice(&idat[p + 5..p + 5 + n]);
        p += 5 + n;
        if last {
            break;
        }
    }
    let mut rgb = Vec::new();
    for row in raw.chunks(1 + 3 * w) {
        assert_eq!(row[0], 0);
        rgb.extend_from_slice(&row[1..]);
    }
    (w, h, rgb)
}

fn decode_base64(text: &str) -> Vec<u8> {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for b in text.bytes().filter(|b| *b != b'=') {
        bits = (bits << 6) | ABC.iter().position(|c| *c == b).unwrap() as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    out
}

fn pixel(png: &(usize, usize, Vec<u8>), x: usize, y: usize) -> [u8; 3] {
    let i = (y * png.0 + x) * 3;
    [png.2[i], png.2[i + 1], png.2[i + 2]]
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// Runs one frame, with the viewport commands it produced.
fn frame(ctx: &egui::Context, app: &mut SimpleSimApp) -> Vec<ViewportCommand> {
    frame_with(ctx, app, egui::RawInput::default())
}

fn frame_with(
    ctx: &egui::Context,
    app: &mut SimpleSimApp,
    raw: egui::RawInput,
) -> Vec<ViewportCommand> {
    let mut output = ctx.run_ui(raw, |ui| {
        app.agent_pump(Some(ui.ctx()));
        app.pictures_frame(Some(ui.ctx()));
    });
    output.textures_delta.clear();
    output
        .viewport_output
        .get(&ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default()
}

/// The screenshot commands among `commands`, answered by `image` as the backend would.
fn answer_screenshots(commands: Vec<ViewportCommand>, image: &Arc<ColorImage>) -> usize {
    let mut n = 0;
    for command in commands {
        if let ViewportCommand::Screenshot(callback) = command {
            callback.complete(image.clone());
            n += 1;
        }
    }
    n
}

fn view_rect() -> Rect {
    Rect::from_min_max(pos2(100.0, 50.0), pos2(300.0, 250.0))
}

fn plain_app() -> SimpleSimApp {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.export.view_rect = Some(view_rect());
    app
}

fn ask(app: &mut SimpleSimApp) -> std::sync::mpsc::Receiver<Result<Vec<u8>, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.agent.picture_requests.push(tx);
    rx
}

// Acceptance 3: the long side is scaled to 1024 keeping the aspect ratio.
#[test]
fn a_long_side_over_1024_is_scaled_down_keeping_the_aspect_ratio() {
    let big = vec![9u8; 2048 * 1000 * 4];
    let (w, h, out) = scale_down(&big, 2048, 1000, MAX_SIDE);
    assert_eq!((w, h), (1024, 500));
    assert_eq!(out.len(), 1024 * 500 * 4);
    let (w, h, _) = scale_down(&vec![0; 600 * 3000 * 4], 600, 3000, MAX_SIDE);
    assert_eq!((w, h), (205, 1024));
    // Exactly 1024 and smaller pictures are left alone.
    let fits = window(1024, 10).as_raw().to_vec();
    assert_eq!(scale_down(&fits, 1024, 10, MAX_SIDE), (1024, 10, fits));
}

#[test]
fn scaling_averages_the_pixels_it_covers() {
    // A 4 x 2 picture scaled to a long side of 2: left half 0, right half 200, row 2 is
    // 100 / 100 / 20 / 20 in red.
    let mut px = Vec::new();
    for row in [[0u8, 0, 200, 200], [100, 100, 20, 20]] {
        for r in row {
            px.extend_from_slice(&[r, 50, 0, 255]);
        }
    }
    let (w, h, out) = scale_down(&px, 4, 2, 2);
    assert_eq!((w, h), (2, 1));
    // Left box: (0 + 0 + 100 + 100) / 4 = 50; right box: (200 + 200 + 20 + 20) / 4 = 110.
    assert_eq!(&out[..4], &[50, 50, 0, 255]);
    assert_eq!(&out[4..], &[110, 50, 0, 255]);
}

// Acceptance 1 (without the pipe): the right rectangle is cut, at 1 and at 2 pixels per point.
#[test]
fn the_view_rectangle_is_cut_out_of_the_screenshot() {
    for ppp in [1.0f32, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        let mut app = plain_app();
        let rx = ask(&mut app);
        let commands = frame(&ctx, &mut app);
        let shots: Vec<_> = commands
            .iter()
            .filter(|c| matches!(c, ViewportCommand::Screenshot(_)))
            .collect();
        assert_eq!(shots.len(), 1, "one screenshot is asked for");
        // Not answered yet.
        assert!(rx.try_recv().is_err());
        let scale = ppp as usize;
        let image = Arc::new(window(400 * scale, 300 * scale));
        assert_eq!(answer_screenshots(commands, &image), 1);
        frame(&ctx, &mut app);
        let png = read_png(&rx.try_recv().unwrap().unwrap());
        assert_eq!((png.0, png.1), (200 * scale, 200 * scale));
        // Top left of the view is the window pixel (100, 50) (points) and so on.
        let (x0, y0) = (100 * scale, 50 * scale);
        assert_eq!(pixel(&png, 0, 0), rgb(pattern(x0, y0)));
        assert_eq!(pixel(&png, 7, 3), rgb(pattern(x0 + 7, y0 + 3)));
        assert_eq!(
            pixel(&png, png.0 - 1, png.1 - 1),
            rgb(pattern(x0 + png.0 - 1, y0 + png.1 - 1))
        );
        assert!(app.agent.picture_requests.is_empty() && app.agent.capture.is_none());
    }
}

#[test]
fn a_big_view_is_sent_at_most_1024_pixels_wide() {
    let ctx = egui::Context::default();
    let mut app = plain_app();
    app.export.view_rect = Some(Rect::from_min_max(Pos2::ZERO, pos2(2000.0, 1000.0)));
    let rx = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    answer_screenshots(commands, &Arc::new(window(2000, 1000)));
    frame(&ctx, &mut app);
    let png = read_png(&rx.try_recv().unwrap().unwrap());
    assert_eq!((png.0, png.1), (1024, 512));
}

#[test]
fn requests_of_one_frame_share_one_capture_and_a_later_one_gets_the_next() {
    let ctx = egui::Context::default();
    let mut app = plain_app();
    let (a, b) = (ask(&mut app), ask(&mut app));
    let commands = frame(&ctx, &mut app);
    assert_eq!(
        answer_screenshots(commands.clone(), &Arc::new(window(400, 300))),
        1
    );
    // A third request arrives while the capture is on its way: it waits for its own.
    let c = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    assert!(a.try_recv().unwrap().is_ok() && b.try_recv().unwrap().is_ok());
    assert!(c.try_recv().is_err());
    assert_eq!(answer_screenshots(commands, &Arc::new(window(400, 300))), 1);
    frame(&ctx, &mut app);
    assert!(c.try_recv().unwrap().is_ok());
}

#[test]
fn a_view_that_is_not_on_screen_gets_a_plain_error() {
    let ctx = egui::Context::default();
    // No view area at all.
    let mut app = plain_app();
    app.export.view_rect = None;
    let rx = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    assert!(
        commands
            .iter()
            .all(|c| !matches!(c, ViewportCommand::Screenshot(_)))
    );
    assert_eq!(rx.try_recv().unwrap().unwrap_err(), NOT_ON_SCREEN);
    assert_eq!(NOT_ON_SCREEN, "The 3D view is not on screen right now.");
    // An empty area.
    app.export.view_rect = Some(Rect::from_min_max(Pos2::ZERO, pos2(0.0, 40.0)));
    let rx = ask(&mut app);
    frame(&ctx, &mut app);
    assert_eq!(rx.try_recv().unwrap().unwrap_err(), NOT_ON_SCREEN);
    // A minimised window.
    app.export.view_rect = Some(view_rect());
    let mut raw = egui::RawInput::default();
    raw.viewports.entry(ViewportId::ROOT).or_default().minimized = Some(true);
    let rx = ask(&mut app);
    let commands = frame_with(&ctx, &mut app, raw);
    assert!(
        commands
            .iter()
            .all(|c| !matches!(c, ViewportCommand::Screenshot(_)))
    );
    assert_eq!(rx.try_recv().unwrap().unwrap_err(), NOT_ON_SCREEN);
    // Compare mode.
    app.compare.enter(
        app.doc.project(),
        &app.store,
        None,
        (
            crate::results::plots::Plot::VonMises,
            simplesim_core::stress::FosCriterion::VonMises,
        ),
        app.view.camera,
    );
    assert!(app.compare.is_on());
    let rx = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    assert!(
        commands
            .iter()
            .all(|c| !matches!(c, ViewportCommand::Screenshot(_)))
    );
    let why = rx.try_recv().unwrap().unwrap_err();
    assert_eq!(why, picture::COMPARE_MODE);
    assert!(why.contains("side by side"));
    // A normal view works again afterwards.
    app.compare.leave();
    let rx = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    answer_screenshots(commands, &Arc::new(window(400, 300)));
    frame(&ctx, &mut app);
    assert!(rx.try_recv().unwrap().is_ok());
}

#[test]
fn a_screenshot_that_never_comes_ends_in_a_plain_error_and_the_next_one_works() {
    let ctx = egui::Context::default();
    let mut app = plain_app();
    app.agent.picture_timeout = Duration::from_millis(50);
    let rx = ask(&mut app);
    frame(&ctx, &mut app);
    assert!(rx.try_recv().is_err(), "still waiting");
    std::thread::sleep(Duration::from_millis(80));
    frame(&ctx, &mut app);
    assert_eq!(rx.try_recv().unwrap().unwrap_err(), NO_ANSWER);
    assert!(app.agent.capture.is_none());
    // The next request is not blocked by the lost one.
    let rx = ask(&mut app);
    let commands = frame(&ctx, &mut app);
    assert_eq!(answer_screenshots(commands, &Arc::new(window(400, 300))), 1);
    frame(&ctx, &mut app);
    assert!(rx.try_recv().unwrap().is_ok());
}

/// Everything about the view that the tool must not touch, as text.
fn view_fingerprint(app: &SimpleSimApp) -> String {
    format!(
        "{} {:?} {:?} {} {:?}",
        app.view.fingerprint(),
        app.view.selected_faces,
        app.results.plots().current(),
        app.compare.is_on(),
        app.doc.active_study().map(|s| s.id),
    )
}

// Acceptances 1, 2 and 4 over the real pipe.
#[test]
fn view_picture_over_the_pipe_returns_the_cut_view_and_changes_nothing() {
    let (mut app, name) = app();
    let ctx = egui::Context::default();
    app.export.view_rect = Some(view_rect());
    app.view.section_on = true;
    app.view.show_deformed = false;
    let (project, fingerprint) = (app.doc.project().clone(), view_fingerprint(&app));

    let handle = std::thread::spawn(move || {
        let mut c = Client::connect(&name);
        c.initialize("claude-code");
        let (is_error, reply, result) = c.tool("view_picture", json!({}));
        (is_error, reply, result)
    });
    let image = Arc::new(window(400, 300));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut shots = 0;
    while !handle.is_finished() {
        let commands = frame(&ctx, &mut app);
        shots += answer_screenshots(commands, &image);
        std::thread::sleep(Duration::from_millis(5));
        assert!(Instant::now() < deadline, "the picture took too long");
    }
    let (is_error, reply, result) = handle.join().unwrap();
    assert!(!is_error, "{reply}");
    assert_eq!(shots, 1);

    // Image content: base64 of a PNG of the view's size with the pattern in the right place.
    let image_item = &result["content"][1];
    assert_eq!(image_item["type"], "image");
    assert_eq!(image_item["mimeType"], "image/png");
    let bytes = decode_base64(image_item["data"].as_str().unwrap());
    let png = read_png(&bytes);
    assert_eq!((png.0, png.1), (200, 200));
    assert_eq!(pixel(&png, 0, 0), rgb(pattern(100, 50)));
    assert_eq!(pixel(&png, 199, 199), rgb(pattern(299, 249)));
    assert_eq!(pixel(&png, 10, 120), rgb(pattern(110, 170)));
    assert_eq!(reply["data"]["bytes"], bytes.len());

    // The text says what the picture shows.
    let text = reply["message"].as_str().unwrap();
    assert!(text.contains("Study: Bracket."), "{text}");
    assert!(text.contains("No result plot is shown"), "{text}");
    assert!(text.contains("Deformed shape: off."), "{text}");
    assert!(text.contains("Section: on (cut across the"), "{text}");

    // Nothing changed.
    assert_eq!(app.doc.project(), &project);
    assert!(!app.doc.can_undo());
    assert_eq!(view_fingerprint(&app), fingerprint);
}

#[test]
fn over_the_pipe_no_screenshot_gives_an_error_in_time_and_the_next_call_works() {
    let (mut app, _) = app();
    let name = unique();
    app.start_agent_server_with(
        &name,
        None,
        super::server::UI_TIMEOUT,
        Duration::from_millis(300),
    );
    let ctx = egui::Context::default();
    app.export.view_rect = Some(view_rect());
    let n = name.clone();
    let handle = std::thread::spawn(move || {
        let mut c = Client::connect(&n);
        let started = Instant::now();
        let first = c.tool("view_picture", json!({}));
        let waited = started.elapsed();
        let second = c.tool("view_picture", json!({}));
        (first, waited, second)
    });
    let image = Arc::new(window(400, 300));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut lost_first = false;
    while !handle.is_finished() {
        let commands = frame(&ctx, &mut app);
        let asked = commands
            .iter()
            .any(|c| matches!(c, ViewportCommand::Screenshot(_)));
        if asked && !lost_first {
            // The first screenshot never comes back: wait out the program's timeout.
            lost_first = true;
            std::thread::sleep(Duration::from_millis(450));
        } else {
            answer_screenshots(commands, &image);
        }
        std::thread::sleep(Duration::from_millis(5));
        assert!(Instant::now() < deadline, "the calls took too long");
    }
    let ((is_error, reply, _), waited, (is_error2, _, result2)) = handle.join().unwrap();
    assert!(is_error);
    assert_eq!(reply["message"], NO_ANSWER);
    assert!(waited < Duration::from_secs(5), "{waited:?}");
    assert!(!is_error2);
    assert_eq!(result2["content"][1]["type"], "image");
}

#[test]
fn the_reply_text_names_plot_unit_deformed_scale_and_section() {
    use crate::results::plots::Plot;
    let mut app = plain_app();
    let text = app.view_description();
    assert!(text.contains("No result plot is shown"), "{text}");
    assert!(text.contains("Deformed shape: off."), "{text}");
    assert!(text.contains("Section: off."), "{text}");
    app.view.show_deformed = true;
    app.view.deform_scale = 250.0;
    app.view.section_on = true;
    app.view.section.offset = 12.5;
    let text = app.view_description();
    assert!(
        text.contains("Deformed shape: on (shown 250× larger)."),
        "{text}"
    );
    assert!(text.contains("at 12.5 mm"), "{text}");
    // The plot name and unit come from the plot that is shown.
    assert_eq!(Plot::Displacement.unit(), "mm");
    assert_eq!(
        LiveSession::picture_reply(&json!(1), Ok(vec![]), "Plot: X in MPa.")
            .matches("Plot: X in MPa.")
            .count(),
        1
    );
}
