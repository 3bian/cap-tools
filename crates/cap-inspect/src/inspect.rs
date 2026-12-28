// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as LispReader;
use cap_common::report::color::{BOLD, CYAN, GREEN, RESET};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::{decimal, hex};
use cap_common::text::path::{concat, dirname};
use cap_common::window::input::Input;
use cap_common_elf::archive::{Archive, is_archive};
use cap_common_elf::header::{Header, MAGIC as ELF_MAGIC};
use cap_common_elf::note::Note;
use cap_common_elf::reader::Reader as ElfReader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::error::{problem, report};
use crate::options::Options;

const PATH: usize = 4096;

fn write_styled(system: &mut System, colored: bool, style: &[u8], text: &[u8]) {
    if colored && !style.is_empty() {
        let _ = system.write(File::OUTPUT, style);
    }
    let _ = system.write(File::OUTPUT, text);
    if colored && !style.is_empty() {
        let _ = system.write(File::OUTPUT, RESET);
    }
}

fn write_kv(system: &mut System, colored: bool, key: &[u8], val: &[u8]) {
    write_styled(system, colored, GREEN, key);
    let _ = system.write(File::OUTPUT, b": ");
    let _ = system.write(File::OUTPUT, val);
    let _ = system.write(File::OUTPUT, b"\n");
}

fn write_kv_u64(system: &mut System, colored: bool, key: &[u8], val: u64) {
    let mut buf = [0u8; 24];
    let n = decimal(val, &mut buf);
    write_kv(system, colored, key, &buf[..n]);
}

fn write_kv_hex(system: &mut System, colored: bool, key: &[u8], val: u64) {
    let mut buf = [0u8; 24];
    let n = hex(val, b"0x", &mut buf);
    write_kv(system, colored, key, &buf[..n]);
}

fn ends_with(haystack: &[u8], suffix: &[u8]) -> bool {
    haystack.len() >= suffix.len() && &haystack[haystack.len() - suffix.len()..] == suffix
}

fn starts_with(haystack: &[u8], prefix: &[u8]) -> bool {
    haystack.len() >= prefix.len() && &haystack[..prefix.len()] == prefix
}

fn trim_leading_ws(bytes: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < bytes.len()
        && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r' || bytes[i] == b'\n')
    {
        i += 1;
    }
    &bytes[i..]
}

fn elf_type_name(kind: u16) -> &'static [u8] {
    match kind {
        Header::RELOCATABLE => b"relocatable (ET_REL)",
        Header::EXECUTABLE => b"executable (ET_EXEC)",
        Header::SHARED => b"shared (ET_DYN)",
        4 => b"core (ET_CORE)",
        _ => b"unknown",
    }
}

fn elf_machine_name(machine: u16) -> &'static [u8] {
    if machine == Header::RISCV {
        b"RISC-V (EM_RISCV)"
    } else {
        b"other"
    }
}

fn append_flag(buf: &mut [u8], pos: &mut usize, name: &[u8]) {
    if *pos > 0 && *pos < buf.len() {
        buf[*pos] = b' ';
        *pos += 1;
    }
    let mut i = 0;
    while i < name.len() && *pos < buf.len() {
        buf[*pos] = name[i];
        *pos += 1;
        i += 1;
    }
}

