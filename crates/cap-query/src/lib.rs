// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map
)]

pub mod aggregate;
pub mod compare;
pub mod condition;
pub mod delete;
pub mod editor;
pub mod facts;
pub mod fixes;
pub mod graph;
pub mod index;
pub mod insert;
pub mod pattern;
pub mod place;
pub mod problem;
pub mod program;
pub mod query;
pub mod reader;
pub mod renumber;
pub mod select;
pub mod sort;
pub mod sources;
pub mod statement;
pub mod update;
pub mod value;
pub mod view;
pub mod word;
