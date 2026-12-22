// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fence_i(_processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    Ok(())
}
