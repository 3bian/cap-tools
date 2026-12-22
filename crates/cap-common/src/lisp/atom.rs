// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::error::Error;
use super::kind::Kind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Atom {
    pub kind: Kind,
    pub negative: bool,
    pub value: u128,
}

fn is_digit(b: u8, radix: u32) -> Option<u32> {
    let d = if b.is_ascii_digit() {
        (b - b'0') as u32
    } else if b.is_ascii_lowercase() {
        (b - b'a') as u32 + 10
    } else if b.is_ascii_uppercase() {
        (b - b'A') as u32 + 10
    } else {
        return None;
    };
    if d < radix { Some(d) } else { None }
}

fn lower(b: u8) -> u8 {
    if b.is_ascii_uppercase() { b + 32 } else { b }
}

fn starts(run: &[u8], prefix: &[u8]) -> bool {
    if run.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if lower(run[i]) != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

fn same(run: &[u8], word: &[u8]) -> bool {
    run.len() == word.len() && starts(run, word)
}

fn initial(b: u8) -> bool {
    b.is_ascii_alphabetic()
        || b == b'!'
        || b == b'$'
        || b == b'%'
        || b == b'&'
        || b == b'*'
        || b == b'/'
        || b == b':'
        || b == b'<'
        || b == b'='
        || b == b'>'
        || b == b'?'
        || b == b'^'
        || b == b'_'
        || b == b'~'
}

fn sign(b: u8) -> bool {
    b == b'+' || b == b'-'
}

fn subsequent(b: u8) -> bool {
    initial(b) || b.is_ascii_digit() || sign(b) || b == b'.' || b == b'@' || b == b'#'
}

fn sign_subsequent(b: u8) -> bool {
    initial(b) || sign(b) || b == b'@'
}

fn dot_subsequent(b: u8) -> bool {
    sign_subsequent(b) || b == b'.'
}

fn subsequents(run: &[u8], from: usize) -> bool {
    let mut i = from;
    while i < run.len() {
        if !subsequent(run[i]) {
            return false;
        }
        i += 1;
    }
    true
}

const TYPE_TAGS: [&[u8]; 17] = [
    b"usize", b"isize", b"u128", b"i128", b"f128", b"bf16", b"u16", b"i16", b"f16", b"u32", b"i32",
    b"f32", b"u64", b"i64", b"f64", b"u8", b"i8",
];

impl Atom {
    fn new(kind: Kind) -> Atom {
        Atom {
            kind,
            negative: false,
            value: 0,
        }
    }

    pub fn parse(run: &[u8]) -> Result<Atom, Error> {
        if run.len() == 1 && run[0] == b'.' {
            return Err(Error::LoneDot);
        }
        if !run.is_empty() && run[0] == b'#' {
            return Atom::hash(run);
        }
        if !run.is_empty() && run[0] == b'\\' {
            return Atom::clojure_character(run);
        }
        if let Some(atom) = Atom::boolean(run) {
            return Ok(atom);
        }
        if let Some(atom) = Atom::clojure_integer(run)? {
            return Ok(atom);
        }
        if Atom::decimal(run) {
            return Ok(Atom::new(Kind::Decimal));
        }
        if let Some(t) = Atom::suffix(run) {
            let number = &run[..run.len() - t.len()];
            match Atom::integer(number, 10) {
                Ok(Some(atom)) => return Ok(atom),
                Err(e) => return Err(e),
                Ok(None) => {}
            }
            if (t[0] == b'f' || t == b"bf16") && Atom::decimal(number) {
                return Ok(Atom::new(Kind::Decimal));
            }
        }
        if Atom::excluded(run) {
            return Err(Error::BadToken);
        }
        if Atom::symbol(run) {
            return Ok(Atom::new(Kind::Symbol));
        }
        Err(Error::BadToken)
    }

    pub fn is_type_tag(tag: &[u8]) -> bool {
        let mut i = 0;
        while i < TYPE_TAGS.len() {
            if TYPE_TAGS[i] == tag {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn parse_tagged_number(tag: &[u8], num: &[u8]) -> Result<Atom, Error> {
        match Atom::clojure_integer(num) {
            Ok(Some(atom)) => return Ok(atom),
            Err(e) => return Err(e),
            Ok(None) => {}
        }
        if (!tag.is_empty() && tag[0] == b'f' || tag == b"bf16") && Atom::decimal(num) {
            return Ok(Atom::new(Kind::Decimal));
        }
        Err(Error::BadToken)
    }

    pub fn suffix(run: &[u8]) -> Option<&[u8]> {
        if run.len() >= 4 && run[0] == b'#' {
            let mut sp = 1;
            while sp < run.len() && run[sp] != b' ' {
                sp += 1;
            }
            if sp > 1 && sp + 1 < run.len() {
                let tag = &run[1..sp];
                if Atom::is_type_tag(tag) {
                    return Some(tag);
                }
            }
            return None;
        }
        let mut i = 0;
        while i < TYPE_TAGS.len() {
            let t = TYPE_TAGS[i];
            if run.len() > t.len()
                && run.ends_with(t)
                && run[run.len() - t.len() - 1].is_ascii_digit()
            {
                return Some(&run[run.len() - t.len()..]);
            }
            i += 1;
        }
        None
    }

    pub fn number_part(run: &[u8]) -> &[u8] {
        if run.len() >= 4 && run[0] == b'#' {
            let mut sp = 1;
            while sp < run.len() && run[sp] != b' ' {
                sp += 1;
            }
            if sp > 1 && sp + 1 < run.len() && Atom::is_type_tag(&run[1..sp]) {
                return &run[sp + 1..];
            }
            return run;
        }
        if let Some(t) = Atom::suffix(run) {
            return &run[..run.len() - t.len()];
        }
        run
    }

    fn hash(run: &[u8]) -> Result<Atom, Error> {
        if run == b"#t" || run == b"#f" || run == b"#true" || run == b"#false" {
            return Err(Error::OldBoolean);
        }
        if run.len() >= 2 && run[1] == b'\\' {
            return Atom::character(run);
        }
        if run.len() >= 2 {
            let radix = match run[1] {
                b'b' => 2,
                b'o' => 8,
                b'd' => 10,
                b'x' => 16,
                b'e' | b'i' | b'B' | b'O' | b'D' | b'X' | b'E' | b'I' => {
                    return Err(Error::BadToken);
                }
                _ => 0,
            };
            if radix != 0 {
                return match Atom::integer(&run[2..], radix)? {
                    Some(atom) => Ok(atom),
                    None => Err(Error::BadToken),
                };
            }
        }
        Err(Error::UnknownHash)
    }

    pub fn boolean(run: &[u8]) -> Option<Atom> {
        let mut atom = Atom::new(Kind::Boolean);
        if run == b"true" {
            atom.value = 1;
            return Some(atom);
        }
        if run == b"false" {
            return Some(atom);
        }
        None
    }

    pub fn character(run: &[u8]) -> Result<Atom, Error> {
        let rest = &run[2..];
        let mut atom = Atom::new(Kind::Character);
        if rest.len() == 1 {
            if rest[0] >= 0x80 {
                return Err(Error::BadEncoding);
            }
            atom.value = rest[0] as u128;
            return Ok(atom);
        }
        if rest == b"space" {
            atom.value = 32;
        } else if rest == b"newline" {
            atom.value = 10;
        } else if rest == b"tab" {
            atom.value = 9;
        } else if rest == b"null" {
            atom.value = 0;
        } else if rest.len() > 1 && rest[0] == b'x' {
            let mut v: u128 = 0;
            let mut i = 1;
            while i < rest.len() {
                match is_digit(rest[i], 16) {
                    Some(d) => v = v * 16 + d as u128,
                    None => return Err(Error::BadToken),
                }
                if v > 0x10_FFFF {
                    return Err(Error::BadToken);
                }
                i += 1;
            }
            if v >= 0xD800 && v < 0xE000 {
                return Err(Error::BadToken);
            }
            atom.value = v;
        } else {
            return Err(Error::BadToken);
        }
        Ok(atom)
    }

    pub fn clojure_character(run: &[u8]) -> Result<Atom, Error> {
        let rest = &run[1..];
        let mut atom = Atom::new(Kind::Character);
        if rest.len() == 1 {
            if rest[0] >= 0x80 {
                return Err(Error::BadEncoding);
            }
            atom.value = rest[0] as u128;
            return Ok(atom);
        }
        if rest == b"space" {
            atom.value = 32;
        } else if rest == b"newline" {
            atom.value = 10;
        } else if rest == b"tab" {
            atom.value = 9;
        } else if rest == b"return" {
            atom.value = 13;
        } else if rest == b"formfeed" {
            atom.value = 12;
        } else if rest == b"backspace" {
            atom.value = 8;
        } else if rest.len() == 5 && rest[0] == b'u' {
            let mut v: u128 = 0;
            let mut i = 1;
            while i < 5 {
                match is_digit(rest[i], 16) {
                    Some(d) => v = v * 16 + d as u128,
                    None => return Err(Error::BadToken),
                }
                i += 1;
            }
            if (0xD800..0xE000).contains(&v) {
                return Err(Error::BadToken);
            }
            atom.value = v;
        } else {
            return Err(Error::BadToken);
        }
        Ok(atom)
    }

    pub fn clojure_integer(run: &[u8]) -> Result<Option<Atom>, Error> {
        if run.is_empty() {
            return Ok(None);
        }
        let mut start = 0;
        let mut negative = false;
        if sign(run[0]) {
            negative = run[0] == b'-';
            start = 1;
        }
        let mut end = run.len();
        if end > start && run[end - 1] == b'N' {
            end -= 1;
        }
        if start >= end {
            return Ok(None);
        }
        let body = &run[start..end];
        let (radix, digits) =
            if body.len() > 2 && body[0] == b'0' && (body[1] == b'x' || body[1] == b'X') {
                (16u32, &body[2..])
            } else if body.len() > 2 && body[0] == b'2' && (body[1] == b'r' || body[1] == b'R') {
                (2u32, &body[2..])
            } else if body.len() > 2 && body[0] == b'8' && (body[1] == b'r' || body[1] == b'R') {
                (8u32, &body[2..])
            } else if body.len() > 3
                && body[0] == b'1'
                && body[1] == b'6'
                && (body[2] == b'r' || body[2] == b'R')
            {
                (16u32, &body[3..])
            } else {
                (10u32, body)
            };
        if digits.is_empty() || sign(digits[0]) {
            return Ok(None);
        }
        match Atom::integer(digits, radix)? {
            Some(mut atom) => {
                atom.negative = negative && atom.value != 0;
                Ok(Some(atom))
            }
            None => Ok(None),
        }
    }

    pub fn integer(run: &[u8], radix: u32) -> Result<Option<Atom>, Error> {
        let mut i = 0;
        let mut negative = false;
        if i < run.len() && sign(run[i]) {
            negative = run[i] == b'-';
            i += 1;
        }
        if i == run.len() {
            return Ok(None);
        }
        let mut v: u128 = 0;
        let mut overflow = false;
        while i < run.len() {
            let d = match is_digit(run[i], radix) {
                Some(d) => d,
                None => return Ok(None),
            };
            match v.checked_mul(radix as u128) {
                Some(m) => match m.checked_add(d as u128) {
                    Some(n) => v = n,
                    None => overflow = true,
                },
                None => overflow = true,
            }
            i += 1;
        }
        if overflow {
            return Err(Error::Limit);
        }
        let mut atom = Atom::new(Kind::Integer);
        atom.negative = negative && v != 0;
        atom.value = v;
        Ok(Some(atom))
    }

    pub fn decimal(run: &[u8]) -> bool {
        let mut i = 0;
        if i < run.len() && sign(run[i]) {
            i += 1;
        }
        let start = i;
        while i < run.len() && run[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
        if i < run.len() && run[i] == b'.' {
            i += 1;
            while i < run.len() && run[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i < run.len() && run[i] == b'e' {
            i += 1;
            if i < run.len() && sign(run[i]) {
                i += 1;
            }
            let digits = i;
            while i < run.len() && run[i].is_ascii_digit() {
                i += 1;
            }
            if i == digits {
                return false;
            }
        }
        i == run.len()
    }

    fn excluded(run: &[u8]) -> bool {
        let mut i = 0;
        if i < run.len() && sign(run[i]) {
            i += 1;
        }
        if i + 1 < run.len() && run[i] == b'.' && run[i + 1].is_ascii_digit() {
            return true;
        }
        if i == 1
            && (starts(&run[1..], b"inf.0") || starts(&run[1..], b"nan.0") || same(&run[1..], b"i"))
        {
            return true;
        }
        false
    }

    pub fn symbol(run: &[u8]) -> bool {
        if run.is_empty() {
            return false;
        }
        let a = run[0];
        if initial(a) {
            return subsequents(run, 1);
        }
        if sign(a) {
            if run.len() == 1 {
                return true;
            }
            let b = run[1];
            if sign_subsequent(b) {
                return subsequents(run, 2);
            }
            if b == b'.' {
                return run.len() > 2 && dot_subsequent(run[2]) && subsequents(run, 3);
            }
            return false;
        }
        if a == b'.' {
            return run.len() > 1 && dot_subsequent(run[1]) && subsequents(run, 2);
        }
        false
    }
}
