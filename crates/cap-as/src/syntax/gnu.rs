// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::number;
use cap_common::text::path::join;
use cap_common::text::words::copy;
use cap_common::window::input::Input;
use cap_common_riscv::encoding::registers;
use cap_common_riscv::encoding::{li, pack};
use cap_common_riscv::tables::operand::Class;

use crate::assembler::{Assembler, PATH, Pass, Place};
use crate::fault::Fault;
use crate::syntax::statement::{
    Expr, Form, HERE, Kind, NO_SYMBOL, OPERANDS, Operand, Operator, Statement,
};

const LINE: usize = 4096;
const FRAMES: usize = 24;
const MACROS: usize = 512;
const PARAMS: usize = 16;
const ARGS: usize = 2048;
const CONDITIONS: usize = 64;
const NUMERIC: usize = 256;
const QUEUE: usize = 6;
const ITEMS: usize = 64;
const TEXT: usize = 12288;
const NAME: usize = 256;
const DEPTH: usize = 64;
const SEARCH: usize = 2304;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    File,
    Text,
    Body,
    RawBody,
}

#[derive(Clone, Copy)]
struct Frame {
    kind: Source,
    start: u64,
    end: u64,
    at: u64,
    repeats: u64,
    args: [u8; ARGS],
    args_length: usize,
    names: [(u16, u16, u16, u16); PARAMS],
    count: usize,
    items: [(u16, u16); ITEMS],
    item_count: usize,
    item: usize,
    invocation: u32,
    is_macro: bool,
    origin: Position,
}

const BLANK: Frame = Frame {
    kind: Source::File,
    start: 0,
    end: 0,
    at: 0,
    repeats: 0,
    args: [0; ARGS],
    args_length: 0,
    names: [(0, 0, 0, 0); PARAMS],
    count: 0,
    items: [(0, 0); ITEMS],
    item_count: 0,
    item: 0,
    invocation: 0,
    is_macro: false,
    origin: Position {
        offset: 0,
        line: 0,
        column: 0,
    },
};

#[derive(Clone, Copy)]
struct Macro {
    header: u64,
    header_length: u64,
    body: u64,
    body_length: u64,
    live: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Collect {
    None,
    Macro,
    Rept,
    Irp,
    Irpc,
}

#[derive(Clone, Copy)]
struct Condition {
    on: bool,
    taken: bool,
    outer: bool,
}

#[derive(Clone, Copy)]
struct Value {
    addend: i64,
    plus: [u32; 2],
    plus_count: usize,
    minus: [u32; 2],
    minus_count: usize,
    operator: Operator,
    bad: bool,
}

impl Value {
    fn number(v: i64) -> Value {
        Value {
            addend: v,
            plus: [NO_SYMBOL; 2],
            plus_count: 0,
            minus: [NO_SYMBOL; 2],
            minus_count: 0,
            operator: Operator::None,
            bad: false,
        }
    }
    fn constant(&self) -> bool {
        self.plus_count == 0
            && self.minus_count == 0
            && self.operator == Operator::None
            && !self.bad
    }
    fn expr(&self) -> Option<Expr> {
        if self.bad || self.plus_count > 1 || self.minus_count > 1 {
            return None;
        }
        Some(Expr {
            operator: self.operator,
            plus: if self.plus_count == 1 {
                self.plus[0]
            } else {
                NO_SYMBOL
            },
            minus: if self.minus_count == 1 {
                self.minus[0]
            } else {
                NO_SYMBOL
            },
            addend: self.addend,
        })
    }
}

struct Cursor<'a> {
    text: &'a [u8],
    at: usize,
}

fn space(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\r' || c == 0x0c || c == 0x0b
}

fn symbol_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'.' || c == b'$'
}

fn symbol_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'$'
}

impl<'a> Cursor<'a> {
    fn quoted(&mut self) -> &'a [u8] {
        if !self.eat(b'"') {
            return b"";
        }
        let start = self.at;
        while self.at < self.text.len() && self.text[self.at] != b'"' {
            self.at += 1;
        }
        let end = self.at;
        self.eat(b'"');
        &self.text[start..end]
    }

    fn skip(&mut self) {
        while self.at < self.text.len() && space(self.text[self.at]) {
            self.at += 1;
        }
    }
    fn peek(&self) -> u8 {
        if self.at < self.text.len() {
            self.text[self.at]
        } else {
            0
        }
    }
    fn peek2(&self) -> u8 {
        if self.at + 1 < self.text.len() {
            self.text[self.at + 1]
        } else {
            0
        }
    }
    fn done(&mut self) -> bool {
        self.skip();
        self.at >= self.text.len()
    }
    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        if self.peek() == c {
            self.at += 1;
            return true;
        }
        false
    }
    fn name(&mut self) -> &'a [u8] {
        self.skip();
        let start = self.at;
        if self.at < self.text.len() && symbol_start(self.text[self.at]) {
            self.at += 1;
            while self.at < self.text.len() && symbol_char(self.text[self.at]) {
                self.at += 1;
            }
        }
        &self.text[start..self.at]
    }
    fn rest(&mut self) -> &'a [u8] {
        self.skip();
        let mut end = self.text.len();
        while end > self.at && space(self.text[end - 1]) {
            end -= 1;
        }
        &self.text[self.at..end]
    }
}

fn split(text: &[u8], out: &mut [(usize, usize); OPERANDS]) -> usize {
    let mut n = 0;
    let mut depth = 0i32;
    let mut quote = false;
    let mut start = 0;
    let mut i = 0;
    while i <= text.len() {
        let c = if i < text.len() { text[i] } else { b',' };
        if quote {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                quote = false;
            }
        } else if c == b'"' {
            quote = true;
        } else if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
        } else if c == b',' && depth <= 0 {
            let (mut a, mut b) = (start, i);
            while a < b && space(text[a]) {
                a += 1;
            }
            while b > a && space(text[b - 1]) {
                b -= 1;
            }
            if n < OPERANDS && !(i == text.len() && n == 0 && a == b) {
                out[n] = (a, b);
                n += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    n
}

fn operator(c: u8) -> bool {
    match c {
        b'+' | b'-' | b'*' | b'/' | b'|' | b'&' | b'^' | b'<' | b'>' | b'=' | b'!' | b'~'
        | b'%' => true,
        _ => false,
    }
}

fn split_arguments(text: &[u8], out: &mut [(usize, usize); OPERANDS]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < text.len() && space(text[i]) {
        i += 1;
    }
    if i >= text.len() {
        return 0;
    }
    let mut start = i;
    let mut quote = false;
    let mut depth = 0i32;
    while i < text.len() {
        let c = text[i];
        if quote {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                quote = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            quote = true;
        } else if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
        } else if depth == 0 && (c == b',' || space(c)) {
            let mut end = i;
            while end > start && space(text[end - 1]) {
                end -= 1;
            }
            let mut k = i;
            while k < text.len() && space(text[k]) {
                k += 1;
            }
            if c != b',' {
                let before = if end > start { text[end - 1] } else { b',' };
                let after = if k < text.len() { text[k] } else { b',' };
                if after == b',' {
                    i = k;
                    continue;
                }
                if operator(before) || operator(after) {
                    i = k;
                    continue;
                }
            } else {
                k = i + 1;
                while k < text.len() && space(text[k]) {
                    k += 1;
                }
            }
            if n < OPERANDS {
                out[n] = (start, end);
                n += 1;
            }
            i = k;
            start = k;
            continue;
        }
        i += 1;
    }
    let mut end = text.len();
    while end > start && space(text[end - 1]) {
        end -= 1;
    }
    if n < OPERANDS && (end > start || n > 0) {
        out[n] = (start, end);
        n += 1;
    }
    n
}

fn unquote(text: &[u8]) -> &[u8] {
    if text.len() >= 2 && text[0] == b'"' && text[text.len() - 1] == b'"' {
        return &text[1..text.len() - 1];
    }
    text
}

fn unescape(text: &[u8], out: &mut [u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < text.len() && n < out.len() {
        let c = text[i];
        if c == b'\\' && i + 1 < text.len() {
            i += 1;
            let e = text[i];
            let v = match e {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'b' => 8,
                b'f' => 12,
                b'v' => 11,
                b'a' => 7,
                b'\\' => b'\\',
                b'"' => b'"',
                b'\'' => b'\'',
                b'x' => {
                    let mut v = 0u32;
                    while i + 1 < text.len() && text[i + 1].is_ascii_hexdigit() {
                        i += 1;
                        v = v * 16 + hex_digit(text[i]) as u32;
                    }
                    v as u8
                }
                b'0'..=b'7' => {
                    let mut v = (e - b'0') as u32;
                    let mut k = 0;
                    while k < 2 && i + 1 < text.len() && text[i + 1] >= b'0' && text[i + 1] <= b'7'
                    {
                        i += 1;
                        v = v * 8 + (text[i] - b'0') as u32;
                        k += 1;
                    }
                    v as u8
                }
                _ => e,
            };
            out[n] = v;
        } else {
            out[n] = c;
        }
        n += 1;
        i += 1;
    }
    n
}

fn hex_digit(c: u8) -> u8 {
    if c.is_ascii_digit() {
        c - b'0'
    } else {
        (c | 0x20) - b'a' + 10
    }
}

fn decimal(text: &[u8]) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut v = 0u64;
    let mut i = 0;
    while i < text.len() {
        if !text[i].is_ascii_digit() {
            return None;
        }
        v = v.wrapping_mul(10).wrapping_add((text[i] - b'0') as u64);
        i += 1;
    }
    Some(v)
}

fn append(out: &mut [u8], n: &mut usize, b: &[u8]) -> bool {
    if *n + b.len() > out.len() {
        return false;
    }
    out[*n..*n + b.len()].copy_from_slice(b);
    *n += b.len();
    true
}

pub struct Gnu {
    input: Option<Input>,
    text: [u8; TEXT],
    text_length: usize,
    text_at: Position,
    frames: [Frame; FRAMES],
    depth: usize,
    bodies: Option<Bytes>,
    macros: [Macro; MACROS],
    macro_count: usize,
    invocations: u32,
    conditions: [Condition; CONDITIONS],
    condition_depth: usize,
    collect: Collect,
    collect_depth: usize,
    collect_start: u64,
    collect_header: [u8; LINE],
    collect_header_length: usize,
    collect_at: Position,
    numeric: [(u64, u32); NUMERIC],
    numeric_count: usize,
    pcrel: u32,
    queue: [Statement; QUEUE],
    queue_first: usize,
    queue_count: usize,
    line: [u8; LINE],
    line_length: usize,
    line_used: usize,
    line_at: Position,
    file_at: Position,
    comment: bool,
    ended: bool,
    folders: [u8; SEARCH],
    folders_length: usize,
}

impl Gnu {
    pub fn new() -> Gnu {
        Gnu {
            input: None,
            text: [0; TEXT],
            text_length: 0,
            text_at: Position::new(),
            frames: [BLANK; FRAMES],
            depth: 0,
            bodies: None,
            macros: [Macro {
                header: 0,
                header_length: 0,
                body: 0,
                body_length: 0,
                live: false,
            }; MACROS],
            macro_count: 0,
            invocations: 0,
            conditions: [Condition {
                on: true,
                taken: true,
                outer: true,
            }; CONDITIONS],
            condition_depth: 0,
            collect: Collect::None,
            collect_depth: 0,
            collect_start: 0,
            collect_header: [0; LINE],
            collect_header_length: 0,
            collect_at: Position::new(),
            numeric: [(0, 0); NUMERIC],
            numeric_count: 0,
            pcrel: 0,
            queue: [
                Statement::new(),
                Statement::new(),
                Statement::new(),
                Statement::new(),
                Statement::new(),
                Statement::new(),
            ],
            queue_first: 0,
            queue_count: 0,
            line: [0; LINE],
            line_length: 0,
            line_used: 0,
            line_at: Position::new(),
            file_at: Position::new(),
            comment: false,
            ended: false,
            folders: [0; SEARCH],
            folders_length: 0,
        }
    }

