// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::error::Phrase;
use cap_riscv::isa::Extension;
use cap_riscv::isa::Isa;
use cap_riscv::isa::Xlen;

fn isa(text: &[u8]) -> Isa {
    match Isa::parse(text, b"m") {
        Ok(isa) => isa,
        Err(error) => panic!("{}", String::from_utf8_lossy(error.text())),
    }
}

fn canonical(isa: &Isa) -> Vec<u8> {
    let mut text = Phrase::new();
    isa.canonical(&mut text);
    text.bytes().to_vec()
}

#[test]
fn the_default_isas_parse() {
    let cases: [(&[u8], Xlen); 4] = [
        (b"rv32imc_zicsr_zifencei", Xlen::Rv32),
        (b"rv64imafdc_zicsr_zifencei", Xlen::Rv64),
        (b"rv32emc_zicsr_xcheriot", Xlen::Rv32),
        (b"rv64imafdcy_zicsr_zifencei", Xlen::Rv64),
    ];
    for (text, xlen) in cases {
        let parsed = isa(text);
        assert!(parsed.xlen == xlen);
        assert_eq!(canonical(&parsed), text);
    }
}

#[test]
fn g_names_its_extensions() {
    let parsed = isa(b"rv64gc");
    for extension in [
        Extension::I,
        Extension::M,
        Extension::A,
        Extension::F,
        Extension::D,
        Extension::C,
        Extension::Zicsr,
        Extension::Zifencei,
    ] {
        assert!(
            parsed.has(extension),
            "{}",
            String::from_utf8_lossy(extension.name())
        );
    }
}

#[test]
fn misa_holds_the_letters() {
    let letters = isa(b"rv32imc_zicsr_zifencei").misa() & ((1 << 26) - 1);
    let expected = (1u64 << (b'i' - b'a')) | (1 << (b'm' - b'a')) | (1 << (b'c' - b'a'));
    assert_eq!(letters, expected);
}

#[test]
fn malformed_isas_are_refused() {
    let cases: [&[u8]; 5] = [b"", b"rv16i", b"rv32", b"rv32x", b"rv32i_znotreal"];
    for text in cases {
        assert!(
            Isa::parse(text, b"m").is_err(),
            "{}",
            String::from_utf8_lossy(text)
        );
    }
}

#[test]
fn extension_names_round_trip() {
    let names: [&[u8]; 5] = [b"v", b"zba", b"zicsr", b"zfh", b"xcheriot"];
    for name in names {
        let extension = Extension::from_name(name).expect("a known extension");
        assert_eq!(extension.name(), name);
    }
    assert!(Extension::from_name(b"zzz").is_none());
}

#[test]
fn vector_extension_parses_and_sets_misa_v() {
    let parsed = isa(b"rv64imafdv");
    assert!(parsed.has(Extension::V));
    assert!(parsed.has(Extension::F));
    assert!(parsed.has(Extension::D));
    assert!(parsed.has(Extension::Zicsr));
    assert_ne!(parsed.misa() & (1u64 << (b'v' - b'a')), 0);
    assert_eq!(canonical(&parsed), b"rv64imafdv_zicsr");

    let gcv = isa(b"rv64gcv");
    assert!(gcv.has(Extension::V));
    assert_eq!(canonical(&gcv), b"rv64imafdcv_zicsr_zifencei");

    let rv32v = isa(b"rv32imfv");
    assert!(rv32v.has(Extension::V));
    assert!(rv32v.xlen == Xlen::Rv32);
}

fn canonical_target(text: &[u8]) -> Vec<u8> {
    match Isa::parse_target(text, b"m") {
        Ok(isa) => canonical(&isa),
        Err(error) => panic!("{}", String::from_utf8_lossy(error.text())),
    }
}

fn refusal(text: &[u8]) -> (u8, Vec<u8>, String) {
    let error = Isa::parse_target(text, b"m")
        .err()
        .expect("the target is refused");
    let mut words = String::from_utf8_lossy(error.text()).into_owned();
    words.push(' ');
    if let Some(help) = error.help() {
        words.push_str(&String::from_utf8_lossy(help));
    }
    (error.status.code(), error.code.to_vec(), words)
}

#[test]
fn y_joined_or_underscored_is_one_machine() {
    assert_eq!(
        canonical_target(b"rv64imacy"),
        canonical_target(b"rv64imac_y")
    );
    assert_eq!(canonical_target(b"rv64imacy"), b"rv64imacy");
}

#[test]
fn multi_letter_extensions_come_in_any_order() {
    assert_eq!(
        canonical_target(b"rv64imac_zbb_zba"),
        canonical_target(b"rv64imac_zba_zbb")
    );
    assert_eq!(canonical_target(b"rv64imac_zbb_zba"), b"rv64imac_zba_zbb");
}

#[test]
fn caps_example_has_one_canonical_spelling() {
    assert_eq!(
        canonical_target(b"rv64imaczbb_zba_y-hybrid"),
        b"rv64imacy_zba_zbb_zyhybrid"
    );
    assert_eq!(
        canonical_target(b"rv64imacy-hybrid"),
        canonical_target(b"rv64imacy_zyhybrid")
    );
}

#[test]
fn a_duplicate_extension_is_one_extension() {
    assert_eq!(
        canonical_target(b"rv64imacc"),
        canonical_target(b"rv64imac")
    );
    assert_eq!(
        canonical_target(b"rv64imac_zba_zba"),
        canonical_target(b"rv64imac_zba")
    );
    assert_eq!(
        canonical_target(b"rv64imacy_y"),
        canonical_target(b"rv64imacy")
    );
    let (status, code, _) = refusal(b"rv64imacy-hybrid-hybrid");
    assert_eq!((status, code.as_slice()), (2, &b"C004"[..]));
}

#[test]
fn caps_refusals() {
    let cases: [&[u8]; 12] = [
        b"rv64imacy_xcheriot",
        b"rv32imacy",
        b"rv32imc_xcheriot",
        b"rv64imac_xcheriot",
        b"rv64imac_zyhybrid",
        b"rv64imac-hybrid",
        b"rv64imac_zba-hybrid",
        b"rv64imaczbb-hybrid",
        b"rv32imac-hybrid",
        "rv64i\u{e9}".as_bytes(),
        b"rv32emc_xcheriot-hybrid",
        b"rv64imacy-hybird",
    ];
    for text in cases {
        let (status, code, words) = refusal(text);
        assert_eq!(
            (status, code.as_slice()),
            (2, &b"C004"[..]),
            "{}: {words}",
            String::from_utf8_lossy(text)
        );
    }
    let (status, code, words) = refusal(b"rv64imac-softcaps");
    assert_eq!((status, code.as_slice()), (2, &b"C004"[..]), "{words}");
    assert!(words.contains("--target rv64imac`"), "{words}");
    let (status, code, words) = refusal(b"rva23u64");
    assert_eq!((status, code.as_slice()), (125, &b"S002"[..]), "{words}");
    assert!(words.contains("not built"), "{words}");
}
