// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod directives;
mod expressions;
mod instructions;
mod macros;
mod pseudo;

use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::text::bytes::Bytes;
use cap_common::window::input::Input;
use crate::assembler::Assembler;
use crate::fault::Fault;
use crate::syntax::statement::{Expr, Form, NO_SYMBOL, OPERANDS, Operand, Operator, Statement};

const ARGS: usize = 2048;

const BLANK: Frame = Frame {
    args: [0; ARGS],
    args_length: 0,
    at: 0,
    count: 0,
    end: 0,
    invocation: 0,
    is_macro: false,
    item: 0,
    item_count: 0,
    items: [(0, 0); ITEMS],
    kind: Source::File,
    names: [(0, 0, 0, 0); PARAMS],
    origin: Position {
        offset: 0,
        line: 0,
        column: 0,
    },
    repeats: 0,
    start: 0,
};

const CONDITIONS: usize = 64;
const DEPTH: usize = 64;
const FRAMES: usize = 24;
const ITEMS: usize = 64;
const LINE: usize = 4096;
const MACROS: usize = 512;
const NAME: usize = 256;
const NUMERIC: usize = 256;
const PARAMS: usize = 16;
const QUEUE: usize = 6;
const SEARCH: usize = 2304;
const TEXT: usize = 12288;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Collect {
    Irp,
    Irpc,
    Macro,
    None,
    Rept,
}

#[derive(Clone, Copy)]
struct Condition {
    on: bool,
    outer: bool,
    taken: bool,
}

#[derive(Clone, Copy)]
struct Cursor<'a> {
    stream: ByteStream<'a>,
}

#[derive(Clone, Copy)]
struct Frame {
    args: [u8; ARGS],
    args_length: usize,
    at: u64,
    count: usize,
    end: u64,
    invocation: u32,
    is_macro: bool,
    item: usize,
    item_count: usize,
    items: [(u16, u16); ITEMS],
    kind: Source,
    names: [(u16, u16, u16, u16); PARAMS],
    origin: Position,
    repeats: u64,
    start: u64,
}

pub struct Gnu {
    bodies: Option<Bytes>,
    collect: Collect,
    collect_at: Position,
    collect_depth: usize,
    collect_header: [u8; LINE],
    collect_header_length: usize,
    collect_start: u64,
    comment: bool,
    condition_depth: usize,
    conditions: [Condition; CONDITIONS],
    depth: usize,
    ended: bool,
    file_at: Position,
    folders: [u8; SEARCH],
    folders_length: usize,
    frames: [Frame; FRAMES],
    input: Option<Input>,
    invocations: u32,
    line: [u8; LINE],
    line_at: Position,
    line_length: usize,
    line_used: usize,
    macro_count: usize,
    macros: [Macro; MACROS],
    numeric: [(u64, u32); NUMERIC],
    numeric_count: usize,
    pcrel: u32,
    queue: [Statement; QUEUE],
    queue_count: usize,
    queue_first: usize,
    text: [u8; TEXT],
    text_at: Position,
    text_length: usize,
}

#[derive(Clone, Copy)]
struct Macro {
    body: u64,
    body_length: u64,
    header: u64,
    header_length: u64,
    live: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Body,
    File,
    RawBody,
    Text,
}

#[derive(Clone, Copy)]
struct Value {
    addend: i64,
    bad: bool,
    minus: [u32; 2],
    minus_count: usize,
    operator: Operator,
    plus: [u32; 2],
    plus_count: usize,
}

impl<'a> Cursor<'a> {
    fn advance(&mut self, n: usize) {
        let _ = self.stream.advance(n);
    }

