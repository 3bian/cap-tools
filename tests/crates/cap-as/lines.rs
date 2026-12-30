// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::assemble::{Elf, assemble, fails, folder, run};

#[derive(Debug, PartialEq)]
struct Row {
    section: String,
    address: i64,
    line: u64,
    column: u64,
    file: u64,
    stmt: bool,
    prologue: bool,
    end: bool,
}

fn uleb(b: &[u8], at: &mut usize) -> u64 {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let c = b[*at];
        *at += 1;
        v |= ((c & 0x7f) as u64) << shift;
        shift += 7;
        if c & 0x80 == 0 {
            return v;
        }
    }
}

fn sleb(b: &[u8], at: &mut usize) -> i64 {
    let mut v = 0i64;
    let mut shift = 0;
    loop {
        let c = b[*at];
        *at += 1;
        v |= ((c & 0x7f) as i64) << shift;
        shift += 7;
        if c & 0x80 == 0 {
            if shift < 64 && c & 0x40 != 0 {
                v |= -1 << shift;
            }
            return v;
        }
    }
}

fn cstr(b: &[u8], at: &mut usize) -> String {
    let start = *at;
    while b[*at] != 0 {
        *at += 1;
    }
    *at += 1;
    String::from_utf8(b[start..*at - 1].to_vec()).unwrap()
}

fn decode(elf: &Elf) -> (Vec<String>, Vec<(String, u64)>, Vec<Row>) {
    let b = elf.section(".debug_line");
    let relocations = elf.relocations(".debug_line");
    let length = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
    assert_eq!(length + 4, b.len(), "unit_length");
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 4, "version");
    let header = u32::from_le_bytes(b[6..10].try_into().unwrap()) as usize;
    let program = 10 + header;
    assert_eq!(&b[10..16], &[1, 1, 1, 0xfb, 14, 13]);
    let mut at = 28;
    let mut directories = Vec::new();
    while b[at] != 0 {
        directories.push(cstr(b, &mut at));
    }
    at += 1;
    let mut files = Vec::new();
    while b[at] != 0 {
        let name = cstr(b, &mut at);
        let d = uleb(b, &mut at);
        uleb(b, &mut at);
        uleb(b, &mut at);
        files.push((name, d));
    }
    at += 1;
    assert_eq!(at, program, "header_length");
    let mut rows = Vec::new();
    let fresh = || (String::new(), 0i64, 1u64, 0u64, 1u64, true, false);
    let (mut section, mut address, mut line, mut column, mut file, mut stmt, mut prologue) =
        fresh();
    while at < b.len() {
        let op = b[at];
        at += 1;
        match op {
            0 => {
                let n = uleb(b, &mut at) as usize;
                let sub = b[at];
                match sub {
                    1 => {
                        rows.push(Row {
                            section: section.clone(),
                            address,
                            line,
                            column,
                            file,
                            stmt,
                            prologue: false,
                            end: true,
                        });
                        (section, address, line, column, file, stmt, prologue) = fresh();
                    }
                    2 => {
                        let r = relocations
                            .iter()
                            .find(|r| r.offset as usize == at + 1)
                            .expect("set_address without a relocation");
                        section = r.symbol.clone();
                        address = r.addend;
                    }
                    4 => {}
                    _ => panic!("extended opcode {sub}"),
                }
                at += n;
            }
            1 => {
                rows.push(Row {
                    section: section.clone(),
                    address,
                    line,
                    column,
                    file,
                    stmt,
                    prologue,
                    end: false,
                });
                prologue = false;
            }
            3 => line = (line as i64 + sleb(b, &mut at)) as u64,
            4 => file = uleb(b, &mut at),
            5 => column = uleb(b, &mut at),
            6 => stmt = !stmt,
            10 => prologue = true,
            11 => {}
            _ => panic!("opcode {op} at {at}"),
        }
    }
    (directories, files, rows)
}

