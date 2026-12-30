// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};

use crate::scratch_dir;

fn target(flags: &[(&str, &str)]) -> Result<Target, (String, String)> {
    let dir = scratch_dir("target");
    let mut system = System::new();
    let mut t = Target::new();
    for (flag, value) in flags {
        match t.parse(flag.as_bytes(), value.as_bytes()) {
            Ok(true) => {}
            Ok(false) => panic!("{flag} is not a target flag"),
            Err(p) => {
                return Err((
                    String::from_utf8_lossy(p.code).into(),
                    String::from_utf8_lossy(p.text()).into(),
                ));
            }
        }
    }
    match t.check(&mut system, dir.to_str().unwrap().as_bytes()) {
        Ok(()) => Ok(t),
        Err(p) => Err((
            String::from_utf8_lossy(p.code).into(),
            String::from_utf8_lossy(p.text()).into(),
        )),
    }
}

fn isa(t: &Target) -> String {
    let mut out = [0u8; 2048];
    let n = t.isa.isa_string(&mut out);
    String::from_utf8(out[..n].to_vec()).unwrap()
}

fn written(t: &Target) -> String {
    let mut out = [0u8; 4096];
    let n = t.write(&mut out);
    String::from_utf8(out[..n].to_vec()).unwrap()
}

fn refused(flags: &[(&str, &str)]) -> (String, String) {
    match target(flags) {
        Ok(t) => panic!("{flags:?} was accepted as {}", written(&t)),
        Err(e) => e,
    }
}

fn named(t: &Target) -> (String, String) {
    let mut out = [0u8; 2048];
    let n = t.name(&mut out);
    let name = String::from_utf8(out[..n].to_vec()).unwrap();
    let n = t.named.isa_string(&mut out);
    (name, String::from_utf8(out[..n].to_vec()).unwrap())
}

fn ok(name: &str) -> Target {
    match target(&[("--target", name)]) {
        Ok(t) => t,
        Err((code, text)) => panic!("{name}: {code} {text}"),
    }
}

fn capabilities(t: &Target) -> String {
    let c = t.capabilities;
    format!(
        "{} {} {}",
        String::from_utf8_lossy(c.format.name()),
        String::from_utf8_lossy(c.checked.name()),
        c.hybrid
    )
}

#[test]
fn extension_order_does_not_matter() {
    let a = ok("rv64imac_zbb_zba");
    let b = ok("rv64imac_zba_zbb");
    let c = ok("rv64icam_zba_zbb");
    assert_eq!(written(&a), written(&b));
    assert_eq!(written(&a), written(&c));
    assert_eq!(isa(&a), "rv64imac_zba_zbb_zca");
    assert_eq!(named(&a).1, "rv64imac_zba_zbb");
}

#[test]
fn defaults() {
    let t = target(&[]).ok().unwrap();
    assert_eq!(
        written(&t),
        "(target {:name \"rv64imac\" :isa \"rv64imac\" :abi :lp64 :capabilities {:format :none :checked :erased :hybrid false} :code-model :medlow :environment :hosted :allow-draft {}})"
    );
    let o = crate::lisp::read(written(&t).as_bytes());
    assert!(o.errors.is_empty());
}

#[test]
fn the_recorded_target() {
    let t = ok("rv64imac-softcaps");
    assert!(
        written(&t).starts_with("(target {:name \"rv64imac-softcaps\" :isa \"rv64imac\" :abi :lp64 :capabilities {:format :y :checked :software :hybrid false}"),
        "{}",
        written(&t)
    );
}

