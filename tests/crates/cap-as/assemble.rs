// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::root;

pub struct Run {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

pub fn folder(name: &str) -> PathBuf {
    let test: String = std::thread::current()
        .name()
        .unwrap_or("main")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cap-as")
        .join(format!("{name}-{test}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn run_as(program: &Path, dir: &Path, args: &[&str], input: &[u8]) -> Run {
    let mut child = Command::new(program)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&text);
    });
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

pub fn program() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cap-as"))
}

pub fn run(dir: &Path, args: &[&str], input: &[u8]) -> Run {
    run_as(&program(), dir, args, input)
}

pub fn assemble(dir: &Path, text: &str, args: &[&str]) -> Vec<u8> {
    let path = dir.join("input.lisp");
    std::fs::write(&path, text).unwrap();
    let mut a = args.to_vec();
    a.push(path.to_str().unwrap());
    let r = run(dir, &a, b"");
    assert_eq!(r.status, 0, "assembly failed:\n{text}\n{}", r.stderr);
    r.stdout
}

pub fn fails(dir: &Path, text: &str, args: &[&str], code: &str) -> String {
    let r = run(dir, args, text.as_bytes());
    assert_eq!(r.status, 1, "expected {code}:\n{text}\n{}", r.stderr);
    assert!(
        r.stderr.contains(&format!("[{code}]")),
        "expected {code}:\n{}",
        r.stderr
    );
    r.stderr
}

pub struct Elf {
    pub bytes: Vec<u8>,
    pub wide: bool,
    pub sections: Vec<Header>,
}

