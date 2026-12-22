// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const TABLE: &[u8] = include_bytes!("../../../tables/relocations.lisp");

pub const ROWS: usize = 256;
const NAME: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Static,
    Dynamic,
    Marker,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Absolute,
    AddSubtract,
    Align,
    Branch,
    Call,
    Capability,
    Compartment,
    Dynamic,
    Got,
    High,
    Jump,
    Low,
    Marker,
    PcRelative,
    Set,
    ThreadPointer,
    Uleb,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    B,
    Capability,
    Cb,
    Cj,
    I,
    J,
    Low6,
    None,
    Pair,
    S,
    U,
    Uleb,
    Word16,
    Word32,
    Word64,
    Word8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Set,
    Sub,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Aligned,
    Either,
    Fit,
    Hi20,
    None,
    Signed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub present: bool,
    pub number: u32,
    pub kind: Kind,
    name: [u8; NAME],
    name_length: usize,
    pub family: Family,
    pub encoding: Encoding,
    pub op: Op,
    pub check: Check,
    pub bits: u32,
    pub even: bool,
    pub label: bool,
}

impl Row {
    pub const fn new() -> Row {
        Row {
            present: false,
            number: 0,
            kind: Kind::Marker,
            name: [0; NAME],
            name_length: 0,
            family: Family::Marker,
            encoding: Encoding::None,
            op: Op::Set,
            check: Check::None,
            bits: 0,
            even: false,
            label: false,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }
}

pub struct Relocations {
    pub rows: [Row; ROWS],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Token {
    kind: u8,
    start: usize,
    end: usize,
}

const ATOM: u8 = b'a';
const STRING: u8 = b'"';
const END: u8 = 0;

struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn next(&mut self) -> Token {
        let t = self.text;
        loop {
            while self.at < t.len()
                && (t[self.at] == b' ' || t[self.at] == b'\n' || t[self.at] == b',')
            {
                self.at += 1;
            }
            if self.at < t.len() && t[self.at] == b';' {
                while self.at < t.len() && t[self.at] != b'\n' {
                    self.at += 1;
                }
                continue;
            }
            break;
        }
        if self.at >= t.len() {
            return Token {
                kind: END,
                start: self.at,
                end: self.at,
            };
        }
        let start = self.at;
        let c = t[start];
        if c == b'(' || c == b')' || c == b'{' || c == b'}' || c == b'[' || c == b']' {
            self.at += 1;
            return Token {
                kind: c,
                start,
                end: self.at,
            };
        }
        if c == b'"' {
            self.at += 1;
            while self.at < t.len() && t[self.at] != b'"' {
                self.at += 1;
            }
            self.at += 1;
            return Token {
                kind: STRING,
                start: start + 1,
                end: self.at - 1,
            };
        }
        while self.at < t.len() {
            let d = t[self.at];
            if d == b' ' || d == b'\n' || d == b',' || d == b'(' || d == b')' || d == b'{' {
                break;
            }
            if d == b'}' || d == b'[' || d == b']' {
                break;
            }
            self.at += 1;
        }
        Token {
            kind: ATOM,
            start,
            end: self.at,
        }
    }

    fn text(&self, token: Token) -> &'a [u8] {
        &self.text[token.start..token.end]
    }
}

fn decimal(text: &[u8]) -> Option<u32> {
    if text.is_empty() {
        return None;
    }
    let mut value = 0u32;
    let mut i = 0;
    while i < text.len() {
        if !text[i].is_ascii_digit() || value > 1_000_000 {
            return None;
        }
        value = value * 10 + (text[i] - b'0') as u32;
        i += 1;
    }
    Some(value)
}

fn family(text: &[u8]) -> Option<Family> {
    match text {
        b":absolute" => Some(Family::Absolute),
        b":capability" => Some(Family::Capability),
        b":add_subtract" => Some(Family::AddSubtract),
        b":align" => Some(Family::Align),
        b":branch" => Some(Family::Branch),
        b":call" => Some(Family::Call),
        b":compartment" => Some(Family::Compartment),
        b":dynamic" => Some(Family::Dynamic),
        b":got" => Some(Family::Got),
        b":high" => Some(Family::High),
        b":jump" => Some(Family::Jump),
        b":low" => Some(Family::Low),
        b":marker" => Some(Family::Marker),
        b":pc_relative" => Some(Family::PcRelative),
        b":set" => Some(Family::Set),
        b":thread_pointer" => Some(Family::ThreadPointer),
        b":uleb" => Some(Family::Uleb),
        _ => None,
    }
}

