// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::new_without_default)]
#![allow(
    clippy::manual_unwrap_or_default,
    clippy::manual_unwrap_or,
    clippy::match_like_matches_macro
)]

pub mod assembler;
pub mod encoding;
pub mod facts;
pub mod fault;
pub mod object;
pub mod program;
pub mod syntax;