#[test]
fn profile_shorthand() {
    let t = ok("rva23u64");
    for e in [
        "i", "m", "a", "f", "d", "c", "v", "zba", "zbb", "zbs", "zicond", "zcb", "zfa", "zca",
        "zcd", "zicsr",
    ] {
        assert!(t.has(e.as_bytes()), "{e}");
    }
    assert!(t.has(b"rv64"));
    assert!(!t.has(b"zcf"));
    let t = ok("rvi20u32");
    assert!(t.has(b"rv32") && t.has(b"i") && !t.has(b"m"));
    assert_eq!(refused(&[("--target", "rva99u64")]).0, "C004");
    let g = ok("rv64g");
    assert_eq!(isa(&g), "rv64imafd_zicsr_zifencei");
    let p = ok("rva23u64y");
    assert!(p.has(b"cheri") && p.has(b"rvy") && p.has(b"v") && p.has(b"purecap"));
    assert_eq!(capabilities(&p), "y hardware false");
    // Pinned RISC-V Y profiles (OPT-017, Evidence Boundary 1)
    let p64y = ok("rv64y");
    assert!(p64y.has(b"rv64") && p64y.has(b"cheri") && p64y.has(b"rvy") && p64y.has(b"zba"));
    let plya = ok("rv64lya");
    assert!(
        plya.has(b"rv64")
            && plya.has(b"cheri")
            && plya.has(b"rvy")
            && plya.has(b"zicbom")
            && plya.has(b"zicboz")
            && plya.has(b"zkt")
    );
    assert_eq!(refused(&[("--target", "rv32y")]).0, "C004");
}

#[test]
fn every_valid_target_row() {
    for (given, name, recorded, caps, abi) in [
        (
            "rv64imac",
            "rv64imac",
            "rv64imac",
            "none erased false",
            "lp64",
        ),
        (
            "rv32emc",
            "rv32emc",
            "rv32emc",
            "none erased false",
            "ilp32e",
        ),
        (
            "rv64gcy",
            "rv64imafdcy_zicsr_zifencei",
            "rv64imafdcy_zicsr_zifencei",
            "y hardware false",
            "lp64d",
        ),
        (
            "rv64imacy",
            "rv64imacy",
            "rv64imacy",
            "y hardware false",
            "lp64",
        ),
        (
            "rv64imac_y",
            "rv64imacy",
            "rv64imacy",
            "y hardware false",
            "lp64",
        ),
        (
            "rv64imacy-hybrid",
            "rv64imacy_zyhybrid-hybrid",
            "rv64imacy_zyhybrid",
            "y hardware true",
            "lp64",
        ),
        (
            "rv64imacy_zyhybrid",
            "rv64imacy_zyhybrid",
            "rv64imacy_zyhybrid",
            "y hardware false",
            "lp64",
        ),
        (
            "rv32emc_xcheriot",
            "rv32emc_xcheriot",
            "rv32emc_xcheriot",
            "cheriot hardware false",
            "ilp32e",
        ),
        (
            "rv64imac-softcaps",
            "rv64imac-softcaps",
            "rv64imac",
            "y software false",
            "lp64",
        ),
        (
            "rv64imac-softcaps-hybrid",
            "rv64imac-softcaps-hybrid",
            "rv64imac",
            "y software true",
            "lp64",
        ),
        (
            "rv64imac-hybrid-softcaps",
            "rv64imac-softcaps-hybrid",
            "rv64imac",
            "y software true",
            "lp64",
        ),
        (
            "rv32imac-softcaps",
            "rv32imac-softcaps",
            "rv32imac",
            "cheriot software false",
            "ilp32",
        ),
        (
            "rv32emc-softcaps",
            "rv32emc-softcaps",
            "rv32emc",
            "cheriot software false",
            "ilp32e",
        ),
        (
            "rv64imaczbb_zba_y-hybrid",
            "rv64imacy_zba_zbb_zyhybrid-hybrid",
            "rv64imacy_zba_zbb_zyhybrid",
            "y hardware true",
            "lp64",
        ),
        (
            "rv64emc",
            "rv64emc",
            "rv64emc",
            "none erased false",
            "lp64e",
        ),
        (
            "rv64imafc",
            "rv64imafc",
            "rv64imafc",
            "none erased false",
            "lp64f",
        ),
        (
            "rv32imafdc",
            "rv32imafdc",
            "rv32imafdc",
            "none erased false",
            "ilp32d",
        ),
    ] {
        let t = ok(given);
        assert_eq!(
            named(&t),
            (name.to_string(), recorded.to_string()),
            "{given}"
        );
        assert_eq!(capabilities(&t), caps, "{given}");
        assert_eq!(
            String::from_utf8_lossy(t.abi.unwrap().name()),
            abi,
            "{given}"
        );
    }
    assert_eq!(
        written(&ok("rv64gcy")),
        written(&ok("rv64imafdcy_zicsr_zifencei"))
    );
    assert_eq!(
        written(&ok("rv64imacy-hybrid")),
        written(&ok("rv64imac_zyhybrid_y-hybrid"))
    );
}

