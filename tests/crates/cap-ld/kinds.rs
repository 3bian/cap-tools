// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn three(dir: &Path) {
    let call = [0x97u8, 0, 0, 0, 0xe7, 0x80, 0, 0];
    let mut a = Obj::new(64);
    a.text(".text", &call)
        .rel(0, 19, "b", 0)
        .global("_start", ".text", 0)
        .undefined("b")
        .section(".data", ALLOC | WRITE, 8, &[0; 8])
        .object_symbol("value", ".data", 0, 8)
        .rel(0, 2, "c", 4)
        .undefined("c");
    a.save(dir, "a.o");
    let mut b = Obj::new(64);
    b.text(".text", &call)
        .rel(0, 19, "c", 0)
        .global("b", ".text", 0)
        .undefined("c");
    b.save(dir, "b.o");
    let mut c = Obj::new(64);
    c.text(".text", &[0x17, 0x05, 0, 0, 0x03, 0x35, 0x05, 0])
        .global("c", ".text", 0)
        .local(".L1", ".text", 0)
        .rel(0, 23, "value", 0)
        .rel(4, 24, ".L1", 0)
        .undefined("value");
    c.save(dir, "c.o");
}

fn loadable(elf: &Elf) -> Vec<(u64, Vec<u8>)> {
    elf.sections
        .iter()
        .filter(|s| s.flags & ALLOC != 0)
        .map(|s| {
            let bytes = if s.kind == 8 {
                Vec::new()
            } else {
                elf.bytes[s.offset as usize..(s.offset + s.size) as usize].to_vec()
            };
            (s.address, bytes)
        })
        .collect()
}

#[test]
fn partial_link_is_equivalent() {
    let dir = scratch("partial");
    three(&dir);
    link_ok(&dir, &["a.o", "b.o", "c.o", "-o", "direct"]);
    link_ok(&dir, &["-r", "a.o", "b.o", "-o", "ab.o"]);
    link_ok(&dir, &["ab.o", "c.o", "-o", "staged"]);
    let direct = Elf::read(&dir.join("direct"));
    let staged = Elf::read(&dir.join("staged"));
    assert_eq!(loadable(&direct), loadable(&staged));
    assert_eq!(direct.entry, staged.entry);
    for name in ["_start", "b", "c", "value"] {
        assert_eq!(direct.symbol(name), staged.symbol(name), "{name}");
    }
    assert_eq!(direct.segments.len(), staged.segments.len());
    let ab = Elf::read(&dir.join("ab.o"));
    assert_eq!(ab.kind, 1);
    assert!(ab.segments.is_empty());
    assert!(ab.relocations(".rela.text").len() >= 2);
    assert!(
        ab.symbols(".symtab")
            .iter()
            .any(|s| s.name == "c" && s.section == 0)
    );
}

#[test]
fn raw_image_is_the_loadable_bytes() {
    let dir = scratch("raw");
    three(&dir);
    link_ok(
        &dir,
        &[
            "a.o",
            "b.o",
            "c.o",
            "-o",
            "prog",
            "--text-start",
            "0x80000000",
        ],
    );
    link_ok(
        &dir,
        &[
            "a.o",
            "b.o",
            "c.o",
            "-o",
            "prog.bin",
            "--raw",
            "--text-start",
            "0x80000000",
        ],
    );
    let elf = Elf::read(&dir.join("prog"));
    let raw = std::fs::read(dir.join("prog.bin")).unwrap();
    let base = 0x8000_0000u64;
    let mut end = 0;
    for s in elf
        .sections
        .iter()
        .filter(|s| s.flags & ALLOC != 0 && s.kind != 8 && s.size > 0)
    {
        let at = (s.address - base) as usize;
        assert_eq!(
            &raw[at..at + s.size as usize],
            elf.contents(&s.name),
            "{}",
            s.name
        );
        end = end.max(at + s.size as usize);
    }
    assert_eq!(raw.len(), end);
    assert_ne!(&raw[..4], b"\x7fELF");
}

