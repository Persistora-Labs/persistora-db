//! Core domain model for Persistora DB.
//!
//! This crate is deliberately free of I/O. It contains:
//! - the memory/agent data model shared by the server, client SDK, CLI and MCP server,
//! - request validation for all untrusted input,
//! - the deterministic hybrid-ranking functions used by retrieval,
//! - deterministic memory intelligence (conflict assessment, context packing),
//! - a deterministic, offline "hash" embedding function useful for tests and demos.
//!
//! Everything here is unit- and property-tested without a database.

pub mod api;
pub mod branches;
pub mod compat;
pub mod embedding;
pub mod error;
pub mod events;
pub mod intelligence;
pub mod lifecycle;
pub mod model;
pub mod portable;
pub mod query;
pub mod ranking;
pub mod segmentation;
pub mod validation;

pub use error::ValidationError;
pub use model::*;
