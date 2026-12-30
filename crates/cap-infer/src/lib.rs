// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(
    clippy::result_large_err,
    clippy::large_enum_variant,
    clippy::too_many_arguments
)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map
)]

pub mod aliases;
pub mod bounds;
pub mod codec;
pub mod concurrency;
pub mod contract;
pub mod contracts;
pub mod crown;
pub mod error;
pub mod exposure;
pub mod fills;
pub mod finding;
pub mod function;
pub mod gate;
pub mod ignore;
pub mod leasing;
pub mod length;
pub mod module;
pub mod octagon;
pub mod options;
pub mod ownership;
pub mod pass;
pub mod place;
pub mod points_to;
pub mod program;
pub mod purecap_port;
pub mod raii;
pub mod reason;
pub mod regions;
pub mod related;
pub mod relations;
pub mod report;
pub mod retrofit;
pub mod safety;
pub mod settle;
pub mod site;
pub mod source;
pub mod state;
pub mod text;
pub mod types;
pub mod value;
pub mod verdict;
pub mod whole_tree;