#[derive(Clone)]
pub struct Header {
    pub name: String,
    pub kind: u32,
    pub flags: u64,
    pub offset: usize,
    pub size: usize,
    pub link: u32,
    pub info: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Sym {
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub info: u8,
    pub other: u8,
    pub section: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Rel {
    pub offset: u64,
    pub kind: u32,
    pub symbol: String,
    pub addend: i64,
}

fn get(b: &[u8], at: usize, n: usize) -> u64 {
    let mut v = 0u64;
    for i in 0..n {
        v |= (b[at + i] as u64) << (8 * i);
    }
    v
}

impl Elf {
    pub fn read(bytes: Vec<u8>) -> Elf {
        assert_eq!(&bytes[..4], b"\x7fELF", "not ELF");
        let wide = bytes[4] == 2;
        let (shoff, entsize, count, names) = if wide {
            (
                get(&bytes, 0x28, 8) as usize,
                get(&bytes, 0x3a, 2) as usize,
                get(&bytes, 0x3c, 2) as usize,
                get(&bytes, 0x3e, 2) as usize,
            )
        } else {
            (
                get(&bytes, 0x20, 4) as usize,
                get(&bytes, 0x2e, 2) as usize,
                get(&bytes, 0x30, 2) as usize,
                get(&bytes, 0x32, 2) as usize,
            )
        };
        let mut raw = Vec::new();
        for i in 0..count {
            let h = shoff + i * entsize;
            let s = if wide {
                (
                    get(&bytes, h, 4) as u32,
                    get(&bytes, h + 4, 4) as u32,
                    get(&bytes, h + 8, 8),
                    get(&bytes, h + 24, 8) as usize,
                    get(&bytes, h + 32, 8) as usize,
                    get(&bytes, h + 40, 4) as u32,
                    get(&bytes, h + 44, 4) as u32,
                )
            } else {
                (
                    get(&bytes, h, 4) as u32,
                    get(&bytes, h + 4, 4) as u32,
                    get(&bytes, h + 8, 4),
                    get(&bytes, h + 16, 4) as usize,
                    get(&bytes, h + 20, 4) as usize,
                    get(&bytes, h + 24, 4) as u32,
                    get(&bytes, h + 28, 4) as u32,
                )
            };
            raw.push(s);
        }
        let strings = raw[names].3;
        let sections = raw
            .iter()
            .map(|r| Header {
                name: cstr(&bytes, strings + r.0 as usize),
                kind: r.1,
                flags: r.2,
                offset: r.3,
                size: r.4,
                link: r.5,
                info: r.6,
            })
            .collect();
        Elf {
            bytes,
            wide,
            sections,
        }
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.name == name)
    }

    pub fn section(&self, name: &str) -> &[u8] {
        let s = &self.sections[self
            .index(name)
            .unwrap_or_else(|| panic!("no section {name}"))];
        &self.bytes[s.offset..s.offset + s.size]
    }

    pub fn symbols(&self) -> Vec<Sym> {
        let Some(t) = self.sections.iter().find(|s| s.kind == 2) else {
            return Vec::new();
        };
        let strings = self.sections[t.link as usize].offset;
        let size = if self.wide { 24 } else { 16 };
        (0..t.size / size)
            .map(|i| {
                let e = t.offset + i * size;
                let b = &self.bytes;
                if self.wide {
                    Sym {
                        name: cstr(b, strings + get(b, e, 4) as usize),
                        info: b[e + 4],
                        other: b[e + 5],
                        section: get(b, e + 6, 2) as u16,
                        value: get(b, e + 8, 8),
                        size: get(b, e + 16, 8),
                    }
                } else {
                    Sym {
                        name: cstr(b, strings + get(b, e, 4) as usize),
                        value: get(b, e + 4, 4),
                        size: get(b, e + 8, 4),
                        info: b[e + 12],
                        other: b[e + 13],
                        section: get(b, e + 14, 2) as u16,
                    }
                }
            })
            .collect()
    }

    pub fn relocations(&self, name: &str) -> Vec<Rel> {
        let Some(target) = self.index(name) else {
            return Vec::new();
        };
        let Some(r) = self
            .sections
            .iter()
            .find(|s| s.kind == 4 && s.info as usize == target)
        else {
            return Vec::new();
        };
        let symbols = self.symbols();
        let size = if self.wide { 24 } else { 12 };
        (0..r.size / size)
            .map(|i| {
                let e = r.offset + i * size;
                let b = &self.bytes;
                let (offset, symbol, kind, addend) = if self.wide {
                    let info = get(b, e + 8, 8);
                    (
                        get(b, e, 8),
                        (info >> 32) as usize,
                        (info & 0xffff_ffff) as u32,
                        get(b, e + 16, 8) as i64,
                    )
                } else {
                    let info = get(b, e + 4, 4);
                    (
                        get(b, e, 4),
                        (info >> 8) as usize,
                        (info & 0xff) as u32,
                        get(b, e + 8, 4) as i32 as i64,
                    )
                };
                let s = &symbols[symbol];
                let symbol = if s.info & 0xf == 3 {
                    self.sections[s.section as usize].name.clone()
                } else {
                    s.name.clone()
                };
                Rel {
                    offset,
                    kind,
                    symbol,
                    addend,
                }
            })
            .collect()
    }
}

fn cstr(b: &[u8], at: usize) -> String {
    let end = b[at..].iter().position(|&c| c == 0).unwrap() + at;
    String::from_utf8_lossy(&b[at..end]).into()
}

pub const R_RISCV_64: u32 = 2;
pub const R_RISCV_BRANCH: u32 = 16;
pub const R_RISCV_JAL: u32 = 17;
pub const R_RISCV_CALL_PLT: u32 = 19;
pub const R_RISCV_PCREL_HI20: u32 = 23;
pub const R_RISCV_PCREL_LO12_I: u32 = 24;
pub const R_RISCV_ADD32: u32 = 35;
pub const R_RISCV_SUB32: u32 = 39;
pub const R_RISCV_RELAX: u32 = 51;

fn text(dir: &Path, source: &str, args: &[&str]) -> Vec<u8> {
    Elf::read(assemble(dir, source, args))
        .section(".text")
        .to_vec()
}

fn words(bytes: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] & 3 == 3 {
            out.push(get(bytes, i, 4) as u32);
            i += 4;
        } else {
            out.push(get(bytes, i, 2) as u32);
            i += 2;
        }
    }
    out
}

const RV64: [&str; 2] = ["--target", "rv64imac"];
const CHERIOT: [&str; 2] = ["--target", "rv32emc_xcheriot"];

