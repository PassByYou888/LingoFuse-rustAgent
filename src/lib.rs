//! Official Rust client for the unified Z-AgentHub LingoFuse JSON protocol.
//!
//! The crate exposes a small, typed client ([`Client`]) plus a mockable
//! [`Transport`] boundary. The production transport uses the vendored
//! LingoFuse Rust binding to call the `ZAgentHub` application over the
//! `ipc:z_agenthub` endpoint.

pub mod client;

pub use client::{
    extract_answer, APIError, ChatOptions, ChatResult, Client, Options, Session, SessionList, Task,
    Transport,
};