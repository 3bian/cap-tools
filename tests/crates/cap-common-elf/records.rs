// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::note::Note;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;

use crate::{scratch_dir, target};

fn header(bits: u32) -> Header {
    let mut h = Header::new(bits, Header::EXECUTABLE);
    h.entry = if bits == 64 {
        0x1122_3344_5566_7788
    } else {
        0x1122_3344
    };
    h.segments = Header::size(bits) as u64;
    h.sections = 0x1000;
    h.flags = Header::RVC | Header::FLOAT_DOUBLE;
    h.segment_count = 2;
    h.section_count = 9;
    h.names = 8;
    h
}

#[test]
fn header_bytes() {
    #[rustfmt::skip]
    let elf64: [u8; 64] = [
        0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        2, 0, 0xf3, 0, 1, 0, 0, 0,
        0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11,
        0x40, 0, 0, 0, 0, 0, 0, 0,
        0, 0x10, 0, 0, 0, 0, 0, 0,
        5, 0, 0, 0, 0x40, 0, 0x38, 0,
        2, 0, 0x40, 0, 9, 0, 8, 0,
    ];
    #[rustfmt::skip]
    let elf32: [u8; 52] = [
        0x7f, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        2, 0, 0xf3, 0, 1, 0, 0, 0,
        0x44, 0x33, 0x22, 0x11, 0x34, 0, 0, 0, 0, 0x10, 0, 0,
        5, 0, 0, 0, 0x34, 0, 0x20, 0, 2, 0, 0x28, 0, 9, 0, 8, 0,
    ];
    let mut out = [0u8; 64];
    assert_eq!(header(64).write(&mut out).ok(), Some(64));
    assert_eq!(out, elf64);
    assert!(Header::read(&elf64).ok() == Some(header(64)));
    assert_eq!(header(32).write(&mut out).ok(), Some(52));
    assert_eq!(out[..52], elf32);
    assert!(Header::read(&elf32).ok() == Some(header(32)));
}

#[test]
fn header_refusals() {
    let mut good = [0u8; 64];
    header(64).write(&mut good).ok().unwrap();
    let mut bad = good;
    bad[0] = 0;
    assert!(Header::read(&bad).err() == Some(Error::Format));
    bad = good;
    bad[4] = 3;
    assert!(Header::read(&bad).err() == Some(Error::Format));
    bad = good;
    bad[5] = 2;
    assert!(Header::read(&bad).err() == Some(Error::Format));
    bad = good;
    bad[0x3a] = 40;
    assert!(Header::read(&bad).err() == Some(Error::Format));
    assert!(Header::read(&good[..60]).err() == Some(Error::Truncated));
    let mut wide = header(32);
    wide.entry = 1 << 32;
    assert!(wide.write(&mut good).err() == Some(Error::Layout));
}

fn section(bits: u32) -> Section {
    let mut s = Section::new(
        0x11,
        SectionType::Rela,
        Flags::new(Flags::INFO_LINK),
        0x48,
        if bits == 64 { 8 } else { 4 },
    );
    s.address = 0x2000;
    s.offset = 0x300;
    s.link = 6;
    s.info = 1;
    s.entry_size = Relocation::size(bits) as u64;
    s
}