#[test]
fn pie_is_position_independent() {
    let dir = scratch("pie");
    three(&dir);
    link_ok(&dir, &["a.o", "b.o", "c.o", "-o", "prog", "--pie"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.kind, 3);
    assert!(elf.segments.iter().any(|p| p.kind == 2), "PT_DYNAMIC");
    assert_eq!(
        elf.segments.iter().find(|p| p.kind == 1).unwrap().address,
        0
    );
    let relocations = elf.relocations(".rela.dyn");
    assert_eq!(relocations.len(), 1);
    let r = &relocations[0];
    assert_eq!(r.kind.number(), 3);
    assert_eq!(r.offset, elf.symbol("value"));
    assert_eq!(r.addend as u64, elf.symbol("c") + 4);
    let dynamic = elf.contents(".dynamic");
    let tags: Vec<(u64, u64)> = dynamic
        .chunks(16)
        .map(|e| (word(e, 8), word(&e[8..], 8)))
        .collect();
    assert!(tags.contains(&(0x6fff_fffb, 0x0800_0001)), "{tags:x?}");
    assert_eq!(*tags.last().unwrap(), (0, 0));
}

#[test]
fn shared_symbolic_exports_globals() {
    let dir = scratch("shared");
    let mut lib = Obj::new(64);
    let call = [0x97u8, 0, 0, 0, 0xe7, 0x80, 0, 0];
    lib.text(".text", &call)
        .rel(0, 19, "helper", 0)
        .global("api", ".text", 0)
        .text(".text.helper", &nops(1))
        .global("helper", ".text.helper", 0)
        .section(".data", ALLOC | WRITE, 8, &[0; 8])
        .object_symbol("table", ".data", 0, 8)
        .rel(0, 2, "api", 0);
    lib.save(&dir, "lib.o");
    link_ok(&dir, &["-shared", "-Bsymbolic", "lib.o", "-o", "lib.so"]);
    let elf = Elf::read(&dir.join("lib.so"));
    assert_eq!(elf.kind, 3);
    let exported: Vec<String> = elf
        .symbols(".dynsym")
        .iter()
        .map(|s| s.name.clone())
        .collect();
    for name in ["api", "helper", "table"] {
        assert!(
            exported.contains(&name.to_string()),
            "{name} in {exported:?}"
        );
    }
    assert!(!elf.has(".plt"));
    let relocations = elf.relocations(".rela.dyn");
    assert_eq!(relocations.len(), 1);
    assert_eq!(relocations[0].kind.number(), 3);
    let dynamic = elf.contents(".dynamic");
    let tags: Vec<u64> = dynamic.chunks(16).map(|e| word(e, 8)).collect();
    assert!(tags.contains(&16), "DT_SYMBOLIC");
    let (status, err) = link(&dir, &["-shared", "lib.o", "-o", "lib2.so"]);
    assert_eq!(status, 0, "{err}");
}

#[test]
fn shared_refuses_local_exec_tls() {
    let dir = scratch("shared-tls");
    let mut o = Obj::new(64);
    o.text(".text", &[0xb7, 0x02, 0, 0])
        .global("api", ".text", 0)
        .rel(0, 29, "t", 0)
        .nobits(".tbss", ALLOC | WRITE | TLS, 4, 4)
        .tls("t", ".tbss", 0);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["-shared", "-Bsymbolic", "a.o", "-o", "a.so"]);
    assert_eq!(status, 1);
    assert!(err.contains("K005") && err.contains("TPREL_HI20"), "{err}");
}

