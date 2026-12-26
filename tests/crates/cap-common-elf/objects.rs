// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;
use cap_common_elf::writer::Writer;

use crate::{
    SAMPLE_SECTIONS, bytes_of, close_input, close_output, create, open, sample_file, scratch_dir,
    target,
};

fn name(
    reader: &Reader,
    system: &mut System,
    input: &mut cap_common::window::input::Input,
    strings: &Section,
    offset: u32,
) -> String {
    let mut out = [0u8; 256];
    let n = reader
        .name(system, input, strings, offset, &mut out)
        .ok()
        .unwrap();
    String::from_utf8(out[..n].to_vec()).unwrap()
}

fn round_trip(label: &str, flags: &[(&str, &str)], bits: u32, e_flags: u32) {
    let dir = scratch_dir(label);
    let t = target(&dir, flags);
    let path = dir.join("sample.o");
    let sample = sample_file(&dir, &path, &t);
    let length = std::fs::metadata(&path).unwrap().len();

    let mut system = System::new();
    let (file, mut input) = open(&mut system, &path);
    let reader = Reader::new(&mut system, &mut input, 0).ok().unwrap();
    let h = reader.header();
    assert_eq!(h.bits, bits);
    assert_eq!(h.kind, Header::RELOCATABLE);
    assert_eq!(h.machine, Header::RISCV);
    assert_eq!(h.flags, e_flags);
    assert_eq!(h.section_count, SAMPLE_SECTIONS.len() as u32);
    assert_eq!(h.names, 8);
    assert_eq!(h.segment_count, 0);
    assert_eq!(h.sections % if bits == 64 { 8 } else { 4 }, 0);
    assert_eq!(h.sections + 11 * Section::size(bits) as u64, length);

    let names = reader.section(&mut system, &mut input, 8).ok().unwrap();
    let mut end = Header::size(bits) as u64;
    for (i, (expected_name, expected)) in sample.sections.iter().enumerate() {
        let s = reader
            .section(&mut system, &mut input, i as u32)
            .ok()
            .unwrap();
        assert!(s == *expected, "section {i}");
        assert_eq!(
            &name(&reader, &mut system, &mut input, &names, s.name),
            expected_name
        );
        if i > 0 {
            let found = reader.find(&mut system, &mut input, expected_name.as_bytes());
            assert_eq!(found.ok().unwrap(), Some(i as u32));
            assert_eq!(s.offset % s.align.max(1), 0, "{expected_name} alignment");
            assert!(s.offset >= end, "{expected_name} overlaps");
            if s.kind != SectionType::Nobits {
                end = s.offset + s.size;
            }
        }
    }
    assert_eq!(
        reader
            .find(&mut system, &mut input, b".nothing")
            .ok()
            .unwrap(),
        None
    );

    let symtab = reader.section(&mut system, &mut input, 6).ok().unwrap();
    let strtab = reader.section(&mut system, &mut input, 7).ok().unwrap();
    let mut symbols = [Symbol::new(0, cap_common_elf::binding::Binding::Local, 0, 0, 0); 4];
    let mut read = Vec::new();
    loop {
        let n = reader
            .symbols(
                &mut system,
                &mut input,
                &symtab,
                read.len() as u64,
                &mut symbols,
            )
            .ok()
            .unwrap();
        if n == 0 {
            break;
        }
        read.extend_from_slice(&symbols[..n]);
    }
    assert_eq!(read.len(), sample.symbols.len());
    for (i, (expected_name, expected)) in sample.symbols.iter().enumerate() {
        assert!(read[i] == *expected, "symbol {i}");
        assert_eq!(
            &name(&reader, &mut system, &mut input, &strtab, read[i].name),
            expected_name
        );
    }

    let read_relocations =
        |system: &mut System, input: &mut cap_common::window::input::Input, index: u32| {
            let section = reader.section(system, input, index).ok().unwrap();
            let mut out = [Relocation::new(0, 0, RelocationType::None, 0); 7];
            let mut all = Vec::new();
            loop {
                let n = reader
                    .relocations(system, input, &section, all.len() as u64, &mut out)
                    .ok()
                    .unwrap();
                if n == 0 {
                    break;
                }
                all.extend_from_slice(&out[..n]);
            }
            all
        };
    let relocations = read_relocations(&mut system, &mut input, 5);
    assert!(relocations == sample.relocations);
    assert_eq!(relocations.len(), 58);
    assert!(read_relocations(&mut system, &mut input, 10) == sample.line_relocations);

    let notes = reader.section(&mut system, &mut input, 4).ok().unwrap();
    let note = reader
        .note(&mut system, &mut input, &notes, 0)
        .ok()
        .unwrap();
    assert!(note == sample.note);
    assert!(note.is_target());
    let mut text = [0u8; 4096];
    let n = t.write(&mut text);
    assert_eq!(note.description(), &text[..n]);
    assert_eq!(note.size() as u64, notes.size);

    let contents =
        |system: &mut System, input: &mut cap_common::window::input::Input, index: u32| {
            let s = reader.section(system, input, index).ok().unwrap();
            let mut bytes = vec![0u8; s.size as usize];
            reader
                .bytes(system, input, s.offset, &mut bytes)
                .ok()
                .unwrap();
            bytes
        };
    assert_eq!(contents(&mut system, &mut input, 1), sample.text);
    assert_eq!(contents(&mut system, &mut input, 2), sample.data);
    assert_eq!(contents(&mut system, &mut input, 9), sample.lines);
    close_input(&mut system, file, input);
}

