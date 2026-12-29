// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_common_elf::binding::Binding;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::note::Note;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::strings::Strings;
use cap_common_elf::symbol::Symbol;
use cap_common_elf::writer::Writer;
use cap_obj::archive_builder::{ArchiveBuilder, PATH};
use cap_obj::archive_member::{ArchiveMember, EMPTY, NONE};
use cap_obj::archive_summary::ArchiveSummary;
use cap_obj::copy_spec::{CopySpec, matches_glob};
use cap_obj::elf_inspector::ElfInspector;
use cap_obj::elf_summary::ElfSummary;
use cap_obj::elf_symbols::ElfSymbols;
use cap_obj::object_copier::ObjectCopier;
use cap_obj::out_buf::OutBuf;
use cap_obj::symbol_filter::SymbolFilter;
use cap_obj::symbol_record::{SIZE as RECORD_SIZE, SymbolRecord};
use cap_obj::symbol_table::SymbolTable;

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

fn ok<T, E>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(_) => panic!("expected Ok result"),
    }
}

fn some<T>(o: Option<T>) -> T {
    match o {
        Some(v) => v,
        None => panic!("expected Some value"),
    }
}

fn write_test_object(
    dir: &Path,
    filename: &str,
    with_cap_lisp: bool,
    with_debug: bool,
    with_load_segments: bool,
) -> Vec<u8> {
    let mut system = System::new();
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let full = dir.join(filename);
    let full_bytes = full.to_str().unwrap().as_bytes();

    let mut shstr = ok(Strings::new(&mut system, dir_bytes, 4));
    let n_text = ok(shstr.add(&mut system, b".text"));
    let n_rodata = ok(shstr.add(&mut system, b".rodata"));
    let n_data = ok(shstr.add(&mut system, b".data"));
    let n_bss = ok(shstr.add(&mut system, b".bss"));
    let n_rela = ok(shstr.add(&mut system, b".rela.text"));
    let n_note = ok(shstr.add(&mut system, Note::SECTION));
    let n_cap = if with_cap_lisp {
        ok(shstr.add(&mut system, b".cap.lisp"))
    } else {
        0
    };
    let n_debug = if with_debug {
        ok(shstr.add(&mut system, b".debug_info"))
    } else {
        0
    };
    let n_symtab = ok(shstr.add(&mut system, b".symtab"));
    let n_strtab = ok(shstr.add(&mut system, b".strtab"));
    let n_shstr = ok(shstr.add(&mut system, b".shstrtab"));

    let mut strtab = ok(Strings::new(&mut system, dir_bytes, 4));
    let s_local_fn = ok(strtab.add(&mut system, b"local_fn"));
    let s_dot_l = ok(strtab.add(&mut system, b".Ltmp0"));
    let s_start = ok(strtab.add(&mut system, b"_start"));
    let s_alpha = ok(strtab.add(&mut system, b"alpha"));
    let s_banner = ok(strtab.add(&mut system, b"banner"));
    let s_counter = ok(strtab.add(&mut system, b"counter"));
    let s_bss_buf = ok(strtab.add(&mut system, b"bss_buf"));
    let s_ext_ref = ok(strtab.add(&mut system, b"ext_ref"));
    let s_weak_fn = ok(strtab.add(&mut system, b"weak_fn"));

    let text_bytes: [u8; 8] = [0x13, 0x00, 0x00, 0x00, 0x67, 0x80, 0x00, 0x00];
    let rodata_bytes: [u8; 4] = 0x1122_3344u32.to_le_bytes();
    let data_bytes: [u8; 8] = 0x5566_7788_99aa_bbccu64.to_le_bytes();
    let cap_payload = b"(ns demo) (defn alpha [] i32 1)\n";
    let debug_payload = b"DWARF-TEST";
    let note = ok(Note::new(Note::CAP, Note::TARGET, b"rv64imac"));
    let mut note_buf = [0u8; 256];
    let note_len = ok(note.write(&mut note_buf));

    let mut header = Header::new(
        64,
        if with_load_segments {
            Header::EXECUTABLE
        } else {
            Header::RELOCATABLE
        },
    );
    header.entry = if with_load_segments { 0x1000 } else { 0 };
    header.flags = Header::RVC | Header::CHERIABI;
    header.segment_count = if with_load_segments { 1 } else { 0 };

    let mut next_idx = 7u32;
    let cap_idx = if with_cap_lisp {
        let idx = next_idx;
        next_idx += 1;
        Some(idx)
    } else {
        None
    };
    let debug_idx = if with_debug {
        let idx = next_idx;
        next_idx += 1;
        Some(idx)
    } else {
        None
    };
    let symtab_idx = next_idx;
    let strtab_idx = next_idx + 1;
    let shstr_idx = next_idx + 2;
    header.names = shstr_idx;

    let mut writer = ok(Writer::new(&mut system, dir_bytes, 4, header));

    let mut sec_text = Section::new(
        n_text,
        SectionType::Progbits,
        Flags::new(Flags::ALLOC | Flags::EXECUTE),
        text_bytes.len() as u64,
        4,
    );
    if with_load_segments {
        sec_text.address = 0x1000;
        sec_text.offset = 0x100;
    }
    let idx_text = ok(writer.section(&mut system, &sec_text));
    assert_eq!(idx_text, 1);

    let mut sec_ro = Section::new(
        n_rodata,
        SectionType::Progbits,
        Flags::new(Flags::ALLOC),
        rodata_bytes.len() as u64,
        4,
    );
    if with_load_segments {
        sec_ro.address = 0x1010;
        sec_ro.offset = 0x110;
    }
    let idx_ro = ok(writer.section(&mut system, &sec_ro));
    assert_eq!(idx_ro, 2);

    let mut sec_data = Section::new(
        n_data,
        SectionType::Progbits,
        Flags::new(Flags::ALLOC | Flags::WRITE),
        data_bytes.len() as u64,
        8,
    );
    if with_load_segments {
        sec_data.address = 0x1020;
        sec_data.offset = 0x120;
    }
    let idx_data = ok(writer.section(&mut system, &sec_data));
    assert_eq!(idx_data, 3);

    let mut sec_bss = Section::new(
        n_bss,
        SectionType::Nobits,
        Flags::new(Flags::ALLOC | Flags::WRITE),
        32,
        8,
    );
    if with_load_segments {
        sec_bss.address = 0x1028;
    }
    let idx_bss = ok(writer.section(&mut system, &sec_bss));
    assert_eq!(idx_bss, 4);

    let mut sec_rela = Section::new(
        n_rela,
        SectionType::Rela,
        Flags::new(0),
        Relocation::size(64) as u64,
        8,
    );
    sec_rela.entry_size = Relocation::size(64) as u64;
    sec_rela.link = symtab_idx;
    sec_rela.info = idx_text;
    let idx_rela = ok(writer.section(&mut system, &sec_rela));
    assert_eq!(idx_rela, 5);

    let sec_note = Section::new(n_note, SectionType::Note, Flags::new(0), note_len as u64, 4);
    let idx_note = ok(writer.section(&mut system, &sec_note));
    assert_eq!(idx_note, 6);

    if let Some(expected) = cap_idx {
        let sec_cap = Section::new(
            n_cap,
            SectionType::Progbits,
            Flags::new(0),
            cap_payload.len() as u64,
            1,
        );
        assert_eq!(ok(writer.section(&mut system, &sec_cap)), expected);
    }
    if let Some(expected) = debug_idx {
        let sec_dbg = Section::new(
            n_debug,
            SectionType::Progbits,
            Flags::new(0),
            debug_payload.len() as u64,
            1,
        );
        assert_eq!(ok(writer.section(&mut system, &sec_dbg)), expected);
    }

    let symbols = [
        Symbol::new(0, Binding::Local, 0, 0, 0),
        {
            let mut s = Symbol::new(s_local_fn, Binding::Local, Symbol::FUNCTION, idx_text, 4);
            s.size = 4;
            s
        },
        Symbol::new(s_dot_l, Binding::Local, 0, idx_text, 0),
        {
            let mut s = Symbol::new(s_start, Binding::Global, Symbol::FUNCTION, idx_text, 0);
            s.size = 4;
            s
        },
        {
            let mut s = Symbol::new(s_alpha, Binding::Global, Symbol::FUNCTION, idx_text, 4);
            s.size = 4;
            s
        },
        {
            let mut s = Symbol::new(s_banner, Binding::Global, Symbol::OBJECT, idx_ro, 0);
            s.size = 4;
            s
        },
        {
            let mut s = Symbol::new(s_counter, Binding::Global, Symbol::OBJECT, idx_data, 0);
            s.size = 8;
            s
        },
        {
            let mut s = Symbol::new(s_bss_buf, Binding::Global, Symbol::OBJECT, idx_bss, 0);
            s.size = 32;
            s
        },
        Symbol::new(s_ext_ref, Binding::Global, 0, Symbol::UNDEFINED, 0),
        {
            let mut s = Symbol::new(s_weak_fn, Binding::Weak, Symbol::FUNCTION, idx_text, 4);
            s.size = 4;
            s
        },
    ];

    let mut sec_sym = Section::new(
        n_symtab,
        SectionType::Symtab,
        Flags::new(0),
        (symbols.len() * Symbol::size(64)) as u64,
        8,
    );
    sec_sym.entry_size = Symbol::size(64) as u64;
    sec_sym.link = strtab_idx;
    sec_sym.info = 3;
    assert_eq!(ok(writer.section(&mut system, &sec_sym)), symtab_idx);

    let sec_str = Section::new(
        n_strtab,
        SectionType::Strtab,
        Flags::new(0),
        strtab.length(),
        1,
    );
    assert_eq!(ok(writer.section(&mut system, &sec_str)), strtab_idx);

    let sec_shstr = Section::new(
        n_shstr,
        SectionType::Strtab,
        Flags::new(0),
        shstr.length(),
        1,
    );
    assert_eq!(ok(writer.section(&mut system, &sec_shstr)), shstr_idx);

    if with_load_segments {
        let seg = Segment {
            kind: Segment::LOAD,
            flags: Segment::READ | Segment::WRITE | Segment::EXECUTE,
            offset: 0x100,
            address: 0x1000,
            physical: 0x1000,
            file_size: 0x28,
            memory_size: 0x48,
            align: 0x1000,
        };
        ok(writer.segment(&mut system, 0, &seg));
    }

    let fd = ok(system.open(full_bytes, Access::Write));
    let mut output = ok(Output::new(&mut system, fd, 4));
    ok(writer.header(&mut system, &mut output));

    ok(writer.start(&mut system, &mut output, idx_text));
    ok(writer.bytes(&mut system, &mut output, &text_bytes));

    ok(writer.start(&mut system, &mut output, idx_ro));
    ok(writer.bytes(&mut system, &mut output, &rodata_bytes));

    ok(writer.start(&mut system, &mut output, idx_data));
    ok(writer.bytes(&mut system, &mut output, &data_bytes));

    let rel = Relocation::new(0, 8, RelocationType::CallPlt, 0);
    ok(writer.start(&mut system, &mut output, idx_rela));
    ok(writer.relocations(&mut system, &mut output, &[rel]));

    ok(writer.start(&mut system, &mut output, idx_note));
    ok(writer.note(&mut system, &mut output, &note));

    if let Some(idx) = cap_idx {
        ok(writer.start(&mut system, &mut output, idx));
        ok(writer.bytes(&mut system, &mut output, cap_payload));
    }
    if let Some(idx) = debug_idx {
        ok(writer.start(&mut system, &mut output, idx));
        ok(writer.bytes(&mut system, &mut output, debug_payload));
    }

    ok(writer.start(&mut system, &mut output, symtab_idx));
    ok(writer.symbols(&mut system, &mut output, &symbols));

    ok(writer.start(&mut system, &mut output, strtab_idx));
    ok(writer.strings(&mut system, &mut output, &mut strtab));

    ok(writer.start(&mut system, &mut output, shstr_idx));
    ok(writer.strings(&mut system, &mut output, &mut shstr));

    ok(writer.finish(&mut system, &mut output));
    ok(output.finish(&mut system));
    system.close(fd);
    strtab.finish(&mut system);
    shstr.finish(&mut system);

    std::fs::read(&full).unwrap()
}

