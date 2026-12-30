// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod clang_triple;
pub mod translated;

use cap_common::system::file::File;
use cap_common::system::system::System;
pub use clang_triple::ClangTriple;
pub use translated::Translated;

const CHERIOT: &[u8] = b"rv32emc";
const DEFAULT_RV64: &[u8] = b"rv64imac";
pub const TARGET: usize = 512;

#[allow(clippy::type_complexity)]
static TRIPLES: [(&[u8], Option<&[u8]>, Option<&[u8]>, Option<&[u8]>, &[u8]); 16] = [
    (
        b"riscv64y-linux-gnu",
        Some(b"rv64imafdc"),
        Some(b"l64pc128d"),
        None,
        b"hosted",
    ),
    (
        b"riscv64y-unknown-linux-gnu",
        Some(b"rv64imafdc"),
        Some(b"l64pc128d"),
        None,
        b"hosted",
    ),
    (
        b"riscv64gc-unknown-linux-gnu",
        Some(b"rv64gc"),
        Some(b"lp64d"),
        None,
        b"hosted",
    ),
    (
        b"riscv64gc-unknown-linux-musl",
        Some(b"rv64gc"),
        Some(b"lp64d"),
        None,
        b"hosted",
    ),
    (
        b"riscv64gc-unknown-none-elf",
        Some(b"rv64gc"),
        Some(b"lp64d"),
        None,
        b"freestanding",
    ),
    (
        b"riscv64imac-unknown-none-elf",
        Some(b"rv64imac"),
        Some(b"lp64"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32gc-unknown-linux-gnu",
        Some(b"rv32gc"),
        Some(b"ilp32d"),
        None,
        b"hosted",
    ),
    (
        b"riscv32imac-unknown-none-elf",
        Some(b"rv32imac"),
        Some(b"ilp32"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32imafc-unknown-none-elf",
        Some(b"rv32imafc"),
        Some(b"ilp32f"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32imc-unknown-none-elf",
        Some(b"rv32imc"),
        Some(b"ilp32"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32im-unknown-none-elf",
        Some(b"rv32im"),
        Some(b"ilp32"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32i-unknown-none-elf",
        Some(b"rv32i"),
        Some(b"ilp32"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32e-unknown-none-elf",
        Some(b"rv32e"),
        Some(b"ilp32e"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32em-unknown-none-elf",
        Some(b"rv32em"),
        Some(b"ilp32e"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32emc-unknown-none-elf",
        Some(b"rv32emc"),
        Some(b"ilp32e"),
        None,
        b"freestanding",
    ),
    (
        b"riscv32cheriot-unknown-cheriotrtos",
        None,
        None,
        Some(b"cheriot"),
        b"freestanding",
    ),
];

pub const Y_DRAFT: &[u8] = b"y=0.9.10";

struct Out {
    bytes: [u8; TARGET],
    length: usize,
    full: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pointers {
    Unsaid,
    Integer,
    Capability,
    Cheriot,
}

impl Out {
    fn put(&mut self, text: &[u8]) {
        if self.length + text.len() > TARGET {
            self.full = true;
            return;
        }
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
    }
}

fn abi(value: &[u8]) -> Option<(Option<&'static [u8]>, Pointers)> {
    let a: (Option<&'static [u8]>, Pointers) = match value {
        b"lp64" => (Some(b"lp64"), Pointers::Integer),
        b"lp64f" => (Some(b"lp64f"), Pointers::Integer),
        b"lp64d" => (Some(b"lp64d"), Pointers::Integer),
        b"lp64e" => (Some(b"lp64e"), Pointers::Integer),
        b"ilp32" => (Some(b"ilp32"), Pointers::Integer),
        b"ilp32f" => (Some(b"ilp32f"), Pointers::Integer),
        b"ilp32d" => (Some(b"ilp32d"), Pointers::Integer),
        b"ilp32e" => (Some(b"ilp32e"), Pointers::Integer),
        b"l64pc128" => (Some(b"lp64"), Pointers::Capability),
        b"l64pc128f" => (Some(b"lp64f"), Pointers::Capability),
        b"l64pc128d" => (Some(b"lp64d"), Pointers::Capability),
        b"il32pc64" => (Some(b"ilp32"), Pointers::Capability),
        b"il32pc64f" => (Some(b"ilp32f"), Pointers::Capability),
        b"il32pc64d" => (Some(b"ilp32d"), Pointers::Capability),
        b"il32pc64e" => (Some(b"ilp32e"), Pointers::Capability),
        b"cheriot" | b"cheriot-baremetal" => (None, Pointers::Cheriot),
        _ => return None,
    };
    Some(a)
}

fn cheriot_cpu(cpu: &[u8]) -> bool {
    cpu == b"cheriot" || cpu == b"cheriot-ibex" || cpu == b"cheriot-kudu"
}

pub fn clang_triple(triple: &[u8]) -> Result<ClangTriple, &'static [u8]> {
    let freebsd_major = freebsd_major_version(triple);
    let purecap_vendor = contains_bytes(triple, b"-purecap-") || triple.ends_with(b"-purecap");
    if triple.starts_with(b"riscv64y") && (triple.len() == 8 || triple[8] == b'-') {
        return Ok(ClangTriple {
            default_march: b"rv64imafdc",
            default_mabi: Some(b"l64pc128d"),
            freebsd_major,
        });
    }
    if triple.starts_with(b"riscv64c") && (triple.len() == 8 || triple[8] == b'-') {
        return Ok(ClangTriple {
            default_march: b"rv64imac",
            default_mabi: Some(b"l64pc128"),
            freebsd_major,
        });
    }
    if triple.starts_with(b"riscv64") {
        return Ok(ClangTriple {
            default_march: b"rv64imac",
            default_mabi: if purecap_vendor {
                Some(b"l64pc128")
            } else {
                None
            },
            freebsd_major,
        });
    }
    if triple.starts_with(b"riscv32c") && (triple.len() == 8 || triple[8] == b'-') {
        return Ok(ClangTriple {
            default_march: b"rv32imac",
            default_mabi: Some(b"il32pc64"),
            freebsd_major,
        });
    }
    if triple.starts_with(b"riscv32") {
        return Ok(ClangTriple {
            default_march: b"rv32imac",
            default_mabi: if purecap_vendor {
                Some(b"il32pc64")
            } else {
                None
            },
            freebsd_major,
        });
    }
    Err(b"the --target triple is not a RISC-V one (riscv32-... or riscv64-...)")
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn freebsd_major_version(triple: &[u8]) -> u32 {
    let tag = b"freebsd";
    if triple.len() < tag.len() {
        return 0;
    }
    let mut i = 0;
    while i + tag.len() <= triple.len() {
        if &triple[i..i + tag.len()] == tag && (i == 0 || triple[i - 1] == b'-') {
            let mut j = i + tag.len();
            let mut major: u32 = 0;
            let mut digits = 0;
            while j < triple.len() && triple[j] >= b'0' && triple[j] <= b'9' {
                major = major
                    .saturating_mul(10)
                    .saturating_add((triple[j] - b'0') as u32);
                j += 1;
                digits += 1;
            }
            return if digits > 0 && major > 0 { major } else { 15 };
        }
        i += 1;
    }
    0
}

pub fn rust_triple(triple: &[u8]) -> Option<(Translated, &'static [u8])> {
    let mut k = 0;
    while k < TRIPLES.len() {
        let (name, march, mabi, mcpu, environment) = TRIPLES[k];
        if name == triple {
            return match translate(march, mabi, mcpu) {
                Ok(t) => Some((t, environment)),
                Err(_) => None,
            };
        }
        k += 1;
    }
    None
}

pub fn translate(
    march: Option<&[u8]>,
    mabi: Option<&[u8]>,
    mcpu: Option<&[u8]>,
) -> Result<Translated, &'static [u8]> {
    let (psabi, pointers) = match mabi {
        Some(v) => match abi(v) {
            Some(a) => a,
            None => return Err(b"-mabi names an ABI Cap does not have"),
        },
        None => (None, Pointers::Unsaid),
    };
    let cheriot_core = match mcpu {
        Some(c) if cheriot_cpu(c) => true,
        Some(_) => return Err(b"Cap knows only the CHERIoT cores by -mcpu"),
        None => false,
    };
    let mut t = Translated {
        name: [0; TARGET],
        length: 0,
        abi: None,
        allow_draft: None,
    };
    if march.is_none() && pointers != Pointers::Capability && pointers != Pointers::Cheriot {
        if cheriot_core {
            t.name[..CHERIOT.len()].copy_from_slice(CHERIOT);
            t.name[CHERIOT.len()..CHERIOT.len() + 9].copy_from_slice(b"_xcheriot");
            t.length = CHERIOT.len() + 9;
        }
        t.abi = psabi;
        return Ok(t);
    }
    let isa: &[u8] = match march {
        Some(m) => m,
        None if pointers == Pointers::Capability => DEFAULT_RV64,
        None => CHERIOT,
    };
    if isa == b"rv64y" || isa == b"rv64lya" {
        if cheriot_core || pointers == Pointers::Cheriot {
            return Err(b"-march=rv64y/rv64lya cannot be combined with CHERIoT");
        }
        if pointers == Pointers::Integer {
            return Err(b"-march=rv64y/rv64lya requires a pure-capability -mabi (l64pc128*)");
        }
        t.name[..isa.len()].copy_from_slice(isa);
        t.length = isa.len();
        t.abi = psabi;
        t.allow_draft = Some(Y_DRAFT);
        return Ok(t);
    }
    let mut first_end = 0;
    while first_end < isa.len() && isa[first_end] != b'_' {
        first_end += 1;
    }
    let first = &isa[..first_end];
    let mut letters_end = first.len();
    let mut i = 5.min(first.len());
    while i < first.len() {
        if first[i] == b'x' || first[i] == b'z' || first[i] == b's' {
            letters_end = i;
            break;
        }
        i += 1;
    }
    let mut cheri = false;
    let mut cheriot = cheriot_core || pointers == Pointers::Cheriot;
    let mut hybrid_hardware = false;
    let mut out = Out {
        bytes: [0; TARGET],
        length: 0,
        full: false,
    };
    let mut rest = Out {
        bytes: [0; TARGET],
        length: 0,
        full: false,
    };
    let glued = &first[letters_end..];
    if !glued.is_empty() {
        match glued {
            b"xcheri" | b"zcheripurecap" => cheri = true,
            b"zcherihybrid" => {
                cheri = true;
                hybrid_hardware = true;
            }
            b"xcheriot" => cheriot = true,
            _ => {
                rest.put(b"_");
                rest.put(glued);
            }
        }
    }
    let mut at = first_end;
    while at < isa.len() {
        at += 1;
        let start = at;
        while at < isa.len() && isa[at] != b'_' {
            at += 1;
        }
        let e = &isa[start..at];
        if e == b"xcheri" || e == b"zcheripurecap" {
            cheri = true;
        } else if e == b"zcherihybrid" {
            cheri = true;
            hybrid_hardware = true;
        } else if e == b"xcheriot" {
            cheriot = true;
        } else if e == b"zabhlrsc" || e == b"zcherilevels" {
            return Err(b"-march names an extension Cap does not have");
        } else if !e.is_empty() {
            rest.put(b"_");
            rest.put(e);
        }
    }
    if pointers == Pointers::Capability && !cheriot {
        cheri = true;
    }
    out.put(&first[..letters_end]);
    if cheri && !first[letters_end.saturating_sub(1)..].starts_with(b"y") {
        out.put(b"y");
    }
    if hybrid_hardware {
        out.put(b"_zyhybrid");
    }
    out.put(&rest.bytes[..rest.length]);
    if cheriot {
        out.put(b"_xcheriot");
    }
    if cheri && (pointers == Pointers::Integer || pointers == Pointers::Unsaid) {
        out.put(b"-hybrid");
    }
    if out.full || rest.full {
        return Err(b"the target name is too long");
    }
    t.name = out.bytes;
    t.length = out.length;
    t.abi = psabi;
    if cheri {
        t.allow_draft = Some(Y_DRAFT);
    }
    Ok(t)
}

pub fn write_rust_triples(system: &mut System, file: File) {
    let mut k = 0;
    while k < TRIPLES.len() {
        let (name, _, _, _, _) = TRIPLES[k];
        let _ = system.write(file, name);
        let _ = system.write(file, b"\n");
        k += 1;
    }
}
