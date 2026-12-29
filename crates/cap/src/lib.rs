// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod command;
pub mod error;
pub mod help;

pub use cap_common::command::tool;

pub const VERSION: &[u8] = b"0.1.0";
