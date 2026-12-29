// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]

pub mod archive_builder;
pub mod archive_member;
pub mod archive_summary;
pub mod copy_spec;
pub mod elf_inspector;
pub mod elf_summary;
pub mod elf_symbols;
pub mod object_copier;
pub mod out_buf;
pub mod symbol_filter;
pub mod symbol_record;
pub mod symbol_table;