#[test]
fn forward_branch_from_a_pipe() {
    let dir = folder("pipe");
    let mut source = String::from("(beq a0 zero far)\n");
    for _ in 0..1000 {
        source.push_str("(addi a1 a1 1) ; padding the input past the read window\n");
    }
    source.push_str("(label far)\n(ret)\n");
    assert!(source.len() > 2 * 4096 * 2);
    let spill = dir.join("spill").to_str().unwrap().to_string();
    let _ = std::fs::remove_file(&spill);
    let args = [
        "--target",
        "rv64imac",
        "--window-pages",
        "2",
        "--spill",
        spill.as_str(),
    ];
    let piped = run(&dir, &args, source.as_bytes());
    assert_eq!(piped.status, 0, "{}", piped.stderr);
    let elf = Elf::read(piped.stdout);
    let t = elf.section(".text");
    assert_eq!(get(t, 0, 4), 0x7c050a63);
    assert_eq!(t.len(), 4 + 2000 + 2);
    assert!(elf.relocations(".text").is_empty());
    let path = dir.join("far.lisp");
    std::fs::write(&path, &source).unwrap();
    let from_file = run(
        &dir,
        &[
            "--target",
            "rv64imac",
            "--window-pages",
            "2",
            path.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(from_file.status, 0, "{}", from_file.stderr);
    assert_eq!(Elf::read(from_file.stdout).section(".text"), t);
    fails(
        &dir,
        &source,
        &["--target", "rv64imac", "--window-pages", "2"],
        "C003",
    );
}

#[test]
fn backward_and_forward_labels() {
    let dir = folder("labels");
    let t = text(
        &dir,
        "(label top)\n(beq a0 a1 next)\n(addi a0 a0 1)\n(label next)\n(bne a0 a1 top)\n",
        &RV64,
    );
    assert_eq!(words(&t), vec![0x00b50363, 0x0505, 0xfeb51de3]);
}

#[test]
fn immediate_out_of_range() {
    let dir = folder("range");
    let e = fails(&dir, "(addi a0 a0 4096)\n", &RV64, "A002");
    assert!(e.contains("imm12") && e.contains("-2048 to 2047"), "{e}");
    assert_eq!(
        text(&dir, "(addi a0 a0 2047)\n(addi a0 a0 -2048)\n", &RV64).len(),
        8
    );
}

#[test]
fn constraints() {
    let dir = folder("constraints");
    fails(&dir, "(c.jr zero)\n", &RV64, "A002");
    let zcmt = ["--target", "rv32imac_zcmt"];
    assert_eq!(words(&text(&dir, "(cm.jt 5)\n", &zcmt)), vec![0xa016]);
    assert_eq!(words(&text(&dir, "(cm.jalt 40)\n", &zcmt)), vec![0xa0a2]);
    let e = fails(&dir, "(cm.jalt 5)\n", &zcmt, "A002");
    assert!(e.contains("32 to 255"), "{e}");
    fails(&dir, "(cspecialrw ca0 0 zero)\n", &CHERIOT, "A002");
    let t = words(&text(&dir, "(cspecialrw ca0 mepcc zero)\n", &CHERIOT));
    assert_eq!((t[0] >> 20) & 31, 31);
}

#[test]
fn old_attribute_lists_are_refused() {
    let dir = folder("old-attributes");
    let ok = "(.section \".bss\" {:flags \"aw\" :type \"nobits\"})\n(asm-text {} \"nop\")\n";
    let r = run(&dir, &RV64, ok.as_bytes());
    assert_eq!(r.status, 0, "{}", r.stderr);
    for old in [
        "(.section \".text\" (:flags \"ax\"))\n",
        "(.section \".bss\" (:flags \"aw\") (:type \"nobits\"))\n",
        "(asm-text () \"nop\")\n",
    ] {
        let r = run(&dir, &RV64, old.as_bytes());
        assert_eq!(r.status, 1, "{old}");
        assert!(r.stderr.contains("{:flags \"ax\""), "{old}: {}", r.stderr);
    }
}

#[test]
fn directive_not_for_the_target() {
    let dir = folder("pointer-mode");
    fails(&dir, "(.pointer-mode cap)\n", &RV64, "A003");
    assemble(
        &dir,
        "(.pointer-mode cap)\n",
        &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
    );
}

#[test]
fn unknown_mnemonic_and_directive() {
    let dir = folder("unknown");
    fails(&dir, "(frobnicate a0)\n", &RV64, "A004");
    fails(&dir, "(.frobnicate)\n", &RV64, "A004");
}

#[test]
fn compressed_forms_chosen() {
    let dir = folder("compress");
    assert_eq!(words(&text(&dir, "(add a0 a0 a1)\n", &RV64)), vec![0x952e]);
    assert_eq!(
        words(&text(&dir, "(add a0 a0 a1)\n", &["--target", "rv64ima"])),
        vec![0x00b50533]
    );
    assert_eq!(
        words(&text(&dir, "(.option norvc)\n(add a0 a0 a1)\n", &RV64)),
        vec![0x00b50533]
    );
    assert_eq!(
        words(&text(
            &dir,
            "(addi a0 a0 0)\n(lui a0 0xfffff)\n(lui a0 1)\n(addi a0 a0 64)\n",
            &RV64
        )),
        vec![0x852a, 0x757d, 0x6505, 0x04050513]
    );
}

#[test]
fn external_call_has_no_relax() {
    let dir = folder("call");
    let source = "(auipc ra (%call_plt ext))\n(jalr ra ra 0)\n";
    let elf = Elf::read(assemble(&dir, source, &RV64));
    assert_eq!(elf.section(".text").len(), 8);
    let r = elf.relocations(".text");
    assert_eq!(
        r,
        vec![Rel {
            offset: 0,
            kind: R_RISCV_CALL_PLT,
            symbol: "ext".into(),
            addend: 0
        }]
    );
    let relaxed = Elf::read(assemble(&dir, source, &["--target", "rv64imac", "--relax"]));
    let kinds: Vec<u32> = relaxed
        .relocations(".text")
        .iter()
        .map(|r| r.kind)
        .collect();
    assert_eq!(kinds, vec![R_RISCV_CALL_PLT, R_RISCV_RELAX]);
}

#[test]
fn relocations_where_values_are_unknown() {
    let dir = folder("relocations");
    let source = "(label f)\n(.globl f)\n(beq a0 a1 g)\n(jal zero g)\n(label p)\n(auipc a0 (%pcrel_hi v))\n(addi a0 a0 (%pcrel_lo p))\n(.data)\n(label d)\n(.dword g)\n(.word (- d f))\n";
    let elf = Elf::read(assemble(&dir, source, &RV64));
    let t = elf.relocations(".text");
    let kinds: Vec<(u64, u32, &str)> = t
        .iter()
        .map(|r| (r.offset, r.kind, r.symbol.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (0, R_RISCV_BRANCH, "g"),
            (4, R_RISCV_JAL, "g"),
            (8, R_RISCV_PCREL_HI20, "v"),
            (12, R_RISCV_PCREL_LO12_I, "p")
        ]
    );
    let d = elf.relocations(".data");
    let kinds: Vec<(u64, u32, &str)> = d
        .iter()
        .map(|r| (r.offset, r.kind, r.symbol.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (0, R_RISCV_64, "g"),
            (8, R_RISCV_ADD32, "d"),
            (8, R_RISCV_SUB32, "f")
        ]
    );
    let symbols = elf.symbols();
    let f = symbols.iter().find(|s| s.name == "f").unwrap();
    assert_eq!(f.info >> 4, 1, "f is global");
    let g = symbols.iter().find(|s| s.name == "g").unwrap();
    assert_eq!(
        (g.info >> 4, g.section),
        (1, 0),
        "g is undefined and global"
    );
    let note = elf.section(".note.cap.target");
    assert!(String::from_utf8_lossy(note).contains("rv64imac"));
}

fn disassemble(dir: &Path, object: &[u8], args: &[&str]) -> String {
    let path = dir.join("in.o");
    std::fs::write(&path, object).unwrap();
    let mut a = vec!["--disassemble", path.to_str().unwrap()];
    a.extend_from_slice(args);
    let r = run(dir, &a, b"");
    assert_eq!(r.status, 0, "{}", r.stderr);
    String::from_utf8(r.stdout).unwrap()
}

#[test]
fn disassembly_prints_aliases() {
    let dir = folder("ret");
    let no_c = ["--target", "rv64ima"];
    let o = assemble(&dir, "(.word 0x00008067)\n", &no_c);
    let lisp = disassemble(&dir, &o, &no_c);
    assert!(lisp.contains("\n(ret)\n"), "{lisp}");
    let o = assemble(&dir, "(.word 0x00008067)\n", &RV64);
    let lisp = disassemble(&dir, &o, &RV64);
    assert!(
        lisp.contains("(.option norvc)\n(ret)\n(.option pop)"),
        "{lisp}"
    );
    assert_eq!(
        Elf::read(assemble(&dir, &lisp, &RV64)).section(".text"),
        &[0x67, 0x80, 0, 0]
    );
}

fn round_trip(dir: &Path, source: &str, args: &[&str]) {
    let first = Elf::read(assemble(dir, source, args));
    let lisp = disassemble(dir, &first.bytes, args);
    let second = Elf::read(assemble(dir, &lisp, args));
    for s in &first.sections {
        if s.flags & 2 != 0 {
            assert_eq!(
                first.section(&s.name),
                second.section(&s.name),
                "{}",
                s.name
            );
            assert_eq!(
                first.relocations(&s.name),
                second.relocations(&s.name),
                "{}",
                s.name
            );
        }
    }
    let mut a = first.symbols();
    let mut b = second.symbols();
    a.sort_by(|x, y| x.name.cmp(&y.name));
    b.sort_by(|x, y| x.name.cmp(&y.name));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b.iter()) {
        if x.info & 0xf != 3 {
            assert_eq!(
                (&x.name, x.value, x.size, x.info, x.other),
                (&y.name, y.value, y.size, y.info, y.other)
            );
        }
    }
}

fn corpus() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("rv64imac", vec!["--target", "rv64imac"]),
        ("rv32imac", vec!["--target", "rv32imac"]),
        ("float.rv64imafdc", vec!["--target", "rv64imafdc"]),
        ("float.rv32imafdc", vec!["--target", "rv32imafdc"]),
        ("float.rv64imafc", vec!["--target", "rv64imafc"]),
        ("scalable.rv64gcv", vec!["--target", "rv64gcv"]),
        (
            "scenarios.rvy",
            vec!["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
        ),
        ("scenarios.cheriot", vec!["--target", "rv32emc_xcheriot"]),
        ("owners.cheriot", vec!["--target", "rv32emc_xcheriot"]),
    ]
}

