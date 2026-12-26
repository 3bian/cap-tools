// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_riscv::capability::cheriot::Capability as Cheriot;
use cap_common_riscv::capability::y::Capability as Y;
use cap_infer::retrofit::{
    FfiParamMeta, LifetimeMode, Loan, OriginSet, QuarantineKind, SpatialClass, SpatialProfile,
    WildnessGraph, classify_quarantine, emit_rust_ffi_signature,
};
use cap_policy::cheriot_audit::{
    NetworkStackPolicy, SealedSocketCap, SynthesizedPerms, audit_malloc_key_trailing_zeros,
    audit_network_stack_valid, audit_sealing_header_type, audit_synthesized_permissions,
};
use cap_query::graph::Graph;

#[test]
fn unit_cap_common_clojure_reader_boundaries() {
    let dir = helpers::TempDir::new("unit-reader");
    let src = dir.write("sample.lisp", "(defn f [x #u32 0 y #i32 -1] u64 0xff)\n");
    let mut system = System::new();
    let f = system
        .open(src.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(&mut system, f, None, 16).ok().unwrap();
    let mut nodes = Nodes::new(&mut system, dir.path.to_str().unwrap().as_bytes(), 16)
        .ok()
        .unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let more = reader.run(&mut system, &mut nodes).ok().unwrap();
    assert!(more, "valid Clojure-style CAP LISP must parse");
    system.close(f);
    nodes.finish(&mut system);
}

#[test]
fn unit_cap_common_riscv_capability_boundary_values() {
    for (base, len) in [(0u32, 0u32), (0x1000, 1), (0x1000, 64), (0x8000_0000, 4096)] {
        let c = Cheriot::memory_root().set_bounds(base, len);
        assert!(
            c.capability.tag,
            "valid bounds ({base:#x}, {len}) must stay tagged"
        );
    }
    for (base, len) in [
        (0u64, 0u64),
        (0x1000, 1),
        (0x8000_0000, 0x1000),
        (0x8000_0000, 0x1000_0000),
    ] {
        let top = u128::from(base) + u128::from(len);
        let c = Y::root().set_bounds(base, top);
        assert!(
            c.capability.tag,
            "valid Y bounds ({base:#x}, {len}) must stay tagged"
        );
    }
}

#[test]
fn unit_cap_infer_retrofitting_lattice_and_polonius() {
    assert!(
        classify_quarantine(b"__ptrcheck_abi_assume_unsafe_indexable()")
            == QuarantineKind::AbiAssumeUnsafeIndexable
    );
    assert!(SpatialClass::Single.join(SpatialClass::Buffer) == SpatialClass::Buffer);
    let mut wg = WildnessGraph::new(2);
    wg.mark_wild(0);
    wg.add_flow(0, 1);
    wg.solve();
    assert_eq!(wg.top_unlock_root(), Some((0, 2)));

    let mut origins = OriginSet::new();
    origins.add(Loan::new(1));
    origins.mark_moved(1);
    assert!(origins.check_use(LifetimeMode::Strict).is_err());

    let prof = SpatialProfile::new(2, true);
    assert!(!prof.should_warn(true, b"argv", true, false));
    assert!(!prof.should_warn(false, b"end", false, true));
    let mut out = [0u8; 128];
    let params = [FfiParamMeta {
        name: b"buf",
        elem_ty: b"u8",
        is_mut: false,
        lifetimebound: true,
        noescape: false,
        has_count: true,
    }];
    let n = emit_rust_ffi_signature(b"view", &params, Some(b"u8"), false, &mut out);
    assert_eq!(&out[..n], b"pub fn view<'a>(buf: &'a [u8]) -> &'a u8");
}

#[test]
fn unit_cap_query_and_cap_policy_cheriot_audit() {
    let mut g = Graph::new(3);
    assert!(g.add_edge(0, 1, 32, 8, false));
    g.mark_indirect_call(1);
    g.mark_callback_target(2);
    let r = g.reachable(0, 16);
    assert!(r.indirect_call_reached);
    assert!(r.reached[2]);

    let allowed = SynthesizedPerms {
        permits_load: true,
        permits_store: true,
        permits_load_mutable: true,
        permits_load_store_capabilities: false,
    };
    assert!(audit_synthesized_permissions(allowed, allowed).is_ok());
    assert!(audit_sealing_header_type(0x0000_0003, 0x7).is_ok());
    assert!(audit_sealing_header_type(0x0000_0007, 0x3).is_err());
    assert!(audit_malloc_key_trailing_zeros(&[0u8; 20]).is_ok());

    let sockets = [SealedSocketCap {
        owner_compartment: b"app",
        host: b"10.0.2.2",
        port: 443,
        is_tcp: true,
        sealed: true,
    }];
    let owners: [&[u8]; 1] = [b"firewall"];
    let ports = [443u16];
    let net = NetworkStackPolicy {
        tcpip_owner: b"tcpip",
        firewall_owner: b"firewall",
        ethernet_mmio_owners: &owners,
        sockets: &sockets,
        allowed_ports: &ports,
    };
    assert!(audit_network_stack_valid(&net).is_ok());
}