#[test]
fn static_executable_has_no_dynamic_parts() {
    let dir = scratch("static");
    three(&dir);
    link_ok(&dir, &["a.o", "b.o", "c.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.kind, 2);
    assert!(!elf.has(".dynamic") && !elf.has(".interp") && !elf.has(".rela.dyn"));
    assert!(elf.segments.iter().all(|p| p.kind != 2 && p.kind != 3));
    let value = elf.symbol("value");
    assert_eq!(word(elf.at(value, 8), 8), elf.symbol("c") + 4);
}

#[test]
fn shared_imports_go_through_the_plt() {
    let dir = scratch("plt");
    let mut o = Obj::new(64);
    o.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0])
        .rel(0, 19, "ext", 0)
        .global("api", ".text", 0)
        .section(".data", ALLOC | WRITE, 8, &[0; 8])
        .rel(0, 2, "ext_data", 8)
        .undefined("ext")
        .undefined("ext_data");
    o.save(&dir, "a.o");
    link_ok(&dir, &["-shared", "-Bsymbolic", "a.o", "-o", "a.so"]);
    let elf = Elf::read(&dir.join("a.so"));
    let dynsym = elf.symbols(".dynsym");
    let index = |name: &str| dynsym.iter().position(|s| s.name == name).unwrap() as u32;
    assert_eq!(dynsym[index("ext") as usize].section, 0);
    let plt = elf.relocations(".rela.plt");
    assert_eq!(plt.len(), 1);
    assert_eq!(plt[0].kind.number(), 5);
    assert_eq!(plt[0].symbol, index("ext"));
    assert_eq!(plt[0].offset, elf.section(".got.plt").address + 16);
    let text = elf.contents(".text");
    let call = elf.section(".text").address;
    let hi = (word(text, 4) & 0xffff_f000) as u32 as i32 as i64;
    let lo = (word(&text[4..], 4) as u32 as i32 >> 20) as i64;
    assert_eq!(
        call.wrapping_add((hi + lo) as u64),
        elf.section(".plt").address
    );
    let rela = elf.relocations(".rela.dyn");
    assert!(
        rela.iter()
            .any(|r| r.kind.number() == 2 && r.symbol == index("ext_data") && r.addend == 8),
        "{:?}",
        rela.iter()
            .map(|r| (r.kind.number(), r.symbol, r.addend))
            .collect::<Vec<_>>()
    );
    let tags: Vec<u64> = elf
        .contents(".dynamic")
        .chunks(16)
        .map(|e| word(e, 8))
        .collect();
    for tag in [2u64, 3, 20, 23] {
        assert!(tags.contains(&tag), "DT {tag} in {tags:?}");
    }
}

fn dynamic(elf: &Elf, table: &str) -> Vec<(u32, String, i64)> {
    let names = elf.symbols(".dynsym");
    elf.relocations(table)
        .iter()
        .map(|r| {
            (
                r.kind.number(),
                names[r.symbol as usize].name.clone(),
                r.addend,
            )
        })
        .collect()
}

#[test]
fn shared_writes_dynamic_tls_relocations() {
    let dir = scratch("shared-dyn-tls");
    let mut o = Obj::new(64);
    let auipc = [0x17u8, 0x05, 0, 0];
    let mut text = Vec::new();
    for _ in 0..3 {
        text.extend_from_slice(&auipc);
        text.extend_from_slice(&[0x13, 0x05, 0x05, 0]);
    }
    text.extend_from_slice(&[
        0x03, 0x35, 0x05, 0, 0x13, 0x05, 0x05, 0, 0xe7, 0x02, 0x05, 0,
    ]);
    o.text(".text", &text)
        .global("api", ".text", 0)
        .local(".L0", ".text", 0)
        .local(".L1", ".text", 8)
        .local(".L2", ".text", 16)
        .rel(0, 21, "t", 0)
        .rel(4, 24, ".L0", 0)
        .rel(8, 22, "u", 0)
        .rel(12, 24, ".L1", 0)
        .rel(16, 62, "t", 0)
        .rel(24, 63, ".L2", 0)
        .rel(28, 64, ".L2", 0)
        .rel(32, 65, ".L2", 0)
        .nobits(".tbss", ALLOC | WRITE | TLS, 8, 16)
        .tls("t", ".tbss", 8)
        .tls_undefined("u");
    o.save(&dir, "a.o");
    link_ok(&dir, &["-shared", "-Bsymbolic", "a.o", "-o", "a.so"]);
    let elf = Elf::read(&dir.join("a.so"));
    let mut got = dynamic(&elf, ".rela.dyn");
    got.sort();
    let mut want = vec![
        (11, String::new(), 8),
        (12, String::new(), 8),
        (7, "u".to_string(), 0),
        (9, "u".to_string(), 0),
    ];
    want.sort();
    assert_eq!(got, want);
    let rela = elf.relocations(".rela.dyn");
    let module = rela.iter().find(|r| r.kind.number() == 7).unwrap();
    let offset = rela.iter().find(|r| r.kind.number() == 9).unwrap();
    assert_eq!(offset.offset, module.offset + 8);
}