#[test]
fn archive_member_empty_and_constants() {
    let m = ArchiveMember::empty();
    assert!(m == EMPTY);
    assert_eq!(m.old, NONE);
    assert_eq!(m.size, 0);
    assert_eq!(m.symbols, 0);
}

#[test]
fn archive_builder_normalise_and_relative_paths() {
    let mut out = [0u8; PATH];

    let n = ArchiveBuilder::normalise(b"./a//b/../c/./d.o", &mut out);
    assert_eq!(&out[..n], b"a/c/d.o");

    let n = ArchiveBuilder::normalise(b"/usr/./local/../lib/a.o", &mut out);
    assert_eq!(&out[..n], b"/usr/lib/a.o");

    let n = ArchiveBuilder::normalise(b".", &mut out);
    assert_eq!(&out[..n], b".");

    let n = ArchiveBuilder::relative(b"drivers", b"drivers/net/a.o", &mut out);
    assert_eq!(&out[..n], b"net/a.o");

    let n = ArchiveBuilder::relative(b"drivers/net", b"kernel/core.o", &mut out);
    assert_eq!(&out[..n], b"../../kernel/core.o");

    let n = ArchiveBuilder::relative(b".", b"drivers/a.o", &mut out);
    assert_eq!(&out[..n], b"drivers/a.o");
}

