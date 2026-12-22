// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Xlen;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Trigger {
    Disabled {
        data: u64,
        tdata2: u64,
        textra: TriggerExtra,
    },
    Etrigger {
        hit: bool,
        m: bool,
        pending: bool,
        s: bool,
        tdata2: u64,
        textra: TriggerExtra,
        u: bool,
    },
    Icount {
        active: bool,
        count: u64,
        hit: bool,
        m: bool,
        new_count: Option<u64>,
        pending: bool,
        s: bool,
        tdata2: u64,
        textra: TriggerExtra,
        u: bool,
    },
    Itrigger {
        hit: bool,
        m: bool,
        nmi: bool,
        pending: bool,
        s: bool,
        tdata2: u64,
        textra: TriggerExtra,
        u: bool,
    },
    Mcontrol6 {
        chain: bool,
        comparison: u64,
        execute: bool,
        hit: u64,
        load: bool,
        m: bool,
        match_information: Option<(u64, u64)>,
        s: bool,
        select_data: bool,
        size: u64,
        store: bool,
        tdata2: u64,
        textra: TriggerExtra,
        u: bool,
    },
}

impl Trigger {
    pub const DISABLED: u64 = 15;
    pub const ETRIGGER: u64 = 5;
    pub const HIT_AFTER_IMMEDIATELY: u64 = 3;
    pub const HIT_BEFORE: u64 = 1;
    pub const ICOUNT: u64 = 3;
    pub const ITRIGGER: u64 = 4;
    pub const MCONTROL6: u64 = 6;

    pub fn is_in_chain(&self) -> bool {
        match *self {
            Trigger::Mcontrol6 { chain: true, .. } => true,
            _ => false,
        }
    }

    pub fn new(data: u64, tdata2: u64, textra: TriggerExtra, xlen: Xlen) -> Trigger {
        Trigger::Disabled {
            data: data & Trigger::data_mask(xlen),
            tdata2,
            textra,
        }
    }

    pub fn tdata1(&self, xlen: Xlen) -> u64 {
        let top = xlen.bits();
        let (kind, fields) = match *self {
            Trigger::Disabled { data, .. } => (Trigger::DISABLED, data),
            Trigger::Etrigger { hit, m, s, u, .. } => (
                Trigger::ETRIGGER,
                flag_bit(hit, top - 6) | flag_bit(m, 9) | flag_bit(s, 7) | flag_bit(u, 6),
            ),
            Trigger::Icount {
                count,
                hit,
                m,
                pending,
                s,
                u,
                ..
            } => (
                Trigger::ICOUNT,
                flag_bit(hit, 24)
                    | (count << 10)
                    | flag_bit(m, 9)
                    | flag_bit(pending, 8)
                    | flag_bit(s, 7)
                    | flag_bit(u, 6),
            ),
            Trigger::Itrigger {
                hit, m, nmi, s, u, ..
            } => (
                Trigger::ITRIGGER,
                flag_bit(hit, top - 6)
                    | flag_bit(nmi, 10)
                    | flag_bit(m, 9)
                    | flag_bit(s, 7)
                    | flag_bit(u, 6),
            ),
            Trigger::Mcontrol6 {
                chain,
                comparison,
                execute,
                hit,
                load,
                m,
                s,
                select_data,
                size,
                store,
                u,
                ..
            } => (
                Trigger::MCONTROL6,
                (((hit >> 1) & 1) << 25)
                    | ((hit & 1) << 22)
                    | flag_bit(select_data, 21)
                    | (size << 16)
                    | flag_bit(chain, 11)
                    | (comparison << 7)
                    | flag_bit(m, 6)
                    | flag_bit(s, 4)
                    | flag_bit(u, 3)
                    | flag_bit(execute, 2)
                    | flag_bit(store, 1)
                    | flag_bit(load, 0),
            ),
        };
        (kind << (top - 4)) | fields
    }

    pub fn tdata2(&self) -> u64 {
        match *self {
            Trigger::Disabled { tdata2, .. }
            | Trigger::Etrigger { tdata2, .. }
            | Trigger::Icount { tdata2, .. }
            | Trigger::Itrigger { tdata2, .. }
            | Trigger::Mcontrol6 { tdata2, .. } => tdata2,
        }
    }

    pub fn textra(&self) -> TriggerExtra {
        match *self {
            Trigger::Disabled { textra, .. }
            | Trigger::Etrigger { textra, .. }
            | Trigger::Icount { textra, .. }
            | Trigger::Itrigger { textra, .. }
            | Trigger::Mcontrol6 { textra, .. } => textra,
        }
    }

    #[must_use]
    pub fn with_textra(self, value: TriggerExtra) -> Trigger {
        let mut trigger = self;
        match &mut trigger {
            Trigger::Disabled { textra, .. }
            | Trigger::Etrigger { textra, .. }
            | Trigger::Icount { textra, .. }
            | Trigger::Itrigger { textra, .. }
            | Trigger::Mcontrol6 { textra, .. } => *textra = value,
        }
        trigger
    }

    fn data_mask(xlen: Xlen) -> u64 {
        (1u64 << (xlen.bits() - 5)) - 1
    }
}

fn flag_bit(flag: bool, position: u32) -> u64 {
    u64::from(flag) << position
}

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

    fn is_machine_context_matched(&self, mcontext: u64, xlen: Xlen) -> bool {
        let value_mask = match xlen {
            Xlen::Rv32 => 0x3f,
            Xlen::Rv64 => 0x1fff,
        };
        self.mhselect != 4 || mcontext & value_mask == self.mhvalue & value_mask
    }

    fn is_supervisor_context_matched(&self, scontext: u64, asid: u64, xlen: Xlen) -> bool {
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
