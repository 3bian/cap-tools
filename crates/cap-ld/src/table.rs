// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod check;
pub mod encoding;
pub mod family;
pub mod kind;
pub mod op;
pub mod relocations;
pub mod row;

pub use check::Check;
pub use encoding::Encoding;
pub use family::Family;
pub use kind::Kind;
pub use op::Op;
pub use relocations::Relocations;
pub use row::Row;

const NAME: usize = 32;
pub const ROWS: usize = 256;
pub const TABLE: &[u8] = include_bytes!("../../../tables/relocations.lisp");
