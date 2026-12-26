// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::bytes::Bytes;
use crate::text::field::Field;
use crate::text::sha1::Sha1;
use crate::window::error::Error;
use crate::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex, hash_bytes};
use crate::window::input::Input;
use crate::window::output::Output;
use crate::window::store::Store;

const ENTRY_SIZE: usize = 48;
const HEAD_MAX: usize = 64;
const NAME_MAX: usize = 512;
const COPY_CHUNK: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Defn,
    Declare,
    Define,
    Def,
    Struct,
    Record,
    Union,
    Enum,
    Variant,
    Deftype,
    Extern,
    Ns,
    Defmacro,
    Defalias,
    DeclareType,
    CombineRule,
    Function,
    Label,
    AsmSection,
    MmioImport,
    Other,
}

impl FormKind {
    pub fn from_head(head: &[u8]) -> Option<FormKind> {
        if head == b"defn" {
            Some(FormKind::Defn)
        } else if head == b"declare" {
            Some(FormKind::Declare)
        } else if head == b"define" {
            Some(FormKind::Define)
        } else if head == b"def" || head == b"def-const" || head == b"def-extern" {
            Some(FormKind::Def)
        } else if head == b"struct" {
            Some(FormKind::Struct)
        } else if head == b"record" {
            Some(FormKind::Record)
        } else if head == b"union" {
            Some(FormKind::Union)
        } else if head == b"enum" {
            Some(FormKind::Enum)
        } else if head == b"variant" {
            Some(FormKind::Variant)
        } else if head == b"deftype" {
            Some(FormKind::Deftype)
        } else if head == b"extern" {
            Some(FormKind::Extern)
        } else if head == b"ns" {
            Some(FormKind::Ns)
        } else if head == b"defmacro" || head == b"defmacro-rules" {
            Some(FormKind::Defmacro)
        } else if head == b"defalias" {
            Some(FormKind::Defalias)
        } else if head == b"declare-record" || head == b"declare-type" {
            Some(FormKind::DeclareType)
        } else if head == b"combine-rule" {
            Some(FormKind::CombineRule)
        } else if head == b"function" {
            Some(FormKind::Function)
        } else if head == b"label" {
            Some(FormKind::Label)
        } else if head == b"asm-section" {
            Some(FormKind::AsmSection)
        } else if head == b"mmio-import" {
            Some(FormKind::MmioImport)
        } else if head == b"concept"
            || head == b"trait"
            || head == b"vtable"
            || head == b"rtti-info"
            || head == b"template"
            || head == b"theorem"
            || head == b"lemma"
            || head == b"proof"
            || head == b"spec"
        {
            Some(FormKind::Other)
        } else {
            None
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            FormKind::Defn => 0,
            FormKind::Declare => 1,
            FormKind::Define => 2,
            FormKind::Def => 3,
            FormKind::Struct => 4,
            FormKind::Record => 5,
            FormKind::Union => 6,
            FormKind::Enum => 7,
            FormKind::Variant => 8,
            FormKind::Deftype => 9,
            FormKind::Extern => 10,
            FormKind::Ns => 11,
            FormKind::Defmacro => 12,
            FormKind::Defalias => 13,
            FormKind::DeclareType => 14,
            FormKind::CombineRule => 15,
            FormKind::Function => 16,
            FormKind::Label => 17,
            FormKind::AsmSection => 18,
            FormKind::MmioImport => 19,
            FormKind::Other => 20,
        }
    }