fn inspect_elf(system: &mut System, o: &Options, path: &[u8], colored: bool) -> i32 {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut input = match Input::new(system, file, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let reader = match ElfReader::new(system, &mut input, 0) {
        Ok(r) => r,
        Err(_) => {
            system.close(file);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"invalid or truncated ELF file `", path, b"`"],
            );
            return 2;
        }
    };
    let header = reader.header();
    let mut shstrtab = None;
    if header.section_count > 0 {
        match reader.section(system, &mut input, header.names) {
            Ok(s) => shstrtab = Some(s),
            Err(_) => {
                system.close(file);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"corrupt ELF section name table in `", path, b"`"],
                );
                return 2;
            }
        }
    }
    let mut cap_lisp_size: Option<u64> = None;
    let mut sym_count: u64 = 0;
    let mut cheriot_sections: u64 = 0;
    let mut idx = 1u32;
    while idx < header.section_count {
        let sec = match reader.section(system, &mut input, idx) {
            Ok(s) => s,
            Err(_) => {
                system.close(file);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"truncated or corrupt ELF section header in `", path, b"`"],
                );
                return 2;
            }
        };
        if let Some(names) = shstrtab {
            let mut nbuf = [0u8; 256];
            if let Ok(n) = reader.name(system, &mut input, &names, sec.name, &mut nbuf) {
                let sname = &nbuf[..n];
                if sname == b".cap.lisp" {
                    cap_lisp_size = Some(sec.size);
                }
                if sname == b".compartment_export_table"
                    || sname == b".compartment_imports"
                    || sname == b".cheri_sealed"
                    || sname == b"__cap_relocs"
                    || sname == b".cap_relocs"
                {
                    cheriot_sections += 1;
                }
            }
        }
        if (sec.kind == SectionType::Symtab || sec.kind == SectionType::Dynsym)
            && sec.entry_size > 0
        {
            sym_count += sec.size / sec.entry_size;
        }
        idx += 1;
    }

    write_kv(system, colored, b"file", path);
    write_kv(
        system,
        colored,
        b"format",
        if header.bits == 64 {
            b"ELF64"
        } else {
            b"ELF32"
        },
    );
    write_kv(system, colored, b"type", elf_type_name(header.kind));
    write_kv(
        system,
        colored,
        b"machine",
        elf_machine_name(header.machine),
    );
    write_kv_hex(system, colored, b"entry", header.entry);

    let mut fbuf = [0u8; 160];
    let mut fn_len = hex(header.flags as u64, b"0x", &mut fbuf);
    let mut desc = [0u8; 128];
    let mut dlen = 0;
    if header.flags & Header::RVC != 0 {
        append_flag(&mut desc, &mut dlen, b"RVC");
    }
    if header.flags & Header::RVE != 0 {
        append_flag(&mut desc, &mut dlen, b"RVE");
    }
    if header.flags & Header::CHERIABI != 0 {
        append_flag(&mut desc, &mut dlen, b"CHERIABI");
    }
    if header.flags & Header::CAP_MODE != 0 {
        append_flag(&mut desc, &mut dlen, b"CAP_MODE");
    }
    if header.flags & Header::CHERIOT != 0 {
        append_flag(&mut desc, &mut dlen, b"CHERIOT");
    }
    if dlen > 0 && fn_len + dlen + 3 <= fbuf.len() {
        fbuf[fn_len] = b' ';
        fbuf[fn_len + 1] = b'(';
        fbuf[fn_len + 2..fn_len + 2 + dlen].copy_from_slice(&desc[..dlen]);
        fbuf[fn_len + 2 + dlen] = b')';
        fn_len += dlen + 3;
    }
    write_kv(system, colored, b"flags", &fbuf[..fn_len]);

    if let Ok(Some(note_idx)) = reader.find(system, &mut input, Note::SECTION)
        && let Ok(sec) = reader.section(system, &mut input, note_idx)
        && let Ok(note) = reader.note(system, &mut input, &sec, 0)
        && note.is_target()
    {
        write_kv(system, colored, b"target-note", note.description());
    }

    match cap_lisp_size {
        Some(sz) => {
            let mut sb = [0u8; 64];
            let mut nb = [0u8; 20];
            let nn = decimal(sz, &mut nb);
            if let Some(sn) = concat(&[b"present (", &nb[..nn], b" bytes)"], &mut sb) {
                write_kv(system, colored, b"cap-lisp", &sb[..sn]);
            }
        }
        None => write_kv(system, colored, b"cap-lisp", b"none"),
    }
    if cheriot_sections > 0 {
        write_kv_u64(system, colored, b"capability-sections", cheriot_sections);
    }
    write_kv_u64(system, colored, b"sections", header.section_count as u64);
    write_kv_u64(system, colored, b"symbols", sym_count);

    if let Some(names) = shstrtab {
        idx = 1;
        while idx < header.section_count {
            if let Ok(sec) = reader.section(system, &mut input, idx) {
                let mut nbuf = [0u8; 256];
                if let Ok(n) = reader.name(system, &mut input, &names, sec.name, &mut nbuf) {
                    let sname = &nbuf[..n];
                    let mut szbuf = [0u8; 20];
                    let szn = decimal(sec.size, &mut szbuf);
                    let _ = system.write(File::OUTPUT, b"  section ");
                    write_styled(system, colored, CYAN, sname);
                    let _ = system.write(File::OUTPUT, b" size=");
                    let _ = system.write(File::OUTPUT, &szbuf[..szn]);
                    let _ = system.write(File::OUTPUT, b"\n");
                }
            }
            idx += 1;
        }
    }

    let mut shown_syms = 0u32;
    idx = 1;
    while idx < header.section_count && shown_syms < 32 {
        if let Ok(sec) = reader.section(system, &mut input, idx)
            && (sec.kind == SectionType::Symtab || sec.kind == SectionType::Dynsym)
            && sec.link < header.section_count
            && let Ok(strtab) = reader.section(system, &mut input, sec.link)
        {
            let mut batch = [Symbol::new(
                0,
                cap_common_elf::binding::Binding::Local,
                0,
                0,
                0,
            ); 16];
            let mut first = 0u64;
            while shown_syms < 32 {
                let got = match reader.symbols(system, &mut input, &sec, first, &mut batch) {
                    Ok(0) | Err(_) => break,
                    Ok(g) => g,
                };
                let mut k = 0;
                while k < got && shown_syms < 32 {
                    let sym = batch[k];
                    if sym.name != 0
                        && sym.section != Symbol::UNDEFINED
                        && (sym.kind == Symbol::FUNCTION || sym.kind == Symbol::OBJECT)
                    {
                        let mut nbuf = [0u8; 256];
                        if let Ok(n) =
                            reader.name(system, &mut input, &strtab, sym.name, &mut nbuf)
                            && n > 0
                        {
                            let mut vbuf = [0u8; 20];
                            let vn = hex(sym.value, b"0x", &mut vbuf);
                            let _ = system.write(File::OUTPUT, b"  symbol ");
                            write_styled(system, colored, BOLD, &nbuf[..n]);
                            let _ = system.write(File::OUTPUT, b" ");
                            let _ = system.write(File::OUTPUT, &vbuf[..vn]);
                            let _ = system.write(File::OUTPUT, b"\n");
                            shown_syms += 1;
                        }
                    }
                    k += 1;
                }
                first += got as u64;
            }
        }
        idx += 1;
    }

    system.close(file);
    0
}