fn row(address: i64, line: u64, column: u64, stmt: bool, prologue: bool) -> Row {
    Row {
        section: ".text".into(),
        address,
        line,
        column,
        file: 1,
        stmt,
        prologue,
        end: false,
    }
}

fn end(address: i64, line: u64, column: u64, stmt: bool) -> Row {
    Row {
        end: true,
        ..row(address, line, column, stmt, false)
    }
}

const LOC: &str = r#"(.section ".text" {:flags "ax"})
(.globl f)
(label f)
(.loc "a.c" 3 1 prologue_end)
(addi a0 a0 1)
(addi a0 a0 2)
(.loc "a.c" 4 7 is_stmt 0)
(auipc ra (%call_plt g))
(jalr ra ra 0)
(.loc "a.c" 5 1 is_stmt 1)
(jalr zero ra 0)
"#;

#[test]
fn loc_gives_a_line_table_and_a_unit() {
    let dir = folder("lines");
    let elf = Elf::read(assemble(&dir, LOC, &["--target", "rv64imac"]));
    let (directories, files, rows) = decode(&elf);
    assert!(directories.is_empty(), "{directories:?}");
    assert_eq!(files, [("a.c".to_string(), 0)]);
    assert_eq!(
        rows,
        [
            row(0, 3, 1, true, true),
            row(4, 4, 7, false, false),
            row(12, 5, 1, true, false),
            end(14, 5, 1, true),
        ]
    );
    let info = elf.section(".debug_info");
    let r = elf.relocations(".debug_info");
    let targets: Vec<(u64, &str, i64)> = r
        .iter()
        .map(|r| (r.offset, r.symbol.as_str(), r.addend))
        .collect();
    assert_eq!(
        targets,
        [
            (6, ".debug_abbrev", 0),
            (12, ".debug_line", 0),
            (16, ".text", 0)
        ]
    );
    assert_eq!(u32::from_le_bytes(info[24..28].try_into().unwrap()), 14);
    let text = String::from_utf8_lossy(info);
    assert!(text.contains("a.c\0cap-as\0"), "{text:?}");
    let abbrev = elf.section(".debug_abbrev");
    assert_eq!(&abbrev[..5], &[1, 0x11, 0, 0x10, 0x17]);
}

#[test]
fn without_loc_no_debug_section_is_written() {
    let dir = folder("lines");
    let text = "(.section \".text\" {:flags \"ax\"})\n(addi a0 a0 1)\n";
    let elf = Elf::read(assemble(&dir, text, &["--target", "rv64imac"]));
    assert!(elf.index(".debug_line").is_none());
    assert!(elf.index(".debug_info").is_none());
}

#[test]
fn loc_follows_gnu_rules() {
    let dir = folder("lines");
    let text = "(.section \".text\" {:flags \"ax\"})\n\
        (.option norvc)\n(.loc \"a.c\" 2 0 prologue_end)\n(.loc \"a.c\" 3 0)\n(addi a0 a0 1)\n\
        (.loc \"a.c\" 0 0)\n(addi a0 a0 1)\n(.loc \"a.c\" 9 4)\n(addi a0 a0 1)\n";
    let elf = Elf::read(assemble(&dir, text, &["--target", "rv32imac"]));
    let (_, _, rows) = decode(&elf);
    assert_eq!(
        rows,
        [
            row(0, 2, 0, true, true),
            row(0, 3, 0, true, false),
            row(8, 9, 4, true, false),
            end(12, 9, 4, true),
        ]
    );
    let r = elf.relocations(".debug_line");
    assert!(r.iter().all(|r| r.kind == 1), "R_RISCV_32: {r:?}");
}

#[test]
fn gnu_loc_and_file_are_read() {
    let dir = folder("lines");
    let text = "\t.file\t1 \"d\" \"b.c\"\n\t.text\n\t.loc\t1 7 2 prologue_end  # b.c:7:2\n\
        \taddi a0, a0, 1\n\t.loc\t1 8 3 is_stmt 0 discriminator 2\n\tadd a0, a0, a1\n";
    let elf = Elf::read(assemble(&dir, text, &["--gnu", "--target", "rv64imac"]));
    let (directories, files, rows) = decode(&elf);
    assert_eq!(directories, ["d"]);
    assert_eq!(files, [("b.c".to_string(), 1)]);
    assert_eq!(
        rows,
        [
            row(0, 7, 2, true, true),
            row(2, 8, 3, false, false),
            end(4, 8, 3, false)
        ]
    );
}