#[test]
fn emitted_corpus_assembles_and_round_trips() {
    let dir = folder("corpus");
    for (name, args) in corpus() {
        let path = root().join(format!("tests/crates/cap-lisp/data/emit/{name}.emitted"));
        let source = std::fs::read_to_string(&path).unwrap();
        round_trip(&dir, &source, &args);
    }
}

#[test]
fn random_words_round_trip() {
    let dir = folder("random");
    let mut seed = 0x2545f4914f6cdd1du64;
    let mut source = String::from("(.section \".text\" {:flags \"ax\" :type \"progbits\"})\n");
    for _ in 0..4000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        if seed & 1 == 0 {
            source.push_str(&format!("(.word 0x{:x})\n", (seed >> 16) as u32 | 3));
        } else {
            let mut h = (seed >> 24) as u16;
            if h & 3 == 3 {
                h &= !1;
            }
            source.push_str(&format!("(.half 0x{h:x})\n"));
        }
    }
    round_trip(&dir, &source, &["--target", "rv64gcv"]);
    round_trip(&dir, &source, &["--target", "rv32imafdc_zcb_zba_zbb"]);
    round_trip(
        &dir,
        &source,
        &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
    );
    round_trip(&dir, &source, &CHERIOT);
}

fn named(name: &str) -> PathBuf {
    let dir = folder("names");
    let link = dir.join(name);
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(program(), &link).unwrap();
    link
}

