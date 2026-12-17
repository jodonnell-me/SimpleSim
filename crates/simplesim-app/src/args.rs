//! Command-line arguments: `simplesim [file.ssim]` and `simplesim --version`.

use std::path::PathBuf;

/// The usage line shown after a bad argument.
pub const USAGE: &str = "usage: simplesim [--version | file.ssim]";

/// What the program should do, decided from its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Print "SimpleSim <version>" and exit without opening a window.
    ShowVersion,
    /// Open the window, with this project file if one was given.
    Window(Option<PathBuf>),
}

/// Reads the arguments after the program name.
pub fn parse<I>(args: I) -> Result<Start, String>
where
    I: IntoIterator<Item = String>,
{
    let mut file = None;
    for arg in args {
        if arg == "--version" || arg == "-V" {
            return Ok(Start::ShowVersion);
        }
        if arg.starts_with('-') {
            return Err(format!("Unknown option '{arg}'. {USAGE}"));
        }
        if file.is_some() {
            return Err(format!("Only one project file can be opened. {USAGE}"));
        }
        file = Some(PathBuf::from(arg));
    }
    Ok(Start::Window(file))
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
    fn version_line_has_the_name_and_number() {
        assert_eq!(version_line("0.1.0"), "SimpleSim 0.1.0");
    }

    #[test]
    fn options_and_extra_files_are_refused() {
        assert!(parse(args(&["--fancy"])).is_err());
        assert!(parse(args(&["a.ssim", "b.ssim"])).is_err());
    }
}