#[test]
fn archive_builder_regular_and_thin_round_trip_and_summary() {
    let handle = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(archive_builder_regular_and_thin_round_trip_and_summary_body)
        .unwrap();
    handle.join().unwrap();
}

fn archive_builder_regular_and_thin_round_trip_and_summary_body() {
    let dir = scratch_hygiene::managed("cap-obj", "archive-roundtrip");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let plain_bytes = write_test_object(&dir, "plain.o", false, false, false);
    let _cap_bytes = write_test_object(&dir, "sub/with_cap.o", true, false, false);

    let mut system = System::new();

    // 1. Build a regular archive with symbol index.
    let reg_path = dir.join("libreg.a");
    let mut ar = ArchiveBuilder::new();
    ar.set_folder(reg_path.to_str().unwrap().as_bytes());
    ar.set_index(true);
    let pos = ok(ar.add(
        &mut system,
        dir.join("plain.o").to_str().unwrap().as_bytes(),
        0,
        true,
    ));
    ok(ar.add(
        &mut system,
        dir.join("sub/with_cap.o").to_str().unwrap().as_bytes(),
        pos,
        true,
    ));
    assert_eq!(ar.count(), 2);
    ok(ar.write_to_path(&mut system, reg_path.to_str().unwrap().as_bytes()));

    // Reload and verify deterministic contents + member extraction.
    let mut reloaded = ArchiveBuilder::new();
    reloaded.set_folder(reg_path.to_str().unwrap().as_bytes());
    assert!(ok(reloaded.load(
        &mut system,
        reg_path.to_str().unwrap().as_bytes()
    )));
    assert_eq!(reloaded.count(), 2);
    assert_eq!(reloaded.member_name(0), b"plain.o");
    assert_eq!(reloaded.member_name(1), b"with_cap.o");
    assert_eq!(reloaded.find(b"plain.o"), Some(0));

    // Extract member 0 via copy_member_to and compare bytes.
    let extract_path = dir.join("extracted.o");
    let afd = ok(system.open(reg_path.to_str().unwrap().as_bytes(), Access::Read));
    let mut a_in = Some(ok(Input::new(&mut system, afd, None, 8)));
    let out_fd = ok(system.open(extract_path.to_str().unwrap().as_bytes(), Access::Write));
    reloaded.copy_member_to(&mut system, &mut a_in, 0, out_fd);
    system.close(out_fd);
    some(a_in).finish();
    system.close(afd);
    assert_eq!(std::fs::read(&extract_path).unwrap(), plain_bytes);

    // Validate regular archive via ArchiveSummary and probe `.cap.lisp`.
    let afd = ok(system.open(reg_path.to_str().unwrap().as_bytes(), Access::Read));
    let mut input = ok(Input::new(&mut system, afd, None, 8));
    let (archive, summary) = ok(ArchiveSummary::validate(&mut system, &mut input));
    assert!(!summary.thin);
    assert_eq!(summary.members, 2);
    assert!(summary.symbols >= 6, "expected indexed globals");
    let mut cap_count = 0;
    let mut off = archive.first;
    while let Some(m) = ok(archive.member(&mut system, &mut input, off)) {
        if !m.special() {
            let (is_elf, cap_sz) = ArchiveSummary::probe_member(
                &mut system,
                &mut input,
                reg_path.to_str().unwrap().as_bytes(),
                archive.thin,
                &m,
            );
            assert!(is_elf);
            if cap_sz.is_some() {
                cap_count += 1;
            }
        }
        off = m.next;
    }
    assert_eq!(cap_count, 1);
    input.finish();
    system.close(afd);

    // 2. Build a thin archive and flatten it into an outer thin archive.
    let inner_thin = dir.join("sub/inner.a");
    let mut inner = ArchiveBuilder::new();
    inner.set_thin(true);
    inner.set_folder(inner_thin.to_str().unwrap().as_bytes());
    ok(inner.add(
        &mut system,
        dir.join("sub/with_cap.o").to_str().unwrap().as_bytes(),
        0,
        true,
    ));
    ok(inner.write_to_path(&mut system, inner_thin.to_str().unwrap().as_bytes()));

    let outer_thin = dir.join("outer.a");
    let mut outer = ArchiveBuilder::new();
    outer.set_thin(true);
    outer.set_folder(outer_thin.to_str().unwrap().as_bytes());
    let p = ok(outer.add(
        &mut system,
        dir.join("plain.o").to_str().unwrap().as_bytes(),
        0,
        true,
    ));
    ok(outer.add(
        &mut system,
        inner_thin.to_str().unwrap().as_bytes(),
        p,
        true,
    ));
    assert_eq!(outer.count(), 2);
    ok(outer.write_to_path(&mut system, outer_thin.to_str().unwrap().as_bytes()));

    let tfd = ok(system.open(outer_thin.to_str().unwrap().as_bytes(), Access::Read));
    let mut t_in = ok(Input::new(&mut system, tfd, None, 8));
    let (t_arch, t_sum) = ok(ArchiveSummary::validate(&mut system, &mut t_in));
    assert!(t_sum.thin);
    assert_eq!(t_sum.members, 2);
    let mut t_caps = 0;
    let mut off = t_arch.first;
    while let Some(m) = ok(t_arch.member(&mut system, &mut t_in, off)) {
        if !m.special() {
            let (is_elf, cap_sz) = ArchiveSummary::probe_member(
                &mut system,
                &mut t_in,
                outer_thin.to_str().unwrap().as_bytes(),
                t_arch.thin,
                &m,
            );
            assert!(is_elf);
            if cap_sz.is_some() {
                t_caps += 1;
            }
        }
        off = m.next;
    }
    assert_eq!(t_caps, 1);
    t_in.finish();
    system.close(tfd);
}

