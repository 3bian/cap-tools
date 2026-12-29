// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod guard_permission;
pub mod guard_region;
pub mod physical_memory_protection;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::codes;
pub use crate::machine::protection::guard_permission::GuardPermission;
pub use crate::machine::protection::guard_region::GuardRegion;
pub use crate::machine::protection::physical_memory_protection::PhysicalMemoryProtection;

pub const GUARDS: usize = 32;

const ADDRESS_MATCHING: u8 = 0x18;
const ENTRY_COUNT: usize = 16;
const EXECUTE: u8 = 0x04;
const LOCKED: u8 = 0x80;
const NATURALLY_ALIGNED_FOUR: u8 = 0x10;
const NATURALLY_ALIGNED_POWER_OF_TWO: u8 = 0x18;
const READ: u8 = 0x01;
const TOP_OF_RANGE: u8 = 0x08;
const WRITE: u8 = 0x02;

fn guard_refused(spec: &[u8], reason: &[u8]) -> Error {
    Error::of(ExitStatus::Refused, &[b"`--guard ", spec, b"`: ", reason])
        .with_code(codes::FLAG_VALUE)
        .with_help(b"use `--guard ADDR,SIZE[,perm=none|r|rx]`, such as `--guard 0x80002000,0x1000,perm=none`")
}

fn parse_guard_number(text: &[u8]) -> Option<u64> {
    let text = crate::size::trim(text);
    if text.is_empty() {
        return None;
    }
    if text.len() >= 2 && text[0] == b'0' && (text[1] == b'x' || text[1] == b'X') {
        let mut normalized = [0u8; 64];
        if text.len() > normalized.len() {
            return None;
        }
        normalized[..text.len()].copy_from_slice(text);
        normalized[1] = b'x';
        return CommandLine::parse_integer(b"guard", &normalized[..text.len()]).ok();
    }
    let mut has_underscore = false;
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'_' {
            has_underscore = true;
            break;
        }
        index += 1;
    }
    if has_underscore {
        return CommandLine::parse_integer(b"guard", text).ok();
    }
    crate::size::parse(text).ok()
}
