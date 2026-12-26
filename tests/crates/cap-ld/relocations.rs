// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_ld::table::{Check, Encoding, Family, Kind, Relocations, Row};

use crate::*;

const TEXT: u64 = 0x10000;

fn sext(v: u64, bits: u32) -> i64 {
    ((v << (64 - bits)) as i64) >> (64 - bits)
}

fn decode(e: Encoding, b: &[u8]) -> i64 {
    let i = word(b, 4);
    let h = word(b, 2);
    match e {
        Encoding::B => sext(
            ((i >> 31) & 1) << 12
                | ((i >> 7) & 1) << 11
                | ((i >> 25) & 0x3f) << 5
                | ((i >> 8) & 0xf) << 1,
            13,
        ),
        Encoding::J => sext(
            ((i >> 31) & 1) << 20
                | ((i >> 12) & 0xff) << 12
                | ((i >> 20) & 1) << 11
                | ((i >> 21) & 0x3ff) << 1,
            21,
        ),
        Encoding::Cb => sext(
            ((h >> 12) & 1) << 8
                | ((h >> 10) & 3) << 3
                | ((h >> 5) & 3) << 6
                | ((h >> 3) & 3) << 1
                | ((h >> 2) & 1) << 5,
            9,
        ),
        Encoding::Cj => sext(
            ((h >> 12) & 1) << 11
                | ((h >> 11) & 1) << 4
                | ((h >> 9) & 3) << 8
                | ((h >> 8) & 1) << 10
                | ((h >> 7) & 1) << 6
                | ((h >> 6) & 1) << 7
                | ((h >> 3) & 7) << 1
                | ((h >> 2) & 1) << 5,
            12,
        ),
        Encoding::U => sext(i & 0xffff_f000, 32),
        Encoding::I => sext(i >> 20, 12),
        Encoding::S => sext(((i >> 25) << 5) | ((i >> 7) & 0x1f), 12),
        Encoding::Pair => sext(i & 0xffff_f000, 32) + sext(word(&b[4..], 4) >> 20, 12),
        _ => panic!("not an instruction field"),
    }
}

fn template(e: Encoding, number: u32, bits: u32) -> Vec<u8> {
    let w: u32 = match e {
        Encoding::B => 0x0000_0063,
        Encoding::J => 0x0000_006f,
        Encoding::Cb => 0xc001,
        Encoding::Cj => 0xa001,
        Encoding::U => {
            if number == 26 {
                0x0000_02b7
            } else {
                0x0000_0297
            }
        }
        Encoding::I => 0x0002_8293,
        Encoding::S => {
            if bits == 64 {
                0x0002_b023
            } else {
                0x0002_a023
            }
        }
        Encoding::Pair => return [0x97u8, 0, 0, 0, 0xe7, 0x80, 0, 0].to_vec(),
        _ => panic!(),
    };
    if e == Encoding::Cb || e == Encoding::Cj {
        let mut v = (w as u16).to_le_bytes().to_vec();
        v.extend_from_slice(&[0x01, 0x00]);
        v
    } else {
        w.to_le_bytes().to_vec()
    }
}

fn rows() -> Vec<Row> {
    let table = Relocations::new().expect("tables/relocations.lisp reads");
    table.rows.iter().filter(|r| r.present).copied().collect()
}

fn testable(r: &Row) -> bool {
    !matches!(
        r.family,
        Family::Marker | Family::Dynamic | Family::Align | Family::Capability | Family::Compartment
    )
}

struct Case {
    dir: PathBuf,
    data: bool,
}

fn tls_row(n: u32) -> bool {
    matches!(n, 8 | 9 | 21 | 22 | 29 | 30 | 31 | 62 | 63 | 64)
}

