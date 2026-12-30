// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]

pub mod archive;
pub mod binding;
pub mod dynamic;
pub mod eh_frame;
pub mod error;
pub mod field;
pub mod flags;
pub mod header;
pub mod leb;
pub mod line_reader;
pub mod line_table;
pub mod member;
pub mod note;
pub mod reader;
pub mod relocation;
pub mod relocation_type;
pub mod section;
pub mod section_names;
pub mod section_type;
pub mod segment;
pub mod strings;
pub mod symbol;
pub mod version;
pub mod writer;
