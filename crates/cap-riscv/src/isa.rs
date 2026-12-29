// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bases;
pub mod decode;
pub mod extension;
pub mod instructions;
pub mod privilege;
pub mod xlen;

use cap_common::system::system::System;
use cap_common::target::capabilities::Checked;
use cap_common::target::problem::Problem;
use cap_common::target::target::Target;

use crate::cli::ExitStatus;
use crate::cli::similarity;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
pub use crate::isa::bases::Bases;
pub use crate::isa::extension::Extension;
pub use crate::isa::privilege::Privilege;
pub use crate::isa::xlen::Xlen;

const MISA_LETTERS: &[u8] = b"iemafdcvy";

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Isa {
    pub extensions: u64,
    pub xlen: Xlen,
}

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
}

fn from_problem(problem: &Problem) -> Error {
    Error::refused(problem.text()).with_code(problem.code)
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