#[test]
fn flavour_from_the_name() {
    let dir = folder("flavours");
    let source = b"(label f)\n(add a0 a0 a1)\n(ret)\n";
    let cases: [(&str, &[&str], &[&str]); 3] = [
        (
            "cap-as-riscv",
            &["--target", "rv64imac"],
            &["--target", "rv64imac"],
        ),
        (
            "cap-as-riscv-y",
            &["--target", "rv64imac", "--allow-draft", "y=0.9.10"],
            &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
        ),
        (
            "cap-as-riscv-cheriot",
            &["--target", "rv32emc"],
            &["--target", "rv32emc_xcheriot"],
        ),
    ];
    for (name, short, long) in cases {
        let a = run_as(&named(name), &dir, short, source);
        let b = run(&dir, long, source);
        assert_eq!(
            (a.status, b.status),
            (0, 0),
            "{name}: {} {}",
            a.stderr,
            b.stderr
        );
        assert_eq!(a.stdout, b.stdout, "{name}");
    }
    let r = run_as(
        &named("cap-as-riscv-cheriot"),
        &dir,
        &["--target", "rv32emcy"],
        source,
    );
    assert_eq!(r.status, 2, "{}", r.stderr);
    let r = run_as(
        &named("cap-as-riscv"),
        &dir,
        &["--target", "rv32emc"],
        b"(csetbounds ca0 ca1 a2)\n",
    );
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("[A001]") && r.stderr.contains("xcheriot"),
        "{}",
        r.stderr
    );
    assert_eq!(text(&dir, "(csetbounds ca0 ca1 a2)\n", &CHERIOT).len(), 4);
}

