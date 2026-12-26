// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::archive::Archive;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::{close_input, open, sample_file, target};

const MARK: &str = "cap-child";

fn mode() -> Option<Vec<String>> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == MARK)?;
    Some(args[at + 1..].to_vec())
}

fn text(
    reader: &Reader,
    system: &mut System,
    input: &mut Input,
    strings: u32,
    offset: u32,
) -> String {
    let section = reader.section(system, input, strings).ok().unwrap();
    let mut out = [0u8; 1024];
    let n = reader
        .name(system, input, &section, offset, &mut out)
        .ok()
        .unwrap();
    String::from_utf8_lossy(&out[..n]).into_owned()
}

fn dump(system: &mut System, input: &mut Input, base: u64, out: &mut String) {
    let reader = Reader::new(system, input, base).ok().unwrap();
    let h = reader.header();
    out.push_str(&format!(
        "header class={} type={} machine={} flags={:#x} entry={:#x} sections={} names={}\n",
        h.bits, h.kind, h.machine, h.flags, h.entry, h.section_count, h.names
    ));
    let mut i = 0;
    while i < h.section_count {
        let s = reader.section(system, input, i).ok().unwrap();
        let name = text(&reader, system, input, h.names, s.name);
        out.push_str(&format!(
            "section {i} {name} type={:#x} flags={:#x} address={:#x} offset={:#x} size={:#x} link={} info={} align={} entsize={}\n",
            s.kind.number(), s.flags.bits, s.address, s.offset, s.size, s.link, s.info, s.align, s.entry_size
        ));
        i += 1;
    }
    i = 0;
    while i < h.section_count {
        let s = reader.section(system, input, i).ok().unwrap();
        if s.kind == SectionType::Symtab {
            let mut buffer = [Symbol::new(0, cap_common_elf::binding::Binding::Local, 0, 0, 0); 1];
            let mut k = 0;
            while reader
                .symbols(system, input, &s, k, &mut buffer)
                .ok()
                .unwrap()
                == 1
            {
                let y = buffer[0];
                let name = text(&reader, system, input, s.link, y.name);
                out.push_str(&format!(
                    "symbol {k} value={:#x} size={} type={} bind={} visibility={} section={} name={name}\n",
                    y.value, y.size, y.kind, y.binding.number(), y.visibility & 3, y.section
                ));
                k += 1;
            }
        }
        if s.kind == SectionType::Rela {
            let target_name = {
                let applies = reader.section(system, input, s.info).ok().unwrap();
                text(&reader, system, input, h.names, applies.name)
            };
            let mut buffer = [Relocation::new(0, 0, RelocationType::None, 0); 1];
            let mut k = 0;
            while reader
                .relocations(system, input, &s, k, &mut buffer)
                .ok()
                .unwrap()
                == 1
            {
                let r = buffer[0];
                out.push_str(&format!(
                    "relocation {target_name} offset={:#x} type={} name={} symbol={} addend={}\n",
                    r.offset,
                    r.kind.number(),
                    String::from_utf8_lossy(r.kind.name()),
                    r.symbol,
                    r.addend
                ));
                k += 1;
            }
        }
        if s.kind == SectionType::Note {
            let mut at = 0;
            while at < s.size {
                let note = reader.note(system, input, &s, at).ok().unwrap();
                out.push_str(&format!(
                    "note owner={} type={} description={}\n",
                    String::from_utf8_lossy(note.name()),
                    note.kind,
                    String::from_utf8_lossy(note.description())
                ));
                at += note.size() as u64;
            }
        }
        i += 1;
    }
}

#[test]
fn child() {
    let Some(args) = mode() else {
        return;
    };
    match args[0].as_str() {
        "write" => {
            let dir = std::path::PathBuf::from(&args[1]);
            let work = dir.join("work");
            std::fs::create_dir_all(&work).unwrap();
            let t64 = target(&work, &[("--target", "rv64imafdc"), ("--abi", "lp64d")]);
            sample_file(&work, &dir.join("sample64.o"), &t64);
            let t32 = target(&work, &[("--target", "rv32imac"), ("--abi", "ilp32")]);
            sample_file(&work, &dir.join("sample32.o"), &t32);
            crate::archives::write_archive(&work, &dir.join("lib.a"));
            crate::objects::many_sections(&work, &dir.join("many.o"), 0xff00 + 3);
            std::fs::remove_dir_all(&work).unwrap();
        }
        "dump" => {
            let path = std::path::PathBuf::from(&args[1]);
            let mut system = System::new();
            let (file, mut input) = open(&mut system, &path);
            let mut out = String::new();
            let mut magic = [0u8; 8];
            Reader::copy(&mut system, &mut input, 0, &mut magic)
                .ok()
                .unwrap();
            if &magic == b"!<arch>\n" {
                let archive = Archive::read(&mut system, &mut input).ok().unwrap();
                let mut at = archive.first;
                while let Some(member) = archive.member(&mut system, &mut input, at).ok().unwrap() {
                    if !member.special() {
                        out.push_str(&format!(
                            "member {}\n",
                            String::from_utf8_lossy(member.name())
                        ));
                        dump(&mut system, &mut input, member.data, &mut out);
                    }
                    at = member.next;
                }
                let mut name = [0u8; 1024];
                let mut position = archive.strings;
                let mut k = 0;
                while k < archive.symbols {
                    let (n, member) = archive
                        .symbol(&mut system, &mut input, k, position, &mut name)
                        .ok()
                        .unwrap();
                    out.push_str(&format!(
                        "index {} {member:#x}\n",
                        String::from_utf8_lossy(&name[..n])
                    ));
                    position += n as u64 + 1;
                    k += 1;
                }
            } else {
                dump(&mut system, &mut input, 0, &mut out);
            }
            close_input(&mut system, file, input);
            std::fs::write(&args[2], out).unwrap();
        }
        other => panic!("unknown child mode {other}"),
    }
}
