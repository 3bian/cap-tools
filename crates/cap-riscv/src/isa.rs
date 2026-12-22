// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod decode;
pub mod instructions;

use cap_common::system::system::System;
use cap_common::target::capabilities::Checked;
use cap_common::target::problem::Problem;
use cap_common::target::target::Target;

use crate::cli::ExitStatus;
use crate::cli::similarity;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Isa {
    pub extensions: u64,
    pub xlen: Xlen,
}

const MISA_LETTERS: &[u8] = b"iemafdcvy";

impl Isa {
    pub const BLANK: Isa = Isa {
        extensions: 0,
        xlen: Xlen::Rv32,
    };

    pub fn add(&mut self, extension: Extension) {
        self.extensions |= extension.bit();
    }

    pub fn canonical(&self, text: &mut Phrase) {
        text.add(b"rv");
        text.decimal(self.xlen.bits() as u64);
        let mut letter = 0;
        while letter < MISA_LETTERS.len() {
            let wanted = MISA_LETTERS[letter];
            letter += 1;
            if wanted == b'i' && self.has(Extension::E) {
                continue;
            }
            let mut index = 0;
            while index < Extension::ALL.len() {
                let extension = Extension::ALL[index];
                if self.has(extension) && extension.misa_letter() == Some(wanted) {
                    text.byte(wanted);
                }
                index += 1;
            }
        }
        let mut vendor = 0;
        while vendor < 2 {
            let mut index = 0;
            while index < Extension::ALL.len() {
                let extension = Extension::ALL[index];
                let is_vendor = extension.name().starts_with(b"x");
                if self.has(extension)
                    && extension.misa_letter().is_none()
                    && is_vendor == (vendor == 1)
                {
                    text.byte(b'_');
                    text.add(extension.name());
                }
                index += 1;
            }
            vendor += 1;
        }
    }

    pub fn parse_target(target: &[u8], privileges: &[u8]) -> Result<Isa, Error> {
        let mut system = System::new();
        let mut parsed = Target::new();
        if let Err(problem) = parsed.parse(b"--target", target) {
            return Err(from_problem(&problem));
        }
        if let Err(problem) = parsed.check(&mut system, b".") {
            return Err(from_problem(&problem));
        }
        if parsed.capabilities.checked == Checked::Software {
            let mut without = Phrase::of(&[b"give `--target "]);
            let suffix: &[u8] = b"-softcaps";
            let mut index = 0;
            while index < target.len() {
                let rest = &target[index..];
                if rest.len() >= suffix.len() && lower_equal(&rest[..suffix.len()], suffix) {
                    index += suffix.len();
                    continue;
                }
                without.byte(target[index].to_ascii_lowercase());
                index += 1;
            }
            without.byte(b'`');
            return Err(Error::refused(
                b"`-softcaps` says how Cap compiles capabilities, not what the machine is",
            )
            .with_code(codes::TARGET)
            .with_help(without.bytes()));
        }
        Isa::from_target(&parsed, privileges)
    }

    pub fn parse(text: &[u8], privileges: &[u8]) -> Result<Isa, Error> {
        let mut index = 0;
        while index < text.len() {
            if text[index] == b'-' {
                return Err(Error::of(
                    ExitStatus::Refused,
                    &[b"`", text, b"` is not an ISA string"],
                )
                .with_code(codes::TARGET));
            }
            index += 1;
        }
        Isa::parse_target(text, privileges)
    }

    fn from_target(target: &Target, privileges: &[u8]) -> Result<Isa, Error> {
        let xlen = if target.isa.bits == 32 {
            Xlen::Rv32
        } else {
            Xlen::Rv64
        };
        let mut isa = Isa {
            extensions: 0,
            xlen,
        };
        isa.add(Extension::I);
        if target.isa.embedded {
            isa.add(Extension::E);
        }
        let mut index = 0;
        while index < target.isa.extensions.length() {
            let name = target.isa.extensions.get(index);
            match Extension::from_name(name) {
                Some(extension) => isa.add(extension),
                None if !target.named.extensions.has(name) || name == b"b" => {}
                None => {
                    return Err(Error::not_built(
                        Phrase::of(&[b"the `", name, b"` extension"]).bytes(),
                    ));
                }
            }
            index += 1;
        }
        if privileges == b"mu" {
            isa.add(Extension::U);
        } else if privileges == b"msu" {
            isa.add(Extension::S);
            isa.add(Extension::U);
        } else if privileges != b"m" {
            return Err(similarity::refuse_value(
                b"privileges",
                privileges,
                &[b"m", b"mu", b"msu"],
            ));
        }
        if isa.has(Extension::Zfh) {
            isa.add(Extension::Zfhmin);
        }
        if isa.has(Extension::Zhinx) {
            isa.add(Extension::Zhinxmin);
        }
        if isa.has(Extension::V) {
            isa.add(Extension::Zicsr);
        }
        Ok(isa)
    }

