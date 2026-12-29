// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod trigger_extra;

use crate::isa::Xlen;
pub use crate::machine::triggers::trigger::trigger_extra::TriggerExtra;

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
