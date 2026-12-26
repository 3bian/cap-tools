// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn caller(bits: u32, callee: &str) -> Obj {
    let mut o = Obj::new(bits);
    o.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0, 0x13, 0, 0, 0])
        .rel(0, 19, callee, 0)
        .global("_start", ".text", 0)
        .undefined(callee);
    o
}

fn definer(bits: u32, name: &str) -> Obj {
    let mut o = Obj::new(bits);
    o.text(".text", &nops(2)).global(name, ".text", 0);
    o
}

#[test]
fn unused_member_is_left_out() {
    let dir = scratch("unused");
    caller(64, "f").save(&dir, "a.o");
    let used = definer(64, "f");
    let unused = definer(64, "never_called");
    archive(&dir, "lib.a", &[("used.o", &used), ("unused.o", &unused)]);
    link_ok(&dir, &["a.o", "lib.a", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let names: Vec<String> = elf
        .symbols(".symtab")
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert!(names.contains(&"f".to_string()));
    assert!(!names.contains(&"never_called".to_string()));
    assert_eq!(elf.section(".text").size, 20);
}

#[test]
fn members_pull_each_other_in_any_order() {
    let dir = scratch("chain");
    caller(64, "f").save(&dir, "a.o");
    let g = definer(64, "g");
    let mut f = caller(64, "g");
    f.symbols.retain(|s| s.name != "_start");
    f.global("f", ".text", 0);
    archive(&dir, "lib.a", &[("g.o", &g), ("f.o", &f)]);
    link_ok(&dir, &["a.o", "lib.a", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    elf.symbol("f");
    elf.symbol("g");
}

#[test]
fn duplicate_main_names_both_objects() {
    let dir = scratch("duplicate");
    definer(64, "main").save(&dir, "a.o");
    definer(64, "main").save(&dir, "b.o");
    let (status, err) = link(&dir, &["a.o", "b.o", "-o", "prog", "--entry", "main"]);
    assert_eq!(status, 1);
    assert!(err.contains("K002"), "{err}");
    assert!(err.contains("`main` in a.o and b.o"), "{err}");
    assert!(!dir.join("prog").exists());
}

#[test]
fn weak_yields_to_strong_either_way() {
    for order in [["w.o", "s.o"], ["s.o", "w.o"]] {
        let dir = scratch("weak");
        let mut w = Obj::new(64);
        w.text(".text", &nops(1))
            .weak("f", ".text", 0)
            .global("_start", ".text", 0);
        w.save(&dir, "w.o");
        let mut s = Obj::new(64);
        s.text(".text", &nops(3)).global("f", ".text", 8);
        s.save(&dir, "s.o");
        link_ok(&dir, &[order[0], order[1], "-o", "prog"]);
        let elf = Elf::read(&dir.join("prog"));
        let text = elf.section(".text").address;
        let strong_base = if order[0] == "s.o" { text } else { text + 4 };
        assert_eq!(elf.symbol("f"), strong_base + 8, "order {order:?}");
    }
}

#[test]
fn two_weak_definitions_keep_the_first() {
    let dir = scratch("weak2");
    let mut a = Obj::new(64);
    a.text(".text", &nops(1))
        .weak("f", ".text", 0)
        .global("_start", ".text", 0);
    a.save(&dir, "a.o");
    let mut b = Obj::new(64);
    b.text(".text", &nops(1)).weak("f", ".text", 0);
    b.save(&dir, "b.o");
    link_ok(&dir, &["a.o", "b.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.symbol("f"), elf.section(".text").address);
}

#[test]
fn weak_reference_pulls_nothing_and_is_zero() {
    let dir = scratch("weakref");
    let mut a = Obj::new(64);
    a.text(".text", &nops(1)).global("_start", ".text", 0);
    a.section(".data", ALLOC | WRITE, 8, &[0xff; 8])
        .rel(0, 2, "f", 0);
    a.weak_undefined("f");
    a.save(&dir, "a.o");
    let f = definer(64, "f");
    archive(&dir, "lib.a", &[("f.o", &f)]);
    link_ok(&dir, &["a.o", "lib.a", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.contents(".data"), &[0u8; 8]);
    assert_eq!(elf.section(".text").size, 4);
}

#[test]
fn undefined_symbol_is_k001() {
    let dir = scratch("k001");
    caller(64, "missing").save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(err.contains("K001"), "{err}");
    assert!(err.contains("`missing`, referred to by a.o"), "{err}");
    link_ok(&dir, &["-r", "a.o", "-o", "a2.o"]);
}

#[test]
fn rv32_with_rv64_is_k004_naming_both() {
    let dir = scratch("k004");
    caller(32, "f").save(&dir, "a32.o");
    definer(64, "f").save(&dir, "b64.o");
    let (status, err) = link(&dir, &["a32.o", "b64.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(err.contains("K004"), "{err}");
    assert!(err.contains("a32.o (rv32"), "{err}");
    assert!(err.contains("b64.o (rv64"), "{err}");
}

#[test]
fn rv64_member_with_rv32_object_is_k004() {
    let dir = scratch("k004m");
    caller(32, "f").save(&dir, "a.o");
    let f = definer(64, "f");
    archive(&dir, "lib.a", &[("f64.o", &f)]);
    let (status, err) = link(&dir, &["a.o", "lib.a", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("K004") && err.contains("lib.a(f64.o)"),
        "{err}"
    );
}

#[test]
fn mixed_flavours_are_k004() {
    let dir = scratch("flavour");
    let mut a = caller(32, "f");
    a.cheri = Some("cheriot");
    a.save(&dir, "a.o");
    let mut b = definer(32, "f");
    b.cheri = Some("none");
    b.save(&dir, "b.o");
    let (status, err) = link(&dir, &["a.o", "b.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(err.contains("K004"), "{err}");
    assert!(
        err.contains("capabilities {:format :cheriot :checked :hardware")
            && err.contains("capabilities {:format :none :checked :erased"),
        "{err}"
    );
    b.cheri = Some("cheriot");
    b.save(&dir, "b.o");
    link_ok(&dir, &["a.o", "b.o", "-o", "prog"]);
    let mut c = definer(32, "g");
    c.cheri = None;
    c.save(&dir, "c.o");
    let (status, err) = link(&dir, &["a.o", "b.o", "c.o", "-o", "prog"]);
    assert_eq!(status, 1, "{err}");
    assert!(err.contains("K004") && err.contains("c.o"), "{err}");
}

#[test]
fn objects_built_for_rv64imac_and_rv64imac_softcaps_are_k004() {
    let dir = scratch("softcaps-mix");
    let mut a = caller(64, "f");
    a.cheri = Some("none");
    a.save(&dir, "plain.o");
    let mut b = definer(64, "f");
    b.cheri = Some("soft-y");
    b.save(&dir, "soft.o");
    let (status, err) = link(&dir, &["plain.o", "soft.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("K004") && err.contains("plain.o") && err.contains("soft.o"),
        "{err}"
    );
    assert!(err.contains(":checked :software"), "{err}");
    a.cheri = Some("soft-y");
    a.save(&dir, "plain.o");
    link_ok(&dir, &["plain.o", "soft.o", "-o", "prog"]);
}

#[test]
fn float_abi_mismatch_is_k004() {
    let dir = scratch("abi");
    caller(64, "f").save(&dir, "a.o");
    let mut b = definer(64, "f");
    b.flags |= Header::FLOAT_DOUBLE;
    b.save(&dir, "b.o");
    let (status, err) = link(&dir, &["a.o", "b.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(err.contains("K004") && err.contains("float-abi d"), "{err}");
}

#[test]
fn common_symbols_merge_into_bss() {
    let dir = scratch("common");
    let mut a = Obj::new(64);
    a.text(".text", &nops(1))
        .global("_start", ".text", 0)
        .common("buf", 16, 8);
    a.save(&dir, "a.o");
    let mut b = Obj::new(64);
    b.common("buf", 64, 16);
    b.save(&dir, "b.o");
    link_ok(&dir, &["a.o", "b.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let bss = elf.section(".bss");
    assert_eq!(bss.size, 64);
    assert_eq!(elf.symbol("buf"), bss.address);
    assert_eq!(bss.address % 16, 0);
}

#[test]
fn not_an_object_is_c006() {
    let dir = scratch("c006");
    std::fs::write(dir.join("x.o"), b"hello").unwrap();
    let (status, err) = link(&dir, &["x.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(err.contains("C006"), "{err}");
}