#[test]
fn cheriot_rows() {
    let dir = folder("cheriot");
    let e = fails(&dir, "(ld a0 (mem a1 0))\n", &CHERIOT, "A001");
    assert!(e.contains("`lc`"), "{e}");
    let no_c = ["--target", "rv32em_xcheriot"];
    assert_eq!(
        words(&text(&dir, "(lc ca0 (mem ca1 8))\n", &no_c)),
        vec![0x0085b503]
    );
    let t = text(&dir, "(c.clc ca0 (mem ca1 8))\n", &CHERIOT);
    assert_eq!(words(&t), vec![0x6588]);
    fails(&dir, "(c.clc ca0 (mem ca1 4))\n", &CHERIOT, "A002");
    let o = assemble(&dir, "(c.clc ca0 (mem ca1 8))\n", &CHERIOT);
    let lisp = disassemble(&dir, &o, &CHERIOT);
    assert!(lisp.contains("(c.clc ca0 (mem ca1 8))"), "{lisp}");
    assert_eq!(
        words(&text(&dir, "(lc ca0 (mem ca1 8))\n", &CHERIOT)),
        vec![0x6588]
    );
}

#[test]
fn draft_gating() {
    let dir = folder("draft");
    let e = fails(
        &dir,
        "(padd.h a0 a1 a2)\n",
        &["--target", "rv64imac_p"],
        "A001",
    );
    assert!(
        e.contains("module p") && e.contains("unratified") && e.contains("--allow-draft p="),
        "{e}"
    );
    let rvy = fails(&dir, "(nop)\n", &["--target", "rv64imacy"], "C005");
    assert!(rvy.contains("y"), "{rvy}");
}

const R_RISCV_CHERI_CAPABILITY: u32 = 193;
const R_RISCV_CHERIOT_CAPABILITY: u32 = 67;

#[test]
fn chericap_is_a_capability_word_with_a_relocation() {
    let dir = folder("chericap");
    let y = ["--target", "rv64imacy", "--allow-draft", "y=0.9.10"];
    let lisp = "(.data)\n(.p2align 4)\n(label p)\n(.capability x)\n(.capability (+ x 8))\n(label x)\n(.dword 0)\n";
    let gnu = "\t.data\n\t.p2align 3\np:\n\t.chericap x\n\t.chericap x+8\nx:\n\t.word 0\n";
    for (text, args, cap, reloc) in [
        (lisp, y.to_vec(), 16u64, R_RISCV_CHERI_CAPABILITY),
        (
            gnu,
            [&["--gnu"][..], &CHERIOT[..]].concat(),
            8,
            R_RISCV_CHERIOT_CAPABILITY,
        ),
    ] {
        let elf = Elf::read(assemble(&dir, text, &args));
        let data = elf.section(".data");
        assert!(data[..2 * cap as usize].iter().all(|&b| b == 0));
        let r: Vec<(u64, u32, String, i64)> = elf
            .relocations(".data")
            .into_iter()
            .map(|r| (r.offset, r.kind, r.symbol, r.addend))
            .collect();
        assert_eq!(
            r,
            vec![
                (0, reloc, "x".to_string(), 0),
                (cap, reloc, "x".to_string(), 8)
            ],
            "{args:?}"
        );
    }
    let e = fails(&dir, "(.data)\n(.capability x)\n", &RV64, "E002");
    assert!(e.contains("capability hardware"), "{e}");
    let e = fails(
        &dir,
        "(.data)\n(.byte 1)\n(.capability x)\n",
        &CHERIOT,
        "A002",
    );
    assert!(e.contains("capability-aligned"), "{e}");
}

#[test]
fn chericap_ro_is_the_read_only_capability_relocation() {
    let dir = folder("chericap-ro");
    let lisp = "(.data)\n(.p2align 3)\n(.capability-ro x)\n(.capability-ro (+ x 4))\n(label x)\n(.word 0)\n";
    let gnu = "\t.data\n\t.p2align 3\n\t.chericap_ro x\n\t.chericap_ro x+4\nx:\n\t.word 0\n";
    for (text, args) in [
        (lisp, CHERIOT.to_vec()),
        (gnu, [&["--gnu"][..], &CHERIOT[..]].concat()),
    ] {
        let elf = Elf::read(assemble(&dir, text, &args));
        let r: Vec<(u64, u32, String, i64)> = elf
            .relocations(".data")
            .into_iter()
            .map(|r| (r.offset, r.kind, r.symbol, r.addend))
            .collect();
        assert_eq!(
            r,
            vec![
                (0, 191, "CAP".to_string(), 0),
                (0, 250, "x".to_string(), 0),
                (8, 191, "CAP".to_string(), 0),
                (8, 250, "x".to_string(), 4)
            ],
            "{args:?}"
        );
    }
    let e = fails(&dir, "(.data)\n(.capability-ro x)\n", &RV64, "E002");
    assert!(e.contains("capability hardware"), "{e}");
}