fn probe_external_elf_cap_lisp(system: &mut System, path: &[u8]) -> Option<Option<u64>> {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return None,
    };
    let mut input = match Input::new(system, file, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return None;
        }
    };
    let result = match ElfReader::new(system, &mut input, 0) {
        Ok(r) => match r.find(system, &mut input, b".cap.lisp") {
            Ok(Some(idx)) => match r.section(system, &mut input, idx) {
                Ok(sec) => Some(Some(sec.size)),
                Err(_) => Some(None),
            },
            _ => Some(None),
        },
        Err(_) => None,
    };
    system.close(file);
    result
}

fn inspect_archive(system: &mut System, o: &Options, path: &[u8], colored: bool) -> i32 {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut input = match Input::new(system, file, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let archive = match Archive::read(system, &mut input) {
        Ok(a) => a,
        Err(_) => {
            system.close(file);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"invalid or truncated archive `", path, b"`"],
            );
            return 2;
        }
    };

    // Validate all member headers before printing so corrupt archives fail cleanly.
    let mut offset = archive.first;
    let mut member_count = 0u64;
    loop {
        match archive.member(system, &mut input, offset) {
            Ok(None) => break,
            Ok(Some(m)) => {
                if !m.special() {
                    member_count += 1;
                }
                if m.next <= offset {
                    system.close(file);
                    problem(
                        system,
                        &o.common,
                        b"C002",
                        &[b"corrupt archive layout in `", path, b"`"],
                    );
                    return 2;
                }
                offset = m.next;
            }
            Err(_) => {
                system.close(file);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"corrupt archive member header in `", path, b"`"],
                );
                return 2;
            }
        }
    }

    write_kv(system, colored, b"file", path);
    write_kv(
        system,
        colored,
        b"format",
        if archive.thin {
            b"thin archive (!<thin>)"
        } else {
            b"regular archive (!<arch>)"
        },
    );
    write_kv_u64(system, colored, b"symbols", archive.symbols);
    write_kv_u64(system, colored, b"members", member_count);

    let base_dir = dirname(path);
    let mut cap_lisp_members = 0u64;
    offset = archive.first;
    while let Ok(Some(m)) = archive.member(system, &mut input, offset) {
        if !m.special() {
            let mname = m.name();
            let mut cap_sz: Option<u64> = None;
            let mut is_elf = false;
            if archive.thin {
                let mut resolved = [0u8; PATH];
                let rn = if (!mname.is_empty() && mname[0] == b'/')
                    || base_dir.is_empty()
                    || base_dir == b"."
                {
                    concat(&[mname], &mut resolved).unwrap_or(0)
                } else {
                    concat(&[base_dir, b"/", mname], &mut resolved).unwrap_or(0)
                };
                if rn > 0
                    && let Some(found) = probe_external_elf_cap_lisp(system, &resolved[..rn])
                {
                    is_elf = true;
                    cap_sz = found;
                }
            } else if let Ok(r) = ElfReader::new(system, &mut input, m.data) {
                is_elf = true;
                if let Ok(Some(cidx)) = r.find(system, &mut input, b".cap.lisp")
                    && let Ok(sec) = r.section(system, &mut input, cidx)
                {
                    cap_sz = Some(sec.size);
                }
            }
            if cap_sz.is_some() {
                cap_lisp_members += 1;
            }
            let mut szbuf = [0u8; 20];
            let szn = decimal(m.size, &mut szbuf);
            let _ = system.write(File::OUTPUT, b"  member ");
            write_styled(system, colored, CYAN, mname);
            let _ = system.write(File::OUTPUT, b" size=");
            let _ = system.write(File::OUTPUT, &szbuf[..szn]);
            if is_elf {
                let _ = system.write(File::OUTPUT, b" elf");
            }
            match cap_sz {
                Some(csz) => {
                    let mut cb = [0u8; 20];
                    let cn = decimal(csz, &mut cb);
                    let _ = system.write(File::OUTPUT, b" cap-lisp=");
                    let _ = system.write(File::OUTPUT, &cb[..cn]);
                }
                None => {
                    let _ = system.write(File::OUTPUT, b" cap-lisp=none");
                }
            }
            let _ = system.write(File::OUTPUT, b"\n");
        }
        if m.next <= offset {
            break;
        }
        offset = m.next;
    }
    write_kv_u64(system, colored, b"cap-lisp-members", cap_lisp_members);
    system.close(file);
    0
}