    pub fn has(&self, extension: Extension) -> bool {
        self.extensions & extension.bit() != 0
    }

    pub fn misa(&self) -> u64 {
        let mut value = self.xlen.machine_xlen_field() << (self.xlen.bits() - 2);
        let mut index = 0;
        while index < Extension::ALL.len() {
            let extension = Extension::ALL[index];
            index += 1;
            if !self.has(extension) || (extension == Extension::I && self.has(Extension::E)) {
                continue;
            }
            if let Some(letter) = extension.misa_letter() {
                value |= 1 << (letter - b'a') as u64;
            }
        }
        if self.has(Extension::Xcheriot) {
            value |= 1 << (b'x' - b'a') as u64;
        }
        if self.has(Extension::Zba) && self.has(Extension::Zbb) && self.has(Extension::Zbs) {
            value |= 1 << 1;
        }
        value
    }
}

fn lower_equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut index = 0;
    while index < a.len() {
        if a[index].to_ascii_lowercase() != b[index] {
            return false;
        }
        index += 1;
    }
    true
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Extension {
    A,
    C,
    D,
    E,
    F,
    I,
    M,
    S,
    Sdext,
    Sdtrig,
    U,
    V,
    Xcheriot,
    Y,
    Zba,
    Zbb,
    Zbc,
    Zbs,
    Zcb,
    Zdinx,
    Zfa,
    Zfh,
    Zfhmin,
    Zfinx,
    Zhinx,
    Zhinxmin,
    Zicond,
    Zicsr,
    Zifencei,
    Zyhybrid,
}