#[test]
fn pointer_models_and_features() {
    let soft = ok("rv64imac-softcaps");
    for f in ["rv64", "m", "a", "c", "rvy", "purecap", "soft-caps"] {
        assert!(soft.has(f.as_bytes()), "{f}");
    }
    for f in ["cheri", "zbb", "hybrid", "cheriot", "zcy"] {
        assert!(!soft.has(f.as_bytes()), "{f}");
    }
    let plain = ok("rv64imac");
    for f in ["soft-caps", "cheri", "purecap", "hybrid", "rvy", "cheriot"] {
        assert!(!plain.has(f.as_bytes()), "{f}");
    }
    for f in ["riscv", "rv64", "m", "a", "c", "lp64", "medlow", "hosted"] {
        assert!(plain.has(f.as_bytes()), "{f}");
    }
    let y = ok("rv64imacy");
    assert!(y.has(b"rvy") && y.has(b"cheri") && y.has(b"purecap") && y.has(b"zcy"));
    assert!(!y.has(b"zcd") && !y.has(b"sealing-otypes") && !y.has(b"store-local"));
    let h = ok("rv64imacy-hybrid");
    assert!(h.has(b"hybrid") && !h.has(b"purecap") && !h.has(b"zcy") && h.has(b"zyhybrid"));
    let on_hybrid_hardware = ok("rv64imacy_zyhybrid");
    assert!(on_hybrid_hardware.has(b"purecap") && !on_hybrid_hardware.has(b"hybrid"));
    let sh = ok("rv64imac-softcaps-hybrid");
    assert!(sh.has(b"hybrid") && !sh.has(b"purecap") && !sh.has(b"zyhybrid"));
    let c = ok("rv32emc_xcheriot");
    for f in [
        "cheri",
        "cheriot",
        "purecap",
        "rv32",
        "rve",
        "sealing-otypes",
        "load-filter",
        "store-local",
        "revocation",
        "ilp32e",
    ] {
        assert!(c.has(f.as_bytes()), "{f}");
    }
    assert!(!c.has(b"soft-caps") && !c.has(b"rvy") && !c.has(b"zcf"));
    let s = ok("rv32imc-softcaps");
    assert!(s.has(b"soft-caps") && s.has(b"cheriot") && !s.has(b"cheri") && s.has(b"ilp32"));
    for f in [
        "sealing-otypes",
        "load-filter",
        "store-local",
        "revocation",
        "purecap",
    ] {
        assert!(s.has(f.as_bytes()), "{f}");
    }
    assert!(!soft.has(b"load-filter") && !soft.has(b"sealing-otypes"));
    let t = target(&[("--code-model", "medany"), ("--environment", "kernel")])
        .ok()
        .unwrap();
    assert!(t.has(b"medany") && t.has(b"kernel") && !t.has(b"hosted"));
}

#[test]
fn every_refused_target_row() {
    for (given, wants) in [
        (
            "rv64imacy-softcaps",
            &["rv64imacy`", "rv64imac-softcaps`"][..],
        ),
        (
            "rv32emc_xcheriot-softcaps",
            &["rv32emc_xcheriot`", "rv32emc-softcaps`"][..],
        ),
        (
            "rv32emc_xcheriot-hybrid",
            &["purecap only", "`rv32emc_xcheriot`"][..],
        ),
        (
            "rv32imac-softcaps-hybrid",
            &["purecap only", "`rv32imac-softcaps`"][..],
        ),
        (
            "rv64imac-hybrid",
            &["rv64imacy-hybrid", "rv64imac-softcaps-hybrid"][..],
        ),
        ("rv64imacy_xcheriot", &["two capability formats"][..]),
        ("rv64imac_xcheriot", &["RV32E only"][..]),
        ("rv32imac_xcheriot", &["RV32E only"][..]),
        ("rv32imacy", &["RV64 only", "rv32imac-softcaps"][..]),
        ("rv64emcy", &["rv64i"][..]),
        (
            "rv64imac-sofcaps",
            &["unknown variant `sofcaps`", "did you mean `softcaps`"][..],
        ),
        ("rv64imac-hybird", &["did you mean `hybrid`"][..]),
        ("rv64imac-", &["unknown variant"][..]),
        ("rv64imac-softcaps-softcaps", &["twice"][..]),
        ("rv64imac_zyhybrid", &["zyhybrid is part of Y"][..]),
        ("rv64imafdc_zcmp", &["zcd", "zcmp"][..]),
        ("rv64imafdc_zcmt", &["zcd", "zcmt"][..]),
        ("rv32imafc_zclsd", &["zcf", "zclsd"][..]),
        ("rv64imacy_zcmp", &["zcy", "zcmp"][..]),
        ("rv32emc_zclsd_xcheriot", &["zclsd", "CHERIoT"][..]),
        ("rvq99", &["neither an ISA string nor a profile"][..]),
    ] {
        let (code, text) = refused(&[("--target", given)]);
        assert_eq!(code, "C004", "{given}: {text}");
        for w in wants {
            assert!(text.contains(w), "{given}: {text}");
        }
    }
    assert!(target(&[("--target", "rv32emc_zclsd")]).is_ok());
    assert!(target(&[("--target", "rv32emc_xcheriot")]).is_ok());
    assert!(target(&[("--target", "rv64imac_zcmp")]).is_ok());
    assert!(target(&[("--target", "rv64imac_zcmp-softcaps")]).is_ok());
}

