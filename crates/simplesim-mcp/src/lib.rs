//! SimpleSim MCP server: tools for AI assistants, each mapped to a command.
//!
//! The headless server (`simplesim-cli mcp`) speaks MCP: JSON-RPC 2.0, one JSON message
//! per line, over standard input and output. Nothing listens on the network (CLAUDE.md
//! rule 7). Every change to the project goes through [`simplesim_core::Session::apply`],
//! so one tool call is one undo step. The tools and their replies are listed in
//! `docs/MCP.md`.
//!
//! Use [`serve`] to run a whole session, or [`Server::handle_line`] to drive one message
//! at a time (the tests do this).

pub mod assembly_report;
pub mod assembly_tools;
mod base64;
pub mod design_run;
pub mod fine_report;
pub mod fine_tools;
mod format7;
pub mod live;
pub mod newer_tools;
pub mod pipe;
mod protocol;
mod query;
mod report_tool;
pub mod splits;
mod splits_tools;
mod strict;
pub mod thin_report;
pub mod thin_tools;
mod tools;
mod units;

pub use protocol::{Server, serve};

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The MCP protocol version this server offers first. To be checked against the MCP
/// specification (it could not be read from the cloud session).
pub const PROTOCOL_VERSION: &str = "2025-06-18";

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
