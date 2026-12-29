// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map,
    clippy::new_without_default
)]

pub mod acid;
pub mod cone;
pub mod coverage;
pub mod data;
pub mod derive;
pub mod diff_fuzz;
pub mod doc_anchor;
pub mod ebnf;
pub mod generator;
pub mod prop;
pub mod runtime;
pub mod tables;
