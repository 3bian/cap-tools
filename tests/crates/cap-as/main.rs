// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod annex;
mod assemble;
mod cfi;
mod gnu;
#[allow(dead_code)]
#[path = "../cap-common-riscv/helpers.rs"]
mod helpers;
mod lines;
mod operands;
mod rows;
mod runtime;

use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}
