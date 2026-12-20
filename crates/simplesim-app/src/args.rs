//! Command-line arguments: `simplesim [file.ssim]`, `simplesim --version` and
//! `simplesim --screenshot out.bmp [--run] [file.ssim|file.step]` and
//! `simplesim --report out.pdf file.ssim [--study name] [--logo file.png]`.

use std::path::PathBuf;

/// The usage line shown after a bad argument.
pub const USAGE: &str = "usage: simplesim [--version | file.ssim | --screenshot out.bmp [--run] [file.ssim|file.step] | --report out.pdf file.ssim [--study name] [--logo file]]";

/// What the program should do, decided from its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Print "SimpleSim <version>" and exit without opening a window.
    ShowVersion,
    /// Open the window, with this project file if one was given.
    Window(Option<PathBuf>),
    /// Draw the 3D view once, off screen, write it to `out` (a BMP) and exit.
    Screenshot {
        /// Where to write the picture.
        out: PathBuf,
        /// The project (`.ssim`) or CAD file (`.step`, `.stp`, `.iges`, `.igs`) to show.
        input: Option<PathBuf>,
        /// Solve the project first (`--run`) and draw the von Mises results.
        run: bool,
    },
    /// Solve a study and write its PDF report, without opening a window (CI, scripts).
    Report {
        /// Where to write the PDF.
        out: PathBuf,
        /// The project.
        input: PathBuf,
        /// The study (the first one when not given).
        study: Option<String>,
        /// A PNG or JPEG logo for the title page.
        logo: Option<PathBuf>,
    },
}

/// Reads the arguments after the program name.
pub fn parse<I>(args: I) -> Result<Start, String>
where
    I: IntoIterator<Item = String>,
{
    let mut file = None;
    let mut screenshot: Option<PathBuf> = None;
    let mut run = false;
    let mut report: Option<PathBuf> = None;
    let mut study: Option<String> = None;
    let mut logo: Option<PathBuf> = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--version" || arg == "-V" {
            return Ok(Start::ShowVersion);
        }
        if arg == "--run" {
            run = true;
            continue;
        }
        if arg == "--screenshot" {
            let Some(out) = args.next() else {
                return Err(format!(
                    "--screenshot needs a file name for the picture. {USAGE}"
                ));
            };
            screenshot = Some(PathBuf::from(out));
            continue;
        }
        if arg == "--report" {
            let Some(out) = args.next() else {
                return Err(format!("--report needs a file name for the PDF. {USAGE}"));
            };
            report = Some(PathBuf::from(out));
            continue;
        }
        if arg == "--study" || arg == "--logo" {
            let Some(value) = args.next() else {
                return Err(format!("{arg} needs a value. {USAGE}"));
            };
            if arg == "--study" {
                study = Some(value);
            } else {
                logo = Some(PathBuf::from(value));
            }
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("Unknown option '{arg}'. {USAGE}"));
        }
        if file.is_some() {
            return Err(format!("Only one project file can be opened. {USAGE}"));
        }
        file = Some(PathBuf::from(arg));
    }
    if let Some(out) = report {
        if screenshot.is_some() || run {
            return Err(format!(
                "--report cannot be used with --screenshot or --run. {USAGE}"
            ));
        }
        let Some(input) = file else {
            return Err(format!("--report needs a project file. {USAGE}"));
        };
        return Ok(Start::Report {
            out,
            input,
            study,
            logo,
        });
    }
    if study.is_some() || logo.is_some() {
        return Err(format!("--study and --logo need --report. {USAGE}"));
    }
    match screenshot {
        Some(out) => Ok(Start::Screenshot {
            out,
            input: file,
            run,
        }),
        None if run => Err(format!("--run needs --screenshot. {USAGE}")),
        None => Ok(Start::Window(file)),
    }
}

/// The line printed by `--version`.
pub fn version_line(version: &str) -> String {
    format!("SimpleSim {version}")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn no_argument_opens_the_window_with_no_file() {
        assert_eq!(parse(args(&[])).unwrap(), Start::Window(None));
    }

    #[test]
    fn one_file_is_returned() {
        assert_eq!(
            parse(args(&["Bracket.ssim"])).unwrap(),
            Start::Window(Some(PathBuf::from("Bracket.ssim")))
        );
    }

    #[test]
    fn version_flag_is_recognised() {
        assert_eq!(parse(args(&["--version"])).unwrap(), Start::ShowVersion);
        assert_eq!(parse(args(&["-V"])).unwrap(), Start::ShowVersion);
    }

    #[test]
    fn report_takes_a_pdf_a_project_and_options() {
        assert_eq!(
            parse(args(&[
                "--report", "r.pdf", "b.ssim", "--study", "S1", "--logo", "l.png"
            ]))
            .unwrap(),
            Start::Report {
                out: PathBuf::from("r.pdf"),
                input: PathBuf::from("b.ssim"),
                study: Some("S1".into()),
                logo: Some(PathBuf::from("l.png")),
            }
        );
        assert!(parse(args(&["--report", "r.pdf"])).is_err());
        assert!(parse(args(&["--study", "S1", "b.ssim"])).is_err());
    }

    #[test]
    fn version_line_has_the_name_and_number() {
        assert_eq!(version_line("0.1.0"), "SimpleSim 0.1.0");
    }

    #[test]
    fn screenshot_takes_an_output_file_and_an_optional_input() {
        assert_eq!(
            parse(args(&["--screenshot", "out.bmp"])).unwrap(),
            Start::Screenshot {
                out: PathBuf::from("out.bmp"),
                input: None,
                run: false,
            }
        );
        assert_eq!(
            parse(args(&["--screenshot", "out.bmp", "part.step"])).unwrap(),
            Start::Screenshot {
                out: PathBuf::from("out.bmp"),
                input: Some(PathBuf::from("part.step")),
                run: false,
            }
        );
        assert_eq!(
            parse(args(&["part.ssim", "--screenshot", "o.bmp"])).unwrap(),
            Start::Screenshot {
                out: PathBuf::from("o.bmp"),
                input: Some(PathBuf::from("part.ssim")),
                run: false,
            }
        );
        assert!(parse(args(&["--screenshot"])).is_err());
    }

    #[test]
    fn run_asks_for_a_solve_before_the_screenshot() {
        assert_eq!(
            parse(args(&["--screenshot", "o.bmp", "--run", "p.ssim"])).unwrap(),
            Start::Screenshot {
                out: PathBuf::from("o.bmp"),
                input: Some(PathBuf::from("p.ssim")),
                run: true,
            }
        );
        assert!(parse(args(&["--run", "p.ssim"])).is_err());
    }

    #[test]
    fn options_and_extra_files_are_refused() {
        assert!(parse(args(&["--fancy"])).is_err());
        assert!(parse(args(&["a.ssim", "b.ssim"])).is_err());
    }
}
