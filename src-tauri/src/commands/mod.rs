//! Tauri commands. Each one is also listed in `build.rs` (IPC allowlist) and in
//! `capabilities/default.json`; TypeScript bindings are generated into `src/lib/bindings.ts`.

// Tauri injects `AppHandle` and `State` by value into command handlers.
#![allow(clippy::needless_pass_by_value)]

pub mod accounts;
pub mod advanced;
pub mod agents;
pub mod ai;
pub mod app;
pub mod calendar;
pub mod compose;
pub mod contacts;
pub mod devices;
pub mod mail;
pub mod pairing;
pub mod phone;
pub mod servers;
pub mod settings;
pub mod updates;