fn node_text(system: &mut System, nodes: &mut Nodes, node: &Node, out: &mut [u8]) -> usize {
    match nodes.text(system, node, out) {
        Ok(n) => {
            if n > out.len() {
                out.len()
            } else {
                n
            }
        }
        Err(_) => 0,
    }
}

fn format_atom(system: &mut System, nodes: &mut Nodes, node: &Node, out: &mut [u8]) -> usize {
    match node.kind {
        Kind::Integer => {
            let mut buf = [0u8; 24];
            let mut n = 0;
            if node.negative && n < out.len() {
                out[n] = b'-';
                n += 1;
            }
            let dn = decimal(node.value as u64, &mut buf);
            let copy_len = if n + dn <= out.len() {
                dn
            } else {
                out.len() - n
            };
            out[n..n + copy_len].copy_from_slice(&buf[..copy_len]);
            n + copy_len
        }
        Kind::Boolean => {
            let s: &[u8] = if node.value != 0 { b"true" } else { b"false" };
            let n = if s.len() <= out.len() {
                s.len()
            } else {
                out.len()
            };
            out[..n].copy_from_slice(&s[..n]);
            n
        }
        _ => node_text(system, nodes, node, out),
    }
}

fn inspect_build_manifest(
    system: &mut System,
    o: &Options,
    path: &[u8],
    nodes: &mut Nodes,
    colored: bool,
) -> i32 {
    let root = match nodes.get(system, 0) {
        Ok(n) => n,
        Err(_) => return 2,
    };
    let map_id = match nodes.child(system, 0, 1) {
        Ok(Some(id)) => id,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"malformed build-manifest in `", path, b"`"],
            );
            return 2;
        }
    };
    let map = match nodes.get(system, map_id) {
        Ok(n) if n.kind == Kind::List && n.bracket == Bracket::Curly => n,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"build-manifest body must be a map in `", path, b"`"],
            );
            return 2;
        }
    };
    let _ = root;
    write_kv(system, colored, b"file", path);
    write_kv(system, colored, b"format", b"build-manifest");

    let mut units_id = NO_NODE;
    let mut shared_libs_id = NO_NODE;
    let mut cur = map.first;
    while cur != NO_NODE {
        let key_node = match nodes.get(system, cur) {
            Ok(n) => n,
            Err(_) => break,
        };
        let val_id = key_node.next;
        if val_id == NO_NODE {
            break;
        }
        let val_node = match nodes.get(system, val_id) {
            Ok(n) => n,
            Err(_) => break,
        };
        let mut kbuf = [0u8; 128];
        let kn = node_text(system, nodes, &key_node, &mut kbuf);
        let key = &kbuf[..kn];
        let clean_key = if !key.is_empty() && key[0] == b':' {
            &key[1..]
        } else {
            key
        };
        if key == b":units" {
            units_id = val_id;
        } else if key == b":shared-libs" {
            shared_libs_id = val_id;
        } else if val_node.kind != Kind::List {
            let mut vbuf = [0u8; PATH];
            let vn = format_atom(system, nodes, &val_node, &mut vbuf);
            write_kv(system, colored, clean_key, &vbuf[..vn]);
        }
        cur = val_node.next;
    }

    if units_id != NO_NODE
        && let Ok(units_node) = nodes.get(system, units_id)
    {
        write_kv_u64(system, colored, b"units", units_node.children as u64);
        let mut ucur = units_node.first;
        while ucur != NO_NODE {
            let unode = match nodes.get(system, ucur) {
                Ok(n) => n,
                Err(_) => break,
            };
            if unode.kind == Kind::List && unode.bracket == Bracket::Curly {
                let mut obj = [0u8; PATH];
                let mut obj_len = 0;
                let mut stages = [0u8; 256];
                let mut stages_len = 0;
                let mut entry = unode.first;
                while entry != NO_NODE {
                    let ek = match nodes.get(system, entry) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let ev_id = ek.next;
                    if ev_id == NO_NODE {
                        break;
                    }
                    let ev = match nodes.get(system, ev_id) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let mut kbuf = [0u8; 64];
                    let kn = node_text(system, nodes, &ek, &mut kbuf);
                    let key = &kbuf[..kn];
                    if key == b":object" {
                        obj_len = format_atom(system, nodes, &ev, &mut obj);
                    } else if key == b":source-lisp"
                        || key == b":opt-lisp"
                        || key == b":lowered-lisp"
                        || key == b":asm-opt-lisp"
                        || key == b":facts"
                        || key == b":archive"
                        || key == b":member"
                    {
                        append_flag(&mut stages, &mut stages_len, &key[1..]);
                    }
                    entry = ev.next;
                }
                let _ = system.write(File::OUTPUT, b"  unit ");
                write_styled(system, colored, CYAN, &obj[..obj_len]);
                if stages_len > 0 {
                    let _ = system.write(File::OUTPUT, b" [");
                    let _ = system.write(File::OUTPUT, &stages[..stages_len]);
                    let _ = system.write(File::OUTPUT, b"]");
                }
                let _ = system.write(File::OUTPUT, b"\n");
            }
            ucur = unode.next;
        }
    }

    if shared_libs_id != NO_NODE
        && let Ok(slibs_node) = nodes.get(system, shared_libs_id)
    {
        write_kv_u64(system, colored, b"shared-libs", slibs_node.children as u64);
        let mut scur = slibs_node.first;
        while scur != NO_NODE {
            let snode = match nodes.get(system, scur) {
                Ok(n) => n,
                Err(_) => break,
            };
            if snode.kind == Kind::List && snode.bracket == Bracket::Curly {
                let mut soname = [0u8; 256];
                let mut soname_len = 0;
                let mut lpath = [0u8; PATH];
                let mut lpath_len = 0;
                let mut sha1 = [0u8; 64];
                let mut sha1_len = 0;
                let mut manifest = [0u8; PATH];
                let mut manifest_len = 0;
                let mut entry = snode.first;
                while entry != NO_NODE {
                    let ek = match nodes.get(system, entry) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let ev_id = ek.next;
                    if ev_id == NO_NODE {
                        break;
                    }
                    let ev = match nodes.get(system, ev_id) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let mut kbuf = [0u8; 64];
                    let kn = node_text(system, nodes, &ek, &mut kbuf);
                    let key = &kbuf[..kn];
                    if key == b":soname" {
                        soname_len = format_atom(system, nodes, &ev, &mut soname);
                    } else if key == b":path" {
                        lpath_len = format_atom(system, nodes, &ev, &mut lpath);
                    } else if key == b":sha1" {
                        sha1_len = format_atom(system, nodes, &ev, &mut sha1);
                    } else if key == b":manifest" {
                        manifest_len = format_atom(system, nodes, &ev, &mut manifest);
                    }
                    entry = ev.next;
                }
                let _ = system.write(File::OUTPUT, b"  shared-lib ");
                write_styled(system, colored, CYAN, &soname[..soname_len]);
                if lpath_len > 0 {
                    let _ = system.write(File::OUTPUT, b" path=");
                    let _ = system.write(File::OUTPUT, &lpath[..lpath_len]);
                }
                if sha1_len > 0 {
                    let _ = system.write(File::OUTPUT, b" sha1=");
                    let _ = system.write(File::OUTPUT, &sha1[..sha1_len]);
                }
                if manifest_len > 0 {
                    let _ = system.write(File::OUTPUT, b" manifest=");
                    let _ = system.write(File::OUTPUT, &manifest[..manifest_len]);
                } else {
                    let _ = system.write(File::OUTPUT, b" manifest=none");
                }
                let _ = system.write(File::OUTPUT, b"\n");
            }
            scur = snode.next;
        }
    }
    0
}

