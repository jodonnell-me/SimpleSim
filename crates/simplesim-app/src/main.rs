//! SimpleSim desktop application. Usage: `simplesim [file.ssim]`.

use simplesim_app::app::SimpleSimApp;
use simplesim_app::args::{USAGE, startup_file};

fn main() -> eframe::Result {
    let file = match startup_file(std::env::args().skip(1)) {
        Ok(file) => file,
        Err(message) => {
            eprintln!("{message}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SimpleSim")
            .with_inner_size([1366.0, 820.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "SimpleSim",
        native,
        Box::new(move |cc| Ok(Box::new(SimpleSimApp::new(cc, file)))),
    )
}
