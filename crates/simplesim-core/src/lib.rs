//! SimpleSim core: the project data model, units (mm, N, MPa internally), undoable commands and the `.ssim` file format.
//!
//! See `docs/ROADMAP.md` for what this crate will contain and when.

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
