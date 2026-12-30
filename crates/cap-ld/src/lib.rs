// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(clippy::match_like_matches_macro)]
#![allow(clippy::manual_unwrap_or_default, clippy::manual_unwrap_or)]

pub mod archive;
pub mod capability;
pub mod cheriot;
pub mod collector;
pub mod dynamic;
pub mod facts;
pub mod firmware;
pub mod image;
pub mod linker;
pub mod lto;
pub mod manifest;
pub mod merge;
pub mod millicode;
pub mod object;
pub mod options;
pub mod output;
pub mod part;
pub mod pass;
pub mod placement;
pub mod program;
pub mod relax;
pub mod relocator;
pub mod script;
pub mod section;
pub mod slots;
pub mod symbols;
pub mod table;
pub mod verdict;
pub mod version_script;
pub mod versioning;
