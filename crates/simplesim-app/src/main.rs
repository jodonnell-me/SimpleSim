//! SimpleSim desktop application. Usage: `simplesim [file.ssim]`, or
//! `simplesim --screenshot out.bmp [file.ssim|file.step]` to draw the 3D view to a file.

use simplesim_app::app::SimpleSimApp;
use simplesim_app::args::{Start, USAGE, parse, version_line};

fn main() -> eframe::Result {
    let file = match parse(std::env::args().skip(1)) {
        Ok(Start::ShowVersion) => {
            println!("{}", version_line(env!("CARGO_PKG_VERSION")));
            return Ok(());
        }
        Ok(Start::Window(file)) => file,
        Ok(Start::Screenshot { out, input, run }) => {
            let done = simplesim_app::screenshot::run(&out, input.as_deref(), run);
            // A drawing thread may still be on its way into Gmsh.
            simplesim_mesh::shutdown();
            return match done {
                Ok(()) => Ok(()),
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            };
        }
        Ok(Start::Report {
            out,
            input,
            study,
            logo,
        }) => {
            let done = simplesim_app::report_pictures::run(
                &out,
                &input,
                study.as_deref(),
                logo.as_deref(),
            );
            simplesim_mesh::shutdown();
            return match done {
                Ok(notes) => {
                    for note in notes {
                        eprintln!("{note}");
                    }
                    println!("Wrote {}", out.display());
                    Ok(())
                }
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            };
        }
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
