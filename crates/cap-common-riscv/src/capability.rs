// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod cheriot;
pub mod format;
pub mod text;
pub mod y;

pub use crate::capability::format::Format;
pub use crate::capability::text::Text;

pub const TEXT_BYTES: usize = 160;

const DIGITS_LOWER: &[u8; 16] = b"0123456789abcdef";
const DIGITS_UPPER: &[u8; 16] = b"0123456789ABCDEF";
