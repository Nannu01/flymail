//! `flymail-mcp`: forwards MCP JSON-RPC between stdio and the running Flymail app.
//!
//! Implemented in phase 6 (see `docs/MCP.md`). Until then it exits with a clear message.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("flymail-mcp: the MCP server is not available yet (planned for phase 6).");
    ExitCode::from(2)
}