fn inspect_sbom_manifest(
    system: &mut System,
    o: &Options,
    path: &[u8],
    nodes: &mut Nodes,
    colored: bool,
) -> i32 {
    let map_id = match nodes.child(system, 0, 1) {
        Ok(Some(id)) => id,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"malformed sbom manifest `", path, b"`"],
            );
            return 2;
        }
    };
    let map = match nodes.get(system, map_id) {
        Ok(n) if n.kind == Kind::List && n.bracket == Bracket::Curly => n,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"sbom manifest `", path, b"` must contain a metadata map"],
            );
            return 2;
        }
    };
    write_kv(system, colored, b"file", path);
    write_kv(system, colored, b"format", b"sbom");
    let mut packages_id = NO_NODE;
    let mut compartments_id = NO_NODE;
    let mut units_id = NO_NODE;
    let mut caps_id = NO_NODE;
    let mut cur = map.first;
    while cur != NO_NODE {
        let key_node = match nodes.get(system, cur) {
            Ok(n) => n,
            Err(_) => break,
        };
        let val_id = key_node.next;
        if val_id == NO_NODE {
            break;
        }
        let val_node = match nodes.get(system, val_id) {
            Ok(n) => n,
            Err(_) => break,
        };
        let mut kbuf = [0u8; 128];
        let kn = node_text(system, nodes, &key_node, &mut kbuf);
        let key = &kbuf[..kn];
        let clean_key = if !key.is_empty() && key[0] == b':' {
            &key[1..]
        } else {
            key
        };
        if key == b":packages" {
            packages_id = val_id;
        } else if key == b":compartments" {
            compartments_id = val_id;
        } else if key == b":units" {
            units_id = val_id;
        } else if key == b":caps" {
            caps_id = val_id;
        } else if val_node.kind != Kind::List {
            let mut vbuf = [0u8; PATH];
            let vn = format_atom(system, nodes, &val_node, &mut vbuf);
            write_kv(system, colored, clean_key, &vbuf[..vn]);
        }
        cur = val_node.next;
    }
    if caps_id != NO_NODE
        && let Ok(caps_node) = nodes.get(system, caps_id)
    {
        let mut cbuf = [0u8; 256];
        let mut clen = 0usize;
        let mut cc = caps_node.first;
        while cc != NO_NODE {
            if let Ok(cn) = nodes.get(system, cc) {
                let mut atom = [0u8; 64];
                let al = format_atom(system, nodes, &cn, &mut atom);
                append_flag(&mut cbuf, &mut clen, &atom[..al]);
                cc = cn.next;
            } else {
                break;
            }
        }
        write_kv(system, colored, b"caps", &cbuf[..clen]);
    }
    if packages_id != NO_NODE
        && let Ok(pkgs_node) = nodes.get(system, packages_id)
    {
        write_kv_u64(system, colored, b"packages", pkgs_node.children as u64);
        let mut pcur = pkgs_node.first;
        while pcur != NO_NODE {
            let pnode = match nodes.get(system, pcur) {
                Ok(n) => n,
                Err(_) => break,
            };
            if pnode.kind == Kind::List && pnode.bracket == Bracket::Curly {
                let mut name = [0u8; 128];
                let mut name_len = 0;
                let mut sha = [0u8; 80];
                let mut sha_len = 0;
                let mut caps = [0u8; 256];
                let mut caps_len = 0;
                let mut entry = pnode.first;
                while entry != NO_NODE {
                    let ek = match nodes.get(system, entry) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let ev_id = ek.next;
                    if ev_id == NO_NODE {
                        break;
                    }
                    let ev = match nodes.get(system, ev_id) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let mut kbuf = [0u8; 64];
                    let kn = node_text(system, nodes, &ek, &mut kbuf);
                    let key = &kbuf[..kn];
                    if key == b":name" {
                        name_len = format_atom(system, nodes, &ev, &mut name);
                    } else if key == b":sha256" {
                        sha_len = format_atom(system, nodes, &ev, &mut sha);
                    } else if key == b":caps" && ev.kind == Kind::List {
                        let mut cc = ev.first;
                        while cc != NO_NODE {
                            if let Ok(cn) = nodes.get(system, cc) {
                                let mut ab = [0u8; 64];
                                let al = format_atom(system, nodes, &cn, &mut ab);
                                append_flag(&mut caps, &mut caps_len, &ab[..al]);
                                cc = cn.next;
                            } else {
                                break;
                            }
                        }
                    }
                    entry = ev.next;
                }
                let _ = system.write(File::OUTPUT, b"  package ");
                write_styled(system, colored, CYAN, &name[..name_len]);
                if sha_len > 0 {
                    let _ = system.write(File::OUTPUT, b" sha256=");
                    let _ = system.write(File::OUTPUT, &sha[..sha_len]);
                }
                if caps_len > 0 {
                    let _ = system.write(File::OUTPUT, b" caps=[");
                    let _ = system.write(File::OUTPUT, &caps[..caps_len]);
                    let _ = system.write(File::OUTPUT, b"]");
                }
                let _ = system.write(File::OUTPUT, b"\n");
            }
            pcur = pnode.next;
        }
    }
    if compartments_id != NO_NODE
        && let Ok(comps_node) = nodes.get(system, compartments_id)
    {
        write_kv_u64(system, colored, b"compartments", comps_node.children as u64);
        let mut ccur = comps_node.first;
        while ccur != NO_NODE {
            let cnode = match nodes.get(system, ccur) {
                Ok(n) => n,
                Err(_) => break,
            };
            if cnode.kind == Kind::List && cnode.bracket == Bracket::Curly {
                let mut name = [0u8; 128];
                let mut name_len = 0;
                let mut caps = [0u8; 256];
                let mut caps_len = 0;
                let mut entry = cnode.first;
                while entry != NO_NODE {
                    let ek = match nodes.get(system, entry) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let ev_id = ek.next;
                    if ev_id == NO_NODE {
                        break;
                    }
                    let ev = match nodes.get(system, ev_id) {
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    let mut kbuf = [0u8; 64];
                    let kn = node_text(system, nodes, &ek, &mut kbuf);
                    let key = &kbuf[..kn];
                    if key == b":name" {
                        name_len = format_atom(system, nodes, &ev, &mut name);
                    } else if key == b":caps" && ev.kind == Kind::List {
                        let mut cc = ev.first;
                        while cc != NO_NODE {
                            if let Ok(cn) = nodes.get(system, cc) {
                                let mut ab = [0u8; 64];
                                let al = format_atom(system, nodes, &cn, &mut ab);
                                append_flag(&mut caps, &mut caps_len, &ab[..al]);
                                cc = cn.next;
                            } else {
                                break;
                            }
                        }
                    }
                    entry = ev.next;
                }
                let _ = system.write(File::OUTPUT, b"  compartment ");
                write_styled(system, colored, CYAN, &name[..name_len]);
                if caps_len > 0 {
                    let _ = system.write(File::OUTPUT, b" caps=[");
                    let _ = system.write(File::OUTPUT, &caps[..caps_len]);
                    let _ = system.write(File::OUTPUT, b"]");
                }
                let _ = system.write(File::OUTPUT, b"\n");
            }
            ccur = cnode.next;
        }
    }
    if units_id != NO_NODE
        && let Ok(units_node) = nodes.get(system, units_id)
    {
        write_kv_u64(system, colored, b"units", units_node.children as u64);
    }
    0
}