#[test]
fn ifuncs_get_irelative() {
    let dir = scratch("irelative");
    let mut o = Obj::new(64);
    o.text(
        ".text",
        &[
            0x17, 0x05, 0, 0, 0x03, 0x35, 0x05, 0, 0x97, 0, 0, 0, 0xe7, 0x80, 0, 0,
        ],
    )
    .global("_start", ".text", 0)
    .local(".L0", ".text", 0)
    .rel(0, 20, "pick", 0)
    .rel(4, 24, ".L0", 0)
    .rel(8, 19, "pick", 0)
    .text(".text.resolver", &nops(1))
    .ifunc("pick", ".text.resolver", 0);
    o.save(&dir, "a.o");
    link_ok(&dir, &["--pie", "a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let resolver = elf.section(".text").address + 16;
    let dyn_ = dynamic(&elf, ".rela.dyn");
    assert_eq!(dyn_, vec![(58, String::new(), resolver as i64)]);
    let plt = dynamic(&elf, ".rela.plt");
    assert_eq!(plt, vec![(58, String::new(), resolver as i64)]);
    let (status, err) = link(&dir, &["a.o", "-o", "static"]);
    assert_eq!(status, 1);
    assert!(err.contains("K005"), "{err}");
}

fn dynamic_object(bits: u32) -> Obj {
    let mut o = Obj::new(bits);
    let pair = [0x17u8, 0x05, 0, 0, 0x13, 0x05, 0x05, 0];
    let mut text = Vec::new();
    for _ in 0..5 {
        text.extend_from_slice(&pair);
    }
    o.text(".text", &text)
        .global("api", ".text", 0)
        .local(".L0", ".text", 0)
        .local(".L1", ".text", 8)
        .local(".L2", ".text", 16)
        .local(".L3", ".text", 32)
        .rel(0, 21, "t", 0)
        .rel(4, 24, ".L0", 0)
        .rel(8, 22, "u", 0)
        .rel(12, 24, ".L1", 0)
        .rel(16, 62, "t", 0)
        .rel(20, 63, ".L2", 0)
        .rel(24, 19, "ext", 0)
        .rel(32, 20, "pick", 0)
        .rel(36, 24, ".L3", 0)
        .text(".text.resolver", &nops(1))
        .ifunc("pick", ".text.resolver", 0)
        .nobits(".tbss", ALLOC | WRITE | TLS, 8, 16)
        .tls("t", ".tbss", 8)
        .tls_undefined("u")
        .undefined("ext");
    o
}

fn types_in(elf: &Elf) -> Vec<u32> {
    let mut out = Vec::new();
    for table in [".rela.dyn", ".rela.plt"] {
        if elf.has(table) {
            out.extend(elf.relocations(table).iter().map(|r| r.kind.number()));
        }
    }
    out
}

pub fn shared_relocation_types(bits: u32) -> Vec<u32> {
    let dir = scratch(&format!("shared-types-{bits}"));
    dynamic_object(bits).save(&dir, "a.o");
    link_ok(&dir, &["-shared", "-Bsymbolic", "a.o", "-o", "a.so"]);
    types_in(&Elf::read(&dir.join("a.so")))
}

pub fn pie_relocation_types() -> Vec<u32> {
    let dir = scratch("pie-types");
    three(&dir);
    link_ok(&dir, &["a.o", "b.o", "c.o", "-o", "prog", "--pie"]);
    types_in(&Elf::read(&dir.join("prog")))
}

#[test]
fn shared_writes_every_dynamic_type() {
    let mut types = shared_relocation_types(64);
    types.sort();
    assert_eq!(types, vec![5, 7, 9, 11, 12, 58]);
    let mut types = shared_relocation_types(32);
    types.sort();
    assert_eq!(types, vec![5, 6, 8, 10, 12, 58]);
}

#[test]
fn dynamic_linker_emits_pt_interp_and_dt_needed() {
    let dir = scratch("dynamic-exe");
    let mut lib = Obj::new(64);
    lib.text(".text", &[0x67, 0x80, 0x00, 0x00])
        .global("helper", ".text", 0);
    lib.save(&dir, "libhelper.o");
    link_ok(
        &dir,
        &["-shared", "-Bsymbolic", "libhelper.o", "-o", "libhelper.so"],
    );

    let mut exe = Obj::new(64);
    exe.text(
        ".text",
        &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0, 0x67, 0x80, 0, 0],
    )
    .global("_start", ".text", 0)
    .rel(0, 19, "helper", 0)
    .undefined("helper");
    exe.save(&dir, "main.o");

    link_ok(
        &dir,
        &[
            "--dynamic-linker",
            "/lib/ld-linux-riscv64-lp64d.so.1",
            "main.o",
            "libhelper.so",
            "-o",
            "prog",
        ],
    );
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.kind, 2);
    assert!(elf.has(".interp"));
    assert_eq!(
        elf.contents(".interp"),
        b"/lib/ld-linux-riscv64-lp64d.so.1\0"
    );
    assert!(
        elf.segments.iter().any(|p| p.kind == 3),
        "missing PT_INTERP"
    );
    assert!(
        elf.segments.iter().any(|p| p.kind == 2),
        "missing PT_DYNAMIC"
    );
    let tags: Vec<u64> = elf
        .contents(".dynamic")
        .chunks(16)
        .map(|e| word(e, 8))
        .collect();
    assert!(tags.contains(&1), "missing DT_NEEDED in {tags:?}");
    let dynstr = elf.contents(".dynstr");
    assert!(
        dynstr
            .windows(b"libhelper.so\0".len())
            .any(|w| w == b"libhelper.so\0"),
        "libhelper.so missing from .dynstr"
    );
}

