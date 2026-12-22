// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::Text;

const ADDRESS_LIMIT: u128 = 1 << 64;
const BOTTOM_MASK: u64 = 0x3fff;
const EXPONENT_BITS: u32 = 3;
const LENGTH_MASK: u128 = (1 << 65) - 1;
const MANTISSA_BITS: u32 = 14;
const MAXIMUM_EXPONENT: i32 = 52;
const MINIMUM_EXPONENT: i32 = MAXIMUM_EXPONENT - 63;
const PERMISSION_RESERVED: u64 = 0x00f8_fc00;
const ROOT_METADATA: u64 = 0xf01f_f800_0000_0000;
const ROOT_PERMISSIONS: u64 = 0x1ff;
const SHORT_MANTISSA_MASK: u64 = 0x7ff;

pub const POINTER_MODE_BIT: u64 = 1 << 44;

pub const GRANULE_BYTES: u64 = 16;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Capability {
    pub address: u64,
    pub metadata: u64,
    pub tag: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Permissions {
    pub access_system_registers: bool,
    pub capability: bool,
    pub execute: bool,
    pub load_global: bool,
    pub load_mutable: bool,
    pub read: bool,
    pub store_local: bool,
    pub write: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PointerMode {
    Capability,
    Integer,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Decoded {
    pub permissions: Permissions,
    pub mode: PointerMode,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Unpacked {
    pub permissions: Permissions,
    pub level: u64,
    pub software: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Bounds {
    pub base: u64,
    pub top: u128,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Changed {
    pub exact: bool,
    pub capability: Capability,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Fields {
    bottom: u64,
    exponent: i32,
    internal_exponent: bool,
    top: u64,
}

fn bit_of(value: u64, index: u32) -> bool {
    value & (1 << index) != 0
}

fn place(set: bool, index: u32) -> u64 {
    u64::from(set) << index
}

impl Permissions {
    pub fn none() -> Permissions {
        Permissions {
            access_system_registers: false,
            capability: false,
            execute: false,
            load_global: false,
            load_mutable: false,
            read: false,
            store_local: false,
            write: false,
        }
    }

    pub fn decode(bits: u64) -> Option<Decoded> {
        let permissions = Permissions {
            access_system_registers: bit_of(bits, 5),
            capability: bit_of(bits, 1),
            execute: bit_of(bits, 4),
            load_global: bit_of(bits, 7),
            load_mutable: bit_of(bits, 6),
            read: bit_of(bits, 3),
            store_local: bit_of(bits, 8),
            write: bit_of(bits, 2),
        };
        let mode = if bit_of(bits, 0) {
            PointerMode::Integer
        } else {
            PointerMode::Capability
        };
        let valid = (!permissions.access_system_registers || permissions.execute)
            && (!permissions.capability || permissions.read || permissions.write)
            && (mode == PointerMode::Capability || permissions.execute)
            && (!permissions.store_local || (permissions.capability && permissions.write))
            && (!(permissions.load_global || permissions.load_mutable)
                || (permissions.capability && permissions.read));
        if valid {
            Some(Decoded { permissions, mode })
        } else {
            None
        }
    }

    pub fn encode(self, mode: PointerMode) -> u64 {
        place(self.store_local, 8)
            | place(self.load_global, 7)
            | place(self.load_mutable, 6)
            | place(self.access_system_registers, 5)
            | place(self.execute, 4)
            | place(self.read, 3)
            | place(self.write, 2)
            | place(self.capability, 1)
            | place(mode == PointerMode::Integer, 0)
    }

    pub fn legalized(self, mode: PointerMode) -> Decoded {
        let mut permissions = self;
        permissions.capability = permissions.capability && (permissions.read || permissions.write);
        permissions.load_global =
            permissions.load_global && permissions.capability && permissions.read;
        permissions.load_mutable =
            permissions.load_mutable && permissions.capability && permissions.read;
        permissions.store_local =
            permissions.store_local && permissions.capability && permissions.write;
        permissions.access_system_registers =
            permissions.access_system_registers && permissions.execute;
        let mode = if permissions.execute {
            mode
        } else {
            PointerMode::Capability
        };
        Decoded { permissions, mode }
    }

    pub fn pack(self, level: u64, software: u64) -> u64 {
        PERMISSION_RESERVED
            | place(self.read, 18)
            | place(self.execute, 17)
            | place(self.access_system_registers, 16)
            | ((software & 0xf) << 6)
            | place(self.capability, 5)
            | ((level & 1) << 4)
            | place(self.store_local, 3)
            | place(self.load_global, 2)
            | place(self.load_mutable, 1)
            | place(self.write, 0)
    }

    pub fn unpack(bits: u64) -> Unpacked {
        Unpacked {
            permissions: Permissions {
                access_system_registers: bit_of(bits, 16),
                capability: bit_of(bits, 5),
                execute: bit_of(bits, 17),
                load_global: bit_of(bits, 2),
                load_mutable: bit_of(bits, 1),
                read: bit_of(bits, 18),
                store_local: bit_of(bits, 3),
                write: bit_of(bits, 0),
            },
            level: (bits >> 4) & 1,
            software: (bits >> 6) & 0xf,
        }
    }
}

fn high(value: u64, representable: u64) -> i128 {
    if value < representable { 1 } else { 0 }
}

fn assemble(address_top: i128, correction: i128, mantissa: u64, exponent: u32) -> u128 {
    ((((address_top + correction) as u128) << (exponent + MANTISSA_BITS))
        | (u128::from(mantissa) << exponent))
        & LENGTH_MASK
}

fn encode_fields(metadata: u64, fields: Fields) -> u64 {
    let mut top_low = fields.top & 7;
    let mut bottom_low = fields.bottom & 7;
    if fields.internal_exponent {
        let encoded = ((MAXIMUM_EXPONENT - fields.exponent) as u32 as u64) & 0x3f;
        top_low = encoded >> EXPONENT_BITS;
        bottom_low = encoded & 7;
    }
    (metadata & !((1 << 27) - 1))
        | (u64::from(!fields.internal_exponent) << 26)
        | (((fields.top >> EXPONENT_BITS) & 0x1ff) << 17)
        | (top_low << 14)
        | (((fields.bottom >> EXPONENT_BITS) & SHORT_MANTISSA_MASK) << 3)
        | bottom_low
}

impl Capability {
    pub fn null() -> Capability {
        Capability {
            address: 0,
            metadata: 0,
            tag: false,
        }
    }

    pub fn root() -> Capability {
        Capability {
            address: 0,
            metadata: encode_fields(
                (0xf << 60) | (ROOT_PERMISSIONS << 44) | (1 << 43),
                Fields {
                    bottom: 0,
                    exponent: MAXIMUM_EXPONENT,
                    internal_exponent: true,
                    top: 1 << (MANTISSA_BITS - 2),
                },
            ),
            tag: true,
        }
    }

    pub fn from_parts(tag: bool, metadata: u64, address: u64) -> Capability {
        Capability {
            address,
            metadata,
            tag,
        }
    }

    fn fields(&self) -> Fields {
        let metadata = self.metadata;
        let internal_exponent = (metadata >> 26) & 1 == 0;
        let mut top_low = (metadata >> 14) & 7;
        let mut bottom_low = metadata & 7;
        let mut exponent = 0;
        if internal_exponent {
            exponent = MAXIMUM_EXPONENT - ((top_low << EXPONENT_BITS) | bottom_low) as i32;
            top_low = 0;
            bottom_low = 0;
        }
        let top = (((metadata >> 17) & 0x1ff) << EXPONENT_BITS) | top_low;
        let bottom = (((metadata >> 3) & SHORT_MANTISSA_MASK) << EXPONENT_BITS) | bottom_low;
        let carry = u64::from(top < bottom & 0xfff);
        let implied = u64::from(internal_exponent);
        let top_high = ((bottom >> (MANTISSA_BITS - 2)) + carry + implied) & 3;
        Fields {
            bottom,
            exponent,
            internal_exponent,
            top: (top_high << (MANTISSA_BITS - 2)) | top,
        }
    }

    pub fn reserved_valid(&self) -> bool {
        self.metadata & ((0x7f << 53) | (0x7fff << 28)) == 0
    }

    pub fn permission_bits(&self) -> u64 {
        (self.metadata >> 44) & 0x1ff
    }

    pub fn permissions_malformed(&self) -> bool {
        Permissions::decode(self.permission_bits()).is_none()
    }

    fn bounds_malformed(&self) -> bool {
        let fields = self.fields();
        fields.internal_exponent
            && ((fields.exponent == MAXIMUM_EXPONENT && fields.bottom != 0)
                || (fields.exponent == MAXIMUM_EXPONENT - 1
                    && (fields.bottom >> (MANTISSA_BITS - 1)) & 1 != 0)
                || fields.exponent < 0)
    }

    pub fn is_malformed(&self) -> bool {
        !self.reserved_valid() || self.permissions_malformed() || self.bounds_malformed()
    }

    pub fn bounds(&self) -> Option<Bounds> {
        if self.is_malformed() {
            return None;
        }
        let fields = self.fields();
        let exponent = fields.exponent as u32;
        let address = u128::from(self.address);
        let middle = ((address >> exponent) as u64) & BOTTOM_MASK;
        let representable = fields.bottom.wrapping_sub(1 << (MANTISSA_BITS - 2)) & BOTTOM_MASK;
        let address_high = high(middle, representable);
        let correction_base = high(fields.bottom, representable) - address_high;
        let correction_top = high(fields.top, representable) - address_high;
        let address_top = (address >> (exponent + MANTISSA_BITS)) as i128;
        let base = assemble(address_top, correction_base, fields.bottom, exponent);
        let mut top = assemble(address_top, correction_top, fields.top, exponent);
        let base_high = (base >> 63) & 1;
        let top_high = (top >> 63) & 3;
        if fields.exponent < MAXIMUM_EXPONENT - 1 && top_high.wrapping_sub(base_high) & 3 > 1 {
            top ^= 1 << 64;
        }
        Some(Bounds {
            base: (base & u128::from(u64::MAX)) as u64,
            top,
        })
    }

    pub fn bounds_infinite(&self) -> bool {
        match self.bounds() {
            Some(bounds) => bounds.base == 0 && bounds.top >= ADDRESS_LIMIT,
            None => false,
        }
    }

    pub fn base(&self) -> u64 {
        match self.bounds() {
            Some(bounds) => bounds.base,
            None => 0,
        }
    }

    pub fn top(&self) -> u128 {
        match self.bounds() {
            Some(bounds) => bounds.top,
            None => 0,
        }
    }

    pub fn length(&self) -> u128 {
        match self.bounds() {
            Some(bounds) => bounds.top - u128::from(bounds.base),
            None => 0,
        }
    }

    pub fn in_bounds(&self, address: u64, size: u64) -> bool {
        match self.bounds() {
            None => false,
            Some(bounds) => {
                let limit = if bounds.top < ADDRESS_LIMIT {
                    bounds.top
                } else {
                    ADDRESS_LIMIT
                };
                (address >= bounds.base && u128::from(address) + u128::from(size) <= limit)
                    || (bounds.base == 0 && bounds.top >= ADDRESS_LIMIT)
            }
        }
    }

    pub fn in_bounds_unwrapped(&self, address: u64, size: u64) -> bool {
        match self.bounds() {
            None => false,
            Some(bounds) => {
                address >= bounds.base && u128::from(address) + u128::from(size) <= bounds.top
            }
        }
    }

    pub fn is_root(&self) -> bool {
        self.tag && self.metadata == ROOT_METADATA
    }

    pub fn is_sealed(&self) -> bool {
        (self.metadata >> 27) & 1 != 0
    }

    pub fn level(&self) -> u64 {
        (self.metadata >> 43) & 1
    }

    pub fn software_permissions(&self) -> u64 {
        self.metadata >> 60
    }

    fn decoded_permissions(&self) -> Option<Decoded> {
        if self.is_malformed() {
            return None;
        }
        Permissions::decode(self.permission_bits())
    }

    pub fn mode(&self) -> PointerMode {
        match self.decoded_permissions() {
            Some(decoded) => decoded.mode,
            None => PointerMode::Capability,
        }
    }

    pub fn permissions(&self) -> Permissions {
        match self.decoded_permissions() {
            Some(decoded) => decoded.permissions,
            None => Permissions::none(),
        }
    }

    pub fn packed_permissions(&self) -> u64 {
        if self.is_malformed() {
            return Permissions::none().pack(0, 0);
        }
        self.permissions()
            .pack(self.level(), self.software_permissions())
    }

    pub fn is_subset_of(&self, outer: &Capability) -> bool {
        let bounds = match self.bounds() {
            Some(inner) => match outer.bounds() {
                Some(outside) => inner.base >= outside.base && inner.top <= outside.top,
                None => false,
            },
            None => false,
        };
        let permissions = match self.decoded_permissions() {
            Some(inner) => match outer.decoded_permissions() {
                Some(outside) => {
                    let inner = inner
                        .permissions
                        .pack(self.level(), self.software_permissions());
                    let outer_bits = outside
                        .permissions
                        .pack(outer.level(), outer.software_permissions());
                    inner & outer_bits == inner
                }
                None => false,
            },
            None => false,
        };
        bounds
            && permissions
            && self.level() <= outer.level()
            && self.reserved_valid()
            && outer.reserved_valid()
    }

    pub fn cleared_if(self, condition: bool) -> Capability {
        let mut capability = self;
        capability.tag = self.tag && !condition;
        capability
    }

    pub fn sealed(self) -> Capability {
        let mut capability = self;
        capability.metadata = self.metadata | (1 << 27);
        capability
    }

    pub fn unsealed(self) -> Capability {
        let mut capability = self;
        capability.metadata = self.metadata & !(1 << 27);
        capability
    }

    pub fn set_address(&self, address: u64) -> Changed {
        let mut changed = *self;
        changed.address = address;
        let exact = match self.bounds() {
            Some(before) => match changed.bounds() {
                Some(after) => before == after,
                None => false,
            },
            None => false,
        };
        Changed {
            exact,
            capability: changed,
        }
    }

    pub fn set_address_checked(self, address: u64, allow_sealed_unchanged: bool) -> Capability {
        let changed = self.set_address(address);
        changed.capability.cleared_if(
            !changed.exact
                || (self.is_sealed() && (!allow_sealed_unchanged || address != self.address))
                || self.is_malformed(),
        )
    }

    pub fn increment_address(self, delta: u64) -> Capability {
        self.set_address_checked(self.address.wrapping_add(delta), false)
    }

    pub fn set_bounds(&self, base: u64, top: u128) -> Changed {
        let extended_base = u128::from(base);
        let length = top.wrapping_sub(extended_base) & LENGTH_MASK;
        let leading = ((length >> (MANTISSA_BITS - 1)) as u64).leading_zeros() as i32 - 12;
        let exponent = MAXIMUM_EXPONENT - leading;
        let internal_exponent = exponent != 0 || (length >> (MANTISSA_BITS - 2)) & 1 == 1;
        let mut bottom = base & BOTTOM_MASK;
        let mut top_bits = (top as u64) & BOTTOM_MASK;
        let mut lost_top = false;
        let mut lost_base = false;
        let mut increment = false;
        if internal_exponent {
            let shift = exponent as u32 + EXPONENT_BITS;
            let mut short_bottom = ((extended_base >> shift) as u64) & SHORT_MANTISSA_MASK;
            let mut short_top = ((top >> shift) as u64) & SHORT_MANTISSA_MASK;
            let low_mask = (1u128 << shift) - 1;
            lost_base = extended_base & low_mask != 0;
            lost_top = top & low_mask != 0;
            if lost_top {
                short_top = short_top.wrapping_add(1) & SHORT_MANTISSA_MASK;
            }
            let short_length = short_top.wrapping_sub(short_bottom) & SHORT_MANTISSA_MASK;
            if (short_length >> (MANTISSA_BITS - EXPONENT_BITS - 1)) & 1 == 1 {
                increment = true;
                lost_base = lost_base || short_bottom & 1 == 1;
                lost_top = lost_top || short_top & 1 == 1;
                short_bottom = ((extended_base >> (shift + 1)) as u64) & SHORT_MANTISSA_MASK;
                short_top = ((((top >> (shift + 1)) as u64) & SHORT_MANTISSA_MASK)
                    + u64::from(lost_top))
                    & SHORT_MANTISSA_MASK;
            }
            bottom = short_bottom << EXPONENT_BITS;
            top_bits = short_top << EXPONENT_BITS;
        }
        let mut exponent = exponent;
        if increment {
            exponent = if exponent < MAXIMUM_EXPONENT {
                exponent + 1
            } else {
                MINIMUM_EXPONENT
            };
        }
        let changed = Capability {
            address: base,
            metadata: encode_fields(
                self.metadata,
                Fields {
                    bottom,
                    exponent,
                    internal_exponent,
                    top: top_bits,
                },
            ),
            tag: self.tag,
        };
        Changed {
            exact: !(lost_base || lost_top),
            capability: changed,
        }
    }

    pub fn representable_mask(length: u64) -> u64 {
        let changed = Capability::root().set_bounds(0, u128::from(length));
        let fields = changed.capability.fields();
        if fields.internal_exponent {
            !((1u64 << (fields.exponent as u32 + EXPONENT_BITS)) - 1)
        } else {
            u64::MAX
        }
    }

    pub fn representable_length(length: u64) -> u64 {
        let mask = Capability::representable_mask(length);
        length.wrapping_add(!mask) & mask
    }

    pub fn with_level(self, level: u64) -> Capability {
        let mut capability = self;
        capability.metadata = (self.metadata & !(1 << 43)) | ((level & 1) << 43);
        capability
    }

    pub fn with_permissions_and_mode(
        self,
        permissions: Permissions,
        mode: PointerMode,
    ) -> Capability {
        let legal = permissions.legalized(mode);
        let mut capability = self;
        capability.metadata =
            (self.metadata & !(0x1ff << 44)) | (legal.permissions.encode(legal.mode) << 44);
        capability
    }

    pub fn with_mode(self, mode: PointerMode) -> Capability {
        self.with_permissions_and_mode(self.permissions(), mode)
    }

    pub fn with_permissions(self, permissions: Permissions) -> Capability {
        self.with_permissions_and_mode(permissions, self.mode())
    }

    pub fn with_software_permissions(self, software: u64) -> Capability {
        let mut capability = self;
        capability.metadata = (self.metadata & !(0xf << 60)) | ((software & 0xf) << 60);
        capability
    }

    pub fn describe(&self, out: &mut Text) {
        out.hex_lower(u128::from(self.address));
        out.text(b" (v:");
        out.number(u64::from(self.tag));
        out.text(b" ");
        let bounds = self.bounds();
        let decoded = self.decoded_permissions();
        match bounds {
            Some(found) if decoded.is_some() => {
                out.hex_lower(u128::from(found.base));
                out.text(b"-");
                out.hex_lower(found.top);
            }
            _ => out.text(b"malformed"),
        }
        out.text(b" s:");
        out.number(u64::from(self.is_sealed()));
        out.text(b" p:");
        match decoded {
            Some(found) if bounds.is_some() => {
                let permissions = found.permissions;
                out.letters(permissions.read, b"R");
                out.letters(permissions.write, b"W");
                out.letters(permissions.capability, b"C");
                out.letters(permissions.execute, b"X");
                out.letters(permissions.load_mutable, b"Lm");
                out.letters(permissions.access_system_registers, b"Asr");
                out.letters(permissions.store_local, b"Sl");
                out.letters(permissions.load_global, b"Lg");
            }
            _ => out.text(b"malformed"),
        }
        out.text(b" sd:");
        out.hex_lower(u128::from(self.software_permissions()));
        out.text(b" g:");
        out.number(self.level());
        out.text(b" m:");
        match self.mode() {
            PointerMode::Capability => out.text(b"capability"),
            PointerMode::Integer => out.text(b"integer"),
        }
        out.text(b")");
    }
}
