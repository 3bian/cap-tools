// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability;

use super::CHERIOT_NULL;

#[derive(Clone, Eq, PartialEq)]
pub struct CapabilityRegisters {
    pub ibex_cpuctrlsts: u64,
    pub ibex_secureseed: u64,
    pub mepcc: Capability,
    pub mscratchc: Capability,
    pub mshwm: u64,
    pub mshwmb: u64,
    pub mtcc: Capability,
    pub mtdc: Capability,
    pub pcc: Capability,
}

impl CapabilityRegisters {
    pub const BLANK: CapabilityRegisters = CapabilityRegisters {
        ibex_cpuctrlsts: 0,
        ibex_secureseed: 0,
        mepcc: CHERIOT_NULL,
        mscratchc: CHERIOT_NULL,
        mshwm: 0,
        mshwmb: 0,
        mtcc: CHERIOT_NULL,
        mtdc: CHERIOT_NULL,
        pcc: CHERIOT_NULL,
    };

    pub fn new() -> CapabilityRegisters {
        CapabilityRegisters {
            ibex_cpuctrlsts: 0,
            ibex_secureseed: 0,
            mepcc: Capability::executable_root(),
            mscratchc: Capability::sealing_root(),
            mshwm: 0,
            mshwmb: 0,
            mtcc: Capability::executable_root(),
            mtdc: Capability::memory_root(),
            pcc: Capability::executable_root(),
        }
    }
}