#[test]
fn eh_frame_input_generates_eh_frame_hdr_segment() {
    let dir = scratch("eh-frame-hdr");
    let mut eh = [0u8; 64];
    let mut pers = None;
    let cie_len = cap_common_elf::eh_frame::write_cie(64, false, false, &mut pers, &mut eh);
    let fde_pos = cie_len;
    cap_common_elf::field::Field::put32(&mut eh, fde_pos, 16);
    cap_common_elf::field::Field::put32(&mut eh, fde_pos + 4, (fde_pos + 4) as u32);
    cap_common_elf::field::Field::put32(&mut eh, fde_pos + 8, 0);
    cap_common_elf::field::Field::put32(&mut eh, fde_pos + 12, 4);
    cap_common_elf::field::Field::put32(&mut eh, fde_pos + 16, 0);

    let mut o = Obj::new(64);
    o.text(".text", &[0x67, 0x80, 0x00, 0x00])
        .global("_start", ".text", 0)
        .section(".eh_frame", ALLOC, 8, &eh[..fde_pos + 20])
        .rel((fde_pos + 8) as u64, 57, "_start", 0);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert!(elf.has(".eh_frame_hdr"), "missing .eh_frame_hdr");
    assert!(
        elf.segments.iter().any(|p| p.kind == 0x6474_e550),
        "missing PT_GNU_EH_FRAME"
    );
    let hdr = elf.contents(".eh_frame_hdr");
    assert_eq!(hdr[0], 1);
    assert_eq!(cap_common_elf::field::Field::get32(hdr, 8), 1);
}

