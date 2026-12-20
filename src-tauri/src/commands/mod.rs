//! Tauri commands. Each one is also listed in `build.rs` (IPC allowlist) and in
//! `capabilities/default.json`; TypeScript bindings are generated into `src/lib/bindings.ts`.

// Tauri injects `AppHandle` and `State` by value into command handlers.
#![allow(clippy::needless_pass_by_value)]

pub mod app;
pub mod settings;
pub mod updates;