#[test]
fn elf64_object_round_trip() {
    round_trip(
        "elf64",
        &[("--target", "rv64imac"), ("--abi", "lp64")],
        64,
        Header::RVC,
    );
}

#[test]
fn elf32_object_round_trip() {
    round_trip(
        "elf32",
        &[("--target", "rv32imafdc"), ("--abi", "ilp32d")],
        32,
        Header::RVC | Header::FLOAT_DOUBLE,
    );
}

#[test]
fn not_elf_and_truncated() {
    let dir = scratch_dir("refused-input");
    let mut system = System::new();
    let text = dir.join("text");
    std::fs::write(
        &text,
        b"hello, this is not an ELF file at all; it is text.......",
    )
    .unwrap();
    let (file, mut input) = open(&mut system, &text);
    assert!(Reader::new(&mut system, &mut input, 0).err() == Some(Error::Format));
    close_input(&mut system, file, input);

    let t = target(&dir, &[]);
    let whole = dir.join("whole.o");
    sample_file(&dir, &whole, &t);
    let bytes = std::fs::read(&whole).unwrap();
    let cut = dir.join("cut.o");
    std::fs::write(&cut, &bytes[..bytes.len() - 10]).unwrap();
    let (file, mut input) = open(&mut system, &cut);
    let reader = Reader::new(&mut system, &mut input, 0).ok().unwrap();
    assert!(reader.section(&mut system, &mut input, 10).err() == Some(Error::Truncated));
    assert!(reader.section(&mut system, &mut input, 11).err() == Some(Error::Format));
    let symtab = reader.section(&mut system, &mut input, 6).ok().unwrap();
    let mut out = [Relocation::new(0, 0, RelocationType::None, 0); 1];
    assert!(
        reader
            .relocations(&mut system, &mut input, &symtab, 0, &mut out)
            .err()
            == Some(Error::Format)
    );
    let names = reader.section(&mut system, &mut input, 8).ok().unwrap();
    let mut name = [0u8; 8];
    assert!(
        reader
            .name(
                &mut system,
                &mut input,
                &names,
                names.size as u32,
                &mut name
            )
            .err()
            == Some(Error::Format)
    );
    assert!(
        reader
            .name(&mut system, &mut input, &names, 1, &mut name[..2])
            .err()
            == Some(Error::Limit)
    );
    close_input(&mut system, file, input);

    let short = dir.join("short.o");
    std::fs::write(&short, &bytes[..40]).unwrap();
    let (file, mut input) = open(&mut system, &short);
    assert!(Reader::new(&mut system, &mut input, 0).err() == Some(Error::Format));
    close_input(&mut system, file, input);
}

fn small(
    system: &mut System,
    dir: &std::path::Path,
    path: &std::path::Path,
    bits: u32,
) -> (
    cap_common::system::file::File,
    cap_common::window::output::Output,
    Writer,
) {
    let (file, output) = create(system, path);
    let mut header = Header::new(bits, Header::RELOCATABLE);
    header.names = 1;
    let writer = Writer::new(system, &bytes_of(dir), 2, header).ok().unwrap();
    (file, output, writer)
}

