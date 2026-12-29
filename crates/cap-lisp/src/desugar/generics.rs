// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod concept_table;
pub mod monomorphizer;

pub use crate::desugar::generics::concept_table::ConceptTable;
pub use crate::desugar::generics::monomorphizer::Monomorphizer;

pub const CONSTRAINT_AND: u8 = 2;
pub const CONSTRAINT_ATOMIC: u8 = 1;
pub const CONSTRAINT_OR: u8 = 3;
pub const NO_CONSTRAINT: u32 = u32::MAX;
pub const PARAM_CONST: u8 = 1;
pub const PARAM_PACK: u8 = 3;
pub const PARAM_TEMPLATE: u8 = 2;
pub const PARAM_TYPE: u8 = 0;

const CONSTRAINT_REC: usize = 12;
const INSTANCE_REC: usize = 16;
const PARAM_REC: usize = 20;
const TEMPLATE_REC: usize = 32;
