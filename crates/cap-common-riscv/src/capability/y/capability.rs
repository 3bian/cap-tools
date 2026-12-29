// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::Text;

use super::ADDRESS_LIMIT;
use super::BOTTOM_MASK;
use super::Bounds;
use super::Changed;
use super::Decoded;
use super::EXPONENT_BITS;
use super::Fields;
use super::LENGTH_MASK;
use super::MANTISSA_BITS;
use super::MAXIMUM_EXPONENT;
use super::MINIMUM_EXPONENT;
use super::Permissions;
use super::PointerMode;
use super::ROOT_METADATA;
use super::ROOT_PERMISSIONS;
use super::SHORT_MANTISSA_MASK;
use super::assemble;
use super::encode_fields;
use super::high;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Capability {
    pub address: u64,
    pub metadata: u64,
    pub tag: bool,
}

impl Capability {
    pub fn base(&self) -> u64 {
        match self.bounds() {
            Some(bounds) => bounds.base,
            None => 0,
        }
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

    pub fn cleared_if(self, condition: bool) -> Capability {
        let mut capability = self;
        capability.tag = self.tag && !condition;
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

    pub fn from_parts(tag: bool, metadata: u64, address: u64) -> Capability {
        Capability {
            address,
            metadata,
            tag,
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

    pub fn increment_address(self, delta: u64) -> Capability {
        self.set_address_checked(self.address.wrapping_add(delta), false)
    }

    pub fn is_malformed(&self) -> bool {
        !self.reserved_valid() || self.permissions_malformed() || self.bounds_malformed()
    }

    pub fn is_root(&self) -> bool {
        self.tag && self.metadata == ROOT_METADATA
    }

    pub fn is_sealed(&self) -> bool {
        (self.metadata >> 27) & 1 != 0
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

    pub fn length(&self) -> u128 {
        match self.bounds() {
            Some(bounds) => bounds.top - u128::from(bounds.base),
            None => 0,
        }
    }

    pub fn level(&self) -> u64 {
        (self.metadata >> 43) & 1
    }

    pub fn mode(&self) -> PointerMode {
        match self.decoded_permissions() {
            Some(decoded) => decoded.mode,
            None => PointerMode::Capability,
        }
    }

    pub fn null() -> Capability {
        Capability {
            address: 0,
            metadata: 0,
            tag: false,
        }
    }

    pub fn packed_permissions(&self) -> u64 {
        if self.is_malformed() {
            return Permissions::none().pack(0, 0);
        }
        self.permissions()
            .pack(self.level(), self.software_permissions())
    }

    pub fn permission_bits(&self) -> u64 {
        (self.metadata >> 44) & 0x1ff
    }

    pub fn permissions(&self) -> Permissions {
        match self.decoded_permissions() {
            Some(decoded) => decoded.permissions,
            None => Permissions::none(),
        }
    }

    pub fn permissions_malformed(&self) -> bool {
        Permissions::decode(self.permission_bits()).is_none()
    }

    pub fn representable_length(length: u64) -> u64 {
        let mask = Capability::representable_mask(length);
        length.wrapping_add(!mask) & mask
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

    pub fn reserved_valid(&self) -> bool {
        self.metadata & ((0x7f << 53) | (0x7fff << 28)) == 0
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

    pub fn sealed(self) -> Capability {
        let mut capability = self;
        capability.metadata = self.metadata | (1 << 27);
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

    pub fn software_permissions(&self) -> u64 {
        self.metadata >> 60
    }

    pub fn top(&self) -> u128 {
        match self.bounds() {
            Some(bounds) => bounds.top,
            None => 0,
        }
    }

    pub fn unsealed(self) -> Capability {
        let mut capability = self;
        capability.metadata = self.metadata & !(1 << 27);
        capability
    }

    pub fn with_level(self, level: u64) -> Capability {
        let mut capability = self;
        capability.metadata = (self.metadata & !(1 << 43)) | ((level & 1) << 43);
        capability
    }

    pub fn with_mode(self, mode: PointerMode) -> Capability {
        self.with_permissions_and_mode(self.permissions(), mode)
    }

    pub fn with_permissions(self, permissions: Permissions) -> Capability {
        self.with_permissions_and_mode(permissions, self.mode())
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

    pub fn with_software_permissions(self, software: u64) -> Capability {
        let mut capability = self;
        capability.metadata = (self.metadata & !(0xf << 60)) | ((software & 0xf) << 60);
        capability
    }

    pub(super) fn bounds_malformed(&self) -> bool {
        let fields = self.fields();
        fields.internal_exponent
            && ((fields.exponent == MAXIMUM_EXPONENT && fields.bottom != 0)
                || (fields.exponent == MAXIMUM_EXPONENT - 1
                    && (fields.bottom >> (MANTISSA_BITS - 1)) & 1 != 0)
                || fields.exponent < 0)
    }

    pub(super) fn decoded_permissions(&self) -> Option<Decoded> {
        if self.is_malformed() {
            return None;
        }
        Permissions::decode(self.permission_bits())
    }

    pub(super) fn fields(&self) -> Fields {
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
}
