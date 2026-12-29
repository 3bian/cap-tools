// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Xlen;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TriggerExtra {
    pub mhselect: u64,
    pub mhvalue: u64,
    pub sbytemask: u64,
    pub sselect: u64,
    pub svalue: u64,
}

impl TriggerExtra {
    pub fn bits(&self, xlen: Xlen) -> u64 {
        match xlen {
            Xlen::Rv32 => {
                ((self.mhvalue & 0x3f) << 26)
                    | (self.mhselect << 23)
                    | ((self.sbytemask & 3) << 18)
                    | ((self.svalue & 0xffff) << 2)
                    | self.sselect
            }
            Xlen::Rv64 => {
                (self.mhvalue << 51)
                    | (self.mhselect << 48)
                    | (self.sbytemask << 36)
                    | (self.svalue << 2)
                    | self.sselect
            }
        }
    }

    pub fn is_matched(&self, mcontext: u64, scontext: u64, asid: u64, xlen: Xlen) -> bool {
        self.is_machine_context_matched(mcontext, xlen)
            && self.is_supervisor_context_matched(scontext, asid, xlen)
    }

    pub fn new(value: u64, xlen: Xlen, supervisor: bool) -> TriggerExtra {
        let (mhvalue, mhselect, sbytemask, svalue, sselect) = match xlen {
            Xlen::Rv32 => (
                (value >> 26) & 0x3f,
                (value >> 23) & 7,
                (value >> 18) & 3,
                (value >> 2) & 0xffff,
                value & 3,
            ),
            Xlen::Rv64 => (
                (value >> 51) & 0x1fff,
                (value >> 48) & 7,
                (value >> 36) & 0xf,
                (value >> 2) & 0xffff_ffff,
                value & 3,
            ),
        };
        TriggerExtra {
            mhselect: if mhselect == 4 { mhselect } else { 0 },
            mhvalue,
            sbytemask: if supervisor { sbytemask } else { 0 },
            sselect: if supervisor && sselect != 3 {
                sselect
            } else {
                0
            },
            svalue: if supervisor { svalue } else { 0 },
        }
    }

    pub(super) fn is_machine_context_matched(&self, mcontext: u64, xlen: Xlen) -> bool {
        let value_mask = match xlen {
            Xlen::Rv32 => 0x3f,
            Xlen::Rv64 => 0x1fff,
        };
        self.mhselect != 4 || mcontext & value_mask == self.mhvalue & value_mask
    }

    pub(super) fn is_supervisor_context_matched(&self, scontext: u64, asid: u64, xlen: Xlen) -> bool {
        match self.sselect {
            1 => {
                let bytes = match xlen {
                    Xlen::Rv32 => 2,
                    Xlen::Rv64 => 4,
                };
                let mut byte: u32 = 0;
                while byte < bytes {
                    let shift = 8 * byte;
                    let ignored = (self.sbytemask >> byte) & 1 != 0;
                    if !ignored && (scontext >> shift) & 0xff != (self.svalue >> shift) & 0xff {
                        return false;
                    }
                    byte += 1;
                }
                true
            }
            2 => {
                let asid_mask = match xlen {
                    Xlen::Rv32 => 0x1ff,
                    Xlen::Rv64 => 0xffff,
                };
                asid == self.svalue & asid_mask
            }
            _ => true,
        }
    }
}