#[test]
fn rvy_purecap_lla_csrs_and_c_aliases() {
    let dir = folder("rvy_purecap_lla");
    let y = [
        "--gnu",
        "--target",
        "rv64imacy_zicsr",
        "--allow-draft",
        "y=0.9.10",
    ];
    let src = "\t.text\n\tlla ct0, target\n\tcsrr cs0, ddc\n\tcsrw mtidc, cs0\n\tsd zero, 0(cs0)\ntarget:\n\tnop\n";
    let elf = Elf::read(assemble(&dir, src, &y));
    let w = words(elf.section(".text"));
    assert_eq!(w[0] & 0x7f, 0x17);
    assert_eq!(w[1] & 0x707f, 0x407b);
    assert_eq!((w[2] >> 20) & 0xfff, 0x03f);
    assert_eq!((w[3] >> 20) & 0xfff, 0x37f);
}

#[test]
fn rvy_profile_default_and_v1_0_tags() {
    use cap_common_riscv::flavour::EF_RISCV_RVY_V1_0;
    let dir = folder("rvy_profile_tags");
    let src = "(.text)\n(nop)\n";
    let def_elf = Elf::read(assemble(
        &dir,
        src,
        &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
    ));
    let def_flags = cap_common_elf::header::Header::read(&def_elf.bytes)
        .ok()
        .unwrap()
        .flags;
    assert_eq!(
        def_flags & EF_RISCV_RVY_V1_0,
        0,
        "default RVY profile must stay rvy-0.9.10"
    );
    let def_note = String::from_utf8_lossy(def_elf.section(".note.cap.target"));
    assert!(
        !def_note.contains(":rvy-profile :rvy-1.0"),
        "default note must stay backward-compatible: {def_note}"
    );

    let v1_elf = Elf::read(assemble(
        &dir,
        src,
        &[
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "--rvy-profile",
            "rvy-1.0",
        ],
    ));
    let v1_flags = cap_common_elf::header::Header::read(&v1_elf.bytes)
        .ok()
        .unwrap()
        .flags;
    assert_eq!(
        v1_flags & EF_RISCV_RVY_V1_0,
        EF_RISCV_RVY_V1_0,
        "rvy-1.0 profile must set EF_RISCV_RVY_V1_0"
    );
    let v1_note = String::from_utf8_lossy(v1_elf.section(".note.cap.target"));
    assert!(
        v1_note.contains(":rvy-profile :rvy-1.0"),
        "rvy-1.0 note must tag profile: {v1_note}"
    );

    let r = run(
        &dir,
        &["--target", "rv64imacy", "--rvy-profile", "rvy-9.9"],
        src.as_bytes(),
    );
    assert_ne!(r.status, 0);
    assert!(r.stderr.contains("[C004]"), "expected C004: {}", r.stderr);
}

#[test]
fn embed_lisp_section_includes_form_index_summary() {
    let dir = folder("embed_lisp_section");
    let lisp_path = dir.join("unit.lisp");
    std::fs::write(
        &lisp_path,
        "(ns unit {})\n(defn add [a i32, b i32] i32 (+ a b))\n",
    )
    .unwrap();
    let elf = Elf::read(assemble(
        &dir,
        "(.text)\n(.global add)\n(label add)\n(ret)\n",
        &[
            "--target",
            "rv64imac",
            "--embed-lisp",
            lisp_path.to_str().unwrap(),
        ],
    ));
    let cap_lisp = String::from_utf8_lossy(elf.section(".cap.lisp"));
    assert!(
        cap_lisp.contains(";; cap-lisp-summary {:forms 2"),
        "missing FormIndex summary: {cap_lisp}"
    );
    assert!(
        cap_lisp.contains("(defn add"),
        "missing embedded canonical CAP LISP: {cap_lisp}"
    );
}