#[test]
fn implied_extensions() {
    let t = ok("rv32imafc");
    assert!(t.has(b"zca") && t.has(b"zcf") && t.has(b"zicsr") && !t.has(b"zcd"));
    let t = ok("rv64imafdc");
    assert!(t.has(b"zcd") && !t.has(b"zcf") && t.has(b"lp64d"));
    let t = ok("rv64imab");
    assert!(t.has(b"zba") && t.has(b"zbb") && t.has(b"zbs"));
    let t = ok("rv64imafdcy");
    assert!(t.has(b"zcy") && !t.has(b"zcd"));
    let t = ok("rv64imafdcy-hybrid");
    assert!(!t.has(b"zcy") && t.has(b"zcd"));
}

#[test]
fn cross_build_is_decided_by_the_target() {
    let t = ok("rv32imc");
    assert!(t.has(b"rv32") && !t.has(b"rv64") && t.has(b"ilp32"));
}

#[test]
fn abi_must_match() {
    for (isa, abi) in [
        ("rv32imac", "lp64"),
        ("rv64imac", "lp64d"),
        ("rv32imac", "ilp32e"),
        ("rv64emc", "lp64"),
        ("rv32emc_xcheriot", "ilp32"),
    ] {
        assert_eq!(
            refused(&[("--target", isa), ("--abi", abi)]).0,
            "C004",
            "{isa} {abi}"
        );
    }
    assert!(target(&[("--target", "rv32emc"), ("--abi", "ilp32e")]).is_ok());
    let t = ok("rv64emc");
    assert!(t.has(b"lp64e") && t.has(b"rve") && t.has(b"rv64"));
    assert!(target(&[("--target", "rv64imafdc"), ("--abi", "lp64")]).is_ok());
    assert!(target(&[("--target", "rv64imafdcy"), ("--abi", "lp64")]).is_ok());
}

#[test]
fn capability_abi_names_are_ordinary_bad_values() {
    for abi in ["l64pc128", "l64pc128d", "il32pc64", "il32pc64e", "cheriot"] {
        let (code, text) = refused(&[("--abi", abi)]);
        assert_eq!(code, "C002", "{abi}");
        assert!(
            text.contains("lp64, lp64f, lp64d, lp64e, ilp32, ilp32f, ilp32d or ilp32e"),
            "{abi}: {text}"
        );
        assert!(!text.contains("--target"), "{abi}: {text}");
    }
}

#[test]
fn riscv64y_linux_gnu_triples_map_to_purecap_l64pc128d() {
    for triple in ["riscv64y-linux-gnu", "riscv64y-unknown-linux-gnu"] {
        let t = ok(triple);
        assert_eq!(named(&t).0, "rv64imafdcy", "{triple}");
        assert_eq!(capabilities(&t), "y hardware false", "{triple}");
        assert!(t.capabilities.purecap(), "{triple}");
        assert!(t.capabilities.y_hardware(), "{triple}");
        assert!(t.has(b"rv64"), "{triple}");
        assert!(t.has(b"rvy"), "{triple}");
        assert!(t.has(b"purecap"), "{triple}");
        assert!(t.has(b"cheri"), "{triple}");
        assert!(t.has(b"lp64d"), "{triple}");
        assert!(t.has(b"hosted"), "{triple}");
        assert!(t.has(b"a"), "{triple}");
        assert!(t.has(b"d"), "{triple}");
        assert!(t.has(b"c"), "{triple}");
        assert_eq!(
            t.dynamic_linker(),
            b"/lib/ld-linux-riscv64-l64pc128d.so.1",
            "{triple}"
        );
    }
    let rv64 = ok("rv64imafdc");
    assert_eq!(rv64.dynamic_linker(), b"/lib/ld-linux-riscv64-lp64d.so.1");
}

