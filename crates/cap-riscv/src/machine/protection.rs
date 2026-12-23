// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::codes;
use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::processor::AccessKind;

pub const GUARDS: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum GuardPermission {
    None,
    Read,
    ReadExecute,
}

impl GuardPermission {
    pub fn allows(self, access: AccessKind) -> bool {
        match self {
            GuardPermission::None => false,
            GuardPermission::Read => access == AccessKind::Load,
            GuardPermission::ReadExecute => {
                access == AccessKind::Load || access == AccessKind::Execute
            }
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            GuardPermission::None => b"none",
            GuardPermission::Read => b"r",
            GuardPermission::ReadExecute => b"rx",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct GuardRegion {
    pub base: u64,
    pub size: u64,
    pub permission: GuardPermission,
}

impl GuardRegion {
    pub const BLANK: GuardRegion = GuardRegion {
        base: 0,
        size: 0,
        permission: GuardPermission::None,
    };

    pub fn allows(&self, address: u64, length: u64, access: AccessKind) -> bool {
        if self.size == 0 || length == 0 {
            return true;
        }
        let start = address as u128;
        let end = start + (length as u128);
        let guard_start = self.base as u128;
        let guard_end = guard_start + (self.size as u128);
        if start >= guard_end || end <= guard_start {
            return true;
        }
        self.permission.allows(access)
    }

    pub fn parse(spec: &[u8]) -> Result<GuardRegion, Error> {
        let mut parts: [&[u8]; 4] = [b""; 4];
        let mut count = 0;
        let mut start = 0;
        let mut index = 0;
        while index <= spec.len() {
            if index == spec.len() || spec[index] == b',' {
                if count >= 4 {
                    return Err(guard_refused(spec, b"too many fields"));
                }
                parts[count] = &spec[start..index];
                count += 1;
                start = index + 1;
            }
            index += 1;
        }
        if count != 2 && count != 3 {
            return Err(guard_refused(spec, b"expected ADDR,SIZE[,perm=none|r|rx]"));
        }
        let base = match parse_guard_number(parts[0]) {
            Some(value) => value,
            None => return Err(guard_refused(spec, b"invalid guard address")),
        };
        let size = match parse_guard_number(parts[1]) {
            Some(value) => value,
            None => return Err(guard_refused(spec, b"invalid guard size")),
        };
        if size == 0 {
            return Err(guard_refused(spec, b"guard size must be greater than zero"));
        }
        let permission = if count == 3 {
            let field = crate::size::trim(parts[2]);
            if !field.starts_with(b"perm=") {
                return Err(guard_refused(
                    spec,
                    b"expected perm=none, perm=r or perm=rx",
                ));
            }
            let value = &field[5..];
            if value == b"none" {
                GuardPermission::None
            } else if value == b"r" {
                GuardPermission::Read
            } else if value == b"rx" {
                GuardPermission::ReadExecute
            } else {
                return Err(guard_refused(
                    spec,
                    b"unknown guard perm; use none, r or rx",
                ));
            }
        } else {
            GuardPermission::None
        };
        Ok(GuardRegion {
            base,
            size,
            permission,
        })
    }
}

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

const ADDRESS_MATCHING: u8 = 0x18;
const ENTRY_COUNT: usize = 16;
const EXECUTE: u8 = 0x04;
const LOCKED: u8 = 0x80;
const NATURALLY_ALIGNED_FOUR: u8 = 0x10;
const NATURALLY_ALIGNED_POWER_OF_TWO: u8 = 0x18;
const READ: u8 = 0x01;
const TOP_OF_RANGE: u8 = 0x08;
const WRITE: u8 = 0x02;

#[derive(Clone, Eq, PartialEq)]
pub struct PhysicalMemoryProtection {
    active: bool,
    addresses: [u64; ENTRY_COUNT],
    configurations: [u8; ENTRY_COUNT],
    ranges: [Option<(u128, u128)>; ENTRY_COUNT],
    xlen: Xlen,
}

impl PhysicalMemoryProtection {
    pub const BLANK: PhysicalMemoryProtection = PhysicalMemoryProtection {
        active: false,
        addresses: [0; ENTRY_COUNT],
        configurations: [0; ENTRY_COUNT],
        ranges: [None; ENTRY_COUNT],
        xlen: Xlen::Rv32,
    };

    pub fn allows(
        &self,
        address: u64,
        length: u64,
        access: AccessKind,
        privilege: Privilege,
    ) -> bool {
        if !self.active {
            return privilege == Privilege::Machine;
        }
        let start = address as u128;
        let end = start + (length as u128);
        let mut index = 0;
        while index < ENTRY_COUNT {
            let (base, top) = match self.ranges[index] {
                Some(range) => range,
                None => {
                    index += 1;
                    continue;
                }
            };
            let entry = index;
            index += 1;
            let overlaps = start < top && end > base;
            if !overlaps {
                continue;
            }
            let covers = start >= base && end <= top;
            if !covers {
                return false;
            }
            let configuration = self.configurations[entry];
            if privilege == Privilege::Machine && configuration & LOCKED == 0 {
                return true;
            }
            let permission = match access {
                AccessKind::Execute => EXECUTE,
                AccessKind::Load => READ,
                AccessKind::Store => WRITE,
            };
            return configuration & permission != 0;
        }
        privilege == Privilege::Machine
    }

    pub fn new(xlen: Xlen) -> PhysicalMemoryProtection {
        PhysicalMemoryProtection {
            active: false,
            addresses: [0; ENTRY_COUNT],
            configurations: [0; ENTRY_COUNT],
            ranges: [None; ENTRY_COUNT],
            xlen,
        }
    }

    pub fn read_address(&self, index: usize) -> u64 {
        if index < ENTRY_COUNT {
            self.addresses[index]
        } else {
            0
        }
    }

    pub fn read_configuration(&self, index: usize) -> Option<u64> {
        let per_register = self.registers_per_configuration();
        if self.xlen == Xlen::Rv64 && index % 2 == 1 {
            return None;
        }
        let first = index * 4;
        let mut value = 0u64;
        let mut byte = 0;
        while byte < per_register {
            let configuration = if first + byte < ENTRY_COUNT {
                self.configurations[first + byte]
            } else {
                0
            };
            value |= (configuration as u64) << (8 * byte);
            byte += 1;
        }
        Some(value)
    }

    pub fn write_address(&mut self, index: usize, value: u64) {
        if index >= ENTRY_COUNT || self.configurations[index] & LOCKED != 0 {
            return;
        }
        if index + 1 < ENTRY_COUNT
            && self.configurations[index + 1] & LOCKED != 0
            && self.configurations[index + 1] & ADDRESS_MATCHING == TOP_OF_RANGE
        {
            return;
        }
        let width = match self.xlen {
            Xlen::Rv32 => 30,
            Xlen::Rv64 => 54,
        };
        self.addresses[index] = value & ((1u64 << width) - 1);
        self.refresh();
    }

    pub fn write_configuration(&mut self, index: usize, value: u64) -> bool {
        let per_register = self.registers_per_configuration();
        if self.xlen == Xlen::Rv64 && index % 2 == 1 {
            return false;
        }
        let first = index * 4;
        let mut byte = 0;
        while byte < per_register {
            let entry = first + byte;
            byte += 1;
            if entry >= ENTRY_COUNT || self.configurations[entry] & LOCKED != 0 {
                continue;
            }
            let mut configuration = ((value >> (8 * (byte - 1))) & 0xff) as u8 & !0x60;
            if configuration & READ == 0 && configuration & WRITE != 0 {
                configuration &= !(READ | WRITE | EXECUTE);
            }
            self.configurations[entry] = configuration;
        }
        self.refresh();
        true
    }

    fn refresh(&mut self) {
        let mut active = false;
        let mut index = 0;
        while index < ENTRY_COUNT {
            self.ranges[index] = self.range(index);
            active = active || self.ranges[index].is_some();
            index += 1;
        }
        self.active = active;
    }

    fn range(&self, index: usize) -> Option<(u128, u128)> {
        let address = self.addresses[index] as u128;
        match self.configurations[index] & ADDRESS_MATCHING {
            TOP_OF_RANGE => {
                let base = if index == 0 {
                    0
                } else {
                    (self.addresses[index - 1] as u128) << 2
                };
                let top = address << 2;
                if base >= top { None } else { Some((base, top)) }
            }
            NATURALLY_ALIGNED_FOUR => Some((address << 2, (address << 2) + 4)),
            NATURALLY_ALIGNED_POWER_OF_TWO => {
                let mask = address ^ (address + 1);
                let base = (address & !mask) << 2;
                Some((base, base + ((mask + 1) << 2)))
            }
            _ => None,
        }
    }

    fn registers_per_configuration(&self) -> usize {
        match self.xlen {
            Xlen::Rv32 => 4,
            Xlen::Rv64 => 8,
        }
    }
}
