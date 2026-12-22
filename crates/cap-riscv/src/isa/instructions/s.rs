// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn sfence_vma(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    processor.fence_virtual_memory()
}

#[inline(always)]
pub fn sret(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    processor.return_from_supervisor()
}
