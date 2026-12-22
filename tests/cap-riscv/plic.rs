// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::devices::plic::Plic;

const CLAIM: u64 = 0x20_0000 + 4;
const CONTEXT_BASE: u64 = 0x20_0000;
const ENABLE_BASE: u64 = 0x2000;

fn counted(plic: &Plic) -> bool {
    plic.pending_count == plic.pending_sources()
}

#[test]
fn claim_and_complete_keep_the_count() {
    let mut plic = Box::new(Plic::new(1));
    plic.write(10 * 4, 4, 3);
    plic.write(20 * 4, 4, 5);
    plic.write(ENABLE_BASE, 4, 1 << 10 | 1 << 20);
    assert!(!plic.context_pending(0));
    plic.set_level(10, true);
    plic.set_level(10, true);
    plic.set_level(20, true);
    assert!(counted(&plic) && plic.pending_count == 2);
    assert!(plic.context_pending(0));
    assert_eq!(plic.read(CLAIM, 4), 20);
    assert!(counted(&plic) && plic.context_pending(0));
    assert_eq!(plic.read(CLAIM, 4), 10);
    assert!(counted(&plic) && !plic.context_pending(0));
    assert_eq!(plic.read(CLAIM, 4), 0);
    plic.set_level(20, false);
    plic.write(CLAIM, 4, 20);
    plic.write(CLAIM, 4, 10);
    assert!(counted(&plic) && plic.pending_count == 1);
    assert_eq!(plic.read(CLAIM, 4), 10);
    plic.set_level(10, false);
    plic.write(CLAIM, 4, 10);
    plic.set_level(20, true);
    plic.write(CONTEXT_BASE, 4, 5);
    assert!(counted(&plic) && !plic.context_pending(0));
}
