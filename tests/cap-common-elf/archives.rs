// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_elf::archive::Archive;
use cap_common_elf::error::Error;
use cap_common_elf::reader::Reader;

use crate::{
    close_input, close_output, create, open, sample_file, scratch_dir, target, write_sample,
};

pub const LONG: &[u8] = b"a-very-long-member-name.o";

pub fn write_archive(dir: &std::path::Path, path: &std::path::Path) -> (u64, u64) {
    let t = target(dir, &[]);
    let size = {
        let alone = dir.join("alone.o");
        sample_file(dir, &alone, &t);
        std::fs::metadata(&alone).unwrap().len()
    };
    let names_size = 13;
    let long_size = LONG.len() as u64 + 2;
    let first = 8
        + Archive::member_size(Archive::index_size(2, names_size))
        + Archive::member_size(long_size);
    let second = first + Archive::member_size(size);

    let mut system = System::new();
    let (file, mut output) = create(&mut system, path);
    Archive::write_magic(&mut system, &mut output).ok().unwrap();
    Archive::write_index(&mut system, &mut output, 2, names_size)
        .ok()
        .unwrap();
    Archive::write_offset(&mut system, &mut output, first)
        .ok()
        .unwrap();
    Archive::write_offset(&mut system, &mut output, second)
        .ok()
        .unwrap();
    Archive::write_name(&mut system, &mut output, b"main")
        .ok()
        .unwrap();
    Archive::write_name(&mut system, &mut output, b"counter")
        .ok()
        .unwrap();
    Archive::write_index_end(&mut system, &mut output, Archive::index_size(2, names_size))
        .ok()
        .unwrap();
    Archive::write_names(&mut system, &mut output, long_size)
        .ok()
        .unwrap();
    Archive::write_long(&mut system, &mut output, LONG)
        .ok()
        .unwrap();
    Archive::write_end(&mut system, &mut output, long_size)
        .ok()
        .unwrap();
    assert_eq!(output.length(), first);
    write_sample(&mut system, &mut output, dir, &t, Some((b"one.o", None)));
    assert_eq!(output.length(), second);
    write_sample(&mut system, &mut output, dir, &t, Some((LONG, Some(0))));
    close_output(&mut system, file, output);
    (first, second)
}

#[test]
fn archive_round_trip() {
    let dir = scratch_dir("archive");
    let path = dir.join("lib.a");
    let (first, second) = write_archive(&dir, &path);
    let alone = std::fs::read(dir.join("alone.o")).unwrap();

    let mut system = System::new();
    let (file, mut input) = open(&mut system, &path);
    let archive = Archive::read(&mut system, &mut input).ok().unwrap();
    assert_eq!(archive.symbols, 2);
    assert_eq!(archive.first, first);
    let one = archive
        .member(&mut system, &mut input, first)
        .ok()
        .unwrap()
        .unwrap();
    assert_eq!(one.name(), b"one.o");
    assert_eq!(one.size, alone.len() as u64);
    assert_eq!(one.next, second);
    assert!(!one.special());
    let two = archive
        .member(&mut system, &mut input, one.next)
        .ok()
        .unwrap()
        .unwrap();
    assert_eq!(two.name(), LONG);
    assert!(
        archive
            .member(&mut system, &mut input, two.next)
            .ok()
            .unwrap()
            .is_none()
    );
    assert_eq!(
        archive.find(&mut system, &mut input, b"main").ok().unwrap(),
        Some(first)
    );
    assert_eq!(
        archive
            .find(&mut system, &mut input, b"counter")
            .ok()
            .unwrap(),
        Some(second)
    );
    assert_eq!(
        archive.find(&mut system, &mut input, b"mai").ok().unwrap(),
        None
    );
    let mut name = [0u8; 2];
    assert!(
        archive
            .symbol(&mut system, &mut input, 0, archive.strings, &mut name)
            .err()
            == Some(Error::Limit)
    );
    assert!(
        archive
            .symbol(&mut system, &mut input, 2, archive.strings, &mut name)
            .err()
            == Some(Error::Archive)
    );

    for member in [one, two] {
        let mut bytes = vec![0u8; member.size as usize];
        let n = Reader::copy(&mut system, &mut input, member.data, &mut bytes)
            .ok()
            .unwrap();
        assert_eq!(n, bytes.len());
        assert_eq!(bytes, alone);
        let reader = Reader::new(&mut system, &mut input, member.data)
            .ok()
            .unwrap();
        let symtab = reader
            .find(&mut system, &mut input, b".symtab")
            .ok()
            .unwrap();
        assert_eq!(symtab, Some(6));
    }
    close_input(&mut system, file, input);

    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..8], b"!<arch>\n");
    assert_eq!(&bytes[8..24], b"/               ");
    assert_eq!(&bytes[66..68], b"`\n");
    assert_eq!(&bytes[8 + 48..8 + 51], b"26 ");
    assert_eq!(&bytes[94..96], b"//");
    assert_eq!(&bytes[94 + 48..94 + 51], b"28 ");
    assert_eq!(
        &bytes[second as usize..second as usize + 16],
        b"/0              "
    );
    assert_eq!(
        &bytes[first as usize..first as usize + 16],
        b"one.o/          "
    );
}

#[test]
fn archive_refusals() {
    let dir = scratch_dir("archive-refusals");
    let path = dir.join("lib.a");
    let (_, second) = write_archive(&dir, &path);
    let good = std::fs::read(&path).unwrap();
    let mut system = System::new();
    let check = |system: &mut System, bytes: &[u8], name: &str| {
        let bad = dir.join(name);
        std::fs::write(&bad, bytes).unwrap();
        let (file, mut input) = open(system, &bad);
        let result = Archive::read(system, &mut input).err();
        close_input(system, file, input);
        result
    };
    let mut bad = good.clone();
    bad[1] = b'?';
    assert!(check(&mut system, &bad, "magic.a") == Some(Error::Archive));
    bad = good.clone();
    bad[66] = b'x';
    assert!(check(&mut system, &bad, "end.a") == Some(Error::Archive));
    bad = good.clone();
    bad[8 + 48] = b'x';
    assert!(check(&mut system, &bad, "size.a") == Some(Error::Archive));
    bad = good.clone();
    let second = second as usize;
    bad[second + 1] = b'9';
    bad[second + 2] = b'9';
    let bad_path = dir.join("long.a");
    std::fs::write(&bad_path, &bad).unwrap();
    let (file, mut input) = open(&mut system, &bad_path);
    let archive = Archive::read(&mut system, &mut input).ok().unwrap();
    assert!(archive.member(&mut system, &mut input, second as u64).err() == Some(Error::Archive));
    close_input(&mut system, file, input);
    let (file, mut output) = create(&mut system, &dir.join("w.a"));
    assert!(
        Archive::write_member(&mut system, &mut output, LONG, None, 1).err() == Some(Error::Limit)
    );
    assert!(Archive::write_offset(&mut system, &mut output, 1 << 32).err() == Some(Error::Limit));
    close_output(&mut system, file, output);
}