#[test]
fn section_bytes() {
    #[rustfmt::skip]
    let elf64: [u8; 64] = [
        0x11, 0, 0, 0, 4, 0, 0, 0,
        0x40, 0, 0, 0, 0, 0, 0, 0,
        0, 0x20, 0, 0, 0, 0, 0, 0,
        0, 3, 0, 0, 0, 0, 0, 0,
        0x48, 0, 0, 0, 0, 0, 0, 0,
        6, 0, 0, 0, 1, 0, 0, 0,
        8, 0, 0, 0, 0, 0, 0, 0,
        24, 0, 0, 0, 0, 0, 0, 0,
    ];
    #[rustfmt::skip]
    let elf32: [u8; 40] = [
        0x11, 0, 0, 0, 4, 0, 0, 0, 0x40, 0, 0, 0, 0, 0x20, 0, 0,
        0, 3, 0, 0, 0x48, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 0,
        4, 0, 0, 0, 12, 0, 0, 0,
    ];
    let mut out = [0u8; 64];
    assert_eq!(section(64).write(64, &mut out).ok(), Some(64));
    assert_eq!(out, elf64);
    assert!(Section::read(64, &elf64) == section(64));
    assert_eq!(section(32).write(32, &mut out).ok(), Some(40));
    assert_eq!(out[..40], elf32);
    assert!(Section::read(32, &elf32) == section(32));
    let mut wide = section(32);
    wide.size = 1 << 32;
    assert!(wide.write(32, &mut out).err() == Some(Error::Layout));
}

fn symbol() -> Symbol {
    let mut s = Symbol::new(0x21, Binding::Global, Symbol::FUNCTION, 1, 0x1234);
    s.size = 0x10;
    s.visibility = 2;
    s
}

#[test]
fn symbol_bytes() {
    #[rustfmt::skip]
    let elf64: [u8; 24] = [
        0x21, 0, 0, 0, 0x12, 2, 1, 0,
        0x34, 0x12, 0, 0, 0, 0, 0, 0,
        0x10, 0, 0, 0, 0, 0, 0, 0,
    ];
    #[rustfmt::skip]
    let elf32: [u8; 16] = [
        0x21, 0, 0, 0, 0x34, 0x12, 0, 0, 0x10, 0, 0, 0, 0x12, 2, 1, 0,
    ];
    let mut out = [0u8; 24];
    assert_eq!(symbol().write(64, &mut out).ok(), Some(24));
    assert_eq!(out, elf64);
    assert!(Symbol::read(64, &elf64) == symbol());
    assert_eq!(symbol().write(32, &mut out).ok(), Some(16));
    assert_eq!(out[..16], elf32);
    assert!(Symbol::read(32, &elf32) == symbol());
    let weak = Symbol::new(0, Binding::Weak, Symbol::OBJECT, Symbol::COMMON, 0);
    weak.write(32, &mut out).ok().unwrap();
    assert_eq!(out[12], 0x21);
    assert_eq!(out[14..16], [0xf2, 0xff]);
}

#[test]
fn relocation_bytes() {
    let r = Relocation::new(0x10, 7, RelocationType::CallPlt, -4);
    #[rustfmt::skip]
    let elf64: [u8; 24] = [
        0x10, 0, 0, 0, 0, 0, 0, 0,
        19, 0, 0, 0, 7, 0, 0, 0,
        0xfc, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    ];
    #[rustfmt::skip]
    let elf32: [u8; 12] = [
        0x10, 0, 0, 0, 19, 7, 0, 0, 0xfc, 0xff, 0xff, 0xff,
    ];
    let mut out = [0u8; 24];
    assert_eq!(r.write(64, &mut out).ok(), Some(24));
    assert_eq!(out, elf64);
    assert!(Relocation::read(64, &elf64) == r);
    assert_eq!(r.write(32, &mut out).ok(), Some(12));
    assert_eq!(out[..12], elf32);
    assert!(Relocation::read(32, &elf32) == r);
    let far = Relocation::new(0, 1 << 24, RelocationType::Word32, 0);
    assert!(far.write(32, &mut out).err() == Some(Error::Layout));
    let big = Relocation::new(0, 1, RelocationType::Word32, 1i64 << 32);
    assert!(big.write(32, &mut out).err() == Some(Error::Layout));
}