fn encoding(text: &[u8]) -> Option<Encoding> {
    match text {
        b":b" => Some(Encoding::B),
        b":capability" => Some(Encoding::Capability),
        b":cb" => Some(Encoding::Cb),
        b":cj" => Some(Encoding::Cj),
        b":i" => Some(Encoding::I),
        b":j" => Some(Encoding::J),
        b":low6" => Some(Encoding::Low6),
        b":none" => Some(Encoding::None),
        b":pair" => Some(Encoding::Pair),
        b":s" => Some(Encoding::S),
        b":u" => Some(Encoding::U),
        b":uleb" => Some(Encoding::Uleb),
        b":word16" => Some(Encoding::Word16),
        b":word32" => Some(Encoding::Word32),
        b":word64" => Some(Encoding::Word64),
        b":word8" => Some(Encoding::Word8),
        _ => None,
    }
}

fn check(text: &[u8]) -> Option<Check> {
    match text {
        b":aligned" => Some(Check::Aligned),
        b":either" => Some(Check::Either),
        b":fit" => Some(Check::Fit),
        b":hi20" => Some(Check::Hi20),
        b":none" => Some(Check::None),
        b":signed" => Some(Check::Signed),
        _ => None,
    }
}

impl Relocations {
    pub fn new() -> Option<Relocations> {
        Relocations::read(TABLE)
    }

    pub fn read(text: &[u8]) -> Option<Relocations> {
        let mut table = Relocations {
            rows: [Row::new(); ROWS],
        };
        let mut s = Scanner { text, at: 0 };
        loop {
            let open = s.next();
            if open.kind == END {
                return Some(table);
            }
            let head = s.next();
            let name = s.next();
            let number = s.next();
            let kind = s.next();
            let brace = s.next();
            if open.kind != b'(' || s.text(head) != b"relocation" || name.kind != STRING {
                return None;
            }
            if number.kind != ATOM || kind.kind != ATOM {
                return None;
            }
            if brace.kind != b'{' || name.end - name.start > NAME {
                return None;
            }
            let mut row = Row::new();
            row.name_length = name.end - name.start;
            row.name[..row.name_length].copy_from_slice(s.text(name));
            row.kind = match s.text(kind) {
                b"static" => Kind::Static,
                b"dynamic" => Kind::Dynamic,
                b"marker" => Kind::Marker,
                _ => return None,
            };
            let number = decimal(s.text(number));
            let mut seen_family = false;
            let mut seen_field = false;
            loop {
                let key = s.next();
                if key.kind == b'}' {
                    break;
                }
                let value = s.next();
                if key.kind != ATOM || (value.kind != ATOM && value.kind != STRING) {
                    return None;
                }
                let v = s.text(value);
                match s.text(key) {
                    b":family" => {
                        row.family = family(v)?;
                        seen_family = true;
                    }
                    b":field" => {
                        row.encoding = encoding(v)?;
                        seen_field = true;
                    }
                    b":op" => {
                        row.op = match v {
                            b":add" => Op::Add,
                            b":sub" => Op::Sub,
                            b":set" => Op::Set,
                            _ => return None,
                        }
                    }
                    b":value" => row.label = value.kind == ATOM && v == b":label",
                    b":check" => row.check = check(v)?,
                    b":bits" => row.bits = decimal(v)?,
                    b":even" => row.even = v == b"true",
                    _ => return None,
                }
            }
            if s.next().kind != b')' {
                return None;
            }
            let n = number?;
            let expected = match row.family {
                Family::Dynamic => Kind::Dynamic,
                Family::Marker => Kind::Marker,
                _ => Kind::Static,
            };
            if expected != row.kind {
                return None;
            }
            if !seen_family || !seen_field || n as usize >= ROWS || table.rows[n as usize].present {
                return None;
            }
            let needs_bits = row.check == Check::Signed || row.check == Check::Either;
            if needs_bits && (row.bits == 0 || row.bits > 64) {
                return None;
            }
            row.number = n;
            row.present = true;
            table.rows[n as usize] = row;
        }
    }

    pub fn get(&self, number: u32) -> Option<Row> {
        if (number as usize) < ROWS && self.rows[number as usize].present {
            Some(self.rows[number as usize])
        } else {
            None
        }
    }
}
