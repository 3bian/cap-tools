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

pub mod analyze;
pub mod desugar;
pub mod emit;
pub mod facts;
pub mod macroexpand;
pub mod program;
pub mod report;
pub mod shape;
pub mod types;