    pub fn from_u8(v: u8) -> FormKind {
        match v {
            0 => FormKind::Defn,
            1 => FormKind::Declare,
            2 => FormKind::Define,
            3 => FormKind::Def,
            4 => FormKind::Struct,
            5 => FormKind::Record,
            6 => FormKind::Union,
            7 => FormKind::Enum,
            8 => FormKind::Variant,
            9 => FormKind::Deftype,
            10 => FormKind::Extern,
            11 => FormKind::Ns,
            12 => FormKind::Defmacro,
            13 => FormKind::Defalias,
            14 => FormKind::DeclareType,
            15 => FormKind::CombineRule,
            16 => FormKind::Function,
            17 => FormKind::Label,
            18 => FormKind::AsmSection,
            19 => FormKind::MmioImport,
            _ => FormKind::Other,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            FormKind::Defn => b"defn",
            FormKind::Declare => b"declare",
            FormKind::Define => b"define",
            FormKind::Def => b"def",
            FormKind::Struct => b"struct",
            FormKind::Record => b"record",
            FormKind::Union => b"union",
            FormKind::Enum => b"enum",
            FormKind::Variant => b"variant",
            FormKind::Deftype => b"deftype",
            FormKind::Extern => b"extern",
            FormKind::Ns => b"ns",
            FormKind::Defmacro => b"defmacro",
            FormKind::Defalias => b"defalias",
            FormKind::DeclareType => b"declare-type",
            FormKind::CombineRule => b"combine-rule",
            FormKind::Function => b"function",
            FormKind::Label => b"label",
            FormKind::AsmSection => b"asm-section",
            FormKind::MmioImport => b"mmio-import",
            FormKind::Other => b"other",
        }
    }