#[test]
fn loc_may_name_its_file() {
    let dir = folder("lines");
    let named = "(.section \".text\" {:flags \"ax\"})\n(.loc \"a.c\" 3 1)\n(addi a0 a0 1)\n\
                 (.loc \"b.c\" 9 2)\n(addi a0 a0 2)\n(.loc \"a.c\" 4 1)\n(addi a0 a0 3)\n";
    let a = assemble(&dir, named, &["--target", "rv64imac"]);
    let (_, files, rows) = decode(&Elf::read(a));
    assert_eq!(files, [("a.c".to_string(), 0), ("b.c".to_string(), 0)]);
    assert_eq!(rows.len(), 4);
}

#[test]
fn numbered_file_and_loc_are_gnu_text_only() {
    let dir = folder("lines");
    for text in [
        "(.file 1 \"a.c\")\n(.section \".text\" {:flags \"ax\"})\n(addi a0 a0 1)\n",
        "(.section \".text\" {:flags \"ax\"})\n(.loc 1 3 1)\n(addi a0 a0 1)\n",
    ] {
        let out = fails(&dir, text, &["--target", "rv64imac"], "E002");
        assert!(out.contains("(.loc \"FILE\" LINE COL)"), "{out}");
    }
}

#[test]
fn loc_needs_a_file() {
    let dir = folder("lines");
    let text = "\t.text\n\t.loc 2 1 0\n\taddi a0, a0, 1\n";
    let out = fails(&dir, text, &["--gnu", "--target", "rv64imac"], "A002");
    assert!(out.contains("no .file gave"), "{out}");
}

