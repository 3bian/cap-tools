// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod names;

pub use crate::rules::names::Names;

pub const BRANCH_OVER_JUMP: u32 = 8;

pub const BRANCH_TO_NEXT: u32 = 7;

pub const COMBINE: u32 = 64;

pub const COMPRESS: u32 = 12;

pub const CONST_MERGE: u32 = 13;

pub const DEAD_AFTER_EXIT: u32 = 4;

pub const DEAD_BINDING: u32 = 3;

pub const DEAD_BRANCH: u32 = 2;

pub const FOLD: u32 = 1;

pub const INLINE: u32 = 5;

pub const JUMP_TO_NEXT: u32 = 6;

pub const LTO_CONST_PROP: u32 = 15;

pub const LTO_DEAD_STRIP: u32 = 14;

pub const OWN: [&[u8]; 16] = [
    b"",
    b"fold-constant",
    b"dead-branch",
    b"dead-binding",
    b"dead-after-exit",
    b"inline",
    b"jump-to-next",
    b"branch-to-next",
    b"branch-over-jump",
    b"peephole",
    b"scev-elide",
    b"scev-hoist",
    b"compress",
    b"const-merge",
    b"lto-dead-strip",
    b"lto-const-prop",
];

pub const PEEPHOLE: u32 = 9;

pub const SCEV_ELIDE: u32 = 10;

pub const SCEV_HOIST: u32 = 11;