#[test]
fn copy_spec_glob_and_filter_lists() {
    assert!(matches_glob(b".debug*", b".debug_info"));
    assert!(matches_glob(b".ro?ata", b".rodata"));
    assert!(!matches_glob(b".debug*", b".text"));
    assert!(matches_glob(b"a*b*c", b"aXXbYYc"));

    let mut spec = CopySpec::new();
    assert!(spec.add_remove(b".debug*"));
    assert!(spec.add_remove(b"!.debug_keep"));
    assert!(spec.is_removed(b".debug_info"));
    assert!(!spec.is_removed(b".debug_keep"));

    assert!(!spec.has_only());
    assert!(spec.add_only(b".text*"));
    assert!(spec.has_only());
    assert!(spec.is_only(b".text.hot"));
    assert!(!spec.is_only(b".data"));

    assert!(spec.add_keep_global(b"_start"));
    assert!(spec.has_keep_global());
    assert!(spec.is_keep_global(b"_start"));
    assert!(!spec.is_keep_global(b"alpha"));

    assert!(spec.set_prefix_symbols(b"__pi_"));
    assert_eq!(spec.prefix_symbols(), Some(&b"__pi_"[..]));
    assert!(spec.set_prefix_alloc_sections(b".init.pi"));
    assert_eq!(spec.prefix_alloc_sections(), Some(&b".init.pi"[..]));
}

