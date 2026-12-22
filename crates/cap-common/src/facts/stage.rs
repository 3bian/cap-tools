// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const SHIFT: u32 = 40;
pub const BITS: u32 = 4;

pub const CHECK: u64 = 0;
pub const LOWER: u64 = 1;
pub const EMIT: u64 = 2;
pub const SOURCE: u64 = 3;
pub const OPT: u64 = 4;
pub const EXPORT: u64 = 8;
pub const PREPROCESS: u64 = 9;
pub const PARSE: u64 = 10;
pub const RUST_IMPORT: u64 = 11;
pub const IMPORT_INFER: u64 = 12;

pub const fn base(stage: u64) -> u64 {
    stage << SHIFT
}

pub const fn unit_bits(unit: u64) -> u64 {
    unit << (SHIFT + BITS)
}

pub const fn file(unit: u64, stage: u64) -> u64 {
    nth_file(unit, stage, 1)
}

pub const fn nth_file(unit: u64, stage: u64, n: u64) -> u64 {
    unit_bits(unit) | base(stage) | n
}