#[test]
fn segment_bytes() {
    let mut s = Segment::new(Segment::LOAD, Segment::READ | Segment::EXECUTE);
    s.address = 0x8000_0000;
    s.physical = 0x8000_0000;
    s.file_size = 0x100;
    s.memory_size = 0x200;
    s.align = 0x1000;
    #[rustfmt::skip]
    let elf64: [u8; 56] = [
        1, 0, 0, 0, 5, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0x80, 0, 0, 0, 0,
        0, 0, 0, 0x80, 0, 0, 0, 0,
        0, 1, 0, 0, 0, 0, 0, 0,
        0, 2, 0, 0, 0, 0, 0, 0,
        0, 0x10, 0, 0, 0, 0, 0, 0,
    ];
    #[rustfmt::skip]
    let elf32: [u8; 32] = [
        1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0, 0, 0, 0x80,
        0, 1, 0, 0, 0, 2, 0, 0, 5, 0, 0, 0, 0, 0x10, 0, 0,
    ];
    let mut out = [0u8; 56];
    assert_eq!(s.write(64, &mut out).ok(), Some(56));
    assert_eq!(out, elf64);
    assert!(Segment::read(64, &elf64) == s);
    assert_eq!(s.write(32, &mut out).ok(), Some(32));
    assert_eq!(out[..32], elf32);
    assert!(Segment::read(32, &elf32) == s);
}

#[test]
fn note_bytes() {
    let note = Note::new(b"Cap", Note::TARGET, b"ab").ok().unwrap();
    #[rustfmt::skip]
    let expected: [u8; 20] = [
        4, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, b'C', b'a', b'p', 0, b'a', b'b', 0, 0,
    ];
    let mut out = [0u8; 20];
    assert_eq!(note.size(), 20);
    assert_eq!(note.write(&mut out).ok(), Some(20));
    assert_eq!(out, expected);
    assert!(Note::read(&expected).ok() == Some(note));
    assert!(note.is_target());
    let mut bad = expected;
    bad[15] = b'!';
    assert!(Note::read(&bad).err() == Some(Error::Format));
    assert!(Note::read(&expected[..18]).err() == Some(Error::Format));
    assert!(note.write(&mut out[..19]).err() == Some(Error::Limit));
}

#[test]
fn target_note_holds_the_target_form() {
    let dir = scratch_dir("target-note");
    let t = target(&dir, &[("--target", "rv32imac"), ("--abi", "ilp32")]);
    let note = Note::target(&t).ok().unwrap();
    let mut text = [0u8; 4096];
    let n = t.write(&mut text);
    assert!(note.is_target());
    assert_eq!(note.description(), &text[..n]);
    assert!(
        note.description()
            .starts_with(b"(target {:name \"rv32imac\" :isa \"rv32imac\" :abi :ilp32 ")
    );
}

#[test]
fn target_flags() {
    let dir = scratch_dir("target-flags");
    let cases: [(&[(&str, &str)], u32); 4] = [
        (&[("--target", "rv64imac"), ("--abi", "lp64")], Header::RVC),
        (
            &[("--target", "rv64imafdc"), ("--abi", "lp64d")],
            Header::RVC | Header::FLOAT_DOUBLE,
        ),
        (
            &[("--target", "rv32imaf"), ("--abi", "ilp32f")],
            Header::FLOAT_SINGLE,
        ),
        (
            &[("--target", "rv32emac"), ("--abi", "ilp32e")],
            Header::RVC | Header::RVE,
        ),
    ];
    for (flags, expected) in cases {
        assert_eq!(
            Header::target_flags(&target(&dir, flags)),
            expected,
            "{flags:?}"
        );
    }
}

#[test]
fn section_flag_letters() {
    assert!(Flags::parse(b"ax") == Some(Flags::new(Flags::ALLOC | Flags::EXECUTE)));
    assert!(Flags::parse(b"aw") == Some(Flags::new(Flags::ALLOC | Flags::WRITE)));
    assert!(Flags::parse(b"") == Some(Flags::new(0)));
    assert!(Flags::parse(b"aMS") == Some(Flags::new(Flags::ALLOC | Flags::MERGE | Flags::STRINGS)));
    let all = Flags::parse(b"awxMSGToRe").unwrap();
    assert_eq!(
        all.bits,
        0x8000_0000 | 0x20_0000 | 0x400 | 0x200 | 0x80 | 0x30 | 0x7
    );
    assert!(all.has(Flags::TLS | Flags::GROUP));
    assert!(Flags::parse(b"aq").is_none());
}