#[test]
fn elf_inspector_and_summary_cover_sections_relocs_symbols_and_notes() {
    let dir = scratch_hygiene::managed("cap-obj", "elf-inspector");
    let _ = write_test_object(&dir, "unit.o", true, true, false);
    let path = dir.join("unit.o");
    let path_bytes = path.to_str().unwrap().as_bytes();

    let mut system = System::new();
    let fd = ok(system.open(path_bytes, Access::Read));
    let mut input = ok(Input::new(&mut system, fd, None, 8));

    let elf = ok(ElfInspector::open(&mut system, &mut input, 0));
    assert_eq!(elf.bits(), 64);
    let summary = ok(elf.summarize(&mut system, &mut input));
    assert_eq!(ElfSummary::type_name(summary.header.kind), b"relocatable (ET_REL)");
    assert_eq!(
        ElfSummary::machine_name(summary.header.machine),
        b"RISC-V (EM_RISCV)"
    );
    assert!(summary.cap_lisp_size.is_some());
    assert_eq!(summary.symbol_count, 10);
    assert_eq!(summary.target_note.as_slice(), b"rv64imac");
    assert_eq!(elf.find_cap_lisp(&mut system, &mut input), summary.cap_lisp_size);

    let mut fbuf = [0u8; 128];
    let flen = ElfSummary::format_flags(summary.header.flags, &mut fbuf);
    let ftext = std::str::from_utf8(&fbuf[..flen]).unwrap();
    assert!(ftext.contains("RVC") && ftext.contains("CHERIABI"), "{ftext}");
    assert!(ElfSummary::is_capability_section(b".compartment_export_table"));
    assert!(!ElfSummary::is_capability_section(b".text"));

    // Verify relocation reading via ElfInspector.
    let rela_sec = ok(elf.section(&mut system, &mut input, 5));
    assert_eq!(elf.relocation_count(&rela_sec), 1);
    let mut rels = [Relocation::new(0, 0, RelocationType::None, 0); 4];
    let got = ok(elf.relocations(&mut system, &mut input, &rela_sec, 0, &mut rels));
    assert_eq!(got, 1);
    assert!(rels[0].kind == RelocationType::CallPlt);

    // Verify symbol_table lookup.
    let (sym_sec, str_sec, scount) = some(ok(elf.symbol_table(&mut system, &mut input, 9)));
    assert_eq!(scount, 10);
    let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); 4];
    let ngot = ok(elf.symbols(&mut system, &mut input, &sym_sec, 3, &mut batch));
    assert_eq!(ngot, 4);
    let mut nbuf = [0u8; 64];
    let nn = ok(elf.name(&mut system, &mut input, &str_sec, batch[0].name, &mut nbuf));
    assert_eq!(&nbuf[..nn], b"_start");

    input.finish();
    system.close(fd);

    assert_eq!(
        ElfSummary::probe_file_cap_lisp(&mut system, path_bytes),
        Some(summary.cap_lisp_size)
    );
}