fn inspect_lisp_manifest(system: &mut System, o: &Options, path: &[u8], colored: bool) -> i32 {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let input = match Input::new(system, file, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let temp = o.common.temp_dir(b".");
    let mut nodes = match Nodes::new(system, temp, 4) {
        Ok(n) => n,
        Err(_) => {
            system.close(file);
            report(system, &o.common, b"C006", temp);
            return 1;
        }
    };
    let mut reader = LispReader::new(input, 0, Limits::new());
    let first_ok = match reader.run(system, &mut nodes) {
        Ok(true) => true,
        Ok(false) => {
            system.close(file);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"empty LISP manifest `", path, b"`"],
            );
            return 2;
        }
        Err(_) => {
            system.close(file);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"malformed LISP manifest `", path, b"`"],
            );
            return 2;
        }
    };
    let _ = first_ok;
    let head_id = match nodes.child(system, 0, 0) {
        Ok(Some(id)) => id,
        _ => {
            system.close(file);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"malformed manifest form in `", path, b"`"],
            );
            return 2;
        }
    };
    let head_node = match nodes.get(system, head_id) {
        Ok(n) => n,
        Err(_) => {
            system.close(file);
            return 2;
        }
    };
    let mut head = [0u8; 128];
    let hn = node_text(system, &mut nodes, &head_node, &mut head);
    let head_name = &head[..hn];

    if head_name == b"build-manifest" {
        let rc = inspect_build_manifest(system, o, path, &mut nodes, colored);
        system.close(file);
        return rc;
    }

    if head_name == b"sbom" {
        let rc = inspect_sbom_manifest(system, o, path, &mut nodes, colored);
        system.close(file);
        return rc;
    }

    if head_name == b"verdict"
        || head_name == b"proof-verdict"
        || head_name == b"axioms"
        || head_name == b"axiom"
    {
        write_kv(system, colored, b"file", path);
        write_kv(system, colored, b"format", b"verdict-axioms");
        let mut axiom_forms = 0u64;
        let mut reported_axioms: Option<u64> = None;
        let mut has_form = true;
        while has_form {
            if let Ok(Some(fid)) = nodes.child(system, 0, 0)
                && let Ok(fnode) = nodes.get(system, fid)
            {
                let mut fhead = [0u8; 128];
                let fhn = node_text(system, &mut nodes, &fnode, &mut fhead);
                let fname = &fhead[..fhn];
                if fname == b"axiom" {
                    axiom_forms += 1;
                    if let Ok(Some(aid)) = nodes.child(system, 0, 1)
                        && let Ok(anode) = nodes.get(system, aid)
                    {
                        let mut abuf = [0u8; 256];
                        let an = format_atom(system, &mut nodes, &anode, &mut abuf);
                        let _ = system.write(File::OUTPUT, b"  axiom ");
                        write_styled(system, colored, CYAN, &abuf[..an]);
                        let _ = system.write(File::OUTPUT, b"\n");
                    }
                } else if let Ok(Some(mid)) = nodes.child(system, 0, 1)
                    && let Ok(mnode) = nodes.get(system, mid)
                    && mnode.kind == Kind::List
                    && mnode.bracket == Bracket::Curly
                {
                    let mut cur = mnode.first;
                    while cur != NO_NODE {
                        let knode = match nodes.get(system, cur) {
                            Ok(n) => n,
                            Err(_) => break,
                        };
                        let vid = knode.next;
                        if vid == NO_NODE {
                            break;
                        }
                        let vnode = match nodes.get(system, vid) {
                            Ok(n) => n,
                            Err(_) => break,
                        };
                        let mut kbuf = [0u8; 64];
                        let kn = node_text(system, &mut nodes, &knode, &mut kbuf);
                        let key = &kbuf[..kn];
                        let clean_key = if !key.is_empty() && key[0] == b':' {
                            &key[1..]
                        } else {
                            key
                        };
                        if key == b":axioms" && vnode.kind == Kind::Integer {
                            reported_axioms = Some(vnode.value as u64);
                        }
                        if vnode.kind != Kind::List {
                            let mut vbuf = [0u8; 512];
                            let vn = format_atom(system, &mut nodes, &vnode, &mut vbuf);
                            write_kv(system, colored, clean_key, &vbuf[..vn]);
                        } else if key == b":axioms" && vnode.bracket == Bracket::Square {
                            let mut ac = vnode.first;
                            while ac != NO_NODE {
                                if let Ok(an) = nodes.get(system, ac) {
                                    let mut abuf = [0u8; 256];
                                    let al = format_atom(system, &mut nodes, &an, &mut abuf);
                                    let _ = system.write(File::OUTPUT, b"  axiom ");
                                    write_styled(system, colored, CYAN, &abuf[..al]);
                                    let _ = system.write(File::OUTPUT, b"\n");
                                    axiom_forms += 1;
                                    ac = an.next;
                                } else {
                                    break;
                                }
                            }
                        }
                        cur = vnode.next;
                    }
                }
            }
            match reader.run(system, &mut nodes) {
                Ok(more) => has_form = more,
                Err(_) => {
                    system.close(file);
                    problem(
                        system,
                        &o.common,
                        b"C002",
                        &[b"malformed verdict-axioms manifest `", path, b"`"],
                    );
                    return 2;
                }
            }
        }
        if reported_axioms.is_none() {
            write_kv_u64(system, colored, b"axioms", axiom_forms);
        }
        system.close(file);
        return 0;
    }

    system.close(file);
    problem(
        system,
        &o.common,
        b"C002",
        &[b"unrecognized manifest form `", head_name, b"` in `", path, b"`"],
    );
    2
}