#[test]
fn section_type_numbers() {
    let cases = [
        (SectionType::Null, 0),
        (SectionType::Progbits, 1),
        (SectionType::Symtab, 2),
        (SectionType::Strtab, 3),
        (SectionType::Rela, 4),
        (SectionType::Hash, 5),
        (SectionType::Dynamic, 6),
        (SectionType::Note, 7),
        (SectionType::Nobits, 8),
        (SectionType::Rel, 9),
        (SectionType::Dynsym, 11),
        (SectionType::InitArray, 14),
        (SectionType::FiniArray, 15),
        (SectionType::PreinitArray, 16),
        (SectionType::Group, 17),
        (SectionType::SymtabShndx, 18),
        (SectionType::RiscvAttributes, 0x7000_0003),
    ];
    for (kind, number) in cases {
        assert_eq!(kind.number(), number);
        assert!(SectionType::from_number(number) == kind);
    }
    assert!(SectionType::from_number(0x6fff_fff6) == SectionType::Other(0x6fff_fff6));
    assert_eq!(SectionType::Other(0x6fff_fff6).number(), 0x6fff_fff6);
    assert!(Binding::from_number(2) == Binding::Weak);
    assert!(Binding::from_number(10) == Binding::Other(10));
}

const PSABI: [(u32, &str); 58] = [
    (0, "NONE"),
    (1, "32"),
    (2, "64"),
    (3, "RELATIVE"),
    (4, "COPY"),
    (5, "JUMP_SLOT"),
    (6, "TLS_DTPMOD32"),
    (7, "TLS_DTPMOD64"),
    (8, "TLS_DTPREL32"),
    (9, "TLS_DTPREL64"),
    (10, "TLS_TPREL32"),
    (11, "TLS_TPREL64"),
    (12, "TLSDESC"),
    (16, "BRANCH"),
    (17, "JAL"),
    (18, "CALL"),
    (19, "CALL_PLT"),
    (20, "GOT_HI20"),
    (21, "TLS_GOT_HI20"),
    (22, "TLS_GD_HI20"),
    (23, "PCREL_HI20"),
    (24, "PCREL_LO12_I"),
    (25, "PCREL_LO12_S"),
    (26, "HI20"),
    (27, "LO12_I"),
    (28, "LO12_S"),
    (29, "TPREL_HI20"),
    (30, "TPREL_LO12_I"),
    (31, "TPREL_LO12_S"),
    (32, "TPREL_ADD"),
    (33, "ADD8"),
    (34, "ADD16"),
    (35, "ADD32"),
    (36, "ADD64"),
    (37, "SUB8"),
    (38, "SUB16"),
    (39, "SUB32"),
    (40, "SUB64"),
    (41, "GOT32_PCREL"),
    (43, "ALIGN"),
    (44, "RVC_BRANCH"),
    (45, "RVC_JUMP"),
    (51, "RELAX"),
    (52, "SUB6"),
    (53, "SET6"),
    (54, "SET8"),
    (55, "SET16"),
    (56, "SET32"),
    (57, "32_PCREL"),
    (58, "IRELATIVE"),
    (59, "PLT32"),
    (60, "SET_ULEB128"),
    (61, "SUB_ULEB128"),
    (62, "TLSDESC_HI20"),
    (63, "TLSDESC_LOAD_LO12"),
    (64, "TLSDESC_ADD_LO12"),
    (65, "TLSDESC_CALL"),
    (191, "VENDOR"),
];

