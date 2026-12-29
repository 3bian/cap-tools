// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::abi::Abi;
use cap_common::target::environment::Environment;
use cap_common::target::extensions::Extensions;
use cap_common::target::model::Model;
use cap_common::target::target::Target;

use crate::parse::dialect::Dialect;

use super::switches::Switches;

#[derive(Clone, Copy)]
pub struct Conditions {
    cheriot: bool,
    pub capabilities: bool,
    sixty_four: bool,
    linux: bool,
    hosted: bool,
    pub(crate) short_wchar: bool,
    gnu: bool,
    signed_char: bool,
    medany: bool,
    float_double: bool,
    float_single: bool,
    rve: bool,
    extensions: Extensions,
}

impl Conditions {
    pub fn hold(&self, list: &[u8]) -> bool {
        let mut at = 0;
        while at < list.len() {
            while at < list.len() && (list[at] == b' ' || list[at] == b':') {
                at += 1;
            }
            let start = at;
            while at < list.len() && list[at] != b' ' {
                at += 1;
            }
            if start == at {
                break;
            }
            let word = &list[start..at];
            let (negated, fact) = if word.starts_with(b"no-") {
                (true, &word[3..])
            } else {
                (false, word)
            };
            if self.fact(fact) == negated {
                return false;
            }
        }
        true
    }

    pub fn new(dialect: &Dialect, target: &Target, switches: Switches) -> Conditions {
        let abi = match target.abi {
            Some(a) => a,
            None => Abi::Lp64,
        };
        let caps = target.capabilities;
        let cheriot = caps.cheriot_hardware() && caps.purecap();
        Conditions {
            cheriot,
            capabilities: caps.exist(),
            sixty_four: abi.bits() == 64,
            linux: target.environment != Environment::Freestanding && !cheriot,
            hosted: target.environment == Environment::Hosted,
            short_wchar: switches.short_wchar,
            gnu: dialect.gnu,
            signed_char: switches.signed_char,
            medany: target.model == Model::Medany,
            float_double: abi.float() == Some(b"d"),
            float_single: abi.float() == Some(b"f"),
            rve: abi.embedded(),
            extensions: target.isa.extensions,
        }
    }

    pub(super) fn fact(&self, fact: &[u8]) -> bool {
        match fact {
            b"cheriot" => self.cheriot,
            b"64" => self.sixty_four,
            b"linux" => self.linux,
            b"hosted" => self.hosted,
            b"short-wchar" => self.short_wchar,
            b"gnu" => self.gnu,
            b"signed-char" => self.signed_char,
            b"medany" => self.medany,
            b"float-double" => self.float_double,
            b"float-single" => self.float_single,
            b"rve" => self.rve,
            _ => fact.starts_with(b"x/") && self.extensions.has(&fact[2..]),
        }
    }
}