#[test]
fn writer_refusals() {
    let dir = scratch_dir("writer-refusals");
    let path = dir.join("x.o");
    let mut system = System::new();
    let progbits = |size, align| Section::new(0, SectionType::Progbits, Flags::new(0), size, align);

    let (file, mut output, mut writer) = small(&mut system, &dir, &path, 64);
    writer.section(&mut system, &progbits(8, 8)).ok().unwrap();
    writer.section(&mut system, &progbits(4, 4)).ok().unwrap();
    assert!(writer.bytes(&mut system, &mut output, &[1]).err() == Some(Error::Layout));
    let mut early = progbits(1, 1);
    early.offset = 70;
    assert!(writer.section(&mut system, &early).err() == Some(Error::Layout));
    writer.header(&mut system, &mut output).ok().unwrap();
    assert!(writer.section(&mut system, &progbits(1, 1)).err() == Some(Error::Layout));
    assert!(writer.bytes(&mut system, &mut output, &[1]).err() == Some(Error::Layout));
    writer.start(&mut system, &mut output, 1).ok().unwrap();
    writer
        .bytes(&mut system, &mut output, &[1; 5])
        .ok()
        .unwrap();
    assert!(writer.bytes(&mut system, &mut output, &[1; 4]).err() == Some(Error::Size));
    assert!(writer.start(&mut system, &mut output, 2).err() == Some(Error::Size));
    assert!(writer.finish(&mut system, &mut output).err() == Some(Error::Size));
    writer
        .bytes(&mut system, &mut output, &[1; 3])
        .ok()
        .unwrap();
    assert!(writer.start(&mut system, &mut output, 1).err() == Some(Error::Layout));
    assert!(writer.finish(&mut system, &mut output).err() == Some(Error::Size));
    writer.start(&mut system, &mut output, 2).ok().unwrap();
    writer
        .bytes(&mut system, &mut output, &[2; 4])
        .ok()
        .unwrap();
    let length = writer.finish(&mut system, &mut output).ok().unwrap();
    assert_eq!(length, writer.length());
    assert!(writer.finish(&mut system, &mut output).err() == Some(Error::Layout));
    close_output(&mut system, file, output);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), length);

    let (file, output, mut writer) = small(&mut system, &dir, &path, 32);
    let mut wide = progbits(4, 4);
    wide.address = 1 << 32;
    assert!(writer.section(&mut system, &wide).err() == Some(Error::Layout));
    let mut output = output;
    assert!(writer.header(&mut system, &mut output).is_ok());
    writer.discard(&mut system);
    close_output(&mut system, file, output);
    let (file, mut output) = create(&mut system, &path);
    let mut header = Header::new(64, Header::RELOCATABLE);
    header.names = 5;
    let mut writer = Writer::new(&mut system, &bytes_of(&dir), 2, header)
        .ok()
        .unwrap();
    writer.section(&mut system, &progbits(0, 1)).ok().unwrap();
    assert!(writer.header(&mut system, &mut output).err() == Some(Error::Layout));
    writer.discard(&mut system);
    writer.discard(&mut system);
    close_output(&mut system, file, output);
}

