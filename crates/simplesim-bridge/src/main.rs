//! `simplesim-bridge`: connects an AI program to the open SimpleSim window.
//! Usage: the AI program starts `simplesim-bridge` (no arguments) and talks MCP to it.
//! `simplesim-bridge --version` prints the version.

use std::io;

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None => {}
        Some("--version" | "-V") => {
            println!("simplesim-bridge {}", simplesim_bridge::VERSION);
            return;
        }
        Some(_) => {
            eprintln!(
                "Usage: simplesim-bridge\n\
                 Started by an AI program (Claude Desktop, Claude Code) to reach the open \
                 SimpleSim window. --version prints the version."
            );
            std::process::exit(2);
        }
    }
    let name = simplesim_mcp::pipe::default_name();
    if let Err(e) = simplesim_bridge::run(io::stdin().lock(), io::stdout().lock(), &name) {
        eprintln!("simplesim-bridge: {e}");
        std::process::exit(1);
    }
}
