// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;


use super::FetchWindow;
use super::Y_NULL;

#[derive(Clone, Eq, PartialEq)]
pub struct YRegisters {
    pub ddc: Y128,
    pub fetch_window: Option<FetchWindow>,
    pub mepc: Y128,
    pub mscratch: Y128,
    pub mtidc: Y128,
    pub mtvec: Y128,
    pub pcc: Y128,
    pub sepc: Y128,
    pub sscratch: Y128,
    pub stidc: Y128,
    pub stvec: Y128,
    pub utidc: Y128,
}

impl YRegisters {
    pub const BLANK: YRegisters = YRegisters {
        ddc: Y_NULL,
        fetch_window: None,
        mepc: Y_NULL,
        mscratch: Y_NULL,
        mtidc: Y_NULL,
        mtvec: Y_NULL,
        pcc: Y_NULL,
        sepc: Y_NULL,
        sscratch: Y_NULL,
        stidc: Y_NULL,
        stvec: Y_NULL,
        utidc: Y_NULL,
    };

    pub fn new(entry: u64, zyhybrid: bool) -> YRegisters {
        let root = if zyhybrid {
            Y128::root()
        } else {
            Y128::root().with_mode(PointerMode::Capability)
        };
        YRegisters {
            ddc: root,
            fetch_window: None,
            mepc: root,
            mscratch: Y128::null(),
            mtidc: Y128::null(),
            mtvec: root,
            pcc: Y128 {
                address: entry,
                metadata: root.metadata,
                tag: root.tag,
            },
            sepc: root,
            sscratch: Y128::null(),
            stidc: Y128::null(),
            stvec: root,
            utidc: Y128::null(),
        }
    }
}
