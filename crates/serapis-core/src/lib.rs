//! Shared domain types for Serapis.
//!
//! This crate has no dependency on the rest of the workspace. Profiles, the state machine and
//! the error taxonomy live here so the supervisor, the shell and the CLI agree on one shape.

pub mod control;
pub mod error;
pub mod profile;
pub mod session;
pub mod state;
