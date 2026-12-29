// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::reader::Reader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;

use crate::check::Reject;

use super::MAX_CODE;
use super::code_bytes::CodeBytes;
use super::target_isa::TargetIsa;

pub fn load_rv64_set(system: &mut System, set: &mut Set) -> Result<(), Reject> {
    load_target_set(system, TargetIsa::Rv64Imc, set)
}

pub fn load_target_set(system: &mut System, isa: TargetIsa, set: &mut Set) -> Result<(), Reject> {
    let dir = b"/tmp";
    let (flavour, triple): (Flavour, &[u8]) = match isa {
        TargetIsa::Rv64Imc => (Flavour::Plain, b"rv64imc"),
        TargetIsa::Rv64Imcy => (Flavour::Y, b"rv64imcy"),
        TargetIsa::Cheriot => (Flavour::Cheriot, b"rv32emc_xcheriot"),
    };
    if Tables::load(system, dir, flavour, set).is_err() {
        return Err(Reject::Rv64Failed);
    }
    let mut target = Target::new();
    if target.parse(b"--target", triple).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if isa == TargetIsa::Rv64Imcy && target.parse(b"--allow-draft", b"y=0.9.10").is_err() {
        return Err(Reject::Rv64Failed);
    }
    if target.check(system, dir).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if set.select(&target).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if set.validate().is_err() {
        return Err(Reject::Rv64Failed);
    }
    Ok(())
}

pub fn read_symbol_code(
    system: &mut System,
    obj_path: &[u8],
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    read_symbol_code_for_isa(system, TargetIsa::Rv64Imc, obj_path, sym_name, out)
}

pub fn read_symbol_code_for_isa(
    system: &mut System,
    isa: TargetIsa,
    obj_path: &[u8],
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    let fd = match system.open(obj_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let mut input = match Input::new(system, fd, None, 8) {
        Ok(w) => w,
        Err(_) => {
            system.close(fd);
            return Err(Reject::Rv64Failed);
        }
    };
    let res = read_symbol_code_inner(system, isa, &mut input, sym_name, out);
    system.close(fd);
    res
}

pub(super) fn read_symbol_code_inner(
    system: &mut System,
    isa: TargetIsa,
    input: &mut Input,
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    let reader = match Reader::new(system, input, 0) {
        Ok(r) => r,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let hdr = reader.header();
    if hdr.bits != isa.elf_bits() || hdr.machine != 243 {
        return Err(Reject::Rv64Failed);
    }
    let mut symtab_idx: Option<u32> = None;
    let mut s = 1u32;
    while s < hdr.section_count {
        let sec = match reader.section(system, input, s) {
            Ok(v) => v,
            Err(_) => return Err(Reject::Rv64Failed),
        };
        if sec.kind == SectionType::Symtab {
            symtab_idx = Some(s);
            break;
        }
        s += 1;
    }
    let symtab_i = match symtab_idx {
        Some(i) => i,
        None => return Err(Reject::Rv64Failed),
    };
    let symtab = match reader.section(system, input, symtab_i) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let strtab = match reader.section(system, input, symtab.link) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };

    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
    let mut first = 0u64;
    let mut name_buf = [0u8; 256];
    let mut found: Option<Symbol> = None;
    loop {
        let n = match reader.symbols(system, input, &symtab, first, &mut syms) {
            Ok(k) => k,
            Err(_) => return Err(Reject::Rv64Failed),
        };
        if n == 0 {
            break;
        }
        let mut i = 0;
        while i < n {
            let sym = syms[i];
            if sym.name != 0
                && sym.section != 0
                && sym.size > 0
                && let Ok(len) = reader.name(system, input, &strtab, sym.name, &mut name_buf)
                && &name_buf[..len] == sym_name
            {
                found = Some(sym);
                break;
            }
            i += 1;
        }
        if found.is_some() {
            break;
        }
        first += n as u64;
    }

    let sym = match found {
        Some(s) => s,
        None => return Err(Reject::Rv64Failed),
    };
    let code_sec = match reader.section(system, input, sym.section) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    if sym.size as usize > MAX_CODE || sym.value + sym.size > code_sec.size {
        return Err(Reject::Rv64Failed);
    }
    let len = sym.size as usize;
    if reader
        .bytes(
            system,
            input,
            code_sec.offset + sym.value,
            &mut out.bytes[..len],
        )
        .is_err()
    {
        return Err(Reject::Rv64Failed);
    }
    out.len = len;
    Ok(())
}