    fn bytes(&self) -> &'a [u8] {
        self.stream.bytes()
    }

    fn done(&mut self) -> bool {
        self.skip();
        self.stream.is_empty()
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        self.stream.eat_byte(c)
    }

    fn name(&mut self) -> &'a [u8] {
        self.skip();
        let start = self.stream.offset();
        if let Some(c) = self.stream.peek()
            && symbol_start(c)
        {
            let _ = self.stream.next();
            self.stream.skip_while(symbol_char);
        }
        self.stream.slice_from(start)
    }

    fn new(text: &'a [u8]) -> Cursor<'a> {
        Cursor {
            stream: ByteStream::new(text),
        }
    }

    fn offset(&self) -> usize {
        self.stream.offset()
    }

    fn peek(&self) -> u8 {
        match self.stream.peek() {
            Some(b) => b,
            None => 0,
        }
    }

    fn peek2(&self) -> u8 {
        match self.stream.peek_at(1) {
            Some(b) => b,
            None => 0,
        }
    }

    fn quoted(&mut self) -> &'a [u8] {
        if !self.eat(b'"') {
            return b"";
        }
        let start = self.stream.offset();
        while let Some(b) = self.stream.peek() {
            if b == b'"' {
                break;
            }
            let _ = self.stream.next();
        }
        let text = self.stream.slice_from(start);
        let _ = self.stream.eat_byte(b'"');
        text
    }

    fn rest(&mut self) -> &'a [u8] {
        self.skip();
        let rem = self.stream.remaining();
        let mut end = rem.len();
        while end > 0 && space(rem[end - 1]) {
            end -= 1;
        }
        &rem[..end]
    }

    fn skip(&mut self) {
        self.stream.skip_while(space);
    }
}

impl Gnu {
    fn fault(&self, code: &'static [u8], parts: &[&[u8]]) -> Fault {
        Fault::new(code, parts, self.line_at, 1)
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

    fn frames_done(&self) -> bool {
        self.depth == 0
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
            let mut detail = [0u8; 256];
            let dn = e.format_context(b"gnu-keep", b"", asm.pages, &mut detail);
            return Err(Fault::bare(e.code().as_bytes(), &[&detail[..dn]]));
        }
        Ok(at)
    }

    pub fn new() -> Gnu {
        Gnu {
            bodies: None,
            collect: Collect::None,
            collect_at: Position::new(),
            collect_depth: 0,
            collect_header: [0; LINE],
            collect_header_length: 0,
            collect_start: 0,
            comment: false,
            condition_depth: 0,
            conditions: [Condition {
                on: true,
                outer: true,
                taken: true,
            }; CONDITIONS],
            depth: 0,
            ended: false,
            file_at: Position::new(),
            folders: [0; SEARCH],
            folders_length: 0,
            frames: [BLANK; FRAMES],
            input: None,
            invocations: 0,
            line: [0; LINE],
            line_at: Position::new(),
            line_length: 0,
            line_used: 0,
            macro_count: 0,
            macros: [Macro {
                body: 0,
                body_length: 0,
                header: 0,
                header_length: 0,
                live: false,
            }; MACROS],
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
            queue_count: 0,
            queue_first: 0,
            text: [0; TEXT],
            text_at: Position::new(),
            text_length: 0,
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
            self.parse_statement(asm, &piece[..n])?;
        }
    }

    fn on(&self) -> bool {
        self.condition_depth == 0 || self.conditions[self.condition_depth - 1].on
    }

    pub fn open(&mut self, input: Input) {
        self.input = Some(input);
    }

