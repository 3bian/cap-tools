// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapabilityException {
    AccessSystemRegisters,
    Bounds,
    Execute,
    Global,
    Invoke,
    Load,
    LoadCapability,
    Seal,
    SetCompartmentIdentifier,
    Store,
    StoreCapability,
    Tag,
    Type,
    UnalignedBase,
    UserDefined,
}

impl CapabilityException {
    pub const CAUSE: u64 = 28;
    pub const PROGRAM_COUNTER: u32 = 32;

    pub fn code(&self) -> u64 {
        match self {
            CapabilityException::AccessSystemRegisters => 0b11000,
            CapabilityException::Bounds => 0b00001,
            CapabilityException::Execute => 0b10001,
            CapabilityException::Global => 0b10000,
            CapabilityException::Invoke => 0b11001,
            CapabilityException::Load => 0b10010,
            CapabilityException::LoadCapability => 0b10100,
            CapabilityException::Seal => 0b00011,
            CapabilityException::SetCompartmentIdentifier => 0b11100,
            CapabilityException::Store => 0b10011,
            CapabilityException::StoreCapability => 0b10101,
            CapabilityException::Tag => 0b00010,
            CapabilityException::Type => 0b00100,
            CapabilityException::UnalignedBase => 0b01011,
            CapabilityException::UserDefined => 0b01000,
        }
    }

    pub fn value(&self, register: u32) -> u64 {
        (u64::from(register) << 5) | self.code()
    }
}
