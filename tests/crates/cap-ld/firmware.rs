// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

const BASE: u64 = 0x40;
const FRAME: u64 = 0x18;

fn part(dir: &Path, name: &str, library: bool, build: &dyn Fn(&mut Obj)) {
    let mut o = Obj::new(32);
    o.cheri = Some("cheriot");
    build(&mut o);
    let input = format!("{name}.in.o");
    o.save(dir, &input);
    let out = format!(
        "{name}.{}.o",
        if library { "library" } else { "compartment" }
    );
    link_ok(dir, &["--compartment", &input, "-o", &out]);
}

fn ordinary(o: &mut Obj) {
    o.text(".text", &[0x13, 0, 0, 0, 0x13, 0, 0, 0])
        .section(".data", ALLOC | WRITE, 4, &[1, 2, 3, 4])
        .section(".compartment_exports", ALLOC, 4, &[0; 4]);
}

fn inputs(dir: &Path, ram: u64) -> Vec<String> {
    part(dir, "scheduler", false, &ordinary);
    part(dir, "allocator", false, &ordinary);
    part(dir, "hello", false, &|o: &mut Obj| {
        ordinary(o);
        o.global("__export_hello__Z9say_hellov", ".compartment_exports", 0);
    });
    part(dir, "token_library", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0])
            .section(".compartment_exports", ALLOC, 4, &[0; 4]);
    });
    part(dir, "switcher", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0, 0x13, 0, 0, 0])
            .section(".cheriot_compartment_header", ALLOC, 1, &[0; 24])
            .section(".cheriot_export_table", ALLOC, 8, &[0; 20])
            .absolute("__cheriot_switcher_trusted_stack_base_size", BASE)
            .absolute("__cheriot_switcher_trusted_stack_frame_size", FRAME);
    });
    part(dir, "loader", true, &|o: &mut Obj| {
        o.section(".loader_start", ALLOC | EXEC, 4, &[0x13, 0, 0, 0])
            .text(".text", &[0x13, 0, 0, 0]);
    });
    let project = format!(
        ";; The resolved project (cap-make configuration).
(chosen {{:board sail, :firmware fw, :mode :debug}})
(board sail {{:revoker :hardware,
             :devices {{:uart {{:address 268435456, :size 256}}}},
             :memory {{:ram {{:origin 2147483648, :size {ram}}}}}}})
(compartment scheduler {{:role :scheduler}})
(compartment allocator {{:role :allocator}})
(library token_library {{:role :token-library}})
(library switcher {{:role :switcher}})
(library loader {{:role :loader}})
(compartment hello {{}})
(firmware fw {{:compartments [hello],
              :threads [{{:name hello, :compartment hello, :entry say_hello,
                         :priority 1, :stack-size 512, :trusted-stack-frames 2}}]}})
(member hello {{:kind :compartment}})
(member scheduler {{:kind :compartment}})
(member allocator {{:kind :compartment}})
(member token_library {{:kind :library}})
(member switcher {{:kind :library}})
(member loader {{:kind :library}})
"
    );
    std::fs::write(dir.join("resolved.lisp"), project).unwrap();
    [
        "scheduler.compartment.o",
        "allocator.compartment.o",
        "token_library.library.o",
        "switcher.library.o",
        "loader.library.o",
        "hello.compartment.o",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn firmware(dir: &Path, objects: &[String], out: &str) -> (i32, String) {
    let mut args = vec!["--firmware", "resolved.lisp", "-o", out];
    for o in objects {
        args.push(o.as_str());
    }
    link(dir, &args)
}

fn u16_at(b: &[u8], at: usize) -> u64 {
    Field::get(b, at, 2)
}

fn u32_at(b: &[u8], at: usize) -> u64 {
    Field::get(b, at, 4)
}

#[test]
fn trusted_stack_sized_from_the_switcher() {
    let dir = scratch("firmware-trusted");
    let objects = inputs(&dir, 0x40000);
    let (status, err) = firmware(&dir, &objects, "fw.elf");
    assert_eq!(status, 0, "{err}");
    let elf = Elf::read(&dir.join("fw.elf"));
    let trusted = elf.section(".thread_trusted_stack_0");
    assert_eq!(trusted.size, BASE + 2 * FRAME);
    assert_eq!(trusted.address % 8, 0);
    let stack = elf.section(".thread_stack_0");
    assert_eq!((stack.size, stack.address % 16), (512, 0));
    let t = elf.contents(".thread_config");
    assert_eq!(t.len(), 2 + 18);
    assert_eq!(u16_at(t, 0), 1);
    assert_eq!(u16_at(t, 2), 1);
    let entry = elf
        .symbols(".symtab")
        .into_iter()
        .find(|s| s.name == "__export_hello__Z9say_hellov")
        .unwrap();
    assert_eq!(u32_at(t, 4), entry.value);
    assert_eq!((u32_at(t, 8), u16_at(t, 12)), (stack.address, 512));
    assert_eq!(
        (u32_at(t, 14), u16_at(t, 18)),
        (trusted.address, BASE + 2 * FRAME)
    );
    let h = elf.contents(".compartment_headers");
    assert_eq!(h.len(), 6 + 24 + 3 * 30 + 4 + 2 + 2 + 6 + 34);
    let magic = 6 + 24 + 3 * 30;
    assert_eq!(u32_at(h, magic), 0x196823d6);
    assert_eq!((u16_at(h, magic + 4), u16_at(h, magic + 6)), (0, 1));
    let hello = magic + 14;
    let code = elf.section(".hello_code");
    assert_eq!(u32_at(h, hello), code.address);
    assert_eq!(u16_at(h, hello + 4), code.size.div_ceil(8));
    assert_eq!(elf.section("scheduler_code").size % 8, 0);
}

#[test]
fn same_inputs_same_image() {
    let dir = scratch("firmware-same");
    let objects = inputs(&dir, 0x40000);
    let (s1, e1) = firmware(&dir, &objects, "a.elf");
    let (s2, e2) = firmware(&dir, &objects, "b.elf");
    assert_eq!((s1, s2), (0, 0), "{e1}{e2}");
    assert_eq!(
        std::fs::read(dir.join("a.elf")).unwrap(),
        std::fs::read(dir.join("b.elf")).unwrap()
    );
}

#[test]
fn a_firmware_that_does_not_fit_is_refused() {
    let dir = scratch("firmware-fit");
    let objects = inputs(&dir, 0x100);
    let (status, err) = firmware(&dir, &objects, "fw.elf");
    assert_ne!(status, 0);
    assert!(err.contains("K003"), "{err}");
    assert!(
        err.contains("region `ram` (0x100 bytes at 0x80000000)"),
        "{err}"
    );
    assert!(!dir.join("fw.elf").exists());
}

#[test]
fn a_member_without_its_object_is_refused() {
    let dir = scratch("firmware-member");
    let objects = inputs(&dir, 0x40000);
    let without: Vec<String> = objects
        .into_iter()
        .filter(|o| o != "hello.compartment.o")
        .collect();
    let (status, err) = firmware(&dir, &without, "fw.elf");
    assert_ne!(status, 0);
    assert!(
        err.contains("K004") && err.contains("no object for the part hello"),
        "{err}"
    );
}

#[test]
fn initialisers_are_sorted_by_priority_across_compartments() {
    let dir = scratch("firmware-init");
    let objects = inputs(&dir, 0x40000);
    part(&dir, "hello", false, &|o: &mut Obj| {
        ordinary(o);
        o.global("__export_hello__Z9say_hellov", ".compartment_exports", 0);
        o.section(".cheriot_initialiser.200", ALLOC, 4, &[2, 0, 0, 0]);
        o.section(".cheriot_initialiser", ALLOC, 4, &[3, 0, 0, 0]);
        o.section(".cheriot_initialiser.100", ALLOC, 4, &[1, 0, 0, 0]);
    });
    let (status, err) = firmware(&dir, &objects, "fw.elf");
    assert_eq!(status, 0, "{err}");
    let image = std::fs::read(dir.join("fw.elf")).unwrap();
    let want = [1u8, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0];
    assert!(
        image.windows(want.len()).any(|w| w == want),
        "initialisers out of order"
    );
}

#[test]
fn firmware_grants_no_ambient_authority_and_rejects_undeclared_parts() {
    let dir = scratch("firmware-no-ambient");
    let mut objects = inputs(&dir, 0x40000);
    let (status, err) = firmware(&dir, &objects, "fw.elf");
    assert_eq!(status, 0, "{err}");
    let elf = Elf::read(&dir.join("fw.elf"));

    let syms = elf.symbols(".symtab");
    for forbidden in ["__ddc", "ddc_root", "__root_cap", "__export_mem_undeclared"] {
        assert!(
            !syms.iter().any(|s| s.name == forbidden),
            "unexpected ambient symbol `{forbidden}` in firmware image"
        );
    }

    for name in [".hello_code", ".hello_globals", ".thread_stack_0"] {
        let s = elf.section(name);
        if s.size > 0 {
            let len = s.size as u32;
            let mask = cap_common_riscv::capability::cheriot::Capability::representable_mask(len);
            let repr_len =
                cap_common_riscv::capability::cheriot::Capability::representable_length(len);
            assert_eq!(len, repr_len, "section `{name}` size not representable");
            assert_eq!(
                s.address & !u64::from(mask),
                0,
                "section `{name}` base {:#x} not aligned to representable mask {mask:#x}",
                s.address
            );
        }
    }

    part(&dir, "rogue", false, &ordinary);
    objects.push("rogue.compartment.o".to_string());
    let (status, err) = firmware(&dir, &objects, "rogue.elf");
    assert_ne!(status, 0);
    assert!(
        err.contains("K004") && err.contains("no such compartment"),
        "{err}"
    );
}

#[test]
fn guard_page_inserts_4kib_gap_below_thread_stack_and_preserves_unguarded_layout() {
    let dir_plain = scratch("firmware-guard-plain");
    let objects_plain = inputs(&dir_plain, 0x40000);
    let (s, err) = firmware(&dir_plain, &objects_plain, "plain.elf");
    assert_eq!(s, 0, "{err}");
    let plain_bytes = std::fs::read(dir_plain.join("plain.elf")).unwrap();
    let plain_elf = Elf::read(&dir_plain.join("plain.elf"));
    assert!(
        !plain_elf
            .symbols(".symtab")
            .iter()
            .any(|sym| sym.name.starts_with("__guard_stack_")),
        "unguarded firmware must not emit guard symbols"
    );

    let dir_false = scratch("firmware-guard-false");
    let objects_false = inputs(&dir_false, 0x40000);
    let resolved_false = std::fs::read_to_string(dir_false.join("resolved.lisp"))
        .unwrap()
        .replace(
            ":trusted-stack-frames 2}",
            ":trusted-stack-frames 2, :guard-page false}",
        );
    std::fs::write(dir_false.join("resolved.lisp"), resolved_false).unwrap();
    let (s, err) = firmware(&dir_false, &objects_false, "false.elf");
    assert_eq!(s, 0, "{err}");
    assert_eq!(
        plain_bytes,
        std::fs::read(dir_false.join("false.elf")).unwrap(),
        ":guard-page false must leave layout identical"
    );

    let dir_guard = scratch("firmware-guard-thread");
    let objects_guard = inputs(&dir_guard, 0x40000);
    let resolved_guard = std::fs::read_to_string(dir_guard.join("resolved.lisp"))
        .unwrap()
        .replace(
            ":trusted-stack-frames 2}",
            ":trusted-stack-frames 2, :guard-page true}",
        );
    std::fs::write(dir_guard.join("resolved.lisp"), resolved_guard).unwrap();
    let (s, err) = firmware(&dir_guard, &objects_guard, "guarded.elf");
    assert_eq!(s, 0, "{err}");
    let elf = Elf::read(&dir_guard.join("guarded.elf"));
    let guard = elf.section(".guard_stack_hello");
    let stack = elf.section(".thread_stack_0");
    assert_eq!(guard.size, 0x1000);
    assert_eq!(guard.address % 0x1000, 0);
    assert_eq!(guard.address + 0x1000, stack.address);
    assert_eq!(stack.size, 512);
    let syms = elf.symbols(".symtab");
    let g_start = syms
        .iter()
        .find(|sym| sym.name == "__guard_stack_hello_start")
        .expect("missing __guard_stack_hello_start");
    let g_end = syms
        .iter()
        .find(|sym| sym.name == "__guard_stack_hello_end")
        .expect("missing __guard_stack_hello_end");
    assert_eq!(g_start.value, guard.address);
    assert_eq!(g_end.value, guard.address + 0x1000);
    let t = elf.contents(".thread_config");
    assert_eq!((u32_at(t, 8), u16_at(t, 12)), (stack.address, 512));

    let dir_fw = scratch("firmware-guard-all");
    let objects_fw = inputs(&dir_fw, 0x40000);
    let resolved_fw = std::fs::read_to_string(dir_fw.join("resolved.lisp"))
        .unwrap()
        .replace(
            "(firmware fw {:compartments [hello],",
            "(firmware fw {:guard-pages true, :compartments [hello],",
        )
        .replace(
            ":trusted-stack-frames 2}]",
            ":trusted-stack-frames 2}\n                         {:name worker, :compartment hello, :entry say_hello, :priority 2, :stack-size 512, :trusted-stack-frames 2}]",
        );
    std::fs::write(dir_fw.join("resolved.lisp"), resolved_fw).unwrap();
    let (s, err) = firmware(&dir_fw, &objects_fw, "fw_guarded.elf");
    assert_eq!(s, 0, "{err}");
    let fw_elf = Elf::read(&dir_fw.join("fw_guarded.elf"));
    let g0 = fw_elf.section(".guard_stack_hello");
    let s0 = fw_elf.section(".thread_stack_0");
    let g1 = fw_elf.section(".guard_stack_worker");
    let s1 = fw_elf.section(".thread_stack_1");
    assert_eq!(g0.size, 0x1000);
    assert_eq!(g0.address + 0x1000, s0.address);
    assert_eq!(g1.size, 0x1000);
    assert!(g1.address >= s0.address + s0.size);
    assert_eq!(g1.address + 0x1000, s1.address);
}

#[test]
fn mixed_compiler_cheriot_llvm_and_cap_compartments_link_to_firmware() {
    use std::path::PathBuf;
    use std::process::Command;

    let llvm_dir = match std::env::var("CAP_CHERIOT_LLVM_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            eprintln!("SKIP LD-006 mixed-compiler CHERIoT test: CAP_CHERIOT_LLVM_DIR is not set");
            return;
        }
    };
    let clang = llvm_dir.join("bin").join("clang");
    if !clang.is_file() {
        eprintln!(
            "SKIP LD-006 mixed-compiler CHERIoT test: {} not found",
            clang.display()
        );
        return;
    }

    let dir = scratch("firmware-mixed-cheriot-llvm");
    let cheriot_flags =
        Header::RVC | Header::RVE | Header::CHERIABI | Header::CAP_MODE | Header::CHERIOT;
    let part_rve = |name: &str, library: bool, build: &dyn Fn(&mut Obj)| {
        let mut o = Obj::new(32);
        o.cheri = Some("cheriot");
        o.flags = cheriot_flags;
        build(&mut o);
        let input = format!("{name}.in.o");
        o.save(&dir, &input);
        let out = format!(
            "{name}.{}.o",
            if library { "library" } else { "compartment" }
        );
        link_ok(&dir, &["--compartment", &input, "-o", &out]);
    };
    part_rve("scheduler", false, &ordinary);
    part_rve("allocator", false, &ordinary);
    part_rve("hello", false, &|o: &mut Obj| {
        ordinary(o);
        o.global("__export_hello__Z9say_hellov", ".compartment_exports", 0);
    });
    part_rve("token_library", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0])
            .section(".compartment_exports", ALLOC, 4, &[0; 4]);
    });
    part_rve("switcher", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0, 0x13, 0, 0, 0])
            .section(".cheriot_compartment_header", ALLOC, 1, &[0; 24])
            .section(".cheriot_export_table", ALLOC, 8, &[0; 20])
            .absolute("__cheriot_switcher_trusted_stack_base_size", BASE)
            .absolute("__cheriot_switcher_trusted_stack_frame_size", FRAME);
    });
    part_rve("loader", true, &|o: &mut Obj| {
        o.section(".loader_start", ALLOC | EXEC, 4, &[0x13, 0, 0, 0])
            .text(".text", &[0x13, 0, 0, 0]);
    });
    let resolved_init = ";; The resolved project (cap-make configuration).\n\
(chosen {:board sail, :firmware fw, :mode :debug})\n\
(board sail {:revoker :hardware,\n\
             :devices {:uart {:address 268435456, :size 256}},\n\
             :memory {:ram {:origin 2147483648, :size 262144}}})\n\
(compartment scheduler {:role :scheduler})\n\
(compartment allocator {:role :allocator})\n\
(library token_library {:role :token-library})\n\
(library switcher {:role :switcher})\n\
(library loader {:role :loader})\n\
(compartment hello {})\n\
(compartment llvm_comp {})\n\
(firmware fw {:compartments [hello llvm_comp],\n\
              :threads [{:name hello, :compartment hello, :entry say_hello,\n\
                         :priority 1, :stack-size 512, :trusted-stack-frames 2}]})\n\
(member hello {:kind :compartment})\n\
(member llvm_comp {:kind :compartment})\n\
(member scheduler {:kind :compartment})\n\
(member allocator {:kind :compartment})\n\
(member token_library {:kind :library})\n\
(member switcher {:kind :library})\n\
(member loader {:kind :library})\n";
    std::fs::write(dir.join("resolved.lisp"), resolved_init).unwrap();
    let mut objects: Vec<String> = [
        "scheduler.compartment.o",
        "allocator.compartment.o",
        "token_library.library.o",
        "switcher.library.o",
        "loader.library.o",
        "hello.compartment.o",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    let llvm_src = dir.join("llvm_comp.c");
    std::fs::write(
        &llvm_src,
        "__attribute__((cheri_compartment(\"llvm_comp\")))\n\
         int llvm_entry(int x) {\n\
             return x * 3 + 9;\n\
         }\n",
    )
    .unwrap();
    let llvm_obj = dir.join("llvm_comp.in.o");
    let cc = Command::new(&clang)
        .args([
            "-target",
            "riscv32-unknown-cheriotrtos",
            "-mcpu=cheriot",
            "-mabi=cheriot",
            "-mxcheri-rvc",
            "-cheri-compartment=llvm_comp",
            "-Oz",
            "-ffreestanding",
            "-fno-builtin",
            "-c",
            llvm_src.to_str().unwrap(),
            "-o",
            llvm_obj.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "cheriot-llvm clang failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    link_ok(
        &dir,
        &[
            "--compartment",
            "llvm_comp.in.o",
            "-o",
            "llvm_comp.compartment.o",
        ],
    );
    let llvm_comp = Elf::read(&dir.join("llvm_comp.compartment.o"));
    assert!(
        llvm_comp.contents(".compartment_export_table").len() >= 24,
        "expected non-empty .compartment_export_table from cheriot-llvm object"
    );
    assert!(
        llvm_comp
            .symbols(".symtab")
            .iter()
            .any(|s| s.name.contains("__export_llvm_comp_")),
        "expected __export_llvm_comp_* symbol in llvm_comp.compartment.o"
    );

    objects.push("llvm_comp.compartment.o".to_string());

    let (status, err) = firmware(&dir, &objects, "mixed_fw.elf");
    assert_eq!(status, 0, "mixed firmware link failed:\n{err}");
    let elf = Elf::read(&dir.join("mixed_fw.elf"));
    let sec_names: Vec<&str> = elf.sections.iter().map(|s| s.name.as_str()).collect();
    assert!(
        sec_names.iter().any(|n| n.contains("llvm_comp")),
        "expected llvm_comp section in mixed firmware ELF, got: {sec_names:?}"
    );
    assert!(
        sec_names.iter().any(|n| n.contains("hello")),
        "expected CAP hello compartment section in mixed firmware ELF, got: {sec_names:?}"
    );
    assert!(
        elf.symbols(".symtab")
            .iter()
            .any(|s| s.name.contains("llvm_entry")),
        "expected llvm_entry symbol in mixed firmware ELF"
    );
}

#[test]
fn implicit_heap_clamps_to_allocator_maximum_on_large_ram() {
    let dir = scratch("firmware-large-ram");
    let objects = inputs(&dir, 0x100000);
    part(&dir, "allocator", false, &|o: &mut Obj| {
        ordinary(o);
        o.section(".rodata.heap_refs", ALLOC, 4, &[0; 8]);
        o.undefined("__export_mem_heap");
        o.undefined("__export_mem_heap_end");
        o.rel(0, 1, "__export_mem_heap", 0);
        o.rel(4, 1, "__export_mem_heap_end", 0);
    });
    let (status, err) = firmware(&dir, &objects, "fw.elf");
    assert_eq!(status, 0, "{err}");
    let elf = Elf::read(&dir.join("fw.elf"));
    let syms = elf.symbols(".symtab");
    let heap_start = syms
        .iter()
        .find(|s| s.name == "__export_mem_heap")
        .unwrap()
        .value;
    let heap_end = syms
        .iter()
        .find(|s| s.name == "__export_mem_heap_end")
        .unwrap()
        .value;
    assert!(heap_end > heap_start, "heap must be non-empty");
    assert!(
        heap_end - heap_start <= 512 * 1024,
        "implicit heap must clamp to allocator 512 KiB max, got {}",
        heap_end - heap_start
    );

    let resolved = std::fs::read_to_string(dir.join("resolved.lisp")).unwrap();
    let explicit = resolved.replace(
        "(firmware fw {:compartments [hello],",
        "(firmware fw {:heap 600000, :compartments [hello],",
    );
    std::fs::write(dir.join("resolved.lisp"), explicit).unwrap();
    let (status, err) = firmware(&dir, &objects, "fw-too-big.elf");
    assert_ne!(status, 0, "explicit :heap > 512 KiB must still fail");
    assert!(
        err.contains("K003") && err.contains("512 KiB"),
        "expected K003 512 KiB error, got:\n{err}"
    );
}

#[test]
fn firmware_k004_unplaced_section_lists_offending_symbols_and_stateless_rtti_links() {
    // 1. Stateless library with unplaced `.data` lists offending symbol names & sizes in K004.
    let dir = scratch("firmware-k004-syms");
    let mut objects = inputs(&dir, 0x40000);
    let resolved = std::fs::read_to_string(dir.join("resolved.lisp"))
        .unwrap()
        .replace(
            "(compartment hello {})",
            "(library dbg {})\n(compartment hello {})",
        )
        .replace(
            "(member loader {:kind :library})",
            "(member loader {:kind :library})\n(member dbg {:kind :library})",
        );
    std::fs::write(dir.join("resolved.lisp"), resolved).unwrap();
    part(&dir, "dbg", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0, 0x13, 0, 0, 0]);
        o.global("dbg_fn", ".text", 0);
        o.section(".data", ALLOC | WRITE, 8, &[0; 24]);
        o.object_symbol("rogue_state_sym", ".data", 0, 24);
    });
    objects.push("dbg.library.o".to_string());
    let (status, err) = firmware(&dir, &objects, "bad_stateless.elf");
    assert_ne!(status, 0);
    assert!(
        err.contains("K004") && err.contains("rogue_state_sym") && err.contains("24 B"),
        "expected K004 listing rogue_state_sym [24 B], got:\n{err}"
    );

    // 2. Stateless library with weak RTTI `_ZTI*`/`_ZTS*` in `.rodata` (zero `.data`) links cleanly.
    part(&dir, "dbg", true, &|o: &mut Obj| {
        o.text(".text", &[0x13, 0, 0, 0, 0x13, 0, 0, 0]);
        o.global("dbg_fn", ".text", 0);
        o.section(".rodata", ALLOC, 8, &[0; 24]);
        o.weak("_ZTI7DebugFn", ".rodata", 0);
        o.weak("_ZTS7DebugFn", ".rodata", 16);
    });
    let (status, err) = firmware(&dir, &objects, "good_stateless_rtti.elf");
    assert_eq!(status, 0, "stateless RTTI library link failed:\n{err}");
}
