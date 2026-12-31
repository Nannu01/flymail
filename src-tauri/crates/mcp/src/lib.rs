//! The MCP server (`docs/MCP.md`, `docs/SECURITY.md` §5): which tools there are, who may use
//! them, approvals, the activity log and the two transports.
//!
//! What a tool does is up to the app, behind [`Host`]: here a call is only let through. Every
//! call takes the same way, in [`Engine::call`].

mod catalog;
mod engine;
mod error;
mod fence;
mod http;
mod ids;
mod local;
mod plan;
mod server;
mod token;

pub use catalog::{Kind, ToolSpec, catalog, find};
pub use engine::{
    Activity, CHECK, Caller, Decision, Engine, Event, Guest, Host, Invitation, Seen, Transport,
    known,
};
pub use error::{Code, ToolError, ToolResult};
pub use fence::{defuse, fence};
pub use http::{HttpServer, serve_http};
pub use ids::{Handle, Prefix};
pub use local::serve_local;
pub use plan::{Block, Need, Plan, Reply, Run};
pub use token::{NewToken, hash_token};
