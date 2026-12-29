// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod buffers;
mod child;
mod coverage;
mod export;
mod facts;
mod form_index;
mod form_stream;
mod indexes;
mod lisp;
mod nearest;
mod options;
mod reader;
mod report;
mod sha1;
mod stores;
mod streams;
mod system;
mod system_io;
mod target;
mod tool;
mod window;

use std::path::PathBuf;

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

pub fn scratch_dir(label: &str) -> PathBuf {
    let test: String = std::thread::current()
        .name()
        .unwrap_or("main")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    scratch_hygiene::managed("cap-common", &format!("{label}-{test}"))
}

pub fn pattern(length: usize) -> Vec<u8> {
    let mut state: u32 = 0x1234_5678;
    let mut out = Vec::with_capacity(length);
    for _ in 0..length {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        out.push((state >> 24) as u8);
    }
    out
}
