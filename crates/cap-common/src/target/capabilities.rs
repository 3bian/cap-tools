// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod checked;
pub mod format;

pub use crate::target::capabilities::checked::Checked;
pub use crate::target::capabilities::format::Format;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub format: Format,
    pub checked: Checked,
    pub hybrid: bool,
}

impl Capabilities {
    pub fn cheriot_hardware(&self) -> bool {
        self.format == Format::Cheriot && self.checked == Checked::Hardware
    }

    pub fn erased() -> Capabilities {
        Capabilities {
            format: Format::None,
            checked: Checked::Erased,
            hybrid: false,
        }
    }

    pub fn exist(&self) -> bool {
        self.format != Format::None
    }

    pub fn hardware(&self) -> bool {
        self.checked == Checked::Hardware
    }

    pub fn purecap(&self) -> bool {
        self.format != Format::None && !self.hybrid
    }

    pub fn revokes(&self) -> bool {
        self.format == Format::Cheriot
    }

    pub fn software(&self) -> bool {
        self.checked == Checked::Software
    }

    pub fn y_hardware(&self) -> bool {
        self.format == Format::Y && self.checked == Checked::Hardware
    }
}
