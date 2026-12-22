// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map,
    clippy::new_without_default,
    clippy::too_many_arguments,
    clippy::match_like_matches_macro
)]
#![allow(clippy::module_inception)]

pub mod buffer;
pub mod cpp;
pub mod error;
pub mod export;
pub mod lex;
pub mod options;
pub mod parse;
pub mod pass;
pub mod preprocess;
pub mod program;
pub mod typing;
