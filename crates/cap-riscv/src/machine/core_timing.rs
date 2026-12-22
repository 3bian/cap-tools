// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::similarity;
use crate::error::Error;
use crate::error::Phrase;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Xlen;
use crate::machine::CapabilityKind;

const ATOMIC: u32 = 0x2f;
const BRANCH: u32 = 0x63;
const BRANCH_TAKEN: u64 = 2;
const CAPABILITY: u32 = 0x7b;
const CVA6_DIVIDE: u64 = 63;
const CVA6_MEMORY: u64 = 1;
const CVA6_MULTIPLY: u64 = 1;
const DIVIDE: u64 = 36;
const DIVIDE_BY_ZERO: u64 = 1;
const FENCE: u32 = 0x0f;
const FLOAT_LOAD: u32 = 0x07;
const FLOAT_STORE: u32 = 0x27;
const FENCE_INSTRUCTION: u32 = 1;
const JUMP: u64 = 1;
const JUMP_AND_LINK: u32 = 0x6f;
const JUMP_AND_LINK_REGISTER: u32 = 0x67;
const LOAD: u32 = 0x03;
const MEMORY: u64 = 1;
const MULTIPLY: u64 = 2;
const MULTIPLY_FUNCTION: u32 = 1;
const MULTIPLY_HIGH: u64 = 3;
const OPERATION: u32 = 0x33;
const OPERATION_WORD: u32 = 0x3b;
const PIPELINE_FLUSH: u64 = 1;
const STORE: u32 = 0x23;
const SYSTEM: u32 = 0x73;
const MSCRATCH: u32 = 0x340;
const MEPC: u32 = 0x341;

fn is_ibex_extension(extension: Extension) -> bool {
    match extension {
        Extension::C
        | Extension::E
        | Extension::I
        | Extension::M
        | Extension::Sdext
        | Extension::Sdtrig
        | Extension::U
        | Extension::Zicsr
        | Extension::Zifencei => true,
        _ => false,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CoreTiming {
    Cva6,
    Ibex,
    Plain,
}

impl CoreTiming {
    pub fn branch_taken(word: u32, first: u64, second: u64) -> bool {
        if word & 0x7f != BRANCH {
            return false;
        }
        match (word >> 12) & 7 {
            0 => first == second,
            1 => first != second,
            4 => first.cast_signed() < second.cast_signed(),
            5 => first.cast_signed() >= second.cast_signed(),
            6 => first < second,
            _ => first >= second,
        }
    }

    pub fn cva6_stall(word: u32) -> u64 {
        let opcode = word & 0x7f;
        let function = (word >> 12) & 7;
        match opcode {
            LOAD | STORE | FLOAT_LOAD | FLOAT_STORE | ATOMIC => CVA6_MEMORY,
            CAPABILITY if function >= 1 && function <= 3 => CVA6_MEMORY,
            OPERATION | OPERATION_WORD if word >> 25 == MULTIPLY_FUNCTION => {
                if function < 4 {
                    CVA6_MULTIPLY
                } else {
                    CVA6_DIVIDE
                }
            }
            _ => 0,
        }
    }

    pub fn check(self, isa: &Isa, capabilities: CapabilityKind) -> Result<(), Error> {
        if self == CoreTiming::Plain {
            return Ok(());
        }
        if self == CoreTiming::Cva6 {
            if isa.xlen != Xlen::Rv64 || capabilities == CapabilityKind::Cheriot {
                return Err(Error::refused(b"`--core cva6` is a 64-bit core")
                    .with_help(b"give an `rv64` target, as `--target rv64imafdc_zicsr_zifencei`"));
            }
            return Ok(());
        }
        if capabilities == CapabilityKind::Cheriot {
            return Err(Error::not_built(
                b"`--core ibex` on `cheriot`: CHERIoT Ibex's timing is not written down",
            ));
        }
        if isa.xlen != Xlen::Rv32 {
            return Err(Error::refused(b"`--core ibex` is a 32-bit core")
                .with_help(b"give an `rv32` target, as `--target rv32imc_zicsr_zifencei`"));
        }
        let mut index = 0;
        while index < Extension::ALL.len() {
            let extension = Extension::ALL[index];
            if isa.has(extension) && !is_ibex_extension(extension) {
                let text = Phrase::of(&[
                    b"`--core ibex` has no `",
                    extension.name(),
                    b"`: Ibex's `small` configuration is rv32imc with zicsr, zifencei and sdtrig",
                ]);
                return Err(Error::refused(text.bytes()));
            }
            index += 1;
        }
        Ok(())
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            CoreTiming::Cva6 => b"cva6",
            CoreTiming::Ibex => b"ibex",
            CoreTiming::Plain => b"plain",
        }
    }

    pub fn parse(text: &[u8]) -> Result<CoreTiming, Error> {
        if text == b"cva6" {
            Ok(CoreTiming::Cva6)
        } else if text == b"ibex" {
            Ok(CoreTiming::Ibex)
        } else if text == b"plain" {
            Ok(CoreTiming::Plain)
        } else {
            Err(similarity::refuse_value(
                b"core",
                text,
                &[b"plain", b"ibex", b"cva6"],
            ))
        }
    }

    pub fn stall(self, word: u32, taken: bool, divisor_zero: bool, csr_written: bool) -> u64 {
        if self == CoreTiming::Plain {
            return 0;
        }
        if self == CoreTiming::Cva6 {
            return CoreTiming::cva6_stall(word);
        }
        let opcode = word & 0x7f;
        let function = (word >> 12) & 7;
        match opcode {
            LOAD | STORE => MEMORY,
            JUMP_AND_LINK | JUMP_AND_LINK_REGISTER => JUMP,
            BRANCH if taken => BRANCH_TAKEN,
            FENCE if function == FENCE_INSTRUCTION => JUMP,
            OPERATION if word >> 25 == MULTIPLY_FUNCTION => match function {
                0 => MULTIPLY,
                1..=3 => MULTIPLY_HIGH,
                _ if divisor_zero => DIVIDE_BY_ZERO,
                _ => DIVIDE,
            },
            SYSTEM
                if function != 0 && csr_written && word >> 20 != MSCRATCH && word >> 20 != MEPC =>
            {
                PIPELINE_FLUSH
            }

            _ => 0,
        }
    }
}
