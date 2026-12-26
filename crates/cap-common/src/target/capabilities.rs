// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! How a target has capabilities (design D23): their format, how they are
//! checked, and whether pointers are integers with capabilities only where
//! declared. Worked out from `--target`, never typed.

/// The capability format: sizes, encoding and relocations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// CHERIoT's 64-bit capabilities.
    Cheriot,
    None,
    /// RVY's capabilities (128-bit on RV64).
    Y,
}

/// How lowering realises each capability operation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Proven when compiling, then plain addresses.
    Erased,
    /// Capability registers and instructions.
    Hardware,
    /// Checked by code, on hardware without capabilities.
    Software,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub format: Format,
    pub checked: Checked,
    /// Integer pointers, capabilities only where declared (`-hybrid`).
    pub hybrid: bool,
}

impl Format {
    pub fn name(self) -> &'static [u8] {
        match self {
            Format::Cheriot => b"cheriot",
            Format::None => b"none",
            Format::Y => b"y",
        }
    }
}

impl Checked {
    pub fn name(self) -> &'static [u8] {
        match self {
            Checked::Erased => b"erased",
            Checked::Hardware => b"hardware",
            Checked::Software => b"software",
        }
    }
}

impl Capabilities {
    /// No capabilities: proven when compiling, then erased.
    pub fn erased() -> Capabilities {
        Capabilities {
            format: Format::None,
            checked: Checked::Erased,
            hybrid: false,
        }
    }

    /// Capability registers and instructions.
    pub fn hardware(&self) -> bool {
        self.checked == Checked::Hardware
    }

    /// Capabilities checked in software (`-softcaps`).
    pub fn software(&self) -> bool {
        self.checked == Checked::Software
    }

    /// A capability format, in hardware or software.
    pub fn exist(&self) -> bool {
        self.format != Format::None
    }

    /// Every pointer a capability.
    pub fn purecap(&self) -> bool {
        self.format != Format::None && !self.hybrid
    }

    /// RVY capability instructions.
    pub fn y_hardware(&self) -> bool {
        self.format == Format::Y && self.checked == Checked::Hardware
    }

    /// CHERIoT capability instructions.
    pub fn cheriot_hardware(&self) -> bool {
        self.format == Format::Cheriot && self.checked == Checked::Hardware
    }

    /// Freed memory revoked: CHERIoT's load filter untags a capability
    /// whose base was freed, in hardware or software (soft-cheriot's
    /// `__cap_soft_revoke` keeps every freed range).
    pub fn revokes(&self) -> bool {
        self.format == Format::Cheriot
    }
}
