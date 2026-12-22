// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::processor::AccessKind;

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