    fn parse_label(&mut self, asm: &mut Assembler, c: &mut Cursor) -> Result<bool, Fault> {
        c.skip();
        let mark = *c;
        let text = c.bytes();
        let start = c.offset();
        if c.peek().is_ascii_digit() {
            let mut k = start;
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
                c.advance(j + 1 - start);
                return Ok(true);
            }
            *c = mark;
            return Ok(false);
        }
        let name = c.name();
        if !name.is_empty() {
            let mut j = c.offset();
            while j < text.len() && space(text[j]) {
                j += 1;
            }
            if j < text.len() && text[j] == b':' && !(j + 1 < text.len() && text[j + 1] == b'=') {
                let id = asm.intern(name)?;
                let q = self.push_queue()?;
                self.queue[q].form = Form::Label;
                self.queue[q].push(Operand::expr(Expr::symbol(id)));
                c.advance(j + 1 - c.offset());
                return Ok(true);
            }
        }
        *c = mark;
        Ok(false)
    }

    fn parse_statement(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor::new(text);
        if c.done() {
            return Ok(());
        }
        if self.collect != Collect::None {
            return self.collect_line(asm, text);
        }
        let save = c;
        let word = c.name();
        let word_owned = {
            let mut w = [0u8; NAME];
            let l = if word.len() > NAME { NAME } else { word.len() };
            w[..l].copy_from_slice(&word[..l]);
            (w, l)
        };
        let word = &word_owned.0[..word_owned.1];
        if self.parse_conditional(asm, word, &mut c)? {
            return Ok(());
        }
        if !self.on() {
            return Ok(());
        }
        c = save;
        while self.parse_label(asm, &mut c)? {}
        if c.done() {
            return Ok(());
        }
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
            c.advance(1);
            let rest = c.rest();
            return self.parse_assignment(asm, name, rest);
        }
        let rest_start = c.offset();
        let rest = c.rest();
        if name[0] == b'.' {
            return self.parse_directive(asm, name, rest, text, rest_start);
        }
        if let Some(m) = self.find_macro(asm, name)? {
            return self.parse_macro_invocation(asm, m, rest);
        }
        self.parse_instruction(asm, name, rest)
    }

    pub fn position(&self) -> u64 {
        match &self.input {
            Some(i) => i.position(),
            None => 0,
        }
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

    fn store(&mut self, asm: &mut Assembler) -> Result<&mut Bytes, Fault> {
        if self.bodies.is_none() {
            let d = asm.directory;
            let dn = asm.directory_length;
            match Bytes::new(&mut asm.system, &d[..dn], asm.pages) {
                Ok(b) => self.bodies = Some(b),
                Err(e) => {
                    let mut detail = [0u8; 256];
                    let dn = e.format_context(b"gnu-store", &d[..dn], asm.pages, &mut detail);
                    return Err(Fault::bare(e.code().as_bytes(), &[&detail[..dn]]));
                }
            }
        }
        match &mut self.bodies {
            Some(b) => Ok(b),
            None => Err(Fault::bare(b"C006", &[b"no store"])),
        }
    }

    fn stored(&mut self, asm: &mut Assembler, at: u64, out: &mut [u8]) -> Result<(), Fault> {
        match &mut self.bodies {
            Some(b) => match b.copy(&mut asm.system, at, out) {
                Ok(_) => Ok(()),
                Err(e) => {
                    let mut detail = [0u8; 256];
                    let dn = e.format_context(b"gnu-read", b"", asm.pages, &mut detail);
                    Err(Fault::bare(e.code().as_bytes(), &[&detail[..dn]]))
                }
            },
            None => Err(Fault::bare(b"C006", &[b"no store"])),
        }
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
}

impl Value {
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

    fn number(v: i64) -> Value {
        Value {
            addend: v,
            bad: false,
            minus: [NO_SYMBOL; 2],
            minus_count: 0,
            operator: Operator::None,
            plus: [NO_SYMBOL; 2],
            plus_count: 0,
        }
    }
}

fn append(out: &mut [u8], n: &mut usize, b: &[u8]) -> bool {
    if *n + b.len() > out.len() {
        return false;
    }
    out[*n..*n + b.len()].copy_from_slice(b);
    *n += b.len();
    true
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

fn hex_digit(c: u8) -> u8 {
    if c.is_ascii_digit() {
        c - b'0'
    } else {
        (c | 0x20) - b'a' + 10
    }
}

fn operator(c: u8) -> bool {
    match c {
        b'+' | b'-' | b'*' | b'/' | b'|' | b'&' | b'^' | b'<' | b'>' | b'=' | b'!' | b'~'
        | b'%' => true,
        _ => false,
    }
}

fn space(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\r' || c == 0x0c || c == 0x0b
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

fn symbol_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'$'
}

fn symbol_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'.' || c == b'$'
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

fn unquote(text: &[u8]) -> &[u8] {
    if text.len() >= 2 && text[0] == b'"' && text[text.len() - 1] == b'"' {
        return &text[1..text.len() - 1];
    }
    text
}