impl Extension {
    pub const ALL: &'static [Extension] = &[
        Extension::A,
        Extension::C,
        Extension::D,
        Extension::E,
        Extension::F,
        Extension::I,
        Extension::M,
        Extension::S,
        Extension::Sdext,
        Extension::Sdtrig,
        Extension::U,
        Extension::V,
        Extension::Xcheriot,
        Extension::Y,
        Extension::Zba,
        Extension::Zbb,
        Extension::Zbc,
        Extension::Zbs,
        Extension::Zcb,
        Extension::Zdinx,
        Extension::Zfa,
        Extension::Zfh,
        Extension::Zfhmin,
        Extension::Zfinx,
        Extension::Zhinx,
        Extension::Zhinxmin,
        Extension::Zicond,
        Extension::Zicsr,
        Extension::Zifencei,
        Extension::Zyhybrid,
    ];

    pub fn bit(self) -> u64 {
        1 << (self as u32)
    }

    pub fn from_name(name: &[u8]) -> Option<Extension> {
        match name {
            b"a" => Some(Extension::A),
            b"c" => Some(Extension::C),
            b"d" => Some(Extension::D),
            b"e" => Some(Extension::E),
            b"f" => Some(Extension::F),
            b"i" => Some(Extension::I),
            b"m" => Some(Extension::M),
            b"sdext" => Some(Extension::Sdext),
            b"sdtrig" => Some(Extension::Sdtrig),
            b"v" => Some(Extension::V),
            b"xcheriot" => Some(Extension::Xcheriot),
            b"y" => Some(Extension::Y),
            b"zba" => Some(Extension::Zba),
            b"zbb" => Some(Extension::Zbb),
            b"zbc" => Some(Extension::Zbc),
            b"zbs" => Some(Extension::Zbs),
            b"zcb" => Some(Extension::Zcb),
            b"zdinx" => Some(Extension::Zdinx),
            b"zfa" => Some(Extension::Zfa),
            b"zfh" => Some(Extension::Zfh),
            b"zfhmin" => Some(Extension::Zfhmin),
            b"zfinx" => Some(Extension::Zfinx),
            b"zhinx" => Some(Extension::Zhinx),
            b"zhinxmin" => Some(Extension::Zhinxmin),
            b"zicond" => Some(Extension::Zicond),
            b"zicsr" => Some(Extension::Zicsr),
            b"zifencei" => Some(Extension::Zifencei),
            b"zyhybrid" => Some(Extension::Zyhybrid),
            _ => None,
        }
    }

    pub fn misa_letter(&self) -> Option<u8> {
        match self {
            Extension::A => Some(b'a'),
            Extension::C => Some(b'c'),
            Extension::D => Some(b'd'),
            Extension::E => Some(b'e'),
            Extension::F => Some(b'f'),
            Extension::I => Some(b'i'),
            Extension::M => Some(b'm'),
            Extension::S => Some(b's'),
            Extension::U => Some(b'u'),
            Extension::V => Some(b'v'),
            Extension::Y => Some(b'y'),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            Extension::A => b"a",
            Extension::C => b"c",
            Extension::D => b"d",
            Extension::E => b"e",
            Extension::F => b"f",
            Extension::I => b"i",
            Extension::M => b"m",
            Extension::S => b"s",
            Extension::Sdext => b"sdext",
            Extension::Sdtrig => b"sdtrig",
            Extension::U => b"u",
            Extension::V => b"v",
            Extension::Xcheriot => b"xcheriot",
            Extension::Y => b"y",
            Extension::Zba => b"zba",
            Extension::Zbb => b"zbb",
            Extension::Zbc => b"zbc",
            Extension::Zbs => b"zbs",
            Extension::Zcb => b"zcb",
            Extension::Zdinx => b"zdinx",
            Extension::Zfa => b"zfa",
            Extension::Zfh => b"zfh",
            Extension::Zfhmin => b"zfhmin",
            Extension::Zfinx => b"zfinx",
            Extension::Zhinx => b"zhinx",
            Extension::Zhinxmin => b"zhinxmin",
            Extension::Zicond => b"zicond",
            Extension::Zicsr => b"zicsr",
            Extension::Zifencei => b"zifencei",
            Extension::Zyhybrid => b"zyhybrid",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Xlen {
    Rv32,
    Rv64,
}

impl Xlen {
    pub fn bits(&self) -> u32 {
        match self {
            Xlen::Rv32 => 32,
            Xlen::Rv64 => 64,
        }
    }

    pub fn machine_xlen_field(&self) -> u64 {
        match self {
            Xlen::Rv32 => 1,
            Xlen::Rv64 => 2,
        }
    }

    pub fn normalize(&self, value: u64) -> u64 {
        match self {
            Xlen::Rv32 => value as u32 as i32 as i64 as u64,
            Xlen::Rv64 => value,
        }
    }

    pub fn shift_mask(&self) -> u64 {
        match self {
            Xlen::Rv32 => 31,
            Xlen::Rv64 => 63,
        }
    }

    pub fn unsigned(&self, value: u64) -> u64 {
        match self {
            Xlen::Rv32 => value & 0xffff_ffff,
            Xlen::Rv64 => value,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Bases {
    Both,
    Only32,
    Only64,
}

impl Bases {
    pub fn includes(&self, xlen: Xlen) -> bool {
        match (self, xlen) {
            (Bases::Both, _) | (Bases::Only32, Xlen::Rv32) | (Bases::Only64, Xlen::Rv64) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Privilege {
    User,
    Supervisor,
    Machine,
}

impl Privilege {
    pub fn bits(&self) -> u64 {
        match self {
            Privilege::Machine => 3,
            Privilege::Supervisor => 1,
            Privilege::User => 0,
        }
    }

    pub fn from_bits(bits: u64) -> Option<Privilege> {
        match bits {
            0 => Some(Privilege::User),
            1 => Some(Privilege::Supervisor),
            3 => Some(Privilege::Machine),
            _ => None,
        }
    }

    pub fn letter(&self) -> &'static [u8] {
        match self {
            Privilege::Machine => b"M",
            Privilege::Supervisor => b"S",
            Privilege::User => b"U",
        }
    }
}

fn from_problem(problem: &Problem) -> Error {
    Error::refused(problem.text()).with_code(problem.code)
}
