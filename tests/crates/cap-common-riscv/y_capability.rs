// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::y::Capability;
use cap_common_riscv::capability::y::Permissions;
use cap_common_riscv::capability::y::PointerMode;

#[test]
fn the_null_capability_encodes_to_zero() {
    let null = Capability::null();
    assert_eq!(null.metadata, 0);
    assert!(null.bounds_infinite());
    assert!(!null.is_malformed());
    assert!(null.mode() == PointerMode::Capability);
}

#[test]
fn the_root_has_infinite_bounds_and_every_permission() {
    let root = Capability::root();
    assert_eq!(root.metadata, 0xf01f_f800_0000_0000);
    assert!(root.is_root());
    assert!(root.bounds_infinite());
    let bounds = root.bounds().expect("the root is well formed");
    assert_eq!(bounds.base, 0);
    assert_eq!(bounds.top, 1 << 64);
    assert!(root.mode() == PointerMode::Integer);
    let permissions = root.permissions();
    assert!(permissions.read && permissions.write && permissions.execute);
    assert_eq!(root.packed_permissions(), 0x00ff_ffff);
}

#[test]
fn exact_bounds_round_trip() {
    let root = Capability::root();
    for (base, length) in [
        (0x8000_0000u64, 0x10u64),
        (0x8000_1000, 0x1000),
        (0x8000_0000, 0x3ff0),
        (0x1234_0000, 0x1_0000),
    ] {
        let top = u128::from(base) + u128::from(length);
        let changed = root.set_bounds(base, top);
        assert!(changed.exact, "{base:#x} {length:#x}");
        let capability = changed.capability;
        let bounds = capability.bounds().expect("well formed");
        assert_eq!(bounds.base, base);
        assert_eq!(bounds.top, top);
        let decoded = Capability::from_parts(true, capability.metadata, capability.address);
        assert!(decoded.bounds() == capability.bounds());
    }
}

#[test]
fn inexact_bounds_round_out() {
    let changed = Capability::root().set_bounds(0x8000_0001, 0x8010_0003);
    assert!(!changed.exact);
    let bounds = changed.capability.bounds().expect("well formed");
    assert!(bounds.base <= 0x8000_0001 && bounds.top >= 0x8010_0003);
}

#[test]
fn the_representable_length_rounds_up() {
    assert_eq!(Capability::representable_length(0x10), 0x10);
    assert_eq!(Capability::representable_mask(0x10), u64::MAX);
    let length = Capability::representable_length(0x10_0001);
    assert!(length >= 0x10_0001);
    assert_eq!(length & !Capability::representable_mask(0x10_0001), 0);
}

#[test]
fn permissions_legalize_as_ypermc_does() {
    let mut permissions = Permissions::none();
    permissions.capability = true;
    permissions.load_global = true;
    let decoded = permissions.legalized(PointerMode::Integer);
    assert!(decoded.permissions == Permissions::none());
    assert!(decoded.mode == PointerMode::Capability);
}

#[test]
fn rvy_csr_addresses_match_spec() {
    use cap_common_riscv::csr;
    assert_eq!(csr::find(b"ddc"), Some(0x03f));
    assert_eq!(csr::find(b"utidc"), Some(0x07f));
    assert_eq!(csr::find(b"stidc"), Some(0x17f));
    assert_eq!(csr::find(b"vstidc"), Some(0x27f));
    assert_eq!(csr::find(b"mtidc"), Some(0x37f));
    assert_eq!(csr::find(b"drootcsel"), Some(0x7bd));
    assert_eq!(csr::find(b"drootc"), Some(0x7be));
    assert_eq!(csr::find(b"dddc"), Some(0x7bf));
    let mut i = 1;
    while i < csr::CSRS.len() {
        assert!(csr::CSRS[i - 1].0 < csr::CSRS[i].0);
        i += 1;
    }
}

#[test]
fn rvy_profile_versioning_round_trip() {
    use cap_common_riscv::flavour::{EF_RISCV_RVY_V1_0, RvyProfile};

    assert!(RvyProfile::DEFAULT == RvyProfile::V0_9_10);
    assert_eq!(RvyProfile::V0_9_10.tag(), b"rvy-0.9.10");
    assert_eq!(RvyProfile::V1_0.tag(), b"rvy-1.0");
    assert!(RvyProfile::parse(b"rvy-0.9.10") == Some(RvyProfile::V0_9_10));
    assert!(RvyProfile::parse(b"0.9.10") == Some(RvyProfile::V0_9_10));
    assert!(RvyProfile::parse(b"rvy-1.0") == Some(RvyProfile::V1_0));
    assert!(RvyProfile::parse(b"1.0") == Some(RvyProfile::V1_0));
    assert!(RvyProfile::parse(b"rvy-2.0").is_none());
    assert_eq!(RvyProfile::V0_9_10.elf_flag(), 0);
    assert_eq!(RvyProfile::V1_0.elf_flag(), EF_RISCV_RVY_V1_0);
    assert!(RvyProfile::from_elf_flags(0) == RvyProfile::V0_9_10);
    assert!(RvyProfile::from_elf_flags(EF_RISCV_RVY_V1_0) == RvyProfile::V1_0);
}
