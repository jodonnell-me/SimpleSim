//! SimpleSim MCP server: tools for AI assistants, each mapped to a command. In the app the AI only suggests; headless it has full access.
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