    pub fn search(&mut self, own: &[u8], more: &[u8]) -> bool {
        if own.len() + 1 + more.len() > SEARCH {
            return false;
        }
        self.folders[..own.len()].copy_from_slice(own);
        self.folders[own.len()] = b'\n';
        self.folders[own.len() + 1..own.len() + 1 + more.len()].copy_from_slice(more);
        self.folders_length = own.len() + 1 + more.len();
        true
    }

    fn include(&mut self, asm: &mut Assembler, rest: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor { text: rest, at: 0 };
        c.skip();
        let name = c.quoted();
        if name.is_empty() {
            return Err(self.fault(b"E002", &[b"expected .include \"FILE\""]));
        }
        let mut path = [0u8; PATH];
        let mut file = None;
        if name[0] == b'/' {
            let pn = copy(&mut path, name);
            if let Ok(f) = asm.system.open(&path[..pn], Access::Read) {
                file = Some(f);
            }
        }
        let mut start = 0;
        let mut i = 0;
        while file.is_none() && i < self.folders_length {
            if self.folders[i] == b'\n' {
                let mut folder = [0u8; PATH];
                let fl = copy(&mut folder, &self.folders[start..i]);
                if let Some(pn) = join(&folder[..fl], name, &mut path)
                    && let Ok(f) = asm.system.open(&path[..pn], Access::Read)
                {
                    file = Some(f);
                }
                start = i + 1;
            }
            i += 1;
        }
        let file = match file {
            Some(f) => f,
            None => return Err(self.fault(b"C006", &[b"cannot find .include file ", name])),
        };
        let mut chunk = [0u8; 4096];
        let mut first = None;
        let mut total = 0u64;
        loop {
            let n = match asm.system.read(file, &mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    asm.system.close(file);
                    return Err(self.fault(b"C006", &[b"cannot read .include file ", name]));
                }
            };
            let at = self.keep(asm, &chunk[..n])?;
            if first.is_none() {
                first = Some(at);
            }
            total += n as u64;
        }
        asm.system.close(file);
        let at = self.keep(asm, b"\n")?;
        let start = match first {
            Some(s) => s,
            None => at,
        };
        self.push_frame(asm, start, start + total + 1)?;
        Ok(())
    }

    pub fn open(&mut self, input: Input) {
        self.input = Some(input);
    }

    pub fn reset(&mut self) {
        self.depth = 0;
        self.macro_count = 0;
        self.invocations = 0;
        self.condition_depth = 0;
        self.collect = Collect::None;
        self.numeric_count = 0;
        self.pcrel = 0;
        self.queue_count = 0;
        self.line_length = 0;
        self.line_used = 0;
        self.comment = false;
        self.ended = false;
        if let Some(b) = &mut self.bodies {
            b.clear();
        }
    }

    pub fn rewind(&mut self, system: &mut System) {
        let _ = system;
        if let Some(i) = &mut self.input {
            i.replay(0);
        }
        self.file_at = Position::new();
        self.file_at.line = 1;
        self.file_at.column = 1;
        self.frames[0] = BLANK;
        self.frames[0].kind = Source::File;
        self.depth = 1;
    }

    pub fn text(&mut self, system: &mut System, text: &[u8], at: Position) -> Result<(), Fault> {
        let _ = system;
        if text.len() > TEXT {
            return Err(Fault::new(
                b"R010",
                &[b"asm-text longer than 4096 bytes"],
                at,
                1,
            ));
        }
        self.text[..text.len()].copy_from_slice(text);
        self.text_length = text.len();
        self.text_at = at;
        self.depth = 0;
        self.frames[0] = BLANK;
        self.frames[0].kind = Source::Text;
        self.frames[0].end = text.len() as u64;
        self.frames[0].origin = at;
        self.depth = 1;
        self.line_used = 0;
        self.line_length = 0;
        self.ended = false;
        Ok(())
    }

    pub fn position(&self) -> u64 {
        match &self.input {
            Some(i) => i.position(),
            None => 0,
        }
    }

    pub fn history(&mut self, system: &mut System, start: u64, out: &mut [u8]) -> usize {
        match &mut self.input {
            Some(i) => match i.history(system, start, start + out.len() as u64, out) {
                Ok(n) => n,
                Err(_) => 0,
            },
            None => 0,
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        if let Some(b) = &mut self.bodies {
            b.finish(system);
        }
        self.bodies = None;
        if let Some(i) = &mut self.input {
            i.finish();
        }
    }

    fn fault(&self, code: &'static [u8], parts: &[&[u8]]) -> Fault {
        Fault::new(code, parts, self.line_at, 1)
    }

    fn store(&mut self, asm: &mut Assembler) -> Result<&mut Bytes, Fault> {
        if self.bodies.is_none() {
            let d = asm.directory;
            let dn = asm.directory_length;
            match Bytes::new(&mut asm.system, &d[..dn], asm.pages) {
                Ok(b) => self.bodies = Some(b),
                Err(e) => return Err(Fault::bare(e.code().as_bytes(), &[b"a window failed"])),
            }
        }
        match &mut self.bodies {
            Some(b) => Ok(b),
            None => Err(Fault::bare(b"C006", &[b"no store"])),
        }
    }

    fn keep(&mut self, asm: &mut Assembler, bytes: &[u8]) -> Result<u64, Fault> {
        let at = match &self.bodies {
            Some(b) => b.length(),
            None => 0,
        };
        self.store(asm)?;
        let r = match &mut self.bodies {
            Some(b) => b.add(&mut asm.system, bytes),
            None => return Err(Fault::bare(b"C006", &[b"no store"])),
        };
        if let Err(e) = r {
            return Err(Fault::bare(e.code().as_bytes(), &[b"a window failed"]));
        }
        Ok(at)
    }

    fn stored(&mut self, asm: &mut Assembler, at: u64, out: &mut [u8]) -> Result<(), Fault> {
        match &mut self.bodies {
            Some(b) => match b.copy(&mut asm.system, at, out) {
                Ok(_) => Ok(()),
                Err(e) => Err(Fault::bare(e.code().as_bytes(), &[b"a window failed"])),
            },
            None => Err(Fault::bare(b"C006", &[b"no store"])),
        }
    }

    fn read_line(&mut self, asm: &mut Assembler) -> Result<bool, Fault> {
        loop {
            if self.depth == 0 || self.ended {
                return Ok(false);
            }
            let top = self.depth - 1;
            let mut raw = [0u8; LINE];
            let mut n = 0;
            let mut got = false;
            match self.frames[top].kind {
                Source::File => {
                    let at = self.file_at;
                    if let Some(input) = &mut self.input {
                        loop {
                            let b = match input.next(&mut asm.system) {
                                Ok(b) => b,
                                Err(e) => {
                                    return Err(Fault::bare(
                                        e.code().as_bytes(),
                                        &[b"the input could not be read"],
                                    ));
                                }
                            };
                            match b {
                                None => break,
                                Some(c) => {
                                    got = true;
                                    self.file_at.offset += 1;
                                    if c == b'\n' {
                                        self.file_at.line += 1;
                                        self.file_at.column = 1;
                                        break;
                                    }
                                    if n < LINE {
                                        raw[n] = c;
                                        n += 1;
                                    }
                                }
                            }
                        }
                    }
                    self.line_at = at;
                }
                Source::Text => {
                    let f = &mut self.frames[top];
                    if f.at < f.end {
                        got = true;
                        while f.at < f.end {
                            let c = self.text[f.at as usize];
                            f.at += 1;
                            if c == b'\n' {
                                break;
                            }
                            if n < LINE {
                                raw[n] = c;
                                n += 1;
                            }
                        }
                    }
                    self.line_at = f.origin;
                }
                Source::Body | Source::RawBody => {
                    let (at, end) = (self.frames[top].at, self.frames[top].end);
                    if at < end {
                        got = true;
                        let mut k = at;
                        let mut chunk = [0u8; 256];
                        let mut stop = false;
                        while k < end && !stop {
                            let want = if end - k > 256 {
                                256
                            } else {
                                (end - k) as usize
                            };
                            self.stored(asm, k, &mut chunk[..want])?;
                            let mut j = 0;
                            while j < want {
                                k += 1;
                                if chunk[j] == b'\n' {
                                    stop = true;
                                    break;
                                }
                                if n < LINE {
                                    raw[n] = chunk[j];
                                    n += 1;
                                }
                                j += 1;
                            }
                        }
                        self.frames[top].at = k;
                    }
                    self.line_at = self.frames[top].origin;
                }
            }
            if !got {
                let f = &mut self.frames[top];
                if f.kind == Source::Body && f.item_count > 0 && f.item + 1 < f.item_count {
                    f.item += 1;
                    f.at = f.start;
                    let (s, l) = f.items[f.item];
                    f.names[0].2 = s;
                    f.names[0].3 = l;
                    continue;
                }
                if f.kind == Source::Body && f.repeats > 0 {
                    f.repeats -= 1;
                    f.at = f.start;
                    continue;
                }
                self.depth -= 1;
                continue;
            }
            let substituted = self.frames[top].kind == Source::Body;
            if substituted {
                self.line_length = self.substitute(top, &raw[..n]);
            } else {
                self.line[..n].copy_from_slice(&raw[..n]);
                self.line_length = n;
            }
            self.line_used = 0;
            return Ok(true);
        }
    }

    fn substitute(&mut self, top: usize, raw: &[u8]) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < raw.len() {
            let c = raw[i];
            if c == b'\\' && i + 1 < raw.len() {
                let next = raw[i + 1];
                if next == b'(' && i + 2 < raw.len() && raw[i + 2] == b')' {
                    i += 3;
                    continue;
                }
                if next == b'@' {
                    let mut d = [0u8; 24];
                    let k = number::decimal(self.frames[top].invocation as u64, &mut d);
                    append(&mut self.line, &mut n, &d[..k]);
                    i += 2;
                    continue;
                }
                let mut j = i + 1;
                while j < raw.len()
                    && (raw[j].is_ascii_alphanumeric()
                        || raw[j] == b'_'
                        || raw[j] == b'$'
                        || raw[j] == b'.')
                {
                    j += 1;
                }
                let f = &self.frames[top];
                let mut best: Option<usize> = None;
                let mut best_length = 0;
                let mut p = 0;
                while p < f.count {
                    let (ns, nl, _, _) = f.names[p];
                    let name = &f.args[ns as usize..(ns + nl) as usize];
                    let l = nl as usize;
                    if l > 0 && i + 1 + l <= j && &raw[i + 1..i + 1 + l] == name && l > best_length
                    {
                        best = Some(p);
                        best_length = l;
                    }
                    p += 1;
                }
                if let Some(p) = best {
                    let (_, _, vs, vl) = self.frames[top].names[p];
                    let mut v = [0u8; ARGS];
                    let vl = vl as usize;
                    v[..vl].copy_from_slice(&self.frames[top].args[vs as usize..vs as usize + vl]);
                    append(&mut self.line, &mut n, &v[..vl]);
                    i += 1 + best_length;
                    continue;
                }
            }
            if n < LINE {
                self.line[n] = c;
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn piece(&mut self, asm: &mut Assembler, out: &mut [u8; LINE]) -> Result<Option<usize>, Fault> {
        loop {
            if self.line_used >= self.line_length {
                if !self.read_line(asm)? {
                    return Ok(None);
                }
                if self.line_length == 0 {
                    continue;
                }
            }
            let mut n = 0;
            let mut quote = false;
            let mut i = self.line_used;
            while i < self.line_length {
                let c = self.line[i];
                if self.comment {
                    if c == b'*' && i + 1 < self.line_length && self.line[i + 1] == b'/' {
                        self.comment = false;
                        i += 2;
                        if n < LINE {
                            out[n] = b' ';
                            n += 1;
                        }
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if quote {
                    if c == b'\\' && i + 1 < self.line_length {
                        out[n] = c;
                        out[n + 1] = self.line[i + 1];
                        n += 2;
                        i += 2;
                        continue;
                    }
                    if c == b'"' {
                        quote = false;
                    }
                } else if c == b'"' {
                    quote = true;
                } else if c == b'#'
                    || (c == b'/' && i + 1 < self.line_length && self.line[i + 1] == b'/')
                {
                    break;
                } else if c == b'/' && i + 1 < self.line_length && self.line[i + 1] == b'*' {
                    self.comment = true;
                    i += 2;
                    continue;
                } else if c == b';' {
                    i += 1;
                    self.line_used = i;
                    return Ok(Some(n));
                }
                if n < LINE {
                    out[n] = c;
                    n += 1;
                }
                i += 1;
            }
            self.line_used = self.line_length;
            return Ok(Some(n));
        }
    }

    pub fn next(&mut self, asm: &mut Assembler, out: &mut Statement) -> Result<bool, Fault> {
        let mut piece = [0u8; LINE];
        loop {
            if self.queue_count > 0 {
                out.copy_from(&self.queue[self.queue_first]);
                self.queue_first = (self.queue_first + 1) % QUEUE;
                self.queue_count -= 1;
                return Ok(true);
            }
            let n = match self.piece(asm, &mut piece)? {
                Some(n) => n,
                None => {
                    if self.collect != Collect::None {
                        self.collect = Collect::None;
                        return Err(Fault::new(
                            b"E002",
                            &[b"a block is not closed (.endm or .endr missing)"],
                            self.collect_at,
                            1,
                        ));
                    }
                    if self.condition_depth > 0 && self.frames_done() {
                        self.condition_depth = 0;
                        return Err(self.fault(b"E002", &[b".if without .endif"]));
                    }
                    return Ok(false);
                }
            };
            self.statement(asm, &piece[..n])?;
        }
    }

    fn frames_done(&self) -> bool {
        self.depth == 0
    }

    fn on(&self) -> bool {
        self.condition_depth == 0 || self.conditions[self.condition_depth - 1].on
    }

    fn push_queue(&mut self) -> Result<usize, Fault> {
        if self.queue_count == QUEUE {
            return Err(self.fault(b"R010", &[b"too many statements from one line"]));
        }
        let i = (self.queue_first + self.queue_count) % QUEUE;
        self.queue_count += 1;
        self.queue[i].clear(Form::Instruction);
        self.queue[i].at = self.line_at;
        self.queue[i].length = 1;
        Ok(i)
    }

    fn statement(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor { text, at: 0 };
        c.skip();
        if c.done() {
            return Ok(());
        }
        if self.collect != Collect::None {
            return self.collect_line(asm, text);
        }
        let save = c.at;
        let word = c.name();
        let word_owned = {
            let mut w = [0u8; NAME];
            let l = if word.len() > NAME { NAME } else { word.len() };
            w[..l].copy_from_slice(&word[..l]);
            (w, l)
        };
        let word = &word_owned.0[..word_owned.1];
        if self.conditional(asm, word, &mut c)? {
            return Ok(());
        }
        if !self.on() {
            return Ok(());
        }
        c.at = save;
        loop {
            c.skip();
            let start = c.at;
            if c.peek().is_ascii_digit() {
                let mut k = c.at;
                while k < text.len() && text[k].is_ascii_digit() {
                    k += 1;
                }
                let mut j = k;
                while j < text.len() && space(text[j]) {
                    j += 1;
                }
                if j < text.len() && text[j] == b':' {
                    let v = match decimal(&text[start..k]) {
                        Some(v) => v,
                        None => 0,
                    };
                    let id = self.numeric_label(asm, v, 0, true)?;
                    let q = self.push_queue()?;
                    self.queue[q].form = Form::Label;
                    self.queue[q].push(Operand::expr(Expr::symbol(id)));
                    c.at = j + 1;
                    continue;
                }
                break;
            }
            let name = c.name();
            if !name.is_empty() {
                let mut j = c.at;
                while j < text.len() && space(text[j]) {
                    j += 1;
                }
                if j < text.len() && text[j] == b':' && !(j + 1 < text.len() && text[j + 1] == b'=')
                {
                    let id = asm.intern(name)?;
                    let q = self.push_queue()?;
                    self.queue[q].form = Form::Label;
                    self.queue[q].push(Operand::expr(Expr::symbol(id)));
                    c.at = j + 1;
                    continue;
                }
            }
            c.at = start;
            break;
        }
        if c.done() {
            return Ok(());
        }
        let start = c.at;
        let name = c.name();
        if name.is_empty() {
            return Err(self.fault(b"E002", &[b"expected a label, directive or instruction"]));
        }
        let mut nm = [0u8; NAME];
        let nl = if name.len() > NAME { NAME } else { name.len() };
        nm[..nl].copy_from_slice(&name[..nl]);
        let name = &nm[..nl];
        c.skip();
        if c.peek() == b'=' && c.peek2() != b'=' {
            c.at += 1;
            let rest = c.rest();
            return self.assignment(asm, name, rest);
        }
        let rest_start = c.at;
        let _ = start;
        let rest = c.rest();
        if name[0] == b'.' {
            return self.directive(asm, name, rest, text, rest_start);
        }
        if let Some(m) = self.find_macro(asm, name)? {
            return self.invoke(asm, m, rest);
        }
        self.instruction(asm, name, rest)
    }

    fn collect_line(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor { text, at: 0 };
        let word = c.name();
        let opens = match self.collect {
            Collect::Macro => word == b".macro",
            _ => word == b".rept" || word == b".irp" || word == b".irpc",
        };
        let closes = match self.collect {
            Collect::Macro => word == b".endm" || word == b".endmacro",
            _ => word == b".endr",
        };
        if opens {
            self.collect_depth += 1;
        }
        if closes {
            if self.collect_depth == 0 {
                return self.close_block(asm);
            }
            self.collect_depth -= 1;
        }
        self.keep(asm, text)?;
        self.keep(asm, b"\n")?;
        Ok(())
    }

    fn open_block(
        &mut self,
        asm: &mut Assembler,
        kind: Collect,
        header: &[u8],
    ) -> Result<(), Fault> {
        let n = if header.len() > LINE {
            LINE
        } else {
            header.len()
        };
        self.collect_header[..n].copy_from_slice(&header[..n]);
        self.collect_header_length = n;
        self.collect = kind;
        self.collect_depth = 0;
        self.collect_at = self.line_at;
        self.store(asm)?;
        self.collect_start = match &self.bodies {
            Some(b) => b.length(),
            None => 0,
        };
        Ok(())
    }

    fn close_block(&mut self, asm: &mut Assembler) -> Result<(), Fault> {
        let kind = self.collect;
        self.collect = Collect::None;
        let end = match &self.bodies {
            Some(b) => b.length(),
            None => 0,
        };
        let mut header = [0u8; LINE];
        let hn = self.collect_header_length;
        header[..hn].copy_from_slice(&self.collect_header[..hn]);
        match kind {
            Collect::Macro => {
                if self.macro_count == MACROS {
                    return Err(self.fault(b"R010", &[b"too many macros"]));
                }
                let h = self.keep(asm, &header[..hn])?;
                self.macros[self.macro_count] = Macro {
                    header: h,
                    header_length: hn as u64,
                    body: self.collect_start,
                    body_length: end - self.collect_start,
                    live: true,
                };
                self.macro_count += 1;
                Ok(())
            }
            Collect::Rept => {
                let v = self.evaluate(asm, &header[..hn])?;
                let count = if v.constant() && v.addend > 0 {
                    v.addend as u64
                } else {
                    0
                };
                if count == 0 {
                    return Ok(());
                }
                let f = self.push_frame(asm, self.collect_start, end)?;
                self.frames[f].repeats = count - 1;
                Ok(())
            }
            Collect::Irp | Collect::Irpc => {
                let mut c = Cursor {
                    text: &header[..hn],
                    at: 0,
                };
                let pname = c.name();
                let mut pn = [0u8; NAME];
                let pl = if pname.len() > NAME {
                    NAME
                } else {
                    pname.len()
                };
                pn[..pl].copy_from_slice(&pname[..pl]);
                c.eat(b',');
                let rest = c.rest();
                let mut values = [0u8; ARGS];
                let vn = if rest.len() > ARGS { ARGS } else { rest.len() };
                values[..vn].copy_from_slice(&rest[..vn]);
                let f = self.push_frame(asm, self.collect_start, end)?;
                let fr = &mut self.frames[f];
                fr.args_length = 0;
                let mut an = 0;
                append(&mut fr.args, &mut an, &pn[..pl]);
                let base = an;
                append(&mut fr.args, &mut an, &values[..vn]);
                fr.args_length = an;
                fr.count = 1;
                fr.names[0] = (0, pl as u16, 0, 0);
                fr.item_count = 0;
                if kind == Collect::Irpc {
                    let mut k = 0;
                    while k < vn && fr.item_count < ITEMS {
                        if !space(values[k]) {
                            fr.items[fr.item_count] = ((base + k) as u16, 1);
                            fr.item_count += 1;
                        }
                        k += 1;
                    }
                } else {
                    let mut parts = [(0usize, 0usize); OPERANDS];
                    let pc = split_arguments(&values[..vn], &mut parts);
                    let mut k = 0;
                    while k < pc && fr.item_count < ITEMS {
                        fr.items[fr.item_count] =
                            ((base + parts[k].0) as u16, (parts[k].1 - parts[k].0) as u16);
                        fr.item_count += 1;
                        k += 1;
                    }
                }
                if fr.item_count == 0 {
                    self.depth -= 1;
                    return Ok(());
                }
                let (s, l) = fr.items[0];
                fr.names[0].2 = s;
                fr.names[0].3 = l;
                fr.item = 0;
                Ok(())
            }
            Collect::None => Ok(()),
        }
    }

    fn push_frame(&mut self, asm: &mut Assembler, start: u64, end: u64) -> Result<usize, Fault> {
        if self.line_used < self.line_length {
            let mut tail = [0u8; LINE];
            let tn = self.line_length - self.line_used;
            tail[..tn].copy_from_slice(&self.line[self.line_used..self.line_length]);
            self.line_used = self.line_length;
            let trimmed = trim(&tail[..tn]);
            if !trimmed.is_empty() {
                if self.depth > 0
                    && self.frames[self.depth - 1].kind == Source::RawBody
                    && self.frames[self.depth - 1].at >= self.frames[self.depth - 1].end
                {
                    self.depth -= 1;
                }
                if self.depth == FRAMES {
                    return Err(self.fault(b"R010", &[b"macros or repeats nested too deeply"]));
                }
                let s = self.keep(asm, trimmed)?;
                let _ = self.keep(asm, b"\n")?;
                let rf = self.depth;
                self.frames[rf] = BLANK;
                self.frames[rf].kind = Source::RawBody;
                self.frames[rf].start = s;
                self.frames[rf].end = s + trimmed.len() as u64 + 1;
                self.frames[rf].at = s;
                self.frames[rf].origin = self.line_at;
                self.depth += 1;
            }
        }
        if self.depth == FRAMES {
            return Err(self.fault(b"R010", &[b"macros or repeats nested too deeply"]));
        }
        let f = self.depth;
        self.frames[f] = BLANK;
        self.frames[f].kind = Source::Body;
        self.frames[f].start = start;
        self.frames[f].end = end;
        self.frames[f].at = start;
        self.frames[f].origin = self.line_at;
        self.depth += 1;
        self.line_used = self.line_length;
        Ok(f)
    }

    fn find_macro(&mut self, asm: &mut Assembler, name: &[u8]) -> Result<Option<usize>, Fault> {
        let mut m = self.macro_count;
        while m > 0 {
            m -= 1;
            if !self.macros[m].live {
                continue;
            }
            let mut h = [0u8; NAME];
            let hl = self.macros[m].header_length;
            let take = if hl > NAME as u64 { NAME } else { hl as usize };
            self.stored(asm, self.macros[m].header, &mut h[..take])?;
            let mut c = Cursor {
                text: &h[..take],
                at: 0,
            };
            let mn = c.name();
            if mn.len() == name.len() && eq_fold(mn, name) {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    fn invoke(&mut self, asm: &mut Assembler, m: usize, rest: &[u8]) -> Result<(), Fault> {
        let mut header = [0u8; LINE];
        let hl = self.macros[m].header_length as usize;
        let hl = if hl > LINE { LINE } else { hl };
        self.stored(asm, self.macros[m].header, &mut header[..hl])?;
        let mut args = [0u8; LINE];
        let an = if rest.len() > LINE { LINE } else { rest.len() };
        args[..an].copy_from_slice(&rest[..an]);
        let (body, length) = (self.macros[m].body, self.macros[m].body_length);
        self.invocations += 1;
        let invocation = self.invocations;
        let f = self.push_frame(asm, body, body + length)?;
        let fr = &mut self.frames[f];
        fr.is_macro = true;
        fr.invocation = invocation;
        let mut c = Cursor {
            text: &header[..hl],
            at: 0,
        };
        c.name();
        c.eat(b',');
        let mut params = [(0usize, 0usize); OPERANDS];
        let rest_h = c.rest();
        let pstart = hl - rest_h.len();
        let pc = split_arguments(rest_h, &mut params);
        let mut values = [(0usize, 0usize); OPERANDS];
        let vc = split_arguments(&args[..an], &mut values);
        let mut n = 0usize;
        let mut p = 0;
        while p < pc && p < PARAMS {
            let (a, b) = (pstart + params[p].0, pstart + params[p].1);
            let spec = &header[a..b];
            let mut e = 0;
            while e < spec.len() && spec[e] != b'=' && spec[e] != b':' && !space(spec[e]) {
                e += 1;
            }
            let pname = &spec[..e];
            let mut default: &[u8] = b"";
            let mut vararg = false;
            let mut k = e;
            while k < spec.len() {
                if spec[k] == b'=' {
                    let mut d = k + 1;
                    while d < spec.len() && space(spec[d]) {
                        d += 1;
                    }
                    let mut de = d;
                    while de < spec.len() && spec[de] != b':' {
                        de += 1;
                    }
                    default = &spec[d..de];
                    k = de;
                    continue;
                }
                if spec[k] == b':' && spec.len() >= k + 7 && &spec[k + 1..k + 7] == b"vararg" {
                    vararg = true;
                }
                k += 1;
            }
            let ns = n;
            if !append(&mut fr.args, &mut n, pname) {
                break;
            }
            let vs = n;
            let value: &[u8] = if p < vc {
                if vararg {
                    &args[values[p].0..an]
                } else {
                    &args[values[p].0..values[p].1]
                }
            } else {
                default
            };
            let value = unquote(value);
            if !append(&mut fr.args, &mut n, value) {
                break;
            }
            fr.names[p] = (ns as u16, pname.len() as u16, vs as u16, value.len() as u16);
            p += 1;
        }
        fr.count = p;
        fr.args_length = n;
        Ok(())
    }

    fn conditional(
        &mut self,
        asm: &mut Assembler,
        word: &[u8],
        c: &mut Cursor,
    ) -> Result<bool, Fault> {
        let is_if = word.len() >= 3 && &word[..3] == b".if";
        if is_if {
            let outer = self.on();
            if self.condition_depth == CONDITIONS {
                return Err(self.fault(b"R010", &[b".if nested too deeply"]));
            }
            let truth = if outer {
                self.test(asm, word, c.rest())?
            } else {
                false
            };
            self.conditions[self.condition_depth] = Condition {
                on: outer && truth,
                taken: truth,
                outer,
            };
            self.condition_depth += 1;
            return Ok(true);
        }
        if word == b".elseif" || word == b".else" || word == b".endif" {
            if self.condition_depth == 0 {
                return Err(self.fault(b"E002", &[word, b" without .if"]));
            }
            let top = self.condition_depth - 1;
            if word == b".endif" {
                self.condition_depth -= 1;
                return Ok(true);
            }
            let k = self.conditions[top];
            if word == b".else" {
                self.conditions[top].on = k.outer && !k.taken;
                self.conditions[top].taken = true;
                return Ok(true);
            }
            let truth = if k.outer && !k.taken {
                self.test(asm, b".if", c.rest())?
            } else {
                false
            };
            self.conditions[top].on = truth;
            if truth {
                self.conditions[top].taken = true;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn test(&mut self, asm: &mut Assembler, word: &[u8], rest: &[u8]) -> Result<bool, Fault> {
        match word {
            b".ifdef" | b".ifndef" => {
                let id = asm.intern(rest)?;
                let s = asm.symbol(id)?;
                let defined = (s.has(crate::object::symbols::DEFINED)
                    || s.has(crate::object::symbols::ABSOLUTE))
                    && s.pass == asm.pass;
                Ok(defined == (word == b".ifdef"))
            }
            b".ifb" | b".ifnb" => Ok(rest.is_empty() == (word == b".ifb")),
            b".ifc" | b".ifnc" | b".ifeqs" | b".ifnes" => {
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split(rest, &mut parts);
                let a: &[u8] = if n > 0 {
                    unquote(&rest[parts[0].0..parts[0].1])
                } else {
                    b""
                };
                let b: &[u8] = if n > 1 {
                    unquote(&rest[parts[1].0..parts[1].1])
                } else {
                    b""
                };
                Ok((a == b) == (word == b".ifc" || word == b".ifeqs"))
            }
            _ => {
                let v = self.evaluate(asm, rest)?;
                let x = if v.constant() { v.addend } else { 0 };
                Ok(match word {
                    b".if" | b".ifne" => x != 0,
                    b".ifeq" => x == 0,
                    b".ifgt" => x > 0,
                    b".ifge" => x >= 0,
                    b".iflt" => x < 0,
                    b".ifle" => x <= 0,
                    _ => {
                        return Err(self.fault(b"A004", &[b"unknown directive ", word]));
                    }
                })
            }
        }
    }

    fn numeric_label(
        &mut self,
        asm: &mut Assembler,
        n: u64,
        offset: u32,
        define: bool,
    ) -> Result<u32, Fault> {
        let mut i = 0;
        while i < self.numeric_count && self.numeric[i].0 != n {
            i += 1;
        }
        if i == self.numeric_count {
            if self.numeric_count == NUMERIC {
                return Err(self.fault(b"R010", &[b"too many numeric labels"]));
            }
            self.numeric[i] = (n, 0);
            self.numeric_count += 1;
        }
        if define {
            self.numeric[i].1 += 1;
        }
        let count = self.numeric[i].1 + offset;
        let mut t = [0u8; 64];
        let mut k = 0;
        append(&mut t, &mut k, b".L");
        let mut d = [0u8; 24];
        let dn = number::decimal(n, &mut d);
        append(&mut t, &mut k, &d[..dn]);
        append(&mut t, &mut k, b"\x02");
        let cn = number::decimal(count as u64, &mut d);
        append(&mut t, &mut k, &d[..cn]);
        asm.intern(&t[..k])
    }

    fn evaluate(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<Value, Fault> {
        let mut c = Cursor { text, at: 0 };
        let v = self.expression(asm, &mut c, 0)?;
        if !c.done() {
            return Err(self.fault(b"E002", &[b"unexpected text in expression: ", c.rest()]));
        }
        Ok(v)
    }

    fn expression(
        &mut self,
        asm: &mut Assembler,
        c: &mut Cursor,
        level: u8,
    ) -> Result<Value, Fault> {
        if level > 4 {
            return self.unary(asm, c, 0);
        }
        let mut left = self.expression(asm, c, level + 1)?;
        loop {
            c.skip();
            let a = c.peek();
            let b = c.peek2();
            let (op, width): (&[u8], usize) = match level {
                0 if a == b'|' && b == b'|' => (b"||", 2),
                1 if a == b'&' && b == b'&' => (b"&&", 2),
                2 if a == b'=' && b == b'=' => (b"==", 2),
                2 if a == b'!' && b == b'=' => (b"!=", 2),
                2 if a == b'<' && b == b'>' => (b"!=", 2),
                2 if a == b'<' && b == b'=' => (b"<=", 2),
                2 if a == b'>' && b == b'=' => (b">=", 2),
                2 if a == b'<' && b != b'<' => (b"<", 1),
                2 if a == b'>' && b != b'>' => (b">", 1),
                2 if a == b'+' => (b"+", 1),
                2 if a == b'-' => (b"-", 1),
                3 if a == b'|' && b != b'|' => (b"|", 1),
                3 if a == b'&' && b != b'&' => (b"&", 1),
                3 if a == b'^' => (b"^", 1),
                3 if a == b'!' && b != b'=' => (b"!", 1),
                4 if a == b'*' => (b"*", 1),
                4 if a == b'/' => (b"/", 1),
                4 if a == b'%' && !b.is_ascii_alphabetic() => (b"%", 1),
                4 if a == b'<' && b == b'<' => (b"<<", 2),
                4 if a == b'>' && b == b'>' => (b">>", 2),
                _ => (b"", 0),
            };
            if width == 0 {
                return Ok(left);
            }
            c.at += width;
            let right = self.expression(asm, c, level + 1)?;
            left = self.binary(asm, op, left, right)?;
        }
    }

    fn binary(
        &mut self,
        asm: &mut Assembler,
        op: &[u8],
        a: Value,
        b: Value,
    ) -> Result<Value, Fault> {
        if op == b"+" || op == b"-" {
            let mut v = a;
            if b.operator != Operator::None {
                if v.operator != Operator::None {
                    v.bad = true;
                }
                v.operator = b.operator;
            }
            v.bad |= b.bad;
            if op == b"+" {
                v.addend = v.addend.wrapping_add(b.addend);
            } else {
                v.addend = v.addend.wrapping_sub(b.addend);
            }
            let (bp, bpc, bm, bmc) = if op == b"+" {
                (b.plus, b.plus_count, b.minus, b.minus_count)
            } else {
                (b.minus, b.minus_count, b.plus, b.plus_count)
            };
            let mut i = 0;
            while i < bpc {
                if v.plus_count == 2 {
                    v.bad = true;
                } else {
                    v.plus[v.plus_count] = bp[i];
                    v.plus_count += 1;
                }
                i += 1;
            }
            i = 0;
            while i < bmc {
                if v.minus_count == 2 {
                    v.bad = true;
                } else {
                    v.minus[v.minus_count] = bm[i];
                    v.minus_count += 1;
                }
                i += 1;
            }
            return self.fold(asm, v);
        }
        if !a.constant() || !b.constant() {
            let mut v = Value::number(0);
            v.bad = asm.stage == Pass::Encode;
            return Ok(v);
        }
        let (x, y) = (a.addend, b.addend);
        let r = match op {
            b"*" => x.wrapping_mul(y),
            b"/" => {
                if y == 0 {
                    0
                } else {
                    x.wrapping_div(y)
                }
            }
            b"%" => {
                if y == 0 {
                    0
                } else {
                    x.wrapping_rem(y)
                }
            }
            b"<<" => x.wrapping_shl(y as u32),
            b">>" => x.wrapping_shr(y as u32),
            b"|" => x | y,
            b"&" => x & y,
            b"^" => x ^ y,
            b"!" => x | !y,
            b"==" => -((x == y) as i64),
            b"!=" => -((x != y) as i64),
            b"<" => -((x < y) as i64),
            b">" => -((x > y) as i64),
            b"<=" => -((x <= y) as i64),
            b">=" => -((x >= y) as i64),
            b"&&" => (x != 0 && y != 0) as i64,
            b"||" => (x != 0 || y != 0) as i64,
            _ => 0,
        };
        Ok(Value::number(r))
    }

    fn fold(&mut self, asm: &mut Assembler, v: Value) -> Result<Value, Fault> {
        let mut v = v;
        let mut i = 0;
        while i < v.plus_count {
            let p = asm.place(v.plus[i])?;
            let mut j = 0;
            let mut paired = false;
            while j < v.minus_count && !paired {
                let m = asm.place(v.minus[j])?;
                let value = match (p, m) {
                    (Place::Defined(a, x), Place::Defined(b, y)) if a == b && !asm.relax => {
                        Some(x as i64 - y as i64)
                    }
                    (Place::Unknown, _) | (_, Place::Unknown) => Some(0),
                    _ => None,
                };
                if let Some(d) = value {
                    v.addend = v.addend.wrapping_add(d);
                    v.plus[i] = v.plus[v.plus_count - 1];
                    v.plus_count -= 1;
                    v.minus[j] = v.minus[v.minus_count - 1];
                    v.minus_count -= 1;
                    paired = true;
                }
                j += 1;
            }
            if !paired {
                i += 1;
            }
        }
        Ok(v)
    }

    fn unary(&mut self, asm: &mut Assembler, c: &mut Cursor, depth: usize) -> Result<Value, Fault> {
        if depth > DEPTH {
            return Err(self.fault(b"R010", &[b"expression nested too deeply"]));
        }
        c.skip();
        let ch = c.peek();
        if ch == b'-' || ch == b'~' || ch == b'!' || ch == b'+' {
            c.at += 1;
            let v = self.unary(asm, c, depth + 1)?;
            if ch == b'+' {
                return Ok(v);
            }
            if ch == b'-' {
                let mut n = v;
                n.addend = v.addend.wrapping_neg();
                n.plus = v.minus;
                n.plus_count = v.minus_count;
                n.minus = v.plus;
                n.minus_count = v.plus_count;
                if v.operator != Operator::None {
                    n.bad = true;
                }
                return Ok(n);
            }
            if !v.constant() {
                let mut n = Value::number(0);
                n.bad = asm.stage == Pass::Encode;
                return Ok(n);
            }
            return Ok(Value::number(if ch == b'~' {
                !v.addend
            } else {
                (v.addend == 0) as i64
            }));
        }
        if ch == b'(' {
            c.at += 1;
            let v = self.expression(asm, c, 0)?;
            if !c.eat(b')') {
                return Err(self.fault(b"E002", &[b"expected )"]));
            }
            return Ok(v);
        }
        if ch == b'%' {
            c.at += 1;
            let op = c.name();
            let operator = match Operator::parse(op) {
                Some(o) => o,
                None => return Err(self.fault(b"A004", &[b"unknown relocation operator %", op])),
            };
            if !c.eat(b'(') {
                return Err(self.fault(b"E002", &[b"expected ( after %", op]));
            }
            let mut v = self.expression(asm, c, 0)?;
            if !c.eat(b')') {
                return Err(self.fault(b"E002", &[b"expected )"]));
            }
            if v.operator != Operator::None {
                v.bad = true;
            }
            v.operator = operator;
            return Ok(v);
        }
        if ch == b'\'' {
            c.at += 1;
            let mut v = c.peek() as i64;
            if c.peek() == b'\\' {
                c.at += 1;
                let mut o = [0u8; 1];
                let e = [b'\\', c.peek()];
                unescape(&e, &mut o);
                v = o[0] as i64;
            }
            c.at += 1;
            if c.peek() == b'\'' {
                c.at += 1;
            }
            return Ok(Value::number(v));
        }
        if ch.is_ascii_digit() {
            return self.number(asm, c);
        }
        if ch == b'.' && !symbol_char(c.peek2()) {
            c.at += 1;
            let mut v = Value::number(0);
            v.plus[0] = HERE;
            v.plus_count = 1;
            return Ok(v);
        }
        let name = c.name();
        if name.is_empty() {
            return Err(self.fault(b"E002", &[b"expected an expression"]));
        }
        let mut n = [0u8; NAME];
        let l = if name.len() > NAME { NAME } else { name.len() };
        n[..l].copy_from_slice(&name[..l]);
        if c.peek() == b'@' {
            c.at += 1;
            c.name();
        }
        let id = asm.intern(&n[..l])?;
        if let Place::Absolute(x) = asm.place(id)? {
            return Ok(Value::number(x));
        }
        let mut v = Value::number(0);
        v.plus[0] = id;
        v.plus_count = 1;
        Ok(v)
    }

    fn number(&mut self, asm: &mut Assembler, c: &mut Cursor) -> Result<Value, Fault> {
        let start = c.at;
        let text = c.text;
        let mut i = c.at;
        let mut v: u64 = 0;
        if text[i] == b'0' && i + 1 < text.len() && (text[i + 1] == b'x' || text[i + 1] == b'X') {
            i += 2;
            while i < text.len() && text[i].is_ascii_hexdigit() {
                v = v.wrapping_mul(16).wrapping_add(hex_digit(text[i]) as u64);
                i += 1;
            }
        } else if text[i] == b'0'
            && i + 1 < text.len()
            && (text[i + 1] == b'b' || text[i + 1] == b'B')
            && i + 2 < text.len()
            && (text[i + 2] == b'0' || text[i + 2] == b'1')
        {
            i += 2;
            while i < text.len() && (text[i] == b'0' || text[i] == b'1') {
                v = v * 2 + (text[i] - b'0') as u64;
                i += 1;
            }
        } else {
            while i < text.len() && text[i].is_ascii_digit() {
                i += 1;
            }
            if i < text.len()
                && (text[i] == b'b' || text[i] == b'f')
                && !(i + 1 < text.len() && symbol_char(text[i + 1]))
            {
                let n = match decimal(&text[start..i]) {
                    Some(n) => n,
                    None => 0,
                };
                let forward = text[i] == b'f';
                c.at = i + 1;
                let id = self.numeric_label(asm, n, if forward { 1 } else { 0 }, false)?;
                let mut val = Value::number(0);
                val.plus[0] = id;
                val.plus_count = 1;
                return Ok(val);
            }
            let octal = text[start] == b'0' && i - start > 1;
            let mut k = start;
            while k < i {
                v = if octal {
                    v.wrapping_mul(8).wrapping_add((text[k] - b'0') as u64)
                } else {
                    v.wrapping_mul(10).wrapping_add((text[k] - b'0') as u64)
                };
                k += 1;
            }
        }
        if i < text.len() && (text[i] == b'u' || text[i] == b'U') {
            i += 1;
        }
        let mut l = 0;
        while l < 2 && i < text.len() && (text[i] == b'l' || text[i] == b'L') {
            i += 1;
            l += 1;
        }
        c.at = i;
        Ok(Value::number(v as i64))
    }

    fn assignment(&mut self, asm: &mut Assembler, name: &[u8], rest: &[u8]) -> Result<(), Fault> {
        let id = asm.intern(name)?;
        let v = self.evaluate(asm, rest)?;
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(b".set");
        self.queue[q].push(Operand::expr(Expr::symbol(id)));
        match v.expr() {
            Some(e) => {
                self.queue[q].push(Operand::expr(e));
                Ok(())
            }
            None => {
                self.queue[q].push(Operand::expr(Expr::number(0)));
                Ok(())
            }
        }
    }

    fn operand(
        &mut self,
        asm: &mut Assembler,
        text: &[u8],
        s: &mut Statement,
    ) -> Result<(), Fault> {
        if text.is_empty() {
            return Err(self.fault(b"E002", &[b"an empty operand"]));
        }
        if text[0] == b'"' {
            let mut b = [0u8; TEXT];
            let mut n = 0;
            let mut i = 0;
            while i < text.len() {
                while i < text.len() && space(text[i]) {
                    i += 1;
                }
                if i >= text.len() {
                    break;
                }
                if text[i] != b'"' {
                    return Err(self.fault(b"E002", &[b"expected a string"]));
                }
                let start = i + 1;
                let mut j = start;
                while j < text.len() && text[j] != b'"' {
                    if text[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let end = if j > text.len() { text.len() } else { j };
                n += unescape(&text[start..end], &mut b[n..]);
                i = j + 1;
            }
            if !s.push_text(&b[..n], NO_SYMBOL) {
                return Err(self.fault(b"R010", &[b"too many operands"]));
            }
            return Ok(());
        }
        if text[text.len() - 1] == b')' {
            let mut depth = 0i32;
            let mut k = text.len();
            while k > 0 {
                k -= 1;
                if text[k] == b')' {
                    depth += 1;
                } else if text[k] == b'(' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            if depth == 0 && k + 1 < text.len() {
                let inner = trim(&text[k + 1..text.len() - 1]);
                if is_register(inner) && (k == 0 || text[k - 1] != b'%') {
                    let before = trim(&text[..k]);
                    let offset = if before.is_empty() {
                        Expr::number(0)
                    } else {
                        let v = self.evaluate(asm, before)?;
                        self.expr_of(asm, &v)?
                    };
                    let base = asm.intern(inner)?;
                    let mut o = Operand::expr(offset);
                    o.kind = Kind::Mem;
                    o.base = base;
                    if !s.push(o) {
                        return Err(self.fault(b"R010", &[b"too many operands"]));
                    }
                    return Ok(());
                }
            }
        }
        let mut c = Cursor { text, at: 0 };
        let name = c.name();
        if !name.is_empty() && c.done() && !(name == b".") {
            let id = asm.intern(name)?;
            if !s.push(Operand::expr(Expr::symbol(id))) {
                return Err(self.fault(b"R010", &[b"too many operands"]));
            }
            return Ok(());
        }
        let v = self.evaluate(asm, text)?;
        let e = self.expr_of(asm, &v)?;
        if !s.push(Operand::expr(e)) {
            return Err(self.fault(b"R010", &[b"too many operands"]));
        }
        Ok(())
    }

    fn expr_of(&mut self, asm: &mut Assembler, v: &Value) -> Result<Expr, Fault> {
        match v.expr() {
            Some(e) => Ok(e),
            None => {
                if asm.stage == Pass::Size {
                    return Ok(Expr::number(0));
                }
                Err(self.fault(b"A002", &[b"the expression is not a constant, a symbol plus a constant, or a difference"]))
            }
        }
    }

    fn operands(
        &mut self,
        asm: &mut Assembler,
        rest: &[u8],
        s: &mut Statement,
    ) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        let mut i = 0;
        while i < n {
            self.operand(asm, &rest[parts[i].0..parts[i].1], s)?;
            i += 1;
        }
        Ok(())
    }

    fn directive(
        &mut self,
        asm: &mut Assembler,
        name: &[u8],
        rest: &[u8],
        line: &[u8],
        rest_start: usize,
    ) -> Result<(), Fault> {
        let _ = (line, rest_start);
        match name {
            b".include" => return self.include(asm, rest),
            b".macro" => return self.open_block(asm, Collect::Macro, rest),
            b".rept" => return self.open_block(asm, Collect::Rept, rest),
            b".irp" => return self.open_block(asm, Collect::Irp, rest),
            b".irpc" => return self.open_block(asm, Collect::Irpc, rest),
            b".endm" | b".endr" | b".endmacro" => {
                return Err(self.fault(b"E002", &[name, b" without its opening directive"]));
            }
            b".exitm" => {
                let mut f = self.depth;
                while f > 0 {
                    f -= 1;
                    if self.frames[f].is_macro {
                        self.depth = f;
                        self.line_used = self.line_length;
                        return Ok(());
                    }
                }
                return Err(self.fault(b"E002", &[b".exitm outside a macro"]));
            }
            b".purgem" => {
                if let Some(m) = self.find_macro(asm, trim(rest))? {
                    self.macros[m].live = false;
                }
                return Ok(());
            }
            b".end" => {
                self.ended = true;
                return Ok(());
            }
            b".err" | b".error" => {
                let mut b = [0u8; 160];
                let n = unescape(unquote(rest), &mut b);
                return Err(self.fault(b"E002", &[b".error: ", &b[..n]]));
            }
            b".warning" | b".print" | b".addrsig" | b".addrsig_sym" | b".altmacro"
            | b".noaltmacro" | b".nolist" | b".list" | b".eject" | b".title" | b".sbttl"
            | b".psize" => {
                return Ok(());
            }
            b".insn" => return self.insn(asm, rest),
            b".org" => return self.org(asm, rest),
            b".subsection" => {
                let v = self.evaluate(asm, rest)?;
                let n = if v.constant() { v.addend } else { 0 };
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".subsection");
                self.queue[q].push(Operand::expr(Expr::number(n)));
                return Ok(());
            }
            b".section" | b".pushsection" => return self.section(asm, name, rest),
            b".type" => {
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split_arguments(rest, &mut parts);
                if n != 2 {
                    return Err(self.fault(b"E002", &[b"expected .type SYMBOL, @KIND"]));
                }
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".type");
                let sym = asm.intern(trim(&rest[parts[0].0..parts[0].1]))?;
                let mut kind = trim(&rest[parts[1].0..parts[1].1]);
                if !kind.is_empty() && (kind[0] == b'@' || kind[0] == b'%') {
                    kind = &kind[1..];
                }
                let k = asm.intern(kind)?;
                self.queue[q].push(Operand::expr(Expr::symbol(sym)));
                self.queue[q].push(Operand::expr(Expr::symbol(k)));
                return Ok(());
            }
            b".option" => {
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".option");
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split(rest, &mut parts);
                let mut i = 0;
                while i < n {
                    let w = trim(&rest[parts[i].0..parts[i].1]);
                    let id = asm.intern(w)?;
                    self.queue[q].push(Operand::expr(Expr::symbol(id)));
                    i += 1;
                }
                return Ok(());
            }
            _ => {}
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        let mut dn = [0u8; NAME];
        let mut l = 0;
        let name: &[u8] = match name {
            b".chericap" => b".capability",
            b".chericap_ro" => b".capability-ro",
            _ => name,
        };
        append(&mut dn, &mut l, name);
        self.queue[q].set_name(&dn[..l]);
        let mut s = Statement::new();
        s.clear(Form::Directive);
        if name == b".loc" || name == b".file" {
            let mut parts = [(0usize, 0usize); OPERANDS];
            let n = split_arguments(rest, &mut parts);
            let mut k = 0;
            while k < n {
                self.operand(asm, &rest[parts[k].0..parts[k].1], &mut s)?;
                k += 1;
            }
        } else {
            self.operands(asm, rest, &mut s)?;
        }
        let i = (self.queue_first + self.queue_count - 1) % QUEUE;
        let mut k = 0;
        while k < s.count {
            if s.operands[k].kind == Kind::Text {
                let t = s.text_of(k);
                let mut b = [0u8; TEXT];
                b[..t.len()].copy_from_slice(t);
                self.queue[i].push_text(&b[..t.len()], NO_SYMBOL);
            } else {
                self.queue[i].push(s.operands[k]);
            }
            k += 1;
        }
        Ok(())
    }

    fn section(&mut self, asm: &mut Assembler, directive: &[u8], rest: &[u8]) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        if n == 0 {
            return Err(self.fault(b"E002", &[b"expected a section name"]));
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(directive);
        let name = unquote(trim(&rest[parts[0].0..parts[0].1]));
        let mut nb = [0u8; NAME];
        let nl = if name.len() > NAME { NAME } else { name.len() };
        nb[..nl].copy_from_slice(&name[..nl]);
        self.queue[q].push_text(&nb[..nl], NO_SYMBOL);
        if n > 1 {
            let flags = unquote(trim(&rest[parts[1].0..parts[1].1]));
            let mut fb = [0u8; 32];
            let fl = if flags.len() > 32 { 32 } else { flags.len() };
            fb[..fl].copy_from_slice(&flags[..fl]);
            let key = asm.intern(b":flags")?;
            self.queue[q].push_text(&fb[..fl], key);
        }
        if n > 2 {
            let kind = trim(&rest[parts[2].0..parts[2].1]);
            let mut kb = [0u8; 32];
            let kl = if kind.len() > 32 { 32 } else { kind.len() };
            kb[..kl].copy_from_slice(&kind[..kl]);
            let key = asm.intern(b":type")?;
            self.queue[q].push_text(&kb[..kl], key);
        }
        if n > 3 {
            let group = trim(&rest[parts[3].0..parts[3].1]);
            let mut gb = [0u8; NAME];
            let gl = if group.len() > NAME {
                NAME
            } else {
                group.len()
            };
            gb[..gl].copy_from_slice(&group[..gl]);
            let key = asm.intern(b":group")?;
            self.queue[q].push_text(&gb[..gl], key);
        }
        if n > 4 && trim(&rest[parts[4].0..parts[4].1]) == b"comdat" {
            let key = asm.intern(b":comdat")?;
            self.queue[q].push_text(b"true", key);
        }
        Ok(())
    }

    fn org(&mut self, asm: &mut Assembler, rest: &[u8]) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        if n == 0 {
            return Err(self.fault(b"E002", &[b"expected .org EXPR"]));
        }
        let v = self.evaluate(asm, &rest[parts[0].0..parts[0].1])?;
        let fill = if n > 1 {
            let f = self.evaluate(asm, &rest[parts[1].0..parts[1].1])?;
            f.addend
        } else {
            0
        };
        let (cur_sec, here) = asm.here()?;
        let here = here as i64;
        let target = if v.plus_count == 1 && v.minus_count == 0 && v.plus[0] == HERE {
            here + v.addend
        } else if v.constant() {
            v.addend
        } else if v.plus_count == 1 && v.minus_count == 0 && v.operator == Operator::None && !v.bad
        {
            let sym = asm.symbol(v.plus[0])?;
            if sym.has(crate::object::symbols::DEFINED)
                && sym.section > 0
                && sym.section as usize - 1 == cur_sec
            {
                sym.value as i64 + v.addend
            } else {
                if asm.stage == Pass::Size {
                    return Ok(());
                }
                return Err(self.fault(b"A002", &[b".org needs an offset in the current section"]));
            }
        } else {
            if asm.stage == Pass::Size {
                return Ok(());
            }
            return Err(self.fault(b"A002", &[b".org needs an offset in the current section"]));
        };
        if target < here {
            if asm.stage == Pass::Size {
                return Ok(());
            }
            return Err(self.fault(b"A002", &[b".org cannot move backwards"]));
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(b".zero");
        self.queue[q].push(Operand::expr(Expr::number(target - here)));
        self.queue[q].push(Operand::expr(Expr::number(fill)));
        Ok(())
    }

    fn instruction(&mut self, asm: &mut Assembler, name: &[u8], rest: &[u8]) -> Result<(), Fault> {
        let mut lower = [0u8; NAME];
        let mut i = 0;
        while i < name.len() && i < NAME {
            lower[i] = name[i].to_ascii_lowercase();
            i += 1;
        }
        let name = &lower[..i];
        let mut s = Statement::new();
        s.clear(Form::Instruction);
        s.set_name(name);
        s.at = self.line_at;
        s.length = 1;
        self.operands(asm, rest, &mut s)?;
        if asm.bits() == 32 {
            let mut k = 0;
            while k < s.count {
                let e = &mut s.operands[k].expr;
                if s.operands[k].kind == Kind::Expr
                    && e.operator == Operator::None
                    && e.plus == NO_SYMBOL
                    && e.minus == NO_SYMBOL
                    && (0x8000_0000..=0xffff_ffff).contains(&e.addend)
                {
                    e.addend = e.addend as u32 as i32 as i64;
                }
                k += 1;
            }
        }
        if self.pseudo(asm, &mut s)? {
            return Ok(());
        }
        self.emit(&s)
    }

    fn emit(&mut self, s: &Statement) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].copy_from(s);
        self.queue[q].at = self.line_at;
        self.queue[q].length = 1;
        Ok(())
    }

    fn emit_instruction(&mut self, name: &[u8], operands: &[Operand]) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].form = Form::Instruction;
        self.queue[q].set_name(name);
        let mut i = 0;
        while i < operands.len() {
            self.queue[q].push(operands[i]);
            i += 1;
        }
        Ok(())
    }

    fn emit_label(&mut self, id: u32) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].form = Form::Label;
        self.queue[q].push(Operand::expr(Expr::symbol(id)));
        Ok(())
    }

    fn pcrel_label(&mut self, asm: &mut Assembler) -> Result<u32, Fault> {
        let mut t = [0u8; 40];
        let mut k = 0;
        append(&mut t, &mut k, b".Lpcrel_hi");
        let mut d = [0u8; 24];
        let n = number::decimal(self.pcrel as u64, &mut d);
        append(&mut t, &mut k, &d[..n]);
        self.pcrel += 1;
        asm.intern(&t[..k])
    }

    fn reg(&mut self, asm: &mut Assembler, name: &[u8]) -> Result<Operand, Fault> {
        Ok(Operand::expr(Expr::symbol(asm.intern(name)?)))
    }

    fn pseudo(&mut self, asm: &mut Assembler, s: &mut Statement) -> Result<bool, Fault> {
        let is_cap_mem = match s.name() {
            b"clc" | b"csc" | b"clw" | b"csw" | b"clb" | b"clbu" | b"clh" | b"clhu" | b"csb"
            | b"csh" => true,
            _ => false,
        };
        if is_cap_mem {
            let integer = match s.name() {
                b"clc" | b"csc" => false,
                _ => true,
            };
            let mut b = [0u8; NAME];
            let n = s.name_length - 1;
            b[..n].copy_from_slice(&s.name()[1..]);
            s.set_name(&b[..n]);
            if integer {
                let mut k = 0;
                while k < s.count {
                    if s.operands[k].kind == Kind::Mem {
                        let base = s.operands[k].base;
                        let mut t = [0u8; 16];
                        let m = asm.text(base, &mut t);
                        if m > 1 && m < 16 && t[0] == b'c' && is_register(&t[1..m]) {
                            s.operands[k].base = asm.intern(&t[1..m])?;
                        } else if &t[..m] == b"cnull" {
                            s.operands[k].base = asm.intern(b"zero")?;
                        }
                    }
                    k += 1;
                }
            }
        }
        let is_cheriot_alias = match s.name() {
            b"cincoffset" | b"cincoffsetimm" | b"cincaddr" | b"csetbounds" => true,
            _ => false,
        };
        if is_cheriot_alias && s.count == 3 {
            let last = s.operands[2];
            let register = last.kind == Kind::Expr && is_register_expr(asm, &last.expr);
            let row: &[u8] = match (s.name(), register) {
                (b"csetbounds", false) => b"csetboundsimm",
                (b"csetbounds", true) => b"csetbounds",
                (_, false) => b"cincaddrimm",
                (_, true) => b"cincaddr",
            };
            let mut b = [0u8; NAME];
            b[..row.len()].copy_from_slice(row);
            s.set_name(&b[..row.len()]);
        }
        if asm.y() {
            let mapped: Option<&[u8]> = match s.name() {
                b"modesw.cap" => Some(b"ymodeswy"),
                b"modesw.int" => Some(b"ymodeswi"),
                b"gctag" => Some(b"ytagr"),
                b"gcbase" => Some(b"ybaser"),
                b"gclen" => Some(b"ylenr"),
                b"gcperm" => Some(b"ypermr"),
                b"gctype" => Some(b"ytyper"),
                b"gcmode" => Some(b"ymoder"),
                b"gchi" => Some(b"yhir"),
                b"gctop" => Some(b"ytopr"),
                b"scaddr" => Some(b"yaddrw"),
                b"scbnds" => Some(b"ybndsw"),
                b"scbndsr" => Some(b"ybndsrw"),
                b"scbndsi" => Some(b"ybndswi"),
                b"scmode" => Some(b"ymodew"),
                b"schi" => Some(b"yhiw"),
                b"cram" => Some(b"yamask"),
                b"cbld" => Some(b"ybld"),
                b"sentry" => Some(b"yseale"),
                b"lc" => Some(b"ly"),
                b"sc" => Some(b"sy"),
                b"caddi" => Some(b"yaddi"),
                b"cadd" => Some(b"yadd"),
                b"cmv" => Some(b"ymv"),
                b"sceq" => Some(b"yeq"),
                b"scss" => Some(b"yss"),
                b"csh1add" => Some(b"ysh1add"),
                b"csh2add" => Some(b"ysh2add"),
                b"csh3add" => Some(b"ysh3add"),
                b"csh4add" => Some(b"ysh4add"),
                _ => None,
            };
            if let Some(m) = mapped {
                s.set_name(m);
            } else if s.count >= 2 && is_cap_reg_expr(asm, &s.operands[0].expr) {
                let cap_mapped: Option<&[u8]> = match s.name() {
                    b"mv" | b"move" if s.count == 2 => Some(b"ymv"),
                    b"addi" if s.count == 3 => Some(b"yaddi"),
                    b"add" if s.count == 3 => {
                        if s.operands[2].kind == Kind::Expr
                            && !is_register_expr(asm, &s.operands[2].expr)
                        {
                            Some(b"yaddi")
                        } else {
                            Some(b"yadd")
                        }
                    }
                    b"sh1add" if s.count == 3 => Some(b"ysh1add"),
                    b"sh2add" if s.count == 3 => Some(b"ysh2add"),
                    b"sh3add" if s.count == 3 => Some(b"ysh3add"),
                    b"sh4add" if s.count == 3 => Some(b"ysh4add"),
                    _ => None,
                };
                if let Some(m) = cap_mapped {
                    s.set_name(m);
                }
            }
        }
        let mut nb = [0u8; NAME];
        let nl = s.name_length;
        nb[..nl].copy_from_slice(s.name());
        let name = &nb[..nl];
        let count = s.count;
        let o = s.operands;
        match name {
            b"li" if count == 2 => {
                let e = o[1].expr;
                let value = match asm.constant(&e)? {
                    Some(v) => v,
                    None => {
                        if asm.stage == Pass::Size && e.operator == Operator::None {
                            0
                        } else {
                            return Err(self.fault(b"A002", &[b"li needs a constant"]));
                        }
                    }
                };
                self.li(asm, o[0], value)?;
                Ok(true)
            }
            b"la" | b"lla" | b"lga" | b"llc" | b"lgc" if count == 2 => {
                let got = name == b"lga" || name == b"lgc";
                let label = self.pcrel_label(asm)?;
                self.emit_label(label)?;
                let mut hi = o[1].expr;
                hi.operator = if got {
                    Operator::GotPcrelHi
                } else {
                    Operator::PcrelHi
                };
                self.emit_instruction(b"auipc", &[o[0], Operand::expr(hi)])?;
                let mut lo = Expr::symbol(label);
                lo.operator = Operator::PcrelLo;
                if got {
                    let load: &[u8] = if asm.y() {
                        b"ly"
                    } else if asm.bits() == 64 {
                        b"ld"
                    } else {
                        b"lw"
                    };
                    let mut m = Operand::expr(lo);
                    m.kind = Kind::Mem;
                    m.base = o[0].expr.plus;
                    self.emit_instruction(load, &[o[0], m])?;
                } else {
                    let add: &[u8] = if asm.y() { b"yaddi" } else { b"addi" };
                    self.emit_instruction(add, &[o[0], o[0], Operand::expr(lo)])?;
                }
                Ok(true)
            }
            b"call" | b"tail" | b"jump" if count >= 1 => {
                let (target, link) = if name == b"call" {
                    if count == 2 {
                        (o[1].expr, o[0])
                    } else {
                        (o[0].expr, self.reg(asm, b"ra")?)
                    }
                } else if name == b"tail" {
                    (o[0].expr, self.reg(asm, b"t1")?)
                } else {
                    if count < 2 {
                        return Err(self.fault(b"E002", &[b"expected jump SYMBOL, REGISTER"]));
                    }
                    (o[0].expr, o[1])
                };
                let mut hi = target;
                hi.operator = Operator::CallPlt;
                self.emit_instruction(b"auipc", &[link, Operand::expr(hi)])?;
                let rd = if name == b"call" {
                    link
                } else {
                    self.reg(asm, b"zero")?
                };
                self.emit_instruction(b"jalr", &[rd, link, Operand::expr(Expr::number(0))])?;
                Ok(true)
            }
            b"not" if count == 2 => {
                self.emit_instruction(b"xori", &[o[0], o[1], Operand::expr(Expr::number(-1))])?;
                Ok(true)
            }
            b"unimp" if count == 0 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(b"csrrw", &[zero, Operand::expr(Expr::number(0xc00)), zero])?;
                Ok(true)
            }
            b"c.unimp" if count == 0 => {
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".2byte");
                self.queue[q].push(Operand::expr(Expr::number(0)));
                Ok(true)
            }
            b"negw" if count == 2 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(b"subw", &[o[0], zero, o[1]])?;
                Ok(true)
            }
            b"move" => {
                s.set_name(b"mv");
                Ok(false)
            }
            b"add" | b"and" | b"or" | b"xor" | b"sll" | b"srl" | b"sra" | b"slt" | b"sltu"
            | b"addw" | b"sllw" | b"srlw" | b"sraw"
                if count == 3 && o[2].kind == Kind::Expr && !is_register_expr(asm, &o[2].expr) =>
            {
                let mut b = [0u8; 8];
                let mut k = 0;
                let stem = name;
                if stem.len() > 1 && stem[stem.len() - 1] == b'w' {
                    append(&mut b, &mut k, &stem[..stem.len() - 1]);
                    append(&mut b, &mut k, b"iw");
                } else if stem == b"sltu" {
                    append(&mut b, &mut k, b"sltiu");
                } else {
                    append(&mut b, &mut k, stem);
                    append(&mut b, &mut k, b"i");
                }
                s.set_name(&b[..k]);
                Ok(false)
            }
            b"jalr" if count == 2 && o[1].kind == Kind::Mem => {
                let base = Operand::expr(Expr::symbol(o[1].base));
                self.emit_instruction(b"jalr", &[o[0], base, Operand::expr(o[1].expr)])?;
                Ok(true)
            }
            b"jalr" if count == 1 && o[0].kind == Kind::Mem => {
                let ra = self.reg(asm, b"ra")?;
                let base = Operand::expr(Expr::symbol(o[0].base));
                self.emit_instruction(b"jalr", &[ra, base, Operand::expr(o[0].expr)])?;
                Ok(true)
            }
            b"sfence.vma" if count < 2 => {
                let zero = self.reg(asm, b"zero")?;
                let rs1 = if count == 1 { o[0] } else { zero };
                self.emit_instruction(b"sfence.vma", &[rs1, zero])?;
                Ok(true)
            }
            b"cjalr" if (count == 1 || count == 2) && o[count - 1].kind == Kind::Expr => {
                let cd = if count == 2 {
                    o[0]
                } else {
                    self.reg(asm, b"cra")?
                };
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cd, o[count - 1], zero])?;
                Ok(true)
            }
            b"cjal" if count == 1 => {
                let cra = self.reg(asm, b"cra")?;
                self.emit_instruction(b"cjal", &[cra, o[0]])?;
                Ok(true)
            }
            b"cj" if count == 1 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cjal", &[cnull, o[0]])?;
                Ok(true)
            }
            b"csrw" | b"csrs" | b"csrc"
                if count == 2 && o[1].kind == Kind::Expr && !is_register_expr(asm, &o[1].expr) =>
            {
                let row: &[u8] = match name {
                    b"csrw" => b"csrwi",
                    b"csrs" => b"csrsi",
                    _ => b"csrci",
                };
                self.emit_instruction(row, &[o[0], o[1]])?;
                Ok(true)
            }
            b"fscsr" | b"fsrm" | b"fsflags" | b"fsrmi" | b"fsflagsi" if count == 1 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(name, &[zero, o[0]])?;
                Ok(true)
            }
            b"zext.h" if count == 2 && !asm.target.isa.extensions.has(b"zbb") => {
                let shift = Operand::expr(Expr::number(asm.bits() as i64 - 16));
                self.emit_instruction(b"slli", &[o[0], o[1], shift])?;
                self.emit_instruction(b"srli", &[o[0], o[0], shift])?;
                Ok(true)
            }
            b"cret" if count == 0 => {
                let cnull = self.reg(asm, b"cnull")?;
                let cra = self.reg(asm, b"cra")?;
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cnull, cra, zero])?;
                Ok(true)
            }
            b"cjr" if count == 1 && o[0].kind == Kind::Expr => {
                let cnull = self.reg(asm, b"cnull")?;
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cnull, o[0], zero])?;
                Ok(true)
            }
            b"cspecialr" if count == 2 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cspecialrw", &[o[0], o[1], cnull])?;
                Ok(true)
            }
            b"cspecialw" if count == 2 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cspecialrw", &[cnull, o[0], o[1]])?;
                Ok(true)
            }
            b"acperm" if asm.y() && count == 3 => {
                let mut b0 = [0u8; 16];
                let mut b1 = [0u8; 16];
                let mut b2 = [0u8; 16];
                let n0 = asm.text(o[0].expr.plus, &mut b0);
                let n1 = asm.text(o[1].expr.plus, &mut b1);
                let n2 = asm.text(o[2].expr.plus, &mut b2);
                let rd = registers::capability(&b0[..n0]);
                let rs1 = registers::capability(&b1[..n1]);
                let rs2 = registers::capability(&b2[..n2]);
                let neg1 = Operand::expr(Expr::number(-1));
                match (rd, rs1, rs2) {
                    (Some(0), _, _) => {
                        self.emit_instruction(b"ypermc", &[o[0], o[1], o[2]])?;
                    }
                    (Some(d), Some(s1), Some(0)) if d != s1 => {
                        let d_int = self.reg(asm, registers::integer_name(d))?;
                        let zero = self.reg(asm, b"zero")?;
                        self.emit_instruction(b"addi", &[d_int, zero, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], d_int])?;
                    }
                    (Some(d), Some(s1), Some(s2)) if d == s2 && d != s1 => {
                        let s2_int = self.reg(asm, registers::integer_name(s2))?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], s2_int])?;
                    }
                    (Some(_), _, Some(s2)) if s2 != 0 => {
                        let s2_int = self.reg(asm, registers::integer_name(s2))?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], s2_int])?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                    }
                    _ => {
                        self.emit_instruction(b"ypermc", &[o[0], o[1], o[2]])?;
                    }
                }
                Ok(true)
            }
            b"jr" if count == 1 && o[0].kind == Kind::Mem => {
                let zero = self.reg(asm, b"zero")?;
                let base = Operand::expr(Expr::symbol(o[0].base));
                self.emit_instruction(b"jalr", &[zero, base, Operand::expr(o[0].expr)])?;
                Ok(true)
            }
            _ => {
                let load = is_load(name);
                let store = is_store(name);
                if (load && count == 2 || store && count == 3)
                    && o[1].kind == Kind::Expr
                    && !is_register_expr(asm, &o[1].expr)
                {
                    let temp = if store { o[2] } else { o[0] };
                    let label = self.pcrel_label(asm)?;
                    self.emit_label(label)?;
                    let mut hi = o[1].expr;
                    hi.operator = Operator::PcrelHi;
                    self.emit_instruction(b"auipc", &[temp, Operand::expr(hi)])?;
                    let mut lo = Expr::symbol(label);
                    lo.operator = Operator::PcrelLo;
                    let mut m = Operand::expr(lo);
                    m.kind = Kind::Mem;
                    m.base = temp.expr.plus;
                    self.emit_instruction(name, &[o[0], m])?;
                    return Ok(true);
                }
                let (base, aq, rl) = if name.len() > 5 && &name[name.len() - 5..] == b".aqrl" {
                    (&name[..name.len() - 5], 1, 1)
                } else if name.len() > 3 && &name[name.len() - 3..] == b".aq" {
                    (&name[..name.len() - 3], 1, 0)
                } else if name.len() > 3 && &name[name.len() - 3..] == b".rl" {
                    (&name[..name.len() - 3], 0, 1)
                } else {
                    (name, 0, 0)
                };
                let integer = base.len() > 4
                    && base[0] == b'c'
                    && (&base[1..4] == b"amo" || &base[1..3] == b"lr" || &base[1..3] == b"sc")
                    && base[base.len() - 2] == b'.'
                    && base[base.len() - 1] != b'c';
                let alias = base == b"lr.c" || base == b"sc.c" || base == b"amoswap.c";
                let mut prefixed = [0u8; NAME];
                let row = if integer {
                    &base[1..]
                } else if alias && asm.y() {
                    prefixed[..base.len()].copy_from_slice(base);
                    prefixed[base.len() - 1] = b'y';
                    &prefixed[..base.len()]
                } else if alias {
                    prefixed[0] = b'c';
                    prefixed[1..=base.len()].copy_from_slice(base);
                    &prefixed[..=base.len()]
                } else {
                    base
                };
                if (base.len() != name.len() || integer || alias)
                    && row.len() > 3
                    && (&row[..3] == b"amo"
                        || &row[..2] == b"lr"
                        || &row[..2] == b"sc"
                        || &row[..4] == b"camo"
                        || &row[..3] == b"clr"
                        || &row[..3] == b"csc")
                {
                    let mut b = [0u8; NAME];
                    b[..row.len()].copy_from_slice(row);
                    s.set_name(&b[..row.len()]);
                    s.push(Operand::expr(Expr::number(aq)));
                    s.push(Operand::expr(Expr::number(rl)));
                    return Ok(false);
                }
                Ok(false)
            }
        }
    }

    fn li(&mut self, asm: &mut Assembler, rd: Operand, value: i64) -> Result<(), Fault> {
        let zero = self.reg(asm, b"zero")?;
        let mut steps = [(0u8, 0i64); li::MOST];
        let n = li::li_steps(value, asm.bits(), &mut steps);
        let mut k = 0;
        while k < n {
            let (op, imm) = steps[k];
            let imm = Operand::expr(Expr::number(imm));
            match op {
                li::ADDI_ZERO => self.emit_instruction(b"addi", &[rd, zero, imm])?,
                li::LUI => self.emit_instruction(b"lui", &[rd, imm])?,
                _ => self.emit_instruction(li::mnemonic(op), &[rd, rd, imm])?,
            }
            k += 1;
        }
        Ok(())
    }

    fn insn(&mut self, asm: &mut Assembler, rest: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor { text: rest, at: 0 };
        let format = c.name();
        let mut fb = [0u8; 8];
        let fl = if format.len() > 8 { 8 } else { format.len() };
        fb[..fl].copy_from_slice(&format[..fl]);
        let format = &fb[..fl];
        let tail = c.rest();
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(tail, &mut parts);
        let mut vals = [0i64; 8];
        let mut i = 0;
        while i < n && i < 8 {
            let t = trim(&tail[parts[i].0..parts[i].1]);
            vals[i] = self.insn_field(asm, t)?;
            i += 1;
        }
        let word: u64 = match format {
            b"r" if n == 6 => pack::r_word(
                vals[0] as u32,
                vals[1] as u32,
                vals[2] as u32,
                vals[3] as u32,
                vals[4] as u32,
                vals[5] as u32,
            ) as u64,
            b"i" if n == 5 => pack::i_word(
                vals[0] as u32,
                vals[1] as u32,
                vals[2] as u32,
                vals[3] as u32,
                vals[4] as u64,
            ) as u64,
            b"i" | b"s" if n == 4 => {
                let t = trim(&tail[parts[3].0..parts[3].1]);
                let (imm, base) = self.insn_memory(asm, t)?;
                let word = if format == b"i" {
                    pack::i_word(
                        vals[0] as u32,
                        vals[1] as u32,
                        vals[2] as u32,
                        base as u32,
                        imm as u64,
                    )
                } else {
                    pack::s_word(
                        vals[0] as u32,
                        vals[1] as u32,
                        base as u32,
                        vals[2] as u32,
                        imm as u64,
                    )
                };
                word as u64
            }
            b"u" if n == 3 => pack::u_word(vals[0] as u32, vals[1] as u32, vals[2] as u64) as u64,
            _ => {
                let mut c2 = Cursor { text: rest, at: 0 };
                let _ = c2.name();
                let mut p2 = [(0usize, 0usize); OPERANDS];
                let m = split(rest, &mut p2);
                if m == 1 || m == 2 {
                    let t = trim(&rest[p2[m - 1].0..p2[m - 1].1]);
                    let v = self.evaluate(asm, t)?;
                    if !v.constant() {
                        return Err(self.fault(b"A002", &[b".insn needs constants"]));
                    }
                    v.addend as u64
                } else {
                    return Err(self.fault(b"A004", &[b"unsupported .insn form"]));
                }
            }
        };
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        let short = word & 3 != 3;
        self.queue[q].set_name(if short { b".2byte" } else { b".4byte" });
        self.queue[q].push(Operand::expr(Expr::number(word as i64)));
        Ok(())
    }

    fn insn_field(&mut self, asm: &mut Assembler, t: &[u8]) -> Result<i64, Fault> {
        if let Some(r) = any_register(t) {
            return Ok(r as i64);
        }
        if let Some(v) = opcode_name(t) {
            return Ok(v);
        }
        let v = self.evaluate(asm, t)?;
        if v.constant() {
            return Ok(v.addend);
        }
        if asm.stage == Pass::Size {
            return Ok(0);
        }
        Err(self.fault(b"A002", &[b".insn needs constant fields"]))
    }

    fn insn_memory(&mut self, asm: &mut Assembler, t: &[u8]) -> Result<(i64, u8), Fault> {
        let mut open = 0;
        while open < t.len() && t[open] != b'(' {
            open += 1;
        }
        if open == t.len() || t[t.len() - 1] != b')' {
            return Err(self.fault(b"E002", &[b"expected imm(rs1)"]));
        }
        let base = match any_register(trim(&t[open + 1..t.len() - 1])) {
            Some(r) => r,
            None => return Err(self.fault(b"E002", &[b"expected a register in imm(rs1)"])),
        };
        let before = trim(&t[..open]);
        let imm = if before.is_empty() {
            0
        } else {
            self.insn_field(asm, before)?
        };
        Ok((imm, base))
    }
}