#[test]
fn symbol_record_and_symbol_table_sorting_and_filtering() {
    let rec = SymbolRecord::new(0x1234, 0x40, 12, 5, 7, b'T', false);
    let mut raw = [0u8; RECORD_SIZE];
    rec.encode(b"alpha", &mut raw);
    let dec = SymbolRecord::decode(&raw);
    assert!(dec == rec);

    let dir = scratch_hygiene::managed("cap-obj", "symbol-table");
    let _ = write_test_object(&dir, "syms.o", false, false, false);
    let path = dir.join("syms.o");
    let dir_bytes = dir.to_str().unwrap().as_bytes();

    let mut system = System::new();
    let fd = ok(system.open(path.to_str().unwrap().as_bytes(), Access::Read));
    let mut input = ok(Input::new(&mut system, fd, None, 8));
    let mut store = ok(Store::new(&mut system, dir_bytes, RECORD_SIZE, 8));
    let mut table = SymbolTable::new();

    // Default alphabetical sort (omits .Ltmp0 unless special_syms = true).
    let elf = some(ok(table.scan(
        &mut system,
        &mut input,
        0,
        SymbolFilter::new(),
        &mut store,
    )));
    let mut listed = Vec::new();
    let mut nbuf = [0u8; 256];
    let mut i = 0;
    while i < store.length() {
        let (r, n) = ok(table.read_entry(&mut system, &mut input, &elf, &mut store, i, &mut nbuf));
        listed.push((
            r.letter as char,
            String::from_utf8(nbuf[..n].to_vec()).unwrap(),
        ));
        i += 1;
    }
    assert_eq!(
        listed,
        vec![
            ('T', "_start".to_string()),
            ('T', "alpha".to_string()),
            ('R', "banner".to_string()),
            ('B', "bss_buf".to_string()),
            ('D', "counter".to_string()),
            ('U', "ext_ref".to_string()),
            ('t', "local_fn".to_string()),
            ('W', "weak_fn".to_string()),
        ]
    );

    // Undefined-only filter.
    let mut f_undef = SymbolFilter::new();
    f_undef.undefined_only = true;
    let elf = some(ok(table.scan(
        &mut system,
        &mut input,
        0,
        f_undef,
        &mut store,
    )));
    assert_eq!(store.length(), 1);
    let (r, n) = ok(table.read_entry(&mut system, &mut input, &elf, &mut store, 0, &mut nbuf));
    assert_eq!(r.letter, b'U');
    assert_eq!(&nbuf[..n], b"ext_ref");

    // Size-sort + reverse puts largest symbol (bss_buf size=32) first.
    let mut f_size = SymbolFilter::new();
    f_size.size_sort = true;
    f_size.reverse = true;
    let elf = some(ok(table.scan(
        &mut system,
        &mut input,
        0,
        f_size,
        &mut store,
    )));
    let (r, n) = ok(table.read_entry(&mut system, &mut input, &elf, &mut store, 0, &mut nbuf));
    assert_eq!(r.size, 32);
    assert_eq!(&nbuf[..n], b"bss_buf");

    // Verify ElfSymbols::is_indexed directly.
    let es = some(ok(ElfSymbols::open(&mut system, &mut input, 0)));
    let s_local = ok(es.symbol(&mut system, &mut input, 1));
    let s_global = ok(es.symbol(&mut system, &mut input, 3));
    let s_undef = ok(es.symbol(&mut system, &mut input, 8));
    assert!(!ElfSymbols::is_indexed(&s_local));
    assert!(ElfSymbols::is_indexed(&s_global));
    assert!(!ElfSymbols::is_indexed(&s_undef));

    store.finish(&mut system);
    input.finish();
    system.close(fd);
}

