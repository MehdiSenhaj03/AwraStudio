//! What an AI agent can do in Awra Studio: the tools (JSON schemas and their
//! execution against a [`StudioHost`]) and the engineering know-how behind
//! the high-level ones. The language model itself lives outside: it reaches
//! these tools through the command line, MCP or HTTP (see app/src/control).
//!
//! SPDX-License-Identifier: GPL-3.0-or-later

pub mod engineer;
pub mod host;
pub mod tools;

pub use host::{LayoutCommand, PluginDesc, StudioHost};
