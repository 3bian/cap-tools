// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::number;

use crate::debug::capability::DecodedCapability;
use crate::debug::dwarf::FILE_NAME;
use crate::debug::elf::ElfFile;
use crate::error::Error;
use crate::machine::hart::Hart;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::TrapCause;

const NAME_LIMIT: usize = 256;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Symbolizer {
    elf: ElfFile,
    loaded: bool,
}

impl Symbolizer {
    pub const EMPTY: Symbolizer = Symbolizer {
        elf: ElfFile::EMPTY,
        loaded: false,
    };

    pub fn format_trap(
        &self,
        hart: &Hart,
        cause: TrapCause,
        pc: u64,
        tval: u64,
        word: u32,
        out: &mut [u8],
    ) -> usize {
        let mut n = 0usize;
        append_bytes(out, &mut n, b"cap-riscv: trap ");
        append_bytes(out, &mut n, cause.name());
        append_bytes(out, &mut n, b" at ");
        append_hex(out, &mut n, pc);
        if self.loaded {
            let mut resolved = [0u8; 384];
            let rlen = self.resolve(pc, &mut resolved);
            if rlen > 0 {
                append_bytes(out, &mut n, b" (");
                append_bytes(out, &mut n, &resolved[..rlen]);
                append_bytes(out, &mut n, b")");
            }
        }
        append_bytes(out, &mut n, b" value=");
        append_hex(out, &mut n, tval);
        if hart.y {
            let pcc = hart.y_registers.pcc;
            let decoded = DecodedCapability::from_rvy(pcc.tag, pcc.address, pcc.metadata);
            append_bytes(out, &mut n, b" pcc=[");
            append_cap(out, &mut n, &decoded);
            append_bytes(out, &mut n, b"]");
            if is_capability_cause(cause) {
                let rs1 = ((word >> 15) & 31) as usize;
                if rs1 > 0 && rs1 < 32 {
                    let reg = DecodedCapability::from_rvy(
                        (hart.tags & (1u32 << rs1)) != 0,
                        hart.registers[rs1],
                        hart.metadata[rs1],
                    );
                    append_bytes(out, &mut n, b" c");
                    append_decimal(out, &mut n, rs1 as u64);
                    append_bytes(out, &mut n, b"=[");
                    append_cap(out, &mut n, &reg);
                    append_bounds_delta(out, &mut n, &reg, tval);
                    append_bytes(out, &mut n, b"]");
                }
            }
        } else if hart.capabilities {
            let pcc = hart.capability_registers.pcc;
            let decoded = DecodedCapability::from_cheriot(pcc.tag, pcc.encode());
            append_bytes(out, &mut n, b" pcc=[");
            append_cap(out, &mut n, &decoded);
            append_bytes(out, &mut n, b"]");
            if is_capability_cause(cause) {
                let rs1 = ((word >> 15) & 31) as usize;
                let limit = if hart.embedded { 16 } else { 32 };
                if rs1 > 0 && rs1 < limit {
                    let encoded = (hart.metadata[rs1] << 32) | (hart.registers[rs1] & 0xffff_ffff);
                    let reg =
                        DecodedCapability::from_cheriot((hart.tags & (1u32 << rs1)) != 0, encoded);
                    append_bytes(out, &mut n, b" c");
                    append_decimal(out, &mut n, rs1 as u64);
                    append_bytes(out, &mut n, b"=[");
                    append_cap(out, &mut n, &reg);
                    append_bounds_delta(out, &mut n, &reg, tval);
                    append_bytes(out, &mut n, b"]");
                }
            }
        }
        append_bytes(out, &mut n, b"\n");
        n
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn load(system: &mut System, path: &[u8]) -> Result<Symbolizer, Error> {
        let elf = ElfFile::load(system, path, true)?;
        Ok(Symbolizer { elf, loaded: true })
    }

    pub fn load_optional(system: &mut System, path: &[u8]) -> Symbolizer {
        match ElfFile::load(system, path, true) {
            Ok(mut elf) => {
                if elf.symbol_count() == 0 && elf.lines.is_empty() {
                    elf.release();
                    Symbolizer::EMPTY
                } else {
                    Symbolizer { elf, loaded: true }
                }
            }
            Err(_) => Symbolizer::EMPTY,
        }
    }

    pub fn release(&mut self) {
        if self.loaded {
            self.elf.release();
            self.loaded = false;
        }
    }

    pub fn resolve(&self, address: u64, out: &mut [u8]) -> usize {
        if !self.loaded {
            return 0;
        }
        let mut best_name = [0u8; NAME_LIMIT];
        let mut best_len = 0usize;
        let mut best_delta = u64::MAX;
        let mut best_exact_range = false;
        let mut name_buf = [0u8; NAME_LIMIT];
        let mut at = 0usize;
        let mut index = 0usize;
        while index < self.elf.symbol_count() {
            let sym = self.elf.symbol_at(at);
            let nlen = self.elf.symbol_name(&sym, &mut name_buf);
            if nlen > 0 && sym.address <= address && !is_mapping_symbol(&name_buf[..nlen]) {
                let delta = address - sym.address;
                let in_range = sym.size > 0 && delta < sym.size;
                let better = if in_range && !best_exact_range {
                    true
                } else if !in_range && best_exact_range {
                    false
                } else {
                    delta < best_delta
                };
                if better {
                    best_exact_range = in_range;
                    best_delta = delta;
                    best_len = nlen;
                    best_name[..nlen].copy_from_slice(&name_buf[..nlen]);
                }
            }
            at = self.elf.next_symbol(&sym);
            index += 1;
        }
        let mut n = 0usize;
        if best_len > 0 {
            append_bytes(out, &mut n, &best_name[..best_len]);
            if best_delta > 0 {
                append_bytes(out, &mut n, b"+");
                append_hex(out, &mut n, best_delta);
            }
        }
        if let Some(row) = self.elf.lines.location(address) {
            let mut fbuf = [0u8; FILE_NAME];
            let flen = self.elf.lines.file_name(row.file, &mut fbuf);
            if flen > 0 {
                if n > 0 {
                    append_bytes(out, &mut n, b" ");
                }
                append_bytes(out, &mut n, &fbuf[..flen]);
                append_bytes(out, &mut n, b":");
                append_decimal(out, &mut n, row.line);
            }
        }
        n
    }
}

fn append_bounds_delta(out: &mut [u8], pos: &mut usize, cap: &DecodedCapability, tval: u64) {
    let target = if tval != 0 { tval } else { cap.addr };
    let target128 = u128::from(target);
    let base128 = u128::from(cap.base);
    if target128 < base128 {
        append_bytes(out, pos, b" delta=-");
        append_hex_u128(out, pos, base128 - target128);
    } else if target128 >= cap.top {
        append_bytes(out, pos, b" delta=+");
        append_hex_u128(out, pos, target128 - cap.top);
    }
}

fn append_bytes(out: &mut [u8], pos: &mut usize, src: &[u8]) {
    let mut i = 0;
    while i < src.len() && *pos < out.len() {
        out[*pos] = src[i];
        *pos += 1;
        i += 1;
    }
}

fn append_cap(out: &mut [u8], pos: &mut usize, cap: &DecodedCapability) {
    append_bytes(out, pos, b"tag=");
    append_bytes(out, pos, if cap.tag { b"1" } else { b"0" });
    append_bytes(out, pos, b" addr=");
    append_hex(out, pos, cap.addr);
    append_bytes(out, pos, b" base=");
    append_hex(out, pos, cap.base);
    append_bytes(out, pos, b" top=");
    append_hex_u128(out, pos, cap.top);
    append_bytes(out, pos, b" perms=");
    append_bytes(out, pos, cap.perms_bytes());
    append_bytes(out, pos, b" sealed=");
    append_bytes(out, pos, if cap.sealed { b"1" } else { b"0" });
}

fn append_decimal(out: &mut [u8], pos: &mut usize, value: u64) {
    let mut tmp = [0u8; 24];
    let len = number::decimal(value, &mut tmp);
    append_bytes(out, pos, &tmp[..len]);
}

fn append_hex(out: &mut [u8], pos: &mut usize, value: u64) {
    let mut tmp = [0u8; 20];
    let len = number::hex(value, b"0x", &mut tmp);
    append_bytes(out, pos, &tmp[..len]);
}

fn append_hex_u128(out: &mut [u8], pos: &mut usize, value: u128) {
    if value <= u128::from(u64::MAX) {
        let mut tmp = [0u8; 20];
        let len = number::hex(value as u64, b"0x", &mut tmp);
        append_bytes(out, pos, &tmp[..len]);
        return;
    }
    let hi = (value >> 64) as u64;
    let lo = value as u64;
    let mut tmp = [0u8; 20];
    let hlen = number::hex(hi, b"0x", &mut tmp);
    append_bytes(out, pos, &tmp[..hlen]);
    let mut shift = 60;
    loop {
        let nibble = ((lo >> shift) & 0xf) as usize;
        append_bytes(out, pos, &[b"0123456789abcdef"[nibble]]);
        if shift == 0 {
            break;
        }
        shift -= 4;
    }
}

fn is_capability_cause(cause: TrapCause) -> bool {
    match cause {
        TrapCause::Exception(
            ExceptionCause::Cheri
            | ExceptionCause::CheriInstructionAccess
            | ExceptionCause::CheriLoadAccess
            | ExceptionCause::CheriLoadPageFault
            | ExceptionCause::CheriStoreAccess
            | ExceptionCause::CheriStorePageFault,
        ) => true,
        _ => false,
    }
}

fn is_mapping_symbol(name: &[u8]) -> bool {
    name.len() >= 2 && name[0] == b'$' && (name[1] == b'x' || name[1] == b'd' || name[1] == b'a')
}
