//! SimpleSim solver: linear static analysis with Tet4 (draft) and Tet10 (high quality) elements.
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
