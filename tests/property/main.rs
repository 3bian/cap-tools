// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common_riscv::capability::cheriot::Capability as Cheriot;
use cap_common_riscv::capability::y::Capability as Y;

#[test]
fn property_seeded_clojure_lisp_print_read_roundtrip() {
    let seed = 0x51a7_2026_0001u64;
    let mut rng = helpers::SeededRng::new(seed);
    let dir = helpers::TempDir::new("prop-lisp");

    for case in 0..32 {
        let a = rng.next_range(100_000);
        let b = rng.next_range(100_000);
        let src_text = format!(
            "(defn f{case} {{:inline :never}} [x u64] u64 (add.wrap x (add.wrap #u64 {a} #u64 {b})))\n"
        );
        let p1 = dir.write(&format!("in_{case}.lisp"), &src_text);
        let p2 = dir.path.join(format!("out_{case}.lisp"));

        let mut system = System::new();
        let f_in = system
            .open(p1.to_str().unwrap().as_bytes(), Access::Read)
            .ok()
            .unwrap();
        let input = Input::new(&mut system, f_in, None, 16).ok().unwrap();
        let mut nodes = Nodes::new(&mut system, dir.path.to_str().unwrap().as_bytes(), 16)
            .ok()
            .unwrap();
        let mut reader = Reader::new(input, 0, Limits::new());
        assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
        system.close(f_in);

        let f_out: File = system
            .open(p2.to_str().unwrap().as_bytes(), Access::Write)
            .ok()
            .unwrap();
        let mut output = Output::new(&mut system, f_out, 16).ok().unwrap();
        let mut printer = Printer::new();
        printer
            .datum(&mut system, &mut nodes, 0, &mut output)
            .ok()
            .unwrap();
        output.write(&mut system, b"\n").ok().unwrap();
        output.finish(&mut system).ok().unwrap();
        system.close(f_out);
        nodes.finish(&mut system);

        let mut system2 = System::new();
        let f_in2 = system2
            .open(p2.to_str().unwrap().as_bytes(), Access::Read)
            .ok()
            .unwrap();
        let input2 = Input::new(&mut system2, f_in2, None, 16).ok().unwrap();
        let mut nodes2 = Nodes::new(&mut system2, dir.path.to_str().unwrap().as_bytes(), 16)
            .ok()
            .unwrap();
        let mut reader2 = Reader::new(input2, 0, Limits::new());
        let ok = reader2.run(&mut system2, &mut nodes2).ok().unwrap();
        assert!(ok, "seed={seed:#x} case={case} failed roundtrip parse");
        system2.close(f_in2);
        nodes2.finish(&mut system2);
    }
}

#[test]
fn property_seeded_cheri_capability_bounds_monotonicity_and_shrinking() {
    let seed = 0x51a7_2026_0002u64;
    let mut rng = helpers::SeededRng::new(seed);

    for trial in 0..256 {
        let base = (rng.next_range(0x0010_0000) & !0xf) as u32;
        let len = (1 + rng.next_range(0x0004_0000)) as u32;
        let outer = Cheriot::memory_root().set_bounds(base, len).capability;
        assert!(outer.tag, "seed={seed:#x} trial={trial}");
        let outer_bounds = outer.bounds();
        let sub_off = (rng.next_range(len as u64) as u32) & !0x3;
        let max_sub = len.saturating_sub(sub_off).max(1);
        let sub_len = (1 + rng.next_range(max_sub as u64)) as u32;
        let inner = outer
            .set_bounds(base.wrapping_add(sub_off), sub_len)
            .capability;
        if inner.tag {
            let inner_bounds = inner.bounds();
            assert!(
                inner_bounds.base >= outer_bounds.base && inner_bounds.top <= outer_bounds.top,
                "seed={seed:#x} trial={trial}: CHERIoT narrowing widened bounds"
            );
        }

        let ybase = rng.next_range(0x0010_0000) & !0xf;
        let ylen = 16 + (rng.next_range(0x0004_0000) & !0xf);
        let youter = Y::root()
            .set_bounds(ybase, u128::from(ybase) + u128::from(ylen))
            .capability;
        if let Some(ob) = youter.bounds() {
            let yinner = youter
                .set_bounds(ybase, u128::from(ybase) + u128::from(ylen / 2))
                .capability;
            if yinner.tag {
                let ib = yinner.bounds().unwrap();
                assert!(
                    ib.base >= ob.base && ib.top <= ob.top,
                    "seed={seed:#x} trial={trial}: RV64Y narrowing widened bounds"
                );
            }
        }
    }

    let minimal = helpers::shrink_u64(999_999, |n| n >= 42);
    assert_eq!(minimal, 42);
}
