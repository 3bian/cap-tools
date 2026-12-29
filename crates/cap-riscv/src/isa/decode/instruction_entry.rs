// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Bases;
use crate::isa::Extension;
use crate::isa::Isa;

use super::wanted;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InstructionEntry {
    pub also: Option<Extension>,
    pub bases: Bases,
    pub extension: Extension,
    pub instead: Option<(Extension, Option<Extension>)>,
    pub mnemonic: &'static [u8],
}

impl InstructionEntry {
    pub(super) fn enabled(&self, isa: &Isa) -> bool {
        if !self.bases.includes(isa.xlen) {
            return false;
        }
        if wanted(isa, self.extension, self.also) {
            return true;
        }
        match self.instead {
            Some((extension, also)) => wanted(isa, extension, also),
            None => false,
        }
    }
}