#[test]
fn relocation_numbers_match_the_psabi() {
    for (number, name) in PSABI {
        let kind = RelocationType::from_number(number);
        assert_eq!(kind.number(), number);
        assert_eq!(kind.name(), name.as_bytes(), "{number}");
        assert!(RelocationType::find(name.as_bytes()) == Some(kind));
    }
    assert_eq!(crate::named_relocations().len(), PSABI.len());
    for reserved in [13, 14, 15, 42, 46, 50, 66, 190, 192, 255] {
        assert!(RelocationType::from_number(reserved) == RelocationType::Other(reserved));
    }
    assert!(RelocationType::find(b"NOPE").is_none());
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
        "JUMP_SLOT",
        "IRELATIVE",
        "TLS_DTPMOD32",
        "TLS_DTPMOD64",
        "TLS_TPREL32",
        "TLS_TPREL64",
        "TLSDESC",
    ] {
        assert!(RelocationType::find(name.as_bytes()).is_some(), "{name}");
    }
}

#[test]
fn gnu_symbol_versioning_constants_and_records_round_trip() {
    use cap_common_elf::dynamic::Dynamic;
    use cap_common_elf::section_type::SectionType;
    use cap_common_elf::version::Version;

    assert_eq!(SectionType::GnuVerdef.number(), 0x6fff_fffd);
    assert_eq!(SectionType::GnuVerneed.number(), 0x6fff_fffe);
    assert_eq!(SectionType::GnuVersym.number(), 0x6fff_ffff);
    assert!(SectionType::from_number(0x6fff_fffd) == SectionType::GnuVerdef);
    assert!(SectionType::from_number(0x6fff_fffe) == SectionType::GnuVerneed);
    assert!(SectionType::from_number(0x6fff_ffff) == SectionType::GnuVersym);

    assert_eq!(Dynamic::VERSYM, 0x6fff_fff0);
    assert_eq!(Dynamic::VERDEF, 0x6fff_fffc);
    assert_eq!(Dynamic::VERDEFNUM, 0x6fff_fffd);
    assert_eq!(Dynamic::VERNEED, 0x6fff_fffe);
    assert_eq!(Dynamic::VERNEEDNUM, 0x6fff_ffff);
    assert_eq!(Version::NDX_LOCAL, 0);
    assert_eq!(Version::NDX_GLOBAL, 1);
    assert_eq!(Version::DEF_CURRENT, 1);
    assert_eq!(Version::NEED_CURRENT, 1);

    let h = Version::hash(b"GLIBC_2.27");
    assert_ne!(h, 0);

    let mut vd = [0u8; Version::VERDEF_SIZE];
    assert_eq!(
        Version::write_verdef(Version::FLG_BASE, 2, 1, h, 20, 28, &mut vd),
        Version::VERDEF_SIZE
    );
    assert_eq!(Version::read_verdef(&vd), (1, Version::FLG_BASE, 2, 1, h, 20, 28));

    let mut vda = [0u8; Version::VERDAUX_SIZE];
    assert_eq!(Version::write_verdaux(42, 8, &mut vda), Version::VERDAUX_SIZE);
    assert_eq!(Version::read_verdaux(&vda), (42, 8));

    let mut vn = [0u8; Version::VERNEED_SIZE];
    assert_eq!(Version::write_verneed(2, 17, 16, 48, &mut vn), Version::VERNEED_SIZE);
    assert_eq!(Version::read_verneed(&vn), (1, 2, 17, 16, 48));

    let mut vna = [0u8; Version::VERNAUX_SIZE];
    assert_eq!(
        Version::write_vernaux(h, Version::FLG_WEAK, 3, 99, 0, &mut vna),
        Version::VERNAUX_SIZE
    );
    assert_eq!(Version::read_vernaux(&vna), (h, Version::FLG_WEAK, 3, 99, 0));

    let mut vs = [0u8; Version::VERSYM_SIZE];
    assert_eq!(
        Version::write_versym(2 | Version::NDX_HIDDEN, &mut vs),
        Version::VERSYM_SIZE
    );
    assert_eq!(Version::read_versym(&vs), 2 | Version::NDX_HIDDEN);
}