#[test]
fn object_copier_binary_strip_keep_global_and_prefixes() {
    assert_eq!(ObjectCopier::parse_u64(b"42"), Some(42));
    assert_eq!(ObjectCopier::parse_u64(b"0x100"), Some(256));
    assert_eq!(ObjectCopier::parse_u64(b"077"), Some(63));
    assert_eq!(ObjectCopier::parse_u64(b"0xZZ"), None);
    assert!(ObjectCopier::is_debug_section(b".debug_line"));
    assert!(ObjectCopier::is_debug_section(b".rela.debug_info"));
    assert!(!ObjectCopier::is_debug_section(b".text"));

    let dir = scratch_hygiene::managed("cap-obj", "object-copier");
    let _ = write_test_object(&dir, "img.elf", false, true, true);
    let _ = write_test_object(&dir, "obj.o", false, true, false);
    let img_path = dir.join("img.elf");
    let obj_path = dir.join("obj.o");
    let mut system = System::new();

    // 1. Raw binary extraction with gap-fill 0xaa and pad-to 0x1030.
    let bin_path = dir.join("img.bin");
    let mut bin_spec = CopySpec::new();
    bin_spec.binary = true;
    bin_spec.gap_fill = 0xaa;
    bin_spec.pad_to = Some(0x1030);
    ok(ObjectCopier::copy_file(
        &mut system,
        img_path.to_str().unwrap().as_bytes(),
        bin_path.to_str().unwrap().as_bytes(),
        &bin_spec,
    ));
    let raw = std::fs::read(&bin_path).unwrap();
    assert_eq!(raw.len(), 0x30);
    assert_eq!(&raw[0..8], &[0x13, 0x00, 0x00, 0x00, 0x67, 0x80, 0x00, 0x00]);
    assert!(raw[8..16].iter().all(|&b| b == 0xaa), "gap filled with 0xaa");
    assert_eq!(&raw[16..20], &0x1122_3344u32.to_le_bytes());
    assert!(raw[0x28..0x30].iter().all(|&b| b == 0xaa), "pad_to filled");

    // 2. Strip debug sections (-g).
    let no_dbg = dir.join("obj_nodbg.o");
    let mut dbg_spec = CopySpec::new();
    dbg_spec.strip_debug = true;
    ok(ObjectCopier::copy_file(
        &mut system,
        obj_path.to_str().unwrap().as_bytes(),
        no_dbg.to_str().unwrap().as_bytes(),
        &dbg_spec,
    ));
    let fd = ok(system.open(no_dbg.to_str().unwrap().as_bytes(), Access::Read));
    let mut inp = ok(Input::new(&mut system, fd, None, 8));
    let elf = ok(ElfInspector::open(&mut system, &mut inp, 0));
    let mut k = 1u32;
    while k < elf.header().section_count {
        let s = ok(elf.section(&mut system, &mut inp, k));
        let mut nb = [0u8; 64];
        let nn = ok(elf.section_name(&mut system, &mut inp, &s, &mut nb));
        assert_ne!(&nb[..nn], b".debug_info");
        k += 1;
    }
    inp.finish();
    system.close(fd);

    // 3. Keep-global (-G alpha) localizes _start while keeping alpha global.
    let kept = dir.join("obj_kept.o");
    let mut kg_spec = CopySpec::new();
    assert!(kg_spec.add_keep_global(b"alpha"));
    ok(ObjectCopier::copy_file(
        &mut system,
        obj_path.to_str().unwrap().as_bytes(),
        kept.to_str().unwrap().as_bytes(),
        &kg_spec,
    ));
    let fd = ok(system.open(kept.to_str().unwrap().as_bytes(), Access::Read));
    let mut inp = ok(Input::new(&mut system, fd, None, 8));
    let es = some(ok(ElfSymbols::open(&mut system, &mut inp, 0)));
    let mut saw_alpha_global = false;
    let mut saw_start_local = false;
    let mut idx = 1u64;
    while idx < es.count() {
        let s = ok(es.symbol(&mut system, &mut inp, idx));
        let mut nb = [0u8; 64];
        let nn = es.name(&mut system, &mut inp, s.name, &mut nb).unwrap_or(0);
        if &nb[..nn] == b"alpha" && s.binding == Binding::Global {
            saw_alpha_global = true;
        }
        if &nb[..nn] == b"_start" && s.binding == Binding::Local {
            saw_start_local = true;
        }
        idx += 1;
    }
    assert!(saw_alpha_global);
    assert!(saw_start_local);
    inp.finish();
    system.close(fd);

    // 4. Prefix symbols and alloc sections (--prefix-symbols + --prefix-alloc-sections).
    let prefixed = dir.join("obj_prefixed.o");
    let mut pf_spec = CopySpec::new();
    assert!(pf_spec.set_prefix_symbols(b"__pi_"));
    assert!(pf_spec.set_prefix_alloc_sections(b".init.pi"));
    ok(ObjectCopier::copy_file(
        &mut system,
        obj_path.to_str().unwrap().as_bytes(),
        prefixed.to_str().unwrap().as_bytes(),
        &pf_spec,
    ));
    let fd = ok(system.open(prefixed.to_str().unwrap().as_bytes(), Access::Read));
    let mut inp = ok(Input::new(&mut system, fd, None, 8));
    let elf = ok(ElfInspector::open(&mut system, &mut inp, 0));
    let mut saw_pi_text = false;
    let mut saw_rela_pi_text = false;
    let mut k = 1u32;
    while k < elf.header().section_count {
        let s = ok(elf.section(&mut system, &mut inp, k));
        let mut nb = [0u8; 64];
        let nn = ok(elf.section_name(&mut system, &mut inp, &s, &mut nb));
        if &nb[..nn] == b".init.pi.text" {
            saw_pi_text = true;
        }
        if &nb[..nn] == b".rela.init.pi.text" {
            saw_rela_pi_text = true;
        }
        k += 1;
    }
    assert!(saw_pi_text);
    assert!(saw_rela_pi_text);
    let es = some(ok(ElfSymbols::open(&mut system, &mut inp, 0)));
    let mut saw_pi_alpha = false;
    let mut idx = 1u64;
    while idx < es.count() {
        let s = ok(es.symbol(&mut system, &mut inp, idx));
        let mut nb = [0u8; 64];
        let nn = es.name(&mut system, &mut inp, s.name, &mut nb).unwrap_or(0);
        if &nb[..nn] == b"__pi_alpha" {
            saw_pi_alpha = true;
        }
        idx += 1;
    }
    assert!(saw_pi_alpha);
    inp.finish();
    system.close(fd);
}

#[test]
fn out_buf_constructs_and_formats() {
    let mut system = System::new();
    let mut out = OutBuf::new();
    out.put(&mut system, b"");
    out.flush(&mut system);
}
