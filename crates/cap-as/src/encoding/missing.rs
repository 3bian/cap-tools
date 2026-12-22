// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::{CHERIOT, RVY};

fn module_in(file: &'static [u8], name: &[u8]) -> Option<&'static [u8]> {
    let mut module: &'static [u8] = b"";
    let mut at = 0;
    while at < file.len() {
        let mut end = at;
        while end < file.len() && file[end] != b'\n' {
            end += 1;
        }
        let line = &file[at..end];
        if line.starts_with(b"(table ") {
            let mut i = 0;
            while i + 9 < line.len() && !line[i..].starts_with(b":modules ") {
                i += 1;
            }
            if line[i..].starts_with(b":modules ") {
                let mut s = i + 9;
                if s < line.len() && line[s] == b'[' {
                    s += 1;
                }
                let mut e = s;
                while e < line.len() && !b") ],}".contains(&line[e]) {
                    e += 1;
                }
                module = &file[at + s..at + e];
            }
        }
        let head = if line.starts_with(b"(insn ") {
            6
        } else if line.starts_with(b"(alias ") {
            7
        } else {
            0
        };
        if head > 0
            && line[head..].starts_with(name)
            && line.len() > head + name.len()
            && line[head + name.len()] == b' '
        {
            return Some(module);
        }
        at = end + 1;
    }
    None
}

pub fn module(flavour: Flavour, name: &[u8]) -> Option<&'static [u8]> {
    if flavour != Flavour::Cheriot
        && let Some(m) = module_in(CHERIOT, name)
    {
        return Some(m);
    }
    if flavour != Flavour::Y
        && let Some(m) = module_in(RVY, name)
    {
        return Some(m);
    }
    None
}
