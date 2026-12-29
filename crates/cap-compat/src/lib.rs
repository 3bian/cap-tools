// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]
#![allow(clippy::match_like_matches_macro)]

pub mod ar;
pub mod assembler;
pub mod cargo;
pub mod flags;
pub mod gcc;
pub mod ld;
pub mod nm;
pub mod objcopy;
pub mod program;
pub mod readelf;
pub mod response;
pub mod rustc;
pub mod style;
pub mod target;
pub mod tool;

pub use cap_common::command::commands;
pub use cap_common::command::words;
