// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::line_table::LineTable;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::strings::Strings;
use cap_common_elf::writer::Writer;

use crate::{bytes_of, close_input, close_output, create, golden_rows, open, scratch_dir};

pub fn golden(bits: u32) -> Vec<u8> {
    let a = if bits == 64 { 8u8 } else { 4u8 };
    let mut g = vec![
        0,
        0,
        0,
        0,
        5,
        0,
        a,
        0,
        48,
        0,
        0,
        0,
        1,
        1,
        1,
        0xfb,
        14,
        13,
        0,
        1,
        1,
        1,
        1,
        0,
        0,
        0,
        1,
        0,
        0,
        1,
        1,
        1,
        8,
        1,
        b'/',
        b's',
        b'r',
        b'c',
        0,
        2,
        1,
        8,
        2,
        0x0f,
        3,
        b'a',
        b'.',
        b'c',
        0,
        0,
        b'a',
        b'.',
        b'c',
        0,
        0,
        b'b',
        b'.',
        b'h',
        0,
        0,
        0,
        1 + a,
        2,
    ];
    g.extend(std::iter::repeat_n(0, a as usize));
    g.extend([
        0x14, 5, 5, 0x4b, 4, 2, 5, 0, 0x50, 3, 0x78, 2, 0x28, 0x12, 8, 0x75, 2, 8, 0, 1, 1,
    ]);
    let length = (g.len() - 4) as u32;
    g[..4].copy_from_slice(&length.to_le_bytes());
    g
}

fn golden_through_writer(bits: u32) {
    let dir = scratch_dir(&format!("lines-{bits}"));
    let temp = bytes_of(&dir);
    let path = dir.join("lines.o");
    let mut system = System::new();
    let mut table = LineTable::new(&mut system, &temp, 2, bits).ok().unwrap();
    golden_rows(&mut system, &mut table, 2);
    let size = table.size(&mut system).ok().unwrap();
    assert_eq!(size, golden(bits).len() as u64);
    assert_eq!(table.relocations(), 1);
    let r = table.relocation(&mut system, 0).ok().unwrap();
    assert_eq!(r.offset, 63);
    assert_eq!(r.symbol, 2);
    assert_eq!(r.addend, 0);
    let word = if bits == 64 {
        RelocationType::Word64
    } else {
        RelocationType::Word32
    };
    assert!(r.kind == word);

    let (file, mut output) = create(&mut system, &path);
    let mut names = Strings::new(&mut system, &temp, 2).ok().unwrap();
    let line_name = names.add(&mut system, b".debug_line").ok().unwrap();
    let names_name = names.add(&mut system, b".shstrtab").ok().unwrap();
    let mut header = Header::new(bits, Header::RELOCATABLE);
    header.names = 2;
    let mut writer = Writer::new(&mut system, &temp, 2, header).ok().unwrap();
    let flags = Flags::new(0);
    writer
        .section(
            &mut system,
            &Section::new(line_name, SectionType::Progbits, flags, size, 1),
        )
        .ok()
        .unwrap();
    writer
        .section(
            &mut system,
            &Section::new(names_name, SectionType::Strtab, flags, names.length(), 1),
        )
        .ok()
        .unwrap();
    writer.header(&mut system, &mut output).ok().unwrap();
    writer.start(&mut system, &mut output, 1).ok().unwrap();
    table
        .write(&mut system, &mut writer, &mut output)
        .ok()
        .unwrap();
    writer.start(&mut system, &mut output, 2).ok().unwrap();
    writer
        .strings(&mut system, &mut output, &mut names)
        .ok()
        .unwrap();
    writer.finish(&mut system, &mut output).ok().unwrap();
    close_output(&mut system, file, output);
    table.finish(&mut system);
    names.finish(&mut system);

    let (file, mut input) = open(&mut system, &path);
    let reader = Reader::new(&mut system, &mut input, 0).ok().unwrap();
    let index = reader
        .find(&mut system, &mut input, b".debug_line")
        .ok()
        .unwrap()
        .unwrap();
    let section = reader.section(&mut system, &mut input, index).ok().unwrap();
    let mut bytes = vec![0u8; section.size as usize];
    reader
        .bytes(&mut system, &mut input, section.offset, &mut bytes)
        .ok()
        .unwrap();
    assert_eq!(bytes, golden(bits));
    close_input(&mut system, file, input);
}

#[test]
fn golden_line_table_elf64() {
    golden_through_writer(64);
}

#[test]
fn golden_line_table_elf32() {
    golden_through_writer(32);
}

#[test]
fn line_table_refusals() {
    let dir = scratch_dir("lines-refusals");
    let temp = bytes_of(&dir);
    let mut system = System::new();
    let mut table = LineTable::new(&mut system, &temp, 2, 64).ok().unwrap();
    assert!(table.size(&mut system).err() == Some(Error::Format));
    assert!(table.file(&mut system, b"a.c", 0).err() == Some(Error::Layout));
    let d = table.directory(&mut system, b"/").ok().unwrap();
    let f = table.file(&mut system, b"a.c", d).ok().unwrap();
    assert!(table.add(&mut system, 0, f, 1, 0).err() == Some(Error::Layout));
    table.start(&mut system, 1, 16).ok().unwrap();
    assert!(table.add(&mut system, 8, f, 1, 0).err() == Some(Error::Layout));
    assert!(table.add(&mut system, 16, 9, 1, 0).err() == Some(Error::Layout));
    assert!(table.start(&mut system, 1, 32).err() == Some(Error::Layout));
    assert!(table.size(&mut system).err() == Some(Error::Layout));
    table.add(&mut system, 16, f, 1_000_000, 0).ok().unwrap();
    table.end(&mut system, 20).ok().unwrap();
    assert!(table.relocation(&mut system, 0).err() == Some(Error::Layout));
    table.size(&mut system).ok().unwrap();
    assert_eq!(table.relocation(&mut system, 0).ok().unwrap().addend, 16);
    assert!(table.relocation(&mut system, 1).err() == Some(Error::Layout));
    assert!(table.directory(&mut system, b"a\0b").err() == Some(Error::Format));
    table.finish(&mut system);
}