fn trim(t: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = t.len();
    while a < b && space(t[a]) {
        a += 1;
    }
    while b > a && space(t[b - 1]) {
        b -= 1;
    }
    &t[a..b]
}

fn eq_fold(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if !a[i].eq_ignore_ascii_case(&b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

fn any_register(name: &[u8]) -> Option<u8> {
    if let Some(r) = registers::find(Class::Integer, name) {
        return Some(r);
    }
    if let Some(r) = registers::find(Class::Float, name) {
        return Some(r);
    }
    if let Some(r) = registers::find(Class::Vector, name) {
        return Some(r);
    }
    registers::find(Class::Capability, name)
}

fn is_register(name: &[u8]) -> bool {
    any_register(name).is_some()
}

fn is_register_expr(asm: &mut Assembler, e: &Expr) -> bool {
    if !e.is_name() {
        return false;
    }
    let mut t = [0u8; 16];
    let n = asm.text(e.plus, &mut t);
    n < 16 && is_register(&t[..n])
}

fn is_cap_reg_expr(asm: &mut Assembler, e: &Expr) -> bool {
    if !e.is_name() {
        return false;
    }
    let mut t = [0u8; 16];
    let n = asm.text(e.plus, &mut t);
    n >= 2 && n < 16 && t[0] == b'c' && registers::capability(&t[..n]).is_some()
}

fn is_load(name: &[u8]) -> bool {
    match name {
        b"lb" | b"lbu" | b"lh" | b"lhu" | b"lw" | b"lwu" | b"ld" | b"flh" | b"flw" | b"fld"
        | b"flq" => true,
        _ => false,
    }
}

fn is_store(name: &[u8]) -> bool {
    match name {
        b"sb" | b"sh" | b"sw" | b"sd" | b"fsh" | b"fsw" | b"fsd" | b"fsq" => true,
        _ => false,
    }
}

fn opcode_name(name: &[u8]) -> Option<i64> {
    let v = match name {
        b"LOAD" => 0x03,
        b"LOAD_FP" => 0x07,
        b"CUSTOM_0" => 0x0b,
        b"MISC_MEM" => 0x0f,
        b"OP_IMM" => 0x13,
        b"AUIPC" => 0x17,
        b"OP_IMM_32" => 0x1b,
        b"STORE" => 0x23,
        b"STORE_FP" => 0x27,
        b"CUSTOM_1" => 0x2b,
        b"AMO" => 0x2f,
        b"OP" => 0x33,
        b"LUI" => 0x37,
        b"OP_32" => 0x3b,
        b"MADD" => 0x43,
        b"MSUB" => 0x47,
        b"NMSUB" => 0x4b,
        b"NMADD" => 0x4f,
        b"OP_FP" => 0x53,
        b"OP_V" => 0x57,
        b"CUSTOM_2" => 0x5b,
        b"BRANCH" => 0x63,
        b"JALR" => 0x67,
        b"JAL" => 0x6f,
        b"SYSTEM" => 0x73,
        b"CUSTOM_3" => 0x7b,
        _ => return None,
    };
    Some(v)
}