    pub fn is_forward_decl(self) -> bool {
        self == FormKind::Declare || self == FormKind::DeclareType || self == FormKind::Extern
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FormEntry {
    pub byte_offset: u64,
    pub byte_len: u32,
    pub kind: FormKind,
    pub sha1: [u8; 20],
    pub name_offset: u64,
    pub name_len: u32,
}

fn encode_entry(entry: &FormEntry) -> [u8; ENTRY_SIZE] {
    let mut rec = [0u8; ENTRY_SIZE];
    Field::put64(&mut rec, 0, entry.byte_offset);
    Field::put32(&mut rec, 8, entry.byte_len);
    rec[12] = entry.kind.to_u8();
    rec[16..36].copy_from_slice(&entry.sha1);
    Field::put64(&mut rec, 36, entry.name_offset);
    Field::put32(&mut rec, 44, entry.name_len);
    rec
}

fn decode_entry(rec: &[u8; ENTRY_SIZE]) -> FormEntry {
    let mut sha1 = [0u8; 20];
    sha1.copy_from_slice(&rec[16..36]);
    FormEntry {
        byte_offset: Field::get64(rec, 0),
        byte_len: Field::get32(rec, 8),
        kind: FormKind::from_u8(rec[12]),
        sha1,
        name_offset: Field::get64(rec, 36),
        name_len: Field::get32(rec, 44),
    }
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b','
}

fn is_opener(b: u8) -> bool {
    b == b'(' || b == b'[' || b == b'{'
}

fn is_closer(b: u8) -> bool {
    b == b')' || b == b']' || b == b'}'
}

fn is_delimiter(b: u8) -> bool {
    is_blank(b) || is_opener(b) || is_closer(b) || b == b'"' || b == b';'
}

fn is_prefix(b: u8) -> bool {
    b == b'\'' || b == b'`' || b == b'~' || b == b'^'
}

fn take_opt_hash(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<Option<u8>, Error> {
    let b = input.next(system)?;
    if let Some(byte) = b
        && hashing
    {
        sha.update(&[byte]);
    }
    Ok(b)
}

fn scan_string(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<(), Error> {
    while let Some(b) = take_opt_hash(system, input, sha, hashing)? {
        if b == b'"' {
            break;
        }
        if b == b'\\' {
            let _ = take_opt_hash(system, input, sha, hashing)?;
        }
    }
    Ok(())
}

fn scan_line_comment(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<(), Error> {
    while let Some(b) = input.peek(system)? {
        if b == b'\n' {
            break;
        }
        let _ = take_opt_hash(system, input, sha, hashing)?;
    }
    Ok(())
}

fn scan_char_literal(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<(), Error> {
    let _ = take_opt_hash(system, input, sha, hashing)?;
    while let Some(b) = input.peek(system)? {
        if is_delimiter(b) {
            break;
        }
        let _ = take_opt_hash(system, input, sha, hashing)?;
    }
    Ok(())
}

fn scan_atom_tail(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<(), Error> {
    while let Some(b) = input.peek(system)? {
        if is_delimiter(b) {
            break;
        }
        let _ = take_opt_hash(system, input, sha, hashing)?;
    }
    Ok(())
}

fn scan_balanced_body(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
    initial_depth: u32,
) -> Result<bool, Error> {
    let mut depth = initial_depth;
    while depth > 0 {
        let b = match take_opt_hash(system, input, sha, hashing)? {
            Some(b) => b,
            None => return Ok(false),
        };
        if is_blank(b) || is_prefix(b) {
            continue;
        }
        if b == b';' {
            scan_line_comment(system, input, sha, hashing)?;
        } else if b == b'"' {
            scan_string(system, input, sha, hashing)?;
        } else if is_opener(b) {
            depth += 1;
        } else if is_closer(b) {
            depth -= 1;
        } else if b == b'\\' {
            scan_char_literal(system, input, sha, hashing)?;
        } else if b == b'#' {
            if input.peek(system)? == Some(b'\\') {
                let _ = take_opt_hash(system, input, sha, hashing)?;
                scan_char_literal(system, input, sha, hashing)?;
            } else {
                scan_atom_tail(system, input, sha, hashing)?;
            }
        } else {
            scan_atom_tail(system, input, sha, hashing)?;
        }
    }
    Ok(true)
}

fn skip_space_comments(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<(), Error> {
    loop {
        match input.peek(system)? {
            Some(b) if is_blank(b) => {
                let _ = take_opt_hash(system, input, sha, hashing)?;
            }
            Some(b';') => {
                let _ = take_opt_hash(system, input, sha, hashing)?;
                scan_line_comment(system, input, sha, hashing)?;
            }
            Some(b'#') => {
                let saved = input.position();
                let next_byte = input.byte(system, saved + 1)?;
                if next_byte == Some(b'_') {
                    let _ = take_opt_hash(system, input, sha, hashing)?;
                    let _ = take_opt_hash(system, input, sha, hashing)?;
                    scan_datum(system, input, sha, hashing)?;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    Ok(())
}

fn scan_datum(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    hashing: bool,
) -> Result<bool, Error> {
    skip_space_comments(system, input, sha, hashing)?;
    let b = match take_opt_hash(system, input, sha, hashing)? {
        Some(b) => b,
        None => return Ok(false),
    };
    if is_opener(b) {
        return scan_balanced_body(system, input, sha, hashing, 1);
    }
    if b == b'"' {
        scan_string(system, input, sha, hashing)?;
        return Ok(true);
    }
    if b == b'\\' {
        scan_char_literal(system, input, sha, hashing)?;
        return Ok(true);
    }
    if b == b'^' {
        scan_datum(system, input, sha, hashing)?;
        return scan_datum(system, input, sha, hashing);
    }
    if b == b'\'' || b == b'`' {
        return scan_datum(system, input, sha, hashing);
    }
    if b == b'~' {
        if input.peek(system)? == Some(b'@') {
            let _ = take_opt_hash(system, input, sha, hashing)?;
        }
        return scan_datum(system, input, sha, hashing);
    }
    if is_closer(b) {
        return Ok(true);
    }
    scan_atom_tail(system, input, sha, hashing)?;
    Ok(true)
}

fn read_symbol_token(
    system: &mut System,
    input: &mut Input,
    sha: &mut Sha1,
    buf: &mut [u8],
) -> Result<(usize, bool), Error> {
    let first = match input.peek(system)? {
        Some(b) => b,
        None => return Ok((0, false)),
    };
    if is_delimiter(first) || is_prefix(first) || first == b'\\' || first == b'#' {
        return Ok((0, false));
    }
    let mut len = 0usize;
    let mut overflow = false;
    while let Some(b) = input.peek(system)? {
        if is_delimiter(b) {
            break;
        }
        let _ = take_opt_hash(system, input, sha, true)?;
        if len < buf.len() {
            buf[len] = b;
            len += 1;
        } else {
            overflow = true;
        }
    }
    Ok((len, overflow))
}

pub struct FormIndex {
    entries: Store,
    names: Bytes,
    index: HashIndex,
}

impl FormIndex {
    pub fn build(
        system: &mut System,
        input: &mut Input,
        temp_dir: &[u8],
    ) -> Result<FormIndex, Error> {
        FormIndex::build_with_pages(system, input, temp_dir, DEFAULT_INDEX_PAGES)
    }

    pub fn build_with_pages(
        system: &mut System,
        input: &mut Input,
        temp_dir: &[u8],
        pages: u32,
    ) -> Result<FormIndex, Error> {
        let mut entries = Store::new(system, temp_dir, ENTRY_SIZE, pages)?;
        let mut names = match Bytes::new(system, temp_dir, pages) {
            Ok(b) => b,
            Err(e) => {
                entries.finish(system);
                return Err(e);
            }
        };
        let index = match HashIndex::new(system, temp_dir, pages) {
            Ok(idx) => idx,
            Err(e) => {
                names.finish(system);
                entries.finish(system);
                return Err(e);
            }
        };
        let mut form_index = FormIndex {
            entries,
            names,
            index,
        };
        if let Err(e) = form_index.scan_all(system, input) {
            form_index.finish(system);
            return Err(e);
        }
        Ok(form_index)
    }

    fn scan_all(&mut self, system: &mut System, input: &mut Input) -> Result<(), Error> {
        input.replay(0);
        let mut head_buf = [0u8; HEAD_MAX];
        let mut name_buf = [0u8; NAME_MAX];
        let mut scratch_sha = Sha1::new();
        loop {
            skip_space_comments(system, input, &mut scratch_sha, false)?;
            let next = match input.peek(system)? {
                Some(b) => b,
                None => break,
            };
            if next != b'(' {
                let _ = scan_datum(system, input, &mut scratch_sha, false)?;
                continue;
            }
            let form_start = input.position();
            let mut sha = Sha1::new();
            let _ = take_opt_hash(system, input, &mut sha, true)?;
            skip_space_comments(system, input, &mut sha, true)?;
            let (head_len, head_overflow) =
                read_symbol_token(system, input, &mut sha, &mut head_buf)?;
            let kind = if !head_overflow && head_len > 0 {
                FormKind::from_head(&head_buf[..head_len])
            } else {
                None
            };
            let mut name_len = 0usize;
            let mut name_ok = false;
            if kind.is_some() {
                skip_space_comments(system, input, &mut sha, true)?;
                while input.peek(system)? == Some(b'^') {
                    let _ = take_opt_hash(system, input, &mut sha, true)?;
                    let _ = scan_datum(system, input, &mut sha, true)?;
                    skip_space_comments(system, input, &mut sha, true)?;
                }
                let (nlen, nover) = read_symbol_token(system, input, &mut sha, &mut name_buf)?;
                if !nover && nlen > 0 {
                    name_len = nlen;
                    name_ok = true;
                }
            }
            let closed = scan_balanced_body(system, input, &mut sha, true, 1)?;
            if !closed {
                break;
            }
            let form_end = input.position();
            if let Some(form_kind) = kind
                && name_ok
            {
                let span_len = form_end - form_start;
                if span_len <= u32::MAX as u64 {
                    let digest = sha.finish();
                    let name_offset = self.names.add(system, &name_buf[..name_len])?;
                    let entry = FormEntry {
                        byte_offset: form_start,
                        byte_len: span_len as u32,
                        kind: form_kind,
                        sha1: digest,
                        name_offset,
                        name_len: name_len as u32,
                    };
                    let rec = encode_entry(&entry);
                    let idx = self.entries.add(system, &rec)?;
                    let h = hash_bytes(&name_buf[..name_len]);
                    self.index.insert(system, h, idx, idx)?;
                }
            }
        }
        Ok(())
    }

    fn name_matches(
        &mut self,
        system: &mut System,
        entry: &FormEntry,
        name: &[u8],
    ) -> Result<bool, Error> {
        if entry.name_len as usize != name.len() {
            return Ok(false);
        }
        let mut buf = [0u8; 64];
        let mut i = 0usize;
        while i < name.len() {
            let rem = name.len() - i;
            let chunk = if rem < buf.len() { rem } else { buf.len() };
            let got = self
                .names
                .copy(system, entry.name_offset + i as u64, &mut buf[..chunk])?;
            if got != chunk || buf[..chunk] != name[i..i + chunk] {
                return Ok(false);
            }
            i += chunk;
        }
        Ok(true)
    }

    pub fn lookup(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<Option<FormEntry>, Error> {
        let h = hash_bytes(name);
        let mut probe = self.index.probe(h);
        let mut fallback: Option<FormEntry> = None;
        while let Some((_tag, idx)) = self.index.probe_next(system, h, &mut probe)? {
            let entry = self.entry(system, idx)?;
            if self.name_matches(system, &entry, name)? {
                if !entry.kind.is_forward_decl() {
                    return Ok(Some(entry));
                }
                if fallback.is_none() {
                    fallback = Some(entry);
                }
            }
        }
        Ok(fallback)
    }

    pub fn lookup_kind(
        &mut self,
        system: &mut System,
        name: &[u8],
        kind: FormKind,
    ) -> Result<Option<FormEntry>, Error> {
        let h = hash_bytes(name);
        let mut probe = self.index.probe(h);
        while let Some((_tag, idx)) = self.index.probe_next(system, h, &mut probe)? {
            let entry = self.entry(system, idx)?;
            if entry.kind == kind && self.name_matches(system, &entry, name)? {
                return Ok(Some(entry));
            }
        }
        Ok(None)
    }

    pub fn count(&self) -> u64 {
        self.entries.length()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.length() == 0
    }

    pub fn entry(&mut self, system: &mut System, index: u64) -> Result<FormEntry, Error> {
        if index >= self.entries.length() {
            return Err(Error::Beyond);
        }
        let mut rec = [0u8; ENTRY_SIZE];
        self.entries.get(system, index, &mut rec)?;
        Ok(decode_entry(&rec))
    }

    pub fn name_bytes(
        &mut self,
        system: &mut System,
        entry: &FormEntry,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let total = entry.name_len as usize;
        let take = if total < out.len() { total } else { out.len() };
        if take == 0 {
            return Ok(0);
        }
        self.names
            .copy(system, entry.name_offset, &mut out[..take])
    }

    pub fn seek_to_form(input: &mut Input, entry: &FormEntry) {
        input.replay(entry.byte_offset);
    }

    pub fn read_form_bytes(
        system: &mut System,
        input: &mut Input,
        entry: &FormEntry,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        input.replay(entry.byte_offset);
        let want = entry.byte_len as usize;
        let limit = if want < out.len() { want } else { out.len() };
        let mut n = 0usize;
        while n < limit {
            match input.next(system)? {
                Some(b) => {
                    out[n] = b;
                    n += 1;
                }
                None => break,
            }
        }
        Ok(n)
    }

    pub fn copy_form_to_output(
        system: &mut System,
        input: &mut Input,
        entry: &FormEntry,
        output: &mut Output,
    ) -> Result<u32, Error> {
        input.replay(entry.byte_offset);
        let mut remaining = entry.byte_len;
        let mut written = 0u32;
        let mut buf = [0u8; COPY_CHUNK];
        while remaining > 0 {
            let chunk = if (remaining as usize) < COPY_CHUNK {
                remaining as usize
            } else {
                COPY_CHUNK
            };
            let mut got = 0usize;
            while got < chunk {
                match input.next(system)? {
                    Some(b) => {
                        buf[got] = b;
                        got += 1;
                    }
                    None => break,
                }
            }
            if got == 0 {
                break;
            }
            output.write(system, &buf[..got])?;
            written += got as u32;
            remaining -= got as u32;
        }
        Ok(written)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.index.finish(system);
        self.names.finish(system);
        self.entries.finish(system);
    }
}