#[test]
fn the_old_flags_are_not_target_flags() {
    for flag in ["--cheri", "--pointers"] {
        let mut t = Target::new();
        assert_eq!(t.parse(flag.as_bytes(), b"y").ok(), Some(false), "{flag}");
        assert!(
            !TARGET_FLAGS.iter().any(|f| f.name == flag.as_bytes()),
            "{flag}"
        );
    }
}

#[test]
fn bad_flag_values_are_c002() {
    for (flag, value) in [
        ("--code-model", "large"),
        ("--abi", "eabi"),
        ("--environment", "moon"),
        ("--allow-draft", "y"),
        ("--allow-draft", "=1"),
    ] {
        assert_eq!(refused(&[(flag, value)]).0, "C002", "{flag} {value}");
    }
}

#[test]
fn allow_draft() {
    let t = target(&[("--allow-draft", "y=0.9.10,p=a97ddb2")])
        .ok()
        .unwrap();
    assert!(t.allows(b"y", b"0.9.10"));
    assert!(t.allows(b"y", b"0.9.10-draft"));
    assert!(!t.allows(b"y", b"0.9.11"));
    assert!(t.allows(b"p", b"a97ddb2"));
    assert!(!t.allows(b"q", b"1"));
    assert!(written(&t).ends_with(":allow-draft {y \"0.9.10\" p \"a97ddb2\"}})"));
}

#[test]
fn requirements() {
    use cap_common::lisp::nodes::Nodes;
    use cap_common::target::requirement::Requirement;
    let t = target(&[("--target", "rv64imac_zba"), ("--allow-draft", "y=0.9.10")])
        .ok()
        .unwrap();
    let dir = scratch_dir("requirements");
    let cases = [
        ("rv64", Some(true)),
        ("zbb", Some(false)),
        ("(and rv64 zba (not cheri))", Some(true)),
        ("(or rv32 (and zbb m))", Some(false)),
        ("(or rv32 m)", Some(true)),
        ("(version y \"0.9.10-draft\")", Some(true)),
        ("(version y \"0.9.11\")", Some(false)),
        ("(version y = \"0.9.10\")", Some(true)),
        ("(version y != \"0.9.10\")", Some(false)),
        ("(version y >= \"0.9.9\")", Some(true)),
        ("(version y > \"0.9.10\")", Some(false)),
        ("(version y < \"0.10\")", Some(true)),
        ("(version y <= \"0.9.2\")", Some(false)),
        ("(version y > \"0.9\")", Some(true)),
        ("(version p >= \"1\")", Some(false)),
        ("(version y ~ \"0.9.10\")", None),
        ("(version y >= 9)", None),
        ("(not a b)", None),
        ("\"rv64\"", None),
        ("(frob rv64)", None),
    ];
    for (text, expected) in cases {
        let path = dir.join("r.lisp");
        std::fs::write(&path, text).unwrap();
        let mut system = System::new();
        let file = system
            .open(
                path.to_str().unwrap().as_bytes(),
                cap_common::system::access::Access::Read,
            )
            .ok()
            .unwrap();
        let input = cap_common::window::input::Input::new(&mut system, file, None, 2)
            .ok()
            .unwrap();
        let mut reader = cap_common::lisp::reader::Reader::new(
            input,
            0,
            cap_common::lisp::limits::Limits::new(),
        );
        let mut nodes = Nodes::new(&mut system, dir.to_str().unwrap().as_bytes(), 2)
            .ok()
            .unwrap();
        assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
        let got = Requirement::holds(&mut system, &mut nodes, 0, &t)
            .ok()
            .unwrap();
        assert_eq!(got, expected, "{text}");
    }
}
