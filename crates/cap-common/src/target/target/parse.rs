// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::byte_stream::ByteStream;
use crate::text::nearest::distance;

use super::super::isa::Isa;
use super::super::problem::Problem;
use super::super::profiles::Profiles;
use super::{ALLOWED, Target, VARIANTS, value_problem};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Hybrid,
    Softcaps,
}

impl Target {
    pub(super) fn parse_allow_draft(&mut self, value: &[u8]) -> Result<(), Problem> {
        let mut stream = ByteStream::new(value);
        while !stream.is_empty() {
            self.parse_draft_entry(value, &mut stream)?;
            if !stream.eat_byte(b',') {
                break;
            }
        }
        Ok(())
    }

    fn parse_draft_entry(
        &mut self,
        whole: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        let module = stream.take_while(is_not_eq_or_comma);
        if !stream.eat_byte(b'=') {
            return Err(value_problem(b"--allow-draft", whole));
        }
        let version = stream.take_while(is_not_comma);
        if module.is_empty()
            || version.is_empty()
            || module.len() > 32
            || version.len() > 64
            || self.allowed_count == ALLOWED
        {
            return Err(value_problem(b"--allow-draft", whole));
        }
        let a = &mut self.allowed[self.allowed_count];
        a.module[..module.len()].copy_from_slice(module);
        a.module_length = module.len();
        a.version[..version.len()].copy_from_slice(version);
        a.version_length = version.len();
        self.allowed_count += 1;
        Ok(())
    }

    fn parse_isa_part(
        system: &mut System,
        directory: &[u8],
        text: &[u8],
    ) -> Result<Isa, Problem> {
        match Profiles::find(system, directory, text) {
            Ok(Some(isa)) => return Ok(isa),
            Ok(None) => {}
            Err(_) => {
                return Err(Problem::new(
                    b"C006",
                    &[b"the profile table could not be read"],
                ));
            }
        }
        if let Some(isa) = Isa::parse(text)? {
            return Ok(isa);
        }
        let mut length = text.len();
        while length >= 4 {
            match Profiles::find(system, directory, &text[..length]) {
                Ok(Some(mut isa)) => {
                    isa.extend(text, length)?;
                    return Ok(isa);
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(Problem::new(
                        b"C006",
                        &[b"the profile table could not be read"],
                    ));
                }
            }
            length -= 1;
        }
        Err(Problem::new(
            b"C004",
            &[b"`", text, b"` is neither an ISA string nor a profile"],
        ))
    }

    pub(super) fn parse_target_spec(
        system: &mut System,
        directory: &[u8],
        given: &[u8],
    ) -> Result<(Isa, bool, bool), Problem> {
        if let Some(named) = Target::parse_target_triple(given) {
            return Ok((named, false, false));
        }
        let mut stream = ByteStream::new(given);
        let isa_text = stream.take_while(is_not_dash);
        let mut softcaps = false;
        let mut hybrid = false;
        while stream.eat_byte(b'-') {
            let v = Target::parse_variant(given, &mut stream)?;
            let (seen, word): (bool, &[u8]) = match v {
                Variant::Softcaps => {
                    let s = softcaps;
                    softcaps = true;
                    (s, b"softcaps")
                }
                Variant::Hybrid => {
                    let s = hybrid;
                    hybrid = true;
                    (s, b"hybrid")
                }
            };
            if seen {
                return Err(Problem::new(
                    b"C004",
                    &[b"`", given, b"` names variant `", word, b"` twice"],
                ));
            }
        }
        let named = Target::parse_isa_part(system, directory, isa_text)?;
        Ok((named, softcaps, hybrid))
    }

    fn parse_target_triple(given: &[u8]) -> Option<Isa> {
        match given {
            b"riscv64y-linux-gnu" | b"riscv64y-unknown-linux-gnu" => {
                match Isa::parse(b"rv64imafdc_y") {
                    Ok(isa) => isa,
                    Err(_) => None,
                }
            }
            _ => None,
        }
    }

    fn parse_variant(
        given: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<Variant, Problem> {
        let word = stream.take_while(is_not_dash);
        match word {
            b"softcaps" => Ok(Variant::Softcaps),
            b"hybrid" => Ok(Variant::Hybrid),
            _ => {
                let a = distance(word, VARIANTS[0]);
                let b = distance(word, VARIANTS[1]);
                let near = if b < a { VARIANTS[1] } else { VARIANTS[0] };
                Err(Problem::new(
                    b"C004",
                    &[
                        b"`",
                        given,
                        b"`: unknown variant `",
                        word,
                        b"`; did you mean `",
                        near,
                        b"`? (variants: softcaps, hybrid)",
                    ],
                ))
            }
        }
    }
}

fn is_not_comma(b: u8) -> bool {
    b != b','
}

fn is_not_dash(b: u8) -> bool {
    b != b'-'
}

fn is_not_eq_or_comma(b: u8) -> bool {
    b != b'=' && b != b','
}
