// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! An ISA string: `rv32`/`rv64`, a base letter, single-letter extensions in
//! any order, then `_`-separated multi-letter extensions in any order
//! (draft section 7.1). Capability hardware is named in it (design D23): `y`
//! (RVY), a single letter, and `zyhybrid` and `xcheriot`.

use super::extensions::Extensions;
use super::problem::Problem;

/// Single-letter extensions, in the order a canonical string lists them;
/// `y` last.
pub const LETTERS: &[u8] = b"mafdqlcbjtpvnhy";

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Isa {
    pub bits: u32,
    pub embedded: bool,
    pub extensions: Extensions,
}

fn letter(b: u8) -> bool {
    let mut i = 0;
    while i < LETTERS.len() {
        if LETTERS[i] == b {
            return true;
        }
        i += 1;
    }
    false
}

fn bad(text: &[u8], why: &[u8]) -> Problem {
    Problem::new(b"C004", &[b"ISA string `", text, b"`: ", why])
}

impl Isa {
    pub fn new(bits: u32) -> Isa {
        Isa {
            bits,
            embedded: false,
            extensions: Extensions::new(),
        }
    }

    /// Parses an ISA string. `Ok(None)` if it does not start with `rv`, so
    /// it may be a profile name.
    pub fn parse(text: &[u8]) -> Result<Option<Isa>, Problem> {
        if text.len() < 5 || text[0] != b'r' || text[1] != b'v' {
            return Ok(None);
        }
        let bits = if &text[2..4] == b"32" {
            32
        } else if &text[2..4] == b"64" {
            64
        } else {
            // Not an ISA string; perhaps a profile name.
            return Ok(None);
        };
        let mut isa = Isa::new(bits);
        match text[4] {
            b'i' => {
                isa.extension(b"i");
            }
            b'e' => {
                isa.embedded = true;
                isa.extension(b"e");
            }
            b'g' => {
                isa.extension(b"i");
                isa.extension(b"m");
                isa.extension(b"a");
                isa.extension(b"f");
                isa.extension(b"d");
                isa.extension(b"zicsr");
                isa.extension(b"zifencei");
            }
            _ => return Err(bad(text, b"the base letter must be i, e or g")),
        }
        isa.extend(text, 5)?;
        Ok(Some(isa))
    }

    /// Adds the extensions `text` names from `at` on: single letters
    /// joined, multi-letter names (`z...`, `s...`, `x...`) ended by `_`.
    pub fn extend(&mut self, text: &[u8], at: usize) -> Result<(), Problem> {
        let isa = self;
        let mut at = at;
        while at < text.len() {
            let b = text[at];
            if b == b'_' {
                at += 1;
                continue;
            }
            if b == b'z' || b == b's' || b == b'x' {
                let start = at;
                while at < text.len() && text[at] != b'_' {
                    let c = text[at];
                    if !(c.is_ascii_lowercase() || c.is_ascii_digit()) {
                        return Err(bad(
                            text,
                            b"extension names are lower-case letters and digits",
                        ));
                    }
                    at += 1;
                }
                if at - start < 2 || !isa.extension(&text[start..at]) {
                    return Err(bad(text, b"bad multi-letter extension"));
                }
                continue;
            }
            if !letter(b) {
                return Err(bad(text, b"unknown single-letter extension"));
            }
            if at + 1 < text.len() && text[at + 1].is_ascii_digit() {
                return Err(bad(text, b"extension versions are not supported"));
            }
            isa.extension(&text[at..at + 1]);
            at += 1;
        }
        Ok(())
    }

    /// Adds an extension; false if the set is full.
    pub fn extension(&mut self, name: &[u8]) -> bool {
        self.extensions.add(name)
    }

    pub fn base(&self) -> &'static [u8] {
        match (self.bits, self.embedded) {
            (32, true) => b"rv32e",
            (32, false) => b"rv32i",
            (_, true) => b"rv64e",
            _ => b"rv64i",
        }
    }

    /// Writes the canonical ISA string: the base, single letters in
    /// canonical order, then `_` and the multi-letter names, `z` names
    /// first, then `s`, then `x`, each group in alphabetical order.
    pub fn isa_string(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        let base = self.base();
        out[..5].copy_from_slice(base);
        n += 5;
        let mut i = 0;
        while i < LETTERS.len() {
            if self.extensions.has(&LETTERS[i..i + 1]) && n < out.len() {
                out[n] = LETTERS[i];
                n += 1;
            }
            i += 1;
        }
        let groups = b"zsx";
        let mut g = 0;
        while g < 3 {
            let mut last: [u8; 32] = [0; 32];
            let mut last_length = 0;
            let mut first = true;
            loop {
                // The smallest name of this group greater than `last`.
                let mut best: Option<usize> = None;
                let mut k = 0;
                while k < self.extensions.length() {
                    let name = self.extensions.get(k);
                    if name.len() > 1
                        && name[0] == groups[g]
                        && (first || name > &last[..last_length])
                        && (best.is_none() || name < self.extensions.get(best.unwrap_or(0)))
                    {
                        best = Some(k);
                    }
                    k += 1;
                }
                let k = match best {
                    Some(k) => k,
                    None => break,
                };
                let name = self.extensions.get(k);
                if n + 1 + name.len() <= out.len() {
                    out[n] = b'_';
                    out[n + 1..n + 1 + name.len()].copy_from_slice(name);
                    n += 1 + name.len();
                }
                last[..name.len()].copy_from_slice(name);
                last_length = name.len();
                first = false;
            }
            g += 1;
        }
        n
    }
}