fn run(row: &Row, bits: u32, target: u64, far_got: bool, label: &str) -> (Case, i32, String) {
    let n = row.number;
    let dir = scratch(&format!(
        "rel-{}-{}-{label}",
        row.name().iter().map(|&c| c as char).collect::<String>(),
        bits
    ));
    let mut o = Obj::new(bits);
    let mut args: Vec<String> = vec![
        "a.o".into(),
        "-o".into(),
        "prog".into(),
        "--text-start".into(),
        format!("{TEXT:#x}"),
    ];
    let tls = tls_row(n);
    let data = matches!(
        row.encoding,
        Encoding::Word8
            | Encoding::Word16
            | Encoding::Word32
            | Encoding::Word64
            | Encoding::Low6
            | Encoding::Uleb
    );
    if data {
        o.text(".text", &nops(1)).global("_start", ".text", 0);
        let mut bytes = vec![0x11u8; 16];
        if row.encoding == Encoding::Uleb {
            bytes[0] = 0x80;
            bytes[1] = 0x00;
            bytes[2] = 0x7f;
        }
        o.section(".data", ALLOC | WRITE, 8, &bytes);
        if row.family == Family::Uleb {
            o.rel(2, 60, "t", 0).rel(2, 61, "base", 0);
            o.undefined("base");
            args.push("--define".into());
            args.push("base=0x1000".into());
        } else {
            o.rel(0, n, "t", 0);
        }
    } else if row.label {
        let high = if n == 63 || n == 64 { 62 } else { 23 };
        let mut text = template(Encoding::U, 23, bits);
        text.extend(template(row.encoding, n, bits));
        o.text(".text", &text)
            .global("_start", ".text", 0)
            .local(".L0", ".text", 0);
        o.rel(0, high, "t", 0).rel(4, n, ".L0", 0);
    } else {
        let text = template(row.encoding, n, bits);
        o.text(".text", &text)
            .global("_start", ".text", 0)
            .rel(0, n, "t", 0);
    }
    if tls {
        o.nobits(".tbss", ALLOC | WRITE | TLS, 8, target + 8)
            .tls("t", ".tbss", target);
    } else {
        o.undefined("t");
        args.push("--define".into());
        args.push(format!("t={target:#x}"));
    }
    if far_got {
        args.push("--section-start".into());
        args.push(".got=0x90000000".into());
    }
    o.save(&dir, "a.o");
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let (status, err) = link(&dir, &argv);
    (Case { dir, data }, status, err)
}

fn expected(row: &Row, elf: &Elf, target: u64, bits: u32, data: bool) -> u64 {
    let n = row.number;
    let p = if data {
        elf.section(".data").address
    } else {
        TEXT
    };
    let word_size = bits as u64 / 8;
    let got = if elf.has(".got") {
        elf.section(".got").address
    } else {
        0
    };
    match n {
        20 | 21 | 22 | 41 | 62 | 63 | 64 => (got + word_size).wrapping_sub(p),
        16 | 17 | 18 | 19 | 23 | 24 | 25 | 44 | 45 | 57 | 59 => target.wrapping_sub(p),
        8 | 9 => target.wrapping_sub(0x800),
        _ => target,
    }
}

fn in_range_target(row: &Row) -> u64 {
    match row.encoding {
        Encoding::B | Encoding::Cb | Encoding::Cj | Encoding::J => TEXT + 0x40,
        Encoding::Low6 => 0x15,
        Encoding::Word8 => 0x5a,
        Encoding::Word16 => 0x1234,
        Encoding::Uleb => 0x1000 + 100,
        _ => {
            if tls_row(row.number) {
                0x30
            } else {
                TEXT + 0x12_3456
            }
        }
    }
}

fn wrapping_target(row: &Row) -> u64 {
    if row.label {
        return in_range_target(row) + 0xfff;
    }
    if tls_row(row.number) {
        return 0x1838;
    }
    match row.encoding {
        Encoding::Low6 => 0x1_0015,
        Encoding::Word8 | Encoding::Word16 | Encoding::Word32 => 0x1234_5678_9abc,
        _ => 0xffff_fff0_1234_5678,
    }
}

fn check_in_range(row: &Row, bits: u32) {
    check_value(row, bits, in_range_target(row));
}

