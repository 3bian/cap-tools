// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod build;
pub mod cache;
pub mod command;
pub mod convert;
pub mod error;
pub mod explain;
pub mod help;
pub mod install;
pub mod lint;
pub mod options;
pub mod policy;
pub mod print;
pub mod record;
pub mod rows;
pub mod rules;
pub mod rust;
pub mod rust_crate;
pub mod shapes;
pub mod targets;
pub mod tool;
pub mod watch;

pub const VERSION: &[u8] = b"0.1.0";
