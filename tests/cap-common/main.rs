// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod child;
mod coverage;
mod export;
mod facts;
mod lisp;
mod nearest;
mod options;
mod reader;
mod report;
mod sha1;
mod stores;
mod system;
mod system_io;
mod target;
mod window;

use std::path::PathBuf;

pub fn scratch_dir(label: &str) -> PathBuf {
    let test: String = std::thread::current()
        .name()
        .unwrap_or("main")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir =
        std::env::temp_dir().join(format!("cap-common-{label}-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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