pub fn run(system: &mut System, o: &Options) -> i32 {
    if o.args.count() != 1 {
        report(system, &o.common, b"C002", b"cap-inspect inspect takes one FILE");
        return 2;
    }
    let path = o.args.get(0);
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut head = [0u8; 64];
    let got = match system.read(file, &mut head) {
        Ok(n) => n,
        Err(_) => {
            system.close(file);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    system.close(file);
    if got == 0 {
        problem(
            system,
            &o.common,
            b"C002",
            &[b"empty file `", path, b"` cannot be inspected"],
        );
        return 2;
    }
    let colored = o.common.color.enabled(system, File::OUTPUT);
    if got >= 4 && head[..4] == ELF_MAGIC {
        return inspect_elf(system, o, path, colored);
    }
    if got >= 8 && is_archive(&head[..8]) {
        return inspect_archive(system, o, path, colored);
    }
    let trimmed = trim_leading_ws(&head[..got]);
    if ends_with(path, b".build.lisp")
        || ends_with(path, b".sbom.lisp")
        || ends_with(path, b".verdict.axioms")
        || starts_with(trimmed, b"(build-manifest")
        || starts_with(trimmed, b"(sbom")
        || starts_with(trimmed, b"(verdict")
        || starts_with(trimmed, b"(proof-verdict")
        || starts_with(trimmed, b"(axioms")
        || starts_with(trimmed, b"(axiom ")
    {
        return inspect_lisp_manifest(system, o, path, colored);
    }
    problem(
        system,
        &o.common,
        b"C002",
        &[b"unrecognized or malformed file `", path, b"`"],
    );
    2
}