fn check_value(row: &Row, bits: u32, target: u64) {
    let (case, status, err) = run(row, bits, target, false, "in");
    assert_eq!(
        status,
        0,
        "{} in range: {err}",
        String::from_utf8_lossy(row.name())
    );
    let elf = Elf::read(&case.dir.join("prog"));
    let name = String::from_utf8_lossy(row.name()).to_string();
    let want = expected(row, &elf, target, bits, case.data);
    let field = if case.data {
        elf.contents(".data").to_vec()
    } else {
        elf.contents(".text").to_vec()
    };
    match row.encoding {
        Encoding::Word8 | Encoding::Word16 | Encoding::Word32 | Encoding::Word64 => {
            let w = match row.encoding {
                Encoding::Word8 => 1,
                Encoding::Word16 => 2,
                Encoding::Word32 => 4,
                _ => 8,
            };
            let mask = if w == 8 {
                u64::MAX
            } else {
                (1u64 << (8 * w)) - 1
            };
            let old = word(&[0x11u8; 8], w);
            let got = word(&field, w);
            let expect = match row.op {
                cap_ld::table::Op::Add => old.wrapping_add(want),
                cap_ld::table::Op::Sub => old.wrapping_sub(want),
                cap_ld::table::Op::Set => want,
            } & mask;
            assert_eq!(got, expect, "{name}: {got:#x} != {expect:#x}");
        }
        Encoding::Low6 => {
            let old = 0x11u64;
            let low = match row.op {
                cap_ld::table::Op::Sub => (old & 0x3f).wrapping_sub(want),
                _ => want,
            } & 0x3f;
            assert_eq!(field[0] as u64, (old & 0xc0) | low, "{name}");
        }
        Encoding::Uleb => {
            assert_eq!(field[2], 100, "{name}: the difference in one byte");
        }
        Encoding::I | Encoding::S if row.label => {
            let hi = decode(Encoding::U, &field[0..4]);
            let lo = decode(row.encoding, &field[4..8]);
            assert_eq!((hi + lo) as u64 & 0xffff_ffff, want & 0xffff_ffff, "{name}");
        }
        Encoding::I | Encoding::S => {
            assert_eq!(
                decode(row.encoding, &field) as u64 & 0xfff,
                want & 0xfff,
                "{name}"
            );
        }
        Encoding::U => {
            let v = decode(Encoding::U, &field);
            let rounded = sext(want.wrapping_add(0x800) & 0xffff_f000, 32);
            assert_eq!(v & 0xffff_ffff, rounded & 0xffff_ffff, "{name}");
        }
        e => {
            assert_eq!(
                decode(e, &field) as u64 & 0xffff_ffff,
                want & 0xffff_ffff,
                "{name}"
            );
        }
    }
    let w = bits as usize / 8;
    match row.number {
        20 | 41 => assert_eq!(word(&elf.contents(".got")[w..], w), target, "{name} slot"),
        21 => assert_eq!(word(&elf.contents(".got")[w..], w), target, "{name} slot"),
        22 => {
            let got = elf.contents(".got");
            assert_eq!(word(&got[w..], w), 1, "{name} module");
            assert_eq!(
                word(&got[2 * w..], w),
                target.wrapping_sub(0x800) & mask(w),
                "{name} offset"
            );
        }
        62..=64 => {
            let got = elf.contents(".got");
            let resolver = word(&got[w..], w);
            assert!(resolver >= elf.section(".text").address, "{name} resolver");
            assert_eq!(word(&got[2 * w..], w), target, "{name} argument");
        }
        _ => {}
    }
}

fn mask(w: usize) -> u64 {
    if w == 8 {
        u64::MAX
    } else {
        (1u64 << (8 * w)) - 1
    }
}

fn out_of_range(row: &Row) -> Option<(u64, bool)> {
    let n = row.number;
    match row.check {
        Check::None => None,
        Check::Fit => Some((0x1000 + 200, false)),
        Check::Either => Some((0x1_0000_0000, false)),
        Check::Signed if row.family == Family::Got => Some((TEXT, true)),
        Check::Signed if n == 57 || n == 59 => Some((0x1_0000_0000, false)),
        Check::Signed => Some((TEXT + (1u64 << (row.bits - 1)), false)),
        Check::Aligned => None,
        Check::Hi20 => {
            if row.family == Family::Got {
                Some((0x40, true))
            } else if tls_row(n) || n == 26 {
                Some((0x8000_0000, false))
            } else {
                Some((TEXT + 0x8000_0000, false))
            }
        }
    }
}

#[test]
fn the_table_reads() {
    let table = Relocations::new().unwrap();
    let rows = rows();
    for name in [
        "32",
        "64",
        "BRANCH",
        "JAL",
        "CALL",
        "CALL_PLT",
        "PCREL_HI20",
        "PCREL_LO12_I",
        "PCREL_LO12_S",
        "HI20",
        "LO12_I",
        "LO12_S",
        "RVC_BRANCH",
        "RVC_JUMP",
        "ADD8",
        "ADD16",
        "ADD32",
        "ADD64",
        "SUB6",
        "SUB8",
        "SUB16",
        "SUB32",
        "SUB64",
        "SET6",
        "SET8",
        "SET16",
        "SET32",
        "32_PCREL",
        "SET_ULEB128",
        "SUB_ULEB128",
        "GOT_HI20",
        "TPREL_HI20",
        "TPREL_LO12_I",
        "TPREL_LO12_S",
        "TPREL_ADD",
        "TLS_GOT_HI20",
        "TLS_GD_HI20",
        "RELATIVE",
        "RELAX",
        "ALIGN",
        "PLT32",
        "GOT32_PCREL",
        "TLS_DTPREL32",
        "TLS_DTPREL64",
        "TLSDESC_HI20",
        "TLSDESC_LOAD_LO12",
        "TLSDESC_ADD_LO12",
        "TLSDESC_CALL",
    ] {
        assert!(
            rows.iter().any(|r| r.name() == name.as_bytes()),
            "{name} missing"
        );
    }
    for r in rows
        .iter()
        .filter(|r| r.family != Family::Capability && r.family != Family::Compartment)
    {
        assert_eq!(
            cap_common_elf::relocation_type::RelocationType::from_number(r.number).name(),
            r.name(),
            "row {}",
            r.number
        );
    }
    assert!(table.get(42).is_none());
    assert!(Relocations::read(b"(relocation \"X\" 1 static {:family :nope, :field :i})").is_none());
    assert!(Relocations::read(b"(relocation \"X\" 1 static {:field :i})").is_none());
}

