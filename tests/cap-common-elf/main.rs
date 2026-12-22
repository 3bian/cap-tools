// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod archives;
mod child;
mod eh_frame;
mod leb;
mod lines;
mod objects;
mod records;

use std::path::{Path, PathBuf};

use cap_common_elf::binding::Binding;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::line_table::LineTable;
use cap_common_elf::note::Note;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::strings::Strings;
use cap_common_elf::symbol::Symbol;
use cap_common_elf::writer::Writer;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

pub fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-common-elf-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn bytes_of(path: &Path) -> Vec<u8> {
    path.to_str().unwrap().as_bytes().to_vec()
}

pub fn create(system: &mut System, path: &Path) -> (File, Output) {
    let file = system.open(&bytes_of(path), Access::Write).ok().unwrap();
    let output = Output::new(system, file, 4).ok().unwrap();
    (file, output)
}

pub fn close_output(system: &mut System, file: File, mut output: Output) {
    output.finish(system).ok().unwrap();
    system.close(file);
}

pub fn open(system: &mut System, path: &Path) -> (File, Input) {
    let file = system.open(&bytes_of(path), Access::Read).ok().unwrap();
    let input = Input::new(system, file, None, 4).ok().unwrap();
    (file, input)
}

pub fn close_input(system: &mut System, file: File, mut input: Input) {
    input.finish();
    system.close(file);
}

pub fn target(dir: &Path, flags: &[(&str, &str)]) -> Target {
    let mut system = System::new();
    let mut t = Target::new();
    for (flag, value) in flags {
        assert!(t.parse(flag.as_bytes(), value.as_bytes()).ok().unwrap());
    }
    assert!(t.check(&mut system, &bytes_of(dir)).is_ok());
    t
}

pub fn named_relocations() -> Vec<RelocationType> {
    (0..256)
        .map(RelocationType::from_number)
        .filter(|k| !matches!(k, RelocationType::Other(_)))
        .collect()
}

pub struct Sample {
    pub sections: Vec<(String, Section)>,
    pub symbols: Vec<(String, Symbol)>,
    pub relocations: Vec<Relocation>,
    pub line_relocations: Vec<Relocation>,
    pub note: Note,
    pub text: Vec<u8>,
    pub data: Vec<u8>,
    pub lines: Vec<u8>,
}

pub const SAMPLE_SECTIONS: [&str; 11] = [
    "",
    ".text",
    ".data",
    ".bss",
    ".note.cap.target",
    ".rela.text",
    ".symtab",
    ".strtab",
    ".shstrtab",
    ".debug_line",
    ".rela.debug_line",
];

pub fn golden_rows(system: &mut System, table: &mut LineTable, symbol: u32) {
    let dir = table.directory(system, b"/src").ok().unwrap();
    table.file(system, b"a.c", dir).ok().unwrap();
    table.file(system, b"a.c", dir).ok().unwrap();
    table.file(system, b"b.h", dir).ok().unwrap();
    table.start(system, symbol, 0).ok().unwrap();
    table.add(system, 0, 1, 3, 0).ok().unwrap();
    table.add(system, 4, 1, 4, 5).ok().unwrap();
    table.add(system, 8, 2, 10, 0).ok().unwrap();
    table.add(system, 48, 2, 2, 0).ok().unwrap();
    table.add(system, 72, 2, 3, 0).ok().unwrap();
    table.end(system, 80).ok().unwrap();
}

