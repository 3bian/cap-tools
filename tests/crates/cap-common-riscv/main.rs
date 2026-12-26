// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod builtin;
mod capabilities;
mod encoding;
mod fuzz;
mod helpers;
mod pack;
mod semantics;
mod tables;
mod validate;
mod y_capability;

use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}
