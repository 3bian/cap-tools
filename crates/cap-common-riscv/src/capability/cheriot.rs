// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::Text;

const ADDRESS_MASK: u64 = 0xffff_ffff;
const BAND_GAP_EXPONENT: u32 = 14;
const LENGTH_MASK: u64 = 0x1_ffff_ffff;
const MANTISSA_BITS: u32 = 9;
const MANTISSA_MASK: u64 = 0x1ff;
const MAXIMUM_EXPONENT: u32 = 24;
const RESET_TOP: u16 = 0x100;
const STORED_MAXIMUM_EXPONENT: u64 = 0xf;
const WIDE_MANTISSA_MASK: u64 = 0x3ff;

pub const GRANULE_BYTES: u64 = 8;

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Capability {
    pub access_system_registers: bool,
    pub address: u32,
    pub base_mantissa: u16,
    pub execute: bool,
    pub exponent: u32,
    pub global: bool,
    pub load: bool,
    pub load_global: bool,
    pub load_mutable: bool,
    pub load_store_capability: bool,
    pub object_type: u32,
    pub reserved: bool,
    pub seal: bool,
    pub store: bool,
    pub store_local: bool,
    pub tag: bool,
    pub top_mantissa: u16,
    pub unseal: bool,
    pub user0: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Bounds {
    pub base: u64,
    pub top: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Changed {
    pub exact: bool,
    pub capability: Capability,
}

#[derive(Clone, Copy)]
struct Mantissas {
    base: u64,
    top: u64,
    low_mask: u64,
    lost_top: bool,
}

fn bit_of(value: u64, index: u32) -> bool {
    value & (1 << index) != 0
}

fn place(set: bool, index: u32) -> u64 {
    u64::from(set) << index
}

fn significant_bits(value: u32) -> u32 {
    32 - value.leading_zeros()
}

fn mantissas(base: u64, top: u64, exponent: u32) -> Mantissas {
    let low_mask = (1u64 << exponent) - 1;
    let lost_top = top & low_mask != 0;
    let mut top_mantissa = (top >> exponent) & WIDE_MANTISSA_MASK;
    if lost_top {
        top_mantissa = top_mantissa.wrapping_add(1) & WIDE_MANTISSA_MASK;
    }
    Mantissas {
        base: (base >> exponent) & WIDE_MANTISSA_MASK,
        top: top_mantissa,
        low_mask,
        lost_top,
    }
}

impl Capability {
    pub fn null() -> Capability {
        Capability {
            access_system_registers: false,
            address: 0,
            base_mantissa: 0,
            execute: false,
            exponent: 0,
            global: false,
            load: false,
            load_global: false,
            load_mutable: false,
            load_store_capability: false,
            object_type: 0,
            reserved: false,
            seal: false,
            store: false,
            store_local: false,
            tag: false,
            top_mantissa: 0,
            unseal: false,
            user0: false,
        }
    }

    fn maximum_bounds() -> Capability {
        let mut capability = Capability::null();
        capability.exponent = MAXIMUM_EXPONENT;
        capability.global = true;
        capability.tag = true;
        capability.top_mantissa = RESET_TOP;
        capability
    }

    pub fn executable_root() -> Capability {
        let mut capability = Capability::maximum_bounds();
        capability.access_system_registers = true;
        capability.execute = true;
        capability.load = true;
        capability.load_global = true;
        capability.load_mutable = true;
        capability.load_store_capability = true;
        capability
    }

    pub fn memory_root() -> Capability {
        let mut capability = Capability::maximum_bounds();
        capability.load = true;
        capability.load_global = true;
        capability.load_mutable = true;
        capability.load_store_capability = true;
        capability.store = true;
        capability.store_local = true;
        capability
    }

    pub fn sealing_root() -> Capability {
        let mut capability = Capability::maximum_bounds();
        capability.seal = true;
        capability.unseal = true;
        capability.user0 = true;
        capability
    }

    pub fn decode(tag: bool, bits: u64) -> Capability {
        let permissions = (bits >> 57) & 0x3f;
        let compressed_type = ((bits >> 54) & 7) as u32;
        let stored_exponent = (bits >> 50) & 0xf;
        let mut capability = Capability::null();
        capability.address = (bits & ADDRESS_MASK) as u32;
        capability.base_mantissa = ((bits >> 32) & MANTISSA_MASK) as u16;
        capability.exponent = if stored_exponent == STORED_MAXIMUM_EXPONENT {
            MAXIMUM_EXPONENT
        } else {
            stored_exponent as u32
        };
        capability.global = bit_of(permissions, 5);
        capability.reserved = bits >> 63 != 0;
        capability.tag = tag;
        capability.top_mantissa = ((bits >> 41) & MANTISSA_MASK) as u16;
        let format = permissions & 0x1f;
        let executable = format >> 3 == 0b01;
        if format >> 3 == 0b11 {
            capability.load = true;
            capability.load_store_capability = true;
            capability.store = true;
            capability.store_local = bit_of(permissions, 2);
            capability.load_mutable = bit_of(permissions, 1);
            capability.load_global = bit_of(permissions, 0);
        } else if format >> 2 == 0b101 {
            capability.load = true;
            capability.load_store_capability = true;
            capability.load_mutable = bit_of(permissions, 1);
            capability.load_global = bit_of(permissions, 0);
        } else if format == 0b10000 {
            capability.store = true;
            capability.load_store_capability = true;
        } else if format >> 2 == 0b100 {
            capability.load = bit_of(permissions, 1);
            capability.store = bit_of(permissions, 0);
        } else if executable {
            capability.execute = true;
            capability.load = true;
            capability.load_store_capability = true;
            capability.access_system_registers = bit_of(permissions, 2);
            capability.load_mutable = bit_of(permissions, 1);
            capability.load_global = bit_of(permissions, 0);
        } else {
            capability.user0 = bit_of(permissions, 2);
            capability.seal = bit_of(permissions, 1);
            capability.unseal = bit_of(permissions, 0);
        }
        let high = if executable || compressed_type == 0 {
            0
        } else {
            8
        };
        capability.object_type = high | compressed_type;
        capability
    }

    pub fn encode(&self) -> u64 {
        let mut permissions: u64 = place(self.global, 5);
        if self.execute && self.load && self.load_store_capability {
            permissions |= (0b01 << 3)
                | place(self.access_system_registers, 2)
                | place(self.load_mutable, 1)
                | place(self.load_global, 0);
        } else if self.load && self.load_store_capability && self.store {
            permissions |= (0b11 << 3)
                | place(self.store_local, 2)
                | place(self.load_mutable, 1)
                | place(self.load_global, 0);
        } else if self.load && self.load_store_capability {
            permissions |= (0b101 << 2) | place(self.load_mutable, 1) | place(self.load_global, 0);
        } else if self.store && self.load_store_capability {
            permissions |= 0b10000;
        } else if self.load || self.store {
            permissions |= (0b100 << 2) | place(self.load, 1) | place(self.store, 0);
        } else {
            permissions |= place(self.user0, 2) | place(self.seal, 1) | place(self.unseal, 0);
        }
        let stored_exponent = if self.exponent == MAXIMUM_EXPONENT {
            STORED_MAXIMUM_EXPONENT
        } else {
            u64::from(self.exponent) & 0xf
        };
        (place(self.reserved, 63))
            | (permissions << 57)
            | ((u64::from(self.object_type) & 7) << 54)
            | (stored_exponent << 50)
            | ((u64::from(self.top_mantissa) & MANTISSA_MASK) << 41)
            | ((u64::from(self.base_mantissa) & MANTISSA_MASK) << 32)
            | u64::from(self.address)
    }

    pub fn metadata(&self) -> u64 {
        self.encode() >> 32
    }

    pub fn from_parts(tag: bool, metadata: u64, address: u64) -> Capability {
        Capability::decode(tag, (metadata << 32) | (address & ADDRESS_MASK))
    }

    pub fn normalized(&self) -> Capability {
        Capability::decode(self.tag, self.encode())
    }

    pub fn bounds(&self) -> Bounds {
        let exponent = self.exponent;
        let address = u64::from(self.address);
        let address_middle = (address >> exponent) & MANTISSA_MASK;
        let address_high = u32::from(address_middle < u64::from(self.base_mantissa));
        let top_high = u32::from(self.top_mantissa < self.base_mantissa);
        let address_top = (address >> (exponent + MANTISSA_BITS)) as u32;
        let base_upper = address_top.wrapping_sub(address_high);
        let top_upper = address_top
            .wrapping_add(top_high)
            .wrapping_sub(address_high);
        let base = ((u64::from(base_upper) << (MANTISSA_BITS + exponent))
            | (u64::from(self.base_mantissa) << exponent))
            & ADDRESS_MASK;
        let top = ((u64::from(top_upper) << (MANTISSA_BITS + exponent))
            | (u64::from(self.top_mantissa) << exponent))
            & LENGTH_MASK;
        Bounds { base, top }
    }

    pub fn base(&self) -> u64 {
        self.bounds().base
    }

    pub fn top(&self) -> u64 {
        self.bounds().top
    }

    pub fn length(&self) -> u64 {
        let bounds = self.bounds();
        bounds.top.wrapping_sub(bounds.base) & LENGTH_MASK
    }

    pub fn bounds_equal(&self, other: &Capability) -> bool {
        self.bounds() == other.bounds()
    }

    pub fn in_bounds(&self, address: u32, size: u64) -> bool {
        let bounds = self.bounds();
        let address = u64::from(address);
        address >= bounds.base && address + size <= bounds.top
    }

    pub fn is_sealed(&self) -> bool {
        self.object_type != 0
    }

    pub fn forward_sentry(&self) -> bool {
        self.object_type >= 1 && self.object_type <= 3
    }

    pub fn forward_inherit_sentry(&self) -> bool {
        self.object_type == 1
    }

    pub fn backward_sentry(&self) -> bool {
        self.object_type == 4 || self.object_type == 5
    }

    pub fn cleared_if(self, condition: bool) -> Capability {
        let mut capability = self;
        capability.tag = self.tag && !condition;
        capability
    }

    pub fn sealed_as(self, object_type: u32) -> Capability {
        let mut capability = self;
        capability.object_type = object_type;
        capability
    }

    pub fn unsealed(self) -> Capability {
        self.sealed_as(0)
    }

    pub fn permissions(&self) -> u32 {
        (u32::from(self.user0) << 11)
            | (u32::from(self.seal) << 10)
            | (u32::from(self.unseal) << 9)
            | (u32::from(self.execute) << 8)
            | (u32::from(self.access_system_registers) << 7)
            | (u32::from(self.load_store_capability) << 6)
            | (u32::from(self.load) << 5)
            | (u32::from(self.store_local) << 4)
            | (u32::from(self.load_mutable) << 3)
            | (u32::from(self.store) << 2)
            | (u32::from(self.load_global) << 1)
            | u32::from(self.global)
    }

    pub fn with_permissions(self, permissions: u32) -> Capability {
        let bits = u64::from(permissions);
        let mut capability = self;
        capability.access_system_registers = bit_of(bits, 7);
        capability.execute = bit_of(bits, 8);
        capability.global = bit_of(bits, 0);
        capability.load = bit_of(bits, 5);
        capability.load_global = bit_of(bits, 1);
        capability.load_mutable = bit_of(bits, 3);
        capability.load_store_capability = bit_of(bits, 6);
        capability.seal = bit_of(bits, 10);
        capability.store = bit_of(bits, 2);
        capability.store_local = bit_of(bits, 4);
        capability.unseal = bit_of(bits, 9);
        capability.user0 = bit_of(bits, 11);
        capability
    }

    pub fn set_address(&self, address: u32) -> Changed {
        let mut changed = *self;
        changed.address = address;
        Changed {
            exact: self.bounds_equal(&changed),
            capability: changed,
        }
    }

    pub fn set_address_checked(&self, address: u32) -> Capability {
        let changed = self.set_address(address);
        changed
            .capability
            .cleared_if(!changed.exact || self.is_sealed())
    }

    pub fn increment_address(&self, delta: u32) -> Changed {
        self.set_address(self.address.wrapping_add(delta))
    }

    pub fn set_bounds(&self, base: u32, length: u32) -> Changed {
        let extended_base = u64::from(base);
        let top = extended_base + u64::from(length);
        let length_exponent = significant_bits(length >> MANTISSA_BITS);
        let mut exponent = if length_exponent > BAND_GAP_EXPONENT {
            MAXIMUM_EXPONENT
        } else {
            length_exponent
        };
        let mut found = mantissas(extended_base, top, exponent);
        if found.top.wrapping_sub(found.base) & WIDE_MANTISSA_MASK > 0b01_1111_1111 {
            exponent = if exponent < BAND_GAP_EXPONENT {
                exponent + 1
            } else {
                MAXIMUM_EXPONENT
            };
            found = mantissas(extended_base, top, exponent);
        }
        let lost_base = extended_base & found.low_mask != 0;
        let mut changed = *self;
        changed.address = base;
        changed.base_mantissa = (found.base & MANTISSA_MASK) as u16;
        changed.exponent = exponent;
        changed.top_mantissa = (found.top & MANTISSA_MASK) as u16;
        Changed {
            exact: !(lost_base || found.lost_top),
            capability: changed,
        }
    }

    pub fn set_bounds_round_down(&self, base: u32, length: u32) -> Capability {
        let top = u64::from(base) + u64::from(length);
        let length_exponent = significant_bits(length >> MANTISSA_BITS);
        let base_exponent = u64::from(base).trailing_zeros().min(32);
        let mut exponent = length_exponent.min(base_exponent);
        if exponent > BAND_GAP_EXPONENT {
            exponent = BAND_GAP_EXPONENT;
        }
        let base_mantissa = (u64::from(base) >> exponent) & MANTISSA_MASK;
        let top_mantissa = if length_exponent > base_exponent || length_exponent > BAND_GAP_EXPONENT
        {
            base_mantissa.wrapping_sub(1) & MANTISSA_MASK
        } else {
            (top >> length_exponent) & MANTISSA_MASK
        };
        let mut changed = *self;
        changed.address = base;
        changed.base_mantissa = base_mantissa as u16;
        changed.exponent = exponent;
        changed.top_mantissa = top_mantissa as u16;
        changed
    }

    pub fn representable_mask(length: u32) -> u32 {
        let changed = Capability::memory_root().set_bounds(0, length);
        let exponent = changed.capability.exponent;
        if exponent >= 32 {
            0
        } else {
            u32::MAX.wrapping_shl(exponent)
        }
    }

    pub fn representable_length(length: u32) -> u32 {
        let mask = Capability::representable_mask(length);
        length.wrapping_add(!mask) & mask
    }

    pub fn describe(&self, out: &mut Text) {
        let bounds = self.bounds();
        out.hex(u64::from(self.address), 8);
        out.text(b" (v:");
        out.number(u64::from(self.tag));
        out.text(b" ");
        out.hex(bounds.base, 8);
        out.text(b"-");
        out.hex(bounds.top, 9);
        out.text(b" l:");
        out.hex(self.length(), 9);
        out.text(b" o:");
        out.hex(u64::from(self.object_type), 0);
        out.text(b" p:");
        out.flag(self.global, b'G');
        out.text(b" ");
        out.flag(self.load, b'R');
        out.flag(self.store, b'W');
        out.flag(self.load_store_capability, b'c');
        out.flag(self.load_mutable, b'm');
        out.flag(self.load_global, b'g');
        out.flag(self.store_local, b'l');
        out.text(b" ");
        out.flag(self.execute, b'X');
        out.flag(self.access_system_registers, b'a');
        out.text(b" ");
        out.flag(self.seal, b'S');
        out.flag(self.unseal, b'U');
        out.flag(self.user0, b'0');
        out.text(b")");
    }
}
