// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn mret(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    processor.return_from_machine()
}

#[inline(always)]
pub fn wfi(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    processor.wait_for_interrupt()
}