#[test]
fn objects_with_a_line_table_round_trip() {
    let dir = folder("lines");
    let object = assemble(&dir, LOC, &["--target", "rv64imac"]);
    let path = dir.join("lines.o");
    std::fs::write(&path, &object).unwrap();
    let d = run(
        &dir,
        &[
            "--target",
            "rv64imac",
            "--disassemble",
            path.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(d.status, 0, "{}", d.stderr);
    let again = assemble(
        &dir,
        &String::from_utf8(d.stdout).unwrap(),
        &["--target", "rv64imac"],
    );
    assert!(again == object, "the reassembled object differs");
}

#[test]
fn gnu_syntax_line_one_e002_emits_gnu_hint() {
    let dir = folder("gnu-hint");
    for src in [
        ".text\naddi a0, a0, 1\n",
        ".globl main\nmain:\nret\n",
    ] {
        let out = fails(&dir, src, &["--target", "rv64imac"], "E002");
        assert!(
            out.contains("--gnu") && out.contains("cap-lang-asm"),
            "expected GNU-assembly hint on line-1 E002, got:\n{out}"
        );
    }
}

#[test]
fn insn_facts_name_each_instruction() {
    let dir = folder("lines");
    let source = dir.join("f.lisp");
    std::fs::write(&source, LOC).unwrap();
    let facts = dir.join("f.facts");
    let r = run(
        &dir,
        &[
            "--target",
            "rv64imac",
            "--unit",
            "2",
            "--facts",
            facts.to_str().unwrap(),
            "-o",
            "f.o",
            source.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = std::fs::read_to_string(&facts).unwrap();
    let stage = 3u64 << 40;
    let mut offsets = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("(facts insn [")) {
        let v: Vec<&str> = line["(facts insn [".len()..line.len() - 2]
            .split(' ')
            .collect();
        assert_eq!(v[0], "2");
        assert_eq!(v[2], "\"f.o\"");
        assert_eq!(v[3], "\".text\"");
        let node: u64 = v[1].parse().unwrap();
        assert!(node >= stage, "{line}");
        let head = format!("(facts node [2 {node} ");
        let row = text.lines().find(|l| l.starts_with(&head)).expect(line);
        assert!(row.contains(" list "), "{row}");
        assert!(
            text.contains(&format!("(facts node_origin [2 {node} ")),
            "{node}"
        );
        offsets.push(v[4].parse::<u64>().unwrap());
    }
    assert_eq!(offsets, [0, 2, 4, 8, 12]);
    let file = (2u64 << 44) | stage | 1;
    assert!(
        text.contains(&format!(
            "(facts file [{file} \"{}\" {} ",
            source.display(),
            LOC.len()
        )),
        "{text}"
    );
}

#[test]
fn tprel_add_is_an_uncompressed_add_with_its_relocation() {
    let dir = folder("lines");
    let text = "\t.text\n\tadd a0, a0, tp, %tprel_add(x)\n";
    let object = assemble(&dir, text, &["--gnu", "--target", "rv64imac"]);
    let elf = Elf::read(object.clone());
    assert_eq!(elf.section(".text"), &[0x33, 0x05, 0x45, 0x00]);
    let r = elf.relocations(".text");
    assert_eq!((r[0].offset, r[0].kind, r[0].symbol.as_str()), (0, 32, "x"));
    let path = dir.join("tprel.o");
    std::fs::write(&path, &object).unwrap();
    let d = run(
        &dir,
        &[
            "--target",
            "rv64imac",
            "--disassemble",
            path.to_str().unwrap(),
        ],
        b"",
    );
    let lisp = String::from_utf8(d.stdout).unwrap();
    assert!(lisp.contains("(add a0 a0 tp (%tprel_add x))"), "{lisp}");
    assert!(assemble(&dir, &lisp, &["--target", "rv64imac"]) == object);
}

#[test]
fn local_common_symbols_go_to_bss() {
    let dir = folder("lines");
    let text = "\t.text\n\tnop\n\t.local used\n\t.comm used,4,4\n\t.local pool\n\
        \t.comm pool,40,8\n\t.lcomm z,3\n\tnop\n";
    let elf = Elf::read(assemble(&dir, text, &["--gnu", "--target", "rv64imac"]));
    let bss = elf.index(".bss").unwrap() as u16;
    let symbols: Vec<(String, u64, u64)> = elf
        .symbols()
        .into_iter()
        .filter(|s| s.section == bss && s.info & 0xf == 1)
        .map(|s| (s.name, s.value, s.size))
        .collect();
    assert_eq!(
        symbols,
        [
            ("used".to_string(), 0, 4),
            ("pool".to_string(), 8, 40),
            ("z".to_string(), 48, 3)
        ]
    );
    assert_eq!(elf.sections[bss as usize].size, 51);
    assert_eq!(elf.section(".text").len(), 4, "the code stays in .text");
    let out = fails(
        &dir,
        "\t.text\n\t.comm g,4,4\n",
        &["--gnu", "--target", "rv64imac"],
        "A004",
    );
    assert!(out.contains("common symbols are not supported"), "{out}");
}

fn instructions(text: &[u8]) -> Vec<(u64, u16)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 1 < text.len() {
        let half = u16::from_le_bytes([text[at], text[at + 1]]);
        out.push((at as u64, half));
        at += if half & 3 == 3 { 4 } else { 2 };
    }
    out
}

#[test]
fn a_rust_program_keeps_its_lines() {
    for (bits, target) in [("64", "rv64imac"), ("32", "rv32imac")] {
        let dir = folder(&format!("lines-rust-{bits}"));
        let input = crate::root().join(format!(
            "tests/crates/cap-as/data/lines/collatz-rv{bits}.lisp"
        ));
        let facts = dir.join("f.facts");
        let r = run(
            &dir,
            &[
                "--target",
                target,
                "--unit",
                "1",
                "--facts",
                facts.to_str().unwrap(),
                "--temp-dir",
                dir.to_str().unwrap(),
                "-o",
                "collatz.o",
                input.to_str().unwrap(),
            ],
            b"",
        );
        assert_eq!(r.status, 0, "{}", r.stderr);
        let elf = Elf::read(std::fs::read(dir.join("collatz.o")).unwrap());
        let (directories, files, rows) = decode(&elf);
        assert!(directories.is_empty(), "{directories:?}");
        assert_eq!(files, [("collatz.rs".to_string(), 0)]);
        let text_index = elf.index(".text").unwrap() as u16;
        let mut functions: Vec<(u64, String)> = elf
            .symbols()
            .into_iter()
            .filter(|s| s.section == text_index && s.info & 15 == 2)
            .map(|s| (s.value, s.name))
            .collect();
        functions.sort();
        let at = |address: i64| {
            let f = functions
                .iter()
                .rev()
                .find(|f| f.0 as i64 <= address)
                .expect("an address before every function");
            (f.1.clone(), address - f.0 as i64)
        };
        for (name, line) in [("steps", 3), ("run", 19)] {
            let entry = functions.iter().find(|f| f.1 == name).unwrap().0 as i64;
            assert!(
                rows.iter()
                    .any(|r| !r.end && r.address == entry && r.line == line),
                "rv{bits}: no row for `{name}` at line {line}: {rows:?}"
            );
        }
        let mut table = String::new();
        for r in &rows {
            let (f, offset) = at(r.address);
            let file = &files[r.file as usize - 1].0;
            table.push_str(&format!(
                "{f}+{offset:#x} {}:{:#x} {file}:{}:{}{}{}{}\n",
                r.section,
                r.address,
                r.line,
                r.column,
                if r.stmt { " is_stmt" } else { "" },
                if r.prologue { " prologue_end" } else { "" },
                if r.end { " end_sequence" } else { "" },
            ));
        }
        golden_lines(&format!("collatz-rv{bits}.lines"), &table);
        let locs = std::fs::read_to_string(&input)
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("(.loc "))
            .count();
        assert_eq!(
            rows.iter().filter(|r| !r.end).count(),
            locs,
            "rv{bits}: one row per loc"
        );
        let text = std::fs::read_to_string(&facts).unwrap();
        let mut offsets: Vec<u64> = text
            .lines()
            .filter(|l| l.starts_with("(facts insn ["))
            .map(|l| {
                let v: Vec<&str> = l["(facts insn [".len()..l.len() - 2].split(' ').collect();
                assert_eq!(v[2], "\"collatz.o\"");
                assert_eq!(v[3], "\".text\"");
                v[4].parse().unwrap()
            })
            .collect();
        let n = offsets.len();
        offsets.sort();
        offsets.dedup();
        assert_eq!(offsets.len(), n, "rv{bits}: two insn rows at one offset");
        let walked = instructions(elf.section(".text"));
        let forms = std::fs::read_to_string(&input)
            .unwrap()
            .lines()
            .filter(|l| l.starts_with('(') && !l.starts_with("(.") && !l.starts_with("(label "))
            .count();
        assert_eq!(n, forms, "rv{bits}: one insn row per instruction form");
        for (offset, half) in &walked {
            if offsets.binary_search(offset).is_err() {
                assert!(
                    *half == 0x0001 || *half == 0x0013,
                    "rv{bits}: the instruction at {offset:#x} has no insn row"
                );
            }
        }
        assert!(
            offsets.iter().all(|o| walked.iter().any(|w| w.0 == *o)),
            "rv{bits}: an insn row names no instruction's start"
        );
    }
}

fn golden_lines(name: &str, actual: &str) {
    let path = crate::root()
        .join("tests/crates/cap-as/data/lines")
        .join(name);
    if std::env::var_os("CAP_BLESS").is_some() {
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{}: missing; run with CAP_BLESS=1", path.display()));
    assert!(
        want == actual,
        "{} differs from cap-as's table:\n{actual}rerun with CAP_BLESS=1 and review the diff",
        path.display()
    );
}