#[test]
fn shared_without_bsymbolic_routes_default_visibility_through_plt_and_got() {
    let dir = scratch("shared-preemptible");
    let mut lib = Obj::new(64);
    let text: [u8; 24] = [
        0x97, 0x00, 0x00, 0x00, 0xe7, 0x80, 0x00, 0x00, 0x97, 0x00, 0x00, 0x00, 0xe7, 0x80, 0x00,
        0x00, 0x17, 0x05, 0x00, 0x00, 0x03, 0x35, 0x05, 0x00,
    ];
    lib.text(".text", &text)
        .global("api", ".text", 0)
        .local(".L0", ".text", 16)
        .rel(0, 19, "helper", 0)
        .rel(8, 19, "hidden_fn", 0)
        .rel(16, 20, "glob", 0)
        .rel(20, 24, ".L0", 0)
        .text(".text.helper", &nops(1))
        .global("helper", ".text.helper", 0)
        .text(".text.hidden", &nops(1))
        .hidden("hidden_fn", ".text.hidden", 0)
        .section(".data", ALLOC | WRITE, 8, &[0; 24])
        .object_symbol("glob", ".data", 0, 8)
        .rel(8, 2, "helper", 0)
        .rel(16, 2, "hidden_fn", 0);
    lib.save(&dir, "lib.o");

    link_ok(&dir, &["-shared", "lib.o", "-o", "preempt.so"]);
    let preempt = Elf::read(&dir.join("preempt.so"));
    let dyn_tags: Vec<u64> = preempt
        .contents(".dynamic")
        .chunks(16)
        .map(|e| word(e, 8))
        .collect();
    assert!(
        !dyn_tags.contains(&16),
        "plain -shared must not set DT_SYMBOLIC"
    );
    assert!(preempt.has(".plt"), "plain -shared needs .plt for helper");
    let plt_rels = dynamic(&preempt, ".rela.plt");
    assert_eq!(
        plt_rels,
        vec![(5, "helper".to_string(), 0)],
        "only preemptible helper gets R_RISCV_JUMP_SLOT; hidden_fn must bind locally"
    );
    let mut dyn_rels = dynamic(&preempt, ".rela.dyn");
    dyn_rels.sort();
    let hidden_addr = preempt
        .symbols(".symtab")
        .iter()
        .find(|s| s.name == "hidden_fn")
        .unwrap()
        .value as i64;
    let mut expected = vec![
        (2, "glob".to_string(), 0),
        (2, "helper".to_string(), 0),
        (3, String::new(), hidden_addr),
    ];
    expected.sort();
    assert_eq!(dyn_rels, expected);

    link_ok(&dir, &["-shared", "-Bsymbolic", "lib.o", "-o", "sym.so"]);
    let sym = Elf::read(&dir.join("sym.so"));
    let sym_tags: Vec<u64> = sym
        .contents(".dynamic")
        .chunks(16)
        .map(|e| word(e, 8))
        .collect();
    assert!(sym_tags.contains(&16), "-Bsymbolic must set DT_SYMBOLIC");
    assert!(
        !sym.has(".plt"),
        "-Bsymbolic must not emit .plt for local defs"
    );
    let sym_rels = dynamic(&sym, ".rela.dyn");
    assert!(
        sym_rels
            .iter()
            .all(|(kind, name, _)| *kind == 3 && name.is_empty()),
        "-Bsymbolic .rela.dyn should only contain R_RISCV_RELATIVE: {sym_rels:?}"
    );
    assert_eq!(sym_rels.len(), 3);
}

#[test]
fn riscv_attributes_preserved_and_deduplicated() {
    fn make_attrs(stack_align: u8, arch: &[u8]) -> Vec<u8> {
        let mut body = vec![4, stack_align, 5];
        body.extend_from_slice(arch);
        body.push(0);
        let file_len = (1 + 4 + body.len()) as u32;
        let sub_len = 4 + 6 + file_len;
        let mut out = vec![b'A'];
        out.extend_from_slice(&sub_len.to_le_bytes());
        out.extend_from_slice(b"riscv\0");
        out.push(1);
        out.extend_from_slice(&file_len.to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    let dir = scratch("riscv-attributes");
    let attrs_a = make_attrs(16, b"rv64i2p1_m2p0_a2p1_c2p0");
    let attrs_b = make_attrs(16, b"rv64i2p1_m2p0_a2p1_c2p0");

    let mut a = Obj::new(64);
    a.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0])
        .global("_start", ".text", 0)
        .rel(0, 19, "helper", 0)
        .undefined("helper")
        .riscv_attributes(&attrs_a);
    a.save(&dir, "a.o");

    let mut b = Obj::new(64);
    b.text(".text", &nops(1))
        .global("helper", ".text", 0)
        .riscv_attributes(&attrs_b);
    b.save(&dir, "b.o");

    for (args, out) in [
        (&["a.o", "b.o", "-o", "prog"][..], "prog"),
        (&["-r", "a.o", "b.o", "-o", "rel.o"][..], "rel.o"),
    ] {
        link_ok(&dir, args);
        let elf = Elf::read(&dir.join(out));
        let attr_secs: Vec<_> = elf
            .sections
            .iter()
            .filter(|s| s.kind == SectionType::RiscvAttributes.number())
            .collect();
        assert_eq!(attr_secs.len(), 1, "{out}: expected 1 SHT_RISCV_ATTRIBUTES");
        assert_eq!(attr_secs[0].name, ".riscv.attributes");
        assert_eq!(
            elf.contents(".riscv.attributes"),
            attrs_a.as_slice(),
            "{out}: .riscv.attributes bytes must match first input without concatenation"
        );
    }
}