#[test]
fn fixed_offsets_and_segments() {
    let dir = scratch_dir("segments");
    let path = dir.join("exe");
    let mut system = System::new();
    let (file, mut output) = create(&mut system, &path);
    let mut header = Header::new(64, Header::EXECUTABLE);
    header.segment_count = 2;
    header.entry = 0x8000_1000;
    header.names = 2;
    let mut writer = Writer::new(&mut system, &bytes_of(&dir), 2, header)
        .ok()
        .unwrap();
    let mut text = Section::new(
        0,
        SectionType::Progbits,
        Flags::new(Flags::ALLOC | Flags::EXECUTE),
        8,
        4,
    );
    text.offset = 0x1000;
    text.address = 0x8000_1000;
    let index = writer.section(&mut system, &text).ok().unwrap();
    assert_eq!(writer.get(&mut system, index).ok().unwrap().offset, 0x1000);
    writer
        .section(
            &mut system,
            &Section::new(0, SectionType::Strtab, Flags::new(0), 1, 1),
        )
        .ok()
        .unwrap();
    let mut load = Segment::new(Segment::LOAD, Segment::READ | Segment::EXECUTE);
    load.offset = 0x1000;
    load.address = 0x8000_1000;
    load.physical = 0x8000_1000;
    load.file_size = 8;
    load.memory_size = 8;
    load.align = 0x1000;
    writer.segment(&mut system, 0, &load).ok().unwrap();
    let stack = Segment::new(Segment::GNU_STACK, Segment::READ | Segment::WRITE);
    writer.segment(&mut system, 1, &stack).ok().unwrap();
    assert!(writer.segment(&mut system, 2, &stack).err() == Some(Error::Layout));
    writer.header(&mut system, &mut output).ok().unwrap();
    writer.start(&mut system, &mut output, 1).ok().unwrap();
    writer
        .bytes(&mut system, &mut output, &[0x13, 0, 0, 0, 0x6f, 0, 0, 0])
        .ok()
        .unwrap();
    writer.start(&mut system, &mut output, 2).ok().unwrap();
    writer.bytes(&mut system, &mut output, &[0]).ok().unwrap();
    writer.finish(&mut system, &mut output).ok().unwrap();
    close_output(&mut system, file, output);

    let (file, mut input) = open(&mut system, &path);
    let reader = Reader::new(&mut system, &mut input, 0).ok().unwrap();
    let h = reader.header();
    assert_eq!(h.segment_count, 2);
    assert_eq!(h.segments, 64);
    assert_eq!(h.entry, 0x8000_1000);
    assert!(reader.segment(&mut system, &mut input, 0).ok() == Some(load));
    assert!(reader.segment(&mut system, &mut input, 1).ok() == Some(stack));
    assert!(reader.segment(&mut system, &mut input, 2).err() == Some(Error::Format));
    let mut word = [0u8; 4];
    reader
        .bytes(&mut system, &mut input, 0x1004, &mut word)
        .ok()
        .unwrap();
    assert_eq!(word, [0x6f, 0, 0, 0]);
    close_input(&mut system, file, input);
}

pub fn many_sections(dir: &std::path::Path, path: &std::path::Path, count: u32) {
    let mut system = System::new();
    let (file, mut output) = create(&mut system, path);
    let mut header = Header::new(64, Header::RELOCATABLE);
    header.names = count - 1;
    let mut writer = Writer::new(&mut system, &bytes_of(dir), 2, header)
        .ok()
        .unwrap();
    let empty = Section::new(1, SectionType::Progbits, Flags::new(0), 0, 1);
    let mut i = 1;
    while i < count - 1 {
        writer.section(&mut system, &empty).ok().unwrap();
        i += 1;
    }
    let names = b"\0.x\0.shstrtab\0";
    let shstrtab = Section::new(4, SectionType::Strtab, Flags::new(0), names.len() as u64, 1);
    assert_eq!(
        writer.section(&mut system, &shstrtab).ok().unwrap(),
        count - 1
    );
    writer.header(&mut system, &mut output).ok().unwrap();
    writer
        .start(&mut system, &mut output, count - 1)
        .ok()
        .unwrap();
    writer.bytes(&mut system, &mut output, names).ok().unwrap();
    writer.finish(&mut system, &mut output).ok().unwrap();
    close_output(&mut system, file, output);
}

#[test]
fn more_sections_than_the_header_holds() {
    let dir = scratch_dir("many");
    let path = dir.join("many.o");
    let count = 0xff00 + 3;
    many_sections(&dir, &path, count);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[0x3c..0x40], &[0, 0, 0xff, 0xff]);
    let mut system = System::new();
    let (file, mut input) = open(&mut system, &path);
    let reader = Reader::new(&mut system, &mut input, 0).ok().unwrap();
    assert_eq!(reader.header().section_count, count);
    assert_eq!(reader.header().names, count - 1);
    let zero = reader.section(&mut system, &mut input, 0).ok().unwrap();
    assert_eq!(zero.size, count as u64);
    assert_eq!(zero.link, count - 1);
    assert_eq!(
        reader
            .find(&mut system, &mut input, b".shstrtab")
            .ok()
            .unwrap(),
        Some(count - 1)
    );
    assert_eq!(
        reader.find(&mut system, &mut input, b".x").ok().unwrap(),
        Some(1)
    );
    close_input(&mut system, file, input);
}
