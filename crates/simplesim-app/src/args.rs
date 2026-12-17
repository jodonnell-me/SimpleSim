//! Command-line arguments: `simplesim [file.ssim]`.

use std::path::PathBuf;

/// The usage line shown after a bad argument.
pub const USAGE: &str = "usage: simplesim [file.ssim]";

/// Reads the optional project file to open at start-up.
///
/// `args` are the arguments after the program name. Returns `Ok(None)` when no file is
/// given. Options are not supported yet, so anything starting with `-` is an error.
pub fn startup_file<I>(args: I) -> Result<Option<PathBuf>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut file = None;
    for arg in args {
        if arg.starts_with('-') {
            return Err(format!("Unknown option '{arg}'. {USAGE}"));
        }
        if file.is_some() {
            return Err(format!("Only one project file can be opened. {USAGE}"));
        }
        file = Some(PathBuf::from(arg));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn no_argument_means_no_file() {
        assert_eq!(startup_file(args(&[])), Ok(None));
    }

    #[test]
    fn one_file_is_returned() {
        assert_eq!(
            startup_file(args(&["Bracket.ssim"])).unwrap(),
            Some(PathBuf::from("Bracket.ssim"))
        );
    }

    #[test]
    fn options_and_extra_files_are_refused() {
        assert!(startup_file(args(&["--fancy"])).is_err());
        assert!(startup_file(args(&["a.ssim", "b.ssim"])).is_err());
    }
}
