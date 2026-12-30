// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod names;

pub use crate::rules::names::Names;

pub const ASM_SCHEDULE: u32 = 26;

pub const BRANCH_OVER_JUMP: u32 = 8;

pub const BRANCH_TO_NEXT: u32 = 7;

pub const COMBINE: u32 = 64;

pub const COMPRESS: u32 = 12;

pub const CONST_MERGE: u32 = 13;

pub const DEAD_AFTER_EXIT: u32 = 4;

pub const DEAD_BINDING: u32 = 3;

pub const DEAD_BRANCH: u32 = 2;

pub const DSE_FORWARD: u32 = 19;

pub const FOLD: u32 = 1;

pub const GVN_CSE: u32 = 16;

pub const IF_CONVERT: u32 = 24;

pub const INLINE: u32 = 5;

pub const IPA_CP: u32 = 25;

pub const JUMP_THREAD: u32 = 22;

pub const JUMP_TO_NEXT: u32 = 6;

pub const LICM_HOIST: u32 = 20;

pub const LSR_REDUCE: u32 = 21;

pub const LTO_CONST_PROP: u32 = 15;

pub const LTO_DEAD_STRIP: u32 = 14;

pub const OWN: [&[u8]; 27] = [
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
    b"gvn-cse",
    b"sccp-fold",
    b"sroa-promote",
    b"dse-forward",
    b"licm-hoist",
    b"lsr-reduce",
    b"jump-thread",
    b"tail-merge",
    b"if-convert",
    b"ipa-cp",
    b"asm-schedule",
];

pub const PEEPHOLE: u32 = 9;

pub const SCCP_FOLD: u32 = 17;

pub const SCEV_ELIDE: u32 = 10;

pub const SCEV_HOIST: u32 = 11;

pub const SROA_PROMOTE: u32 = 18;

pub const TAIL_MERGE: u32 = 23;
