// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::lower::Lowering;
use crate::language::Language;

pub static LOWERINGS: [Lowering; 2] = [
    Lowering {
        head: b"shr.mask",
        from: Language::Rust,
        to: b"shr.trap",
    },
    Lowering {
        head: b"sar.mask",
        from: Language::Rust,
        to: b"sar.trap",
    },
];