fn cases() -> Vec<(String, String)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-ld/generated/relocation.lisp");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter_map(|l| l.strip_prefix("(case relocation \""))
        .map(|l| {
            let (name, rest) = l.split_once('"').unwrap();
            (
                name.to_string(),
                rest.trim().trim_end_matches(')').to_string(),
            )
        })
        .collect()
}

fn row_named(name: &str) -> Row {
    rows()
        .into_iter()
        .find(|r| r.name() == name.as_bytes())
        .unwrap()
}

#[test]
fn every_generated_case() {
    let cases = cases();
    assert_eq!(cases.len(), 120);
    for (name, case) in &cases {
        let row = row_named(name);
        assert_eq!(
            case == "in-range" || case == "out-of-range",
            row.kind == Kind::Static,
            "{name} {case}"
        );
        match case.as_str() {
            "in-range" => in_range(&row),
            "out-of-range" => out_of_range_case(&row),
            "written" => written(&row),
            "accepted" => accepted(&row),
            _ => panic!("unknown case {case}"),
        }
    }
}

fn in_range(row: &Row) {
    match row.family {
        Family::Align => align_case(2, true),
        Family::Capability => crate::capability::cheriot_table(),
        Family::Compartment => crate::cheriot::in_range(row),
        _ => {
            check_in_range(row, 64);
            if !(row.encoding == Encoding::Word64 && row.family == Family::Absolute) {
                check_in_range(row, 32);
            }
        }
    }
}

fn out_of_range_case(row: &Row) {
    let name = String::from_utf8_lossy(row.name()).to_string();
    match row.family {
        Family::Align => return align_case(0, false),
        Family::Capability => return crate::capability::misaligned(),
        Family::Compartment => return crate::cheriot::out_of_range(row),
        _ => {}
    }
    if row.check == Check::None {
        check_value(row, 64, wrapping_target(row));
        return;
    }
    let (target, far) = out_of_range(row).unwrap();
    let (_, status, err) = run(row, 64, target, far, "out");
    assert_eq!(status, 1, "{name} out of range linked");
    assert!(err.contains("K003"), "{name}: {err}");
}

fn written(row: &Row) {
    let n = row.number;
    let dir = scratch(&format!("written-{n}"));
    let mut o = Obj::new(64);
    o.text(".text", &nops(2))
        .global("_start", ".text", 0)
        .rel(0, n, "_start", 0);
    o.save(&dir, "in.o");
    let (status, err) = link(&dir, &["in.o", "-o", "prog"]);
    assert_eq!(status, 1, "type {n} in an input");
    assert!(err.contains("K005"), "{err}");
    let found = match n {
        3 => crate::kinds::pie_relocation_types(),
        5 | 7 | 9 | 11 | 12 | 58 => crate::kinds::shared_relocation_types(64),
        6 | 8 | 10 => crate::kinds::shared_relocation_types(32),
        4 => {
            let mut all = crate::kinds::shared_relocation_types(64);
            all.extend(crate::kinds::shared_relocation_types(32));
            all.extend(crate::kinds::pie_relocation_types());
            assert!(!all.contains(&4), "COPY written");
            return;
        }
        _ => panic!("no scenario writes type {n}"),
    };
    assert!(found.contains(&n), "type {n} not in {found:?}");
}

fn accepted(row: &Row) {
    let n = row.number;
    let dir = scratch(&format!("marker-{n}"));
    let mut o = Obj::new(64);
    let text = [0x13u8, 0x05, 0x15, 0x00, 0x13, 0, 0, 0];
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .rel(0, n, "_start", 0);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    assert_eq!(Elf::read(&dir.join("prog")).contents(".text"), &text);
}

#[test]
fn every_relocation_out_of_range_rv64() {
    let mut tested = Vec::new();
    for row in rows().iter().filter(|r| testable(r)) {
        let Some((target, far)) = out_of_range(row) else {
            continue;
        };
        let (_, status, err) = run(row, 64, target, far, "sweep");
        let name = String::from_utf8_lossy(row.name()).to_string();
        assert_eq!(status, 1, "{name} out of range linked");
        assert!(err.contains("K003"), "{name}: {err}");
        tested.push(name);
    }
    assert_eq!(tested.len(), 19, "{tested:?}");
}

