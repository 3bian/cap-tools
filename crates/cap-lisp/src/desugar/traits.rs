// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod trait_table;

pub use crate::desugar::traits::trait_table::TraitTable;

pub const ITEM_ASSOC_CONST: u8 = 2;
pub const ITEM_ASSOC_TYPE: u8 = 1;
pub const ITEM_METHOD: u8 = 0;
pub const TRAIT_OBJECT_SAFE: u8 = 2;
pub const TRAIT_UNSAFE: u8 = 1;

const ITEM_REC: usize = 24;
const RTTI_REC: usize = 24;
const TRAIT_REC: usize = 28;
const VTABLE_REC: usize = 32;