pub fn write_sample(
    system: &mut System,
    output: &mut Output,
    dir: &Path,
    target: &Target,
    member: Option<(&[u8], Option<u64>)>,
) -> Sample {
    let bits = target.isa.bits;
    let temp = bytes_of(dir);
    let word: u64 = if bits == 64 { 8 } else { 4 };
    let relocations_kinds = named_relocations();
    let count = relocations_kinds.len() as u64;
    let text: Vec<u8> = (0..count).flat_map(|_| [0x13u8, 0, 0, 0]).collect();
    let data: Vec<u8> = (1..=8).collect();

    let mut names = Strings::new(system, &temp, 2).ok().unwrap();
    let mut name_of = Vec::new();
    for name in SAMPLE_SECTIONS {
        let offset = if name.is_empty() {
            0
        } else {
            names.add(system, name.as_bytes()).ok().unwrap()
        };
        name_of.push(offset);
    }
    let mut strings = Strings::new(system, &temp, 2).ok().unwrap();
    let symbol_names = [
        "",
        "sample.c",
        "",
        "",
        "local_label",
        "main",
        "counter",
        "weak_thing",
        "extern_fn",
        "common_x",
    ];
    let mut symbol_name_of = Vec::new();
    for name in symbol_names {
        let offset = if name.is_empty() {
            0
        } else {
            strings.add(system, name.as_bytes()).ok().unwrap()
        };
        symbol_name_of.push(offset);
    }

    let mut symbols = vec![
        Symbol::new(0, Binding::Local, Symbol::NOTYPE, 0, 0),
        Symbol::new(
            symbol_name_of[1],
            Binding::Local,
            Symbol::FILE,
            Symbol::ABSOLUTE,
            0,
        ),
        Symbol::new(0, Binding::Local, Symbol::SECTION, 1, 0),
        Symbol::new(0, Binding::Local, Symbol::SECTION, 9, 0),
        Symbol::new(symbol_name_of[4], Binding::Local, Symbol::NOTYPE, 1, 4),
        Symbol::new(symbol_name_of[5], Binding::Global, Symbol::FUNCTION, 1, 0),
        Symbol::new(symbol_name_of[6], Binding::Global, Symbol::OBJECT, 2, 0),
        Symbol::new(symbol_name_of[7], Binding::Weak, Symbol::NOTYPE, 0, 0),
        Symbol::new(symbol_name_of[8], Binding::Global, Symbol::NOTYPE, 0, 0),
        Symbol::new(
            symbol_name_of[9],
            Binding::Global,
            Symbol::OBJECT,
            Symbol::COMMON,
            4,
        ),
    ];
    symbols[5].size = text.len() as u64;
    symbols[6].size = 8;
    symbols[6].visibility = 2;
    symbols[9].size = 4;

    let relocations: Vec<Relocation> = relocations_kinds
        .iter()
        .enumerate()
        .map(|(i, k)| Relocation::new(4 * i as u64, 8, *k, i as i64 - 30))
        .collect();

    let note = Note::target(target).ok().unwrap();
    let mut table = LineTable::new(system, &temp, 2, bits).ok().unwrap();
    golden_rows(system, &mut table, 2);
    let lines_size = table.size(system).ok().unwrap();
    let line_relocations: Vec<Relocation> = (0..table.relocations())
        .map(|i| table.relocation(system, i).ok().unwrap())
        .collect();

    let mut header = Header::new(bits, Header::RELOCATABLE);
    header.flags = Header::target_flags(target);
    header.names = 8;
    let mut writer = Writer::new(system, &temp, 2, header).ok().unwrap();
    let rela = Relocation::size(bits) as u64;
    let symbol_size = Symbol::size(bits) as u64;
    let mut declared = vec![(String::new(), writer.get(system, 0).ok().unwrap())];
    let mut declare = |system: &mut System, writer: &mut Writer, i: usize, mut s: Section| {
        s.name = name_of[i];
        let index = writer.section(system, &s).ok().unwrap();
        assert_eq!(index as usize, i);
        declared.push((
            SAMPLE_SECTIONS[i].to_string(),
            writer.get(system, index).ok().unwrap(),
        ));
    };
    let f = Flags::new;
    declare(
        system,
        &mut writer,
        1,
        Section::new(
            0,
            SectionType::Progbits,
            f(Flags::ALLOC | Flags::EXECUTE),
            text.len() as u64,
            4,
        ),
    );
    declare(
        system,
        &mut writer,
        2,
        Section::new(
            0,
            SectionType::Progbits,
            f(Flags::ALLOC | Flags::WRITE),
            8,
            8,
        ),
    );
    declare(
        system,
        &mut writer,
        3,
        Section::new(
            0,
            SectionType::Nobits,
            f(Flags::ALLOC | Flags::WRITE),
            32,
            16,
        ),
    );
    declare(
        system,
        &mut writer,
        4,
        Section::new(0, SectionType::Note, f(0), note.size() as u64, 4),
    );
    let mut s = Section::new(
        0,
        SectionType::Rela,
        f(Flags::INFO_LINK),
        rela * count,
        word,
    );
    s.link = 6;
    s.info = 1;
    s.entry_size = rela;
    declare(system, &mut writer, 5, s);
    let mut s = Section::new(
        0,
        SectionType::Symtab,
        f(0),
        symbol_size * symbols.len() as u64,
        word,
    );
    s.link = 7;
    s.info = 5;
    s.entry_size = symbol_size;
    declare(system, &mut writer, 6, s);
    declare(
        system,
        &mut writer,
        7,
        Section::new(0, SectionType::Strtab, f(0), strings.length(), 1),
    );
    declare(
        system,
        &mut writer,
        8,
        Section::new(0, SectionType::Strtab, f(0), names.length(), 1),
    );
    declare(
        system,
        &mut writer,
        9,
        Section::new(0, SectionType::Progbits, f(0), lines_size, 1),
    );
    let mut s = Section::new(
        0,
        SectionType::Rela,
        f(Flags::INFO_LINK),
        rela * line_relocations.len() as u64,
        word,
    );
    s.link = 6;
    s.info = 9;
    s.entry_size = rela;
    declare(system, &mut writer, 10, s);

    if let Some((name, long)) = member {
        let size = writer.length();
        cap_common_elf::archive::Archive::write_member(system, output, name, long, size)
            .ok()
            .unwrap();
    }
    let start = output.length();
    writer.header(system, output).ok().unwrap();
    writer.start(system, output, 1).ok().unwrap();
    writer.bytes(system, output, &text).ok().unwrap();
    writer.start(system, output, 2).ok().unwrap();
    writer.bytes(system, output, &data).ok().unwrap();
    writer.start(system, output, 4).ok().unwrap();
    writer.note(system, output, &note).ok().unwrap();
    writer.start(system, output, 5).ok().unwrap();
    writer
        .relocations(system, output, &relocations)
        .ok()
        .unwrap();
    writer.start(system, output, 6).ok().unwrap();
    writer.symbols(system, output, &symbols).ok().unwrap();
    writer.start(system, output, 7).ok().unwrap();
    writer.strings(system, output, &mut strings).ok().unwrap();
    writer.start(system, output, 8).ok().unwrap();
    writer.strings(system, output, &mut names).ok().unwrap();
    writer.start(system, output, 9).ok().unwrap();
    table.write(system, &mut writer, output).ok().unwrap();
    writer.start(system, output, 10).ok().unwrap();
    writer
        .relocations(system, output, &line_relocations)
        .ok()
        .unwrap();
    let length = writer.finish(system, output).ok().unwrap();
    assert_eq!(length, output.length() - start);
    if let Some((_, _)) = member {
        cap_common_elf::archive::Archive::write_end(system, output, length)
            .ok()
            .unwrap();
    }

    table.finish(system);
    names.finish(system);
    strings.finish(system);

    Sample {
        sections: declared,
        symbols: symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (symbol_names[i].to_string(), *s))
            .collect(),
        relocations,
        line_relocations,
        note,
        text,
        data,
        lines: lines::golden(bits),
    }
}

pub fn sample_file(dir: &Path, path: &Path, target: &Target) -> Sample {
    let mut system = System::new();
    let (file, mut output) = create(&mut system, path);
    let sample = write_sample(&mut system, &mut output, dir, target, None);
    close_output(&mut system, file, output);
    sample
}