#[test]
fn branch_eight_kib_away_is_k003() {
    let row = rows().into_iter().find(|r| r.name() == b"BRANCH").unwrap();
    let (_, status, err) = run(&row, 32, TEXT + 8192, false, "8k");
    assert_eq!(status, 1);
    assert!(
        err.contains("K003") && err.contains("R_RISCV_BRANCH"),
        "{err}"
    );
}

#[test]
fn odd_branch_target_is_k003() {
    let row = rows().into_iter().find(|r| r.name() == b"JAL").unwrap();
    let (_, status, err) = run(&row, 64, TEXT + 0x41, false, "odd");
    assert_eq!(status, 1);
    assert!(err.contains("K003") && err.contains("2-byte"), "{err}");
}

#[test]
fn deprecated_call_links_as_call_plt() {
    let mut outputs = Vec::new();
    for kind in [18u32, 19] {
        let dir = scratch(&format!("call-{kind}"));
        let mut o = Obj::new(64);
        o.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0])
            .rel(0, kind, "f", 0)
            .global("_start", ".text", 0)
            .text(".text.f", &nops(1))
            .global("f", ".text.f", 0);
        o.save(&dir, "a.o");
        link_ok(&dir, &["a.o", "-o", "prog"]);
        outputs.push(std::fs::read(dir.join("prog")).unwrap());
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[test]
fn pc_relative_pair_computes_the_address() {
    let dir = scratch("pair");
    let mut o = Obj::new(64);
    o.text(".text", &[0x17, 0x05, 0, 0, 0x13, 0x05, 0x05, 0])
        .global("_start", ".text", 0)
        .local(".L1", ".text", 0)
        .rel(0, 23, "x", 0)
        .rel(4, 24, ".L1", 0)
        .section(".data", ALLOC | WRITE, 8, &[0; 0x900])
        .object_symbol("x", ".data", 0x8f0, 8);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let text = elf.contents(".text");
    let pc = elf.section(".text").address;
    let a0 = pc
        .wrapping_add(decode(Encoding::U, &text[0..4]) as u64)
        .wrapping_add(decode(Encoding::I, &text[4..8]) as u64);
    assert_eq!(a0, elf.symbol("x"));
}

fn align_case(offset: u64, ok: bool) {
    let dir = scratch(&format!("align-{offset}"));
    let mut o = Obj::new(64);
    let text = vec![0x01, 0x00, 0x01, 0x00, 0x13, 0, 0, 0];
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .rel(0, 51, "", 0)
        .rel(offset, 43, "", 2);
    o.sections[0].align = 4;
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog", "--no-relax"]);
    if ok {
        assert_eq!(status, 0, "{err}");
    } else {
        assert_eq!(status, 1);
        assert!(
            err.contains("K003") && err.contains("does not relax"),
            "{err}"
        );
    }
}

#[test]
fn unknown_and_dynamic_types_are_k005() {
    for kind in [3u32, 5, 42, 200] {
        let dir = scratch(&format!("k005-{kind}"));
        let mut o = Obj::new(64);
        o.text(".text", &nops(2))
            .global("_start", ".text", 0)
            .rel(0, kind, "_start", 0);
        o.save(&dir, "a.o");
        let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
        assert_eq!(status, 1, "type {kind}");
        assert!(err.contains("K005"), "type {kind}: {err}");
    }
}

#[test]
fn absolute_address_in_pie_is_k005() {
    let dir = scratch("pie-hi20");
    let mut o = Obj::new(64);
    o.text(".text", &[0xb7, 0x02, 0, 0])
        .global("_start", ".text", 0)
        .rel(0, 26, "_start", 0);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog", "--pie"]);
    assert_eq!(status, 1);
    assert!(err.contains("K005") && err.contains("HI20"), "{err}");
}

#[test]
fn add_sub_pairs_give_differences() {
    let dir = scratch("addsub");
    let mut o = Obj::new(32);
    o.text(".text", &nops(5))
        .global("_start", ".text", 0)
        .local("end", ".text", 20);
    o.section(".data", ALLOC | WRITE, 4, &[0; 5])
        .rel(0, 35, "end", 0)
        .rel(0, 39, "_start", 0)
        .rel(4, 33, "end", 0)
        .rel(4, 37, "_start", 0);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let data = elf.contents(".data");
    assert_eq!(word(data, 4), 20);
    assert_eq!(data[4], 20);
}
