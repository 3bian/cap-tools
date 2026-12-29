// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]

pub mod build;
pub mod cache;
pub mod cargo;
pub mod commands;
pub mod convert;
pub mod driver;
pub mod driver_build;
pub mod driver_record;
pub mod evaluate;
pub mod freebsd;
pub mod generate;
pub mod install;
pub mod load;
pub mod merge;
pub mod plan;
pub mod print;
pub mod problem;
pub mod program;
pub mod record;
pub mod resolve;
pub mod rust_crate;
pub mod sbom;
pub mod schema;
pub mod stage;
pub mod value;
pub mod watch;
pub mod zephyr;

pub const VERSION: &[u8] = b"0.1.0";
