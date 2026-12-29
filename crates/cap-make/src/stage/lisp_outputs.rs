// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct LispOutputs<'a> {
    pub asm_opt: Option<&'a [u8]>,
    pub lowered: Option<&'a [u8]>,
    pub opt: Option<&'a [u8]>,
    pub source: Option<&'a [u8]>,
}

impl<'a> LispOutputs<'a> {
    pub fn any(&self) -> bool {
        self.source.is_some()
            || self.opt.is_some()
            || self.lowered.is_some()
            || self.asm_opt.is_some()
    }

    pub fn none() -> LispOutputs<'a> {
        LispOutputs {
            asm_opt: None,
            lowered: None,
            opt: None,
            source: None,
        }
    }
}
