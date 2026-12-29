// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::text::words::copy;
use super::list::List;
use super::refused::Refused;

pub const NAME: usize = 256;
pub const PATH: usize = 4096;
pub const TEXT: usize = 65536;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Array,
    Other,
    Table,
    Text,
}

#[derive(Clone, Copy)]
pub struct Manifest {
    pub bin_names: List,
    pub bin_paths: List,
    pub dependencies: List,
    pub dependency_paths: List,
    pub dev_dependencies: List,
    pub dev_dependency_paths: List,
    pub edition: [u8; 8],
    pub edition_length: usize,
    pub feature_lists: List,
    pub features: List,
    pub lib_path: [u8; PATH],
    pub lib_path_length: usize,
    pub members: List,
    pub name: [u8; NAME],
    pub name_length: usize,
    pub package: bool,
    pub workspace: bool,
}

#[derive(Clone, Copy)]
struct Parser<'a> {
    line: u32,
    stream: ByteStream<'a>,
}

#[derive(Clone, Copy)]
struct Value {
    end: usize,
    kind: Kind,
    start: usize,
}

impl Manifest {
    pub fn edition(&self) -> &[u8] {
        &self.edition[..self.edition_length]
    }

    fn entry(&mut self, p: &Parser, table: &[u8], key: &[u8], v: Value) -> Result<(), Refused> {
        let text = p.stream.bytes();
        let inner = &text[v.start..v.end];
        if table == b"package" {
            match key {
                b"name" => self.name_length = copy(&mut self.name, inner),
                b"edition" => self.edition_length = copy(&mut self.edition, inner),
                b"build" if !(v.kind == Kind::Other && inner == b"false") => {
                    return Err(p.refuse(&[b"build scripts are not supported"]));
                }
                _ => {}
            }
        } else if table == b"lib" {
            match key {
                b"path" => self.lib_path_length = copy(&mut self.lib_path, inner),
                b"proc-macro" => {
                    if inner == b"true" {
                        return Err(p.refuse(&[b"proc-macro crates are not base Rust"]));
                    }
                }
                b"crate-type" => {
                    return Err(p.refuse(&[b"[lib] crate-type is not read: a library is an rlib"]));
                }
                _ => {}
            }
        } else if table == b"bin" {
            if key == b"name" && !self.bin_names.set_last(inner) {
                return Err(p.refuse(&[b"a [[bin]] name is too long"]));
            }
            if key == b"path" && !self.bin_paths.set_last(inner) {
                return Err(p.refuse(&[b"a [[bin]] path is too long"]));
            }
        } else if table == b"dependencies" || table == b"dev-dependencies" {
            let dev = table == b"dev-dependencies";
            let path = parse_dependency(p, key, v)?;
            let added = if dev {
                self.dev_dependencies.add(key) && self.dev_dependency_paths.add(path)
            } else {
                self.dependencies.add(key) && self.dependency_paths.add(path)
            };
            if !added {
                return Err(p.refuse(&[b"too many dependencies"]));
            }
        } else if table.starts_with(b"dependencies.") || table.starts_with(b"dev-dependencies.") {
            let dev = table.starts_with(b"dev-");
            match key {
                b"path" => {
                    let set = if dev {
                        self.dev_dependency_paths.set_last(inner)
                    } else {
                        self.dependency_paths.set_last(inner)
                    };
                    if !set {
                        return Err(p.refuse(&[b"a dependency path is too long"]));
                    }
                }
                b"git" | b"registry" => {
                    let name = if dev { &table[17..] } else { &table[13..] };
                    return Err(not_path(p.line, name));
                }
                b"package" => {
                    return Err(
                        p.refuse(&[b"renamed dependencies (`package =`) are not supported"])
                    );
                }
                _ => {}
            }
        } else if table == b"workspace" {
            if key == b"members" {
                if v.kind != Kind::Array {
                    return Err(p.refuse(&[b"workspace members must be an array of strings"]));
                }
                parse_string_list(p, v, &mut self.members)?;
            }
        } else if table == b"features" {
            if v.kind != Kind::Array {
                return Err(p.refuse(&[b"a feature must be an array of strings"]));
            }
            let mut list = List::new();
            parse_string_list(p, v, &mut list)?;
            let mut joined = [0u8; PATH];
            let mut n = 0;
            let mut i = 0;
            while i < list.count() {
                let w = list.get(i);
                if n + w.len() + 1 > joined.len() {
                    return Err(p.refuse(&[b"a feature list is too long"]));
                }
                if n > 0 {
                    joined[n] = b' ';
                    n += 1;
                }
                joined[n..n + w.len()].copy_from_slice(w);
                n += w.len();
                i += 1;
            }
            if !self.features.add(key) || !self.feature_lists.add(&joined[..n]) {
                return Err(p.refuse(&[b"too many features"]));
            }
        }
        Ok(())
    }

    pub fn lib_path(&self) -> &[u8] {
        &self.lib_path[..self.lib_path_length]
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn new() -> Manifest {
        Manifest {
            bin_names: List::new(),
            bin_paths: List::new(),
            dependencies: List::new(),
            dependency_paths: List::new(),
            dev_dependencies: List::new(),
            dev_dependency_paths: List::new(),
            edition: [0; 8],
            edition_length: 0,
            feature_lists: List::new(),
            features: List::new(),
            lib_path: [0; PATH],
            lib_path_length: 0,
            members: List::new(),
            name: [0; NAME],
            name_length: 0,
            package: false,
            workspace: false,
        }
    }

    fn open_table(&mut self, p: &Parser, name: &[u8], array: bool) -> Result<(), Refused> {
        if array && name == b"bin" {
            if !self.bin_names.add(b"") || !self.bin_paths.add(b"") {
                return Err(p.refuse(&[b"too many [[bin]] tables"]));
            }
        } else if name == b"package" {
            self.package = true;
        } else if name == b"workspace" {
            self.workspace = true;
        } else if name == b"build-dependencies" || name.starts_with(b"build-dependencies.") {
            return Err(p.refuse(&[b"build dependencies (build scripts) are not supported"]));
        } else if name.starts_with(b"target.") && name.ends_with(b"dependencies") {
            return Err(p.refuse(&[
                b"target-specific dependencies are not supported: `[",
                name,
                b"]`",
            ]));
        } else if name.starts_with(b"dependencies.") {
            let dep = &name[13..];
            if !self.dependencies.add(dep) || !self.dependency_paths.add(b"") {
                return Err(p.refuse(&[b"too many dependencies"]));
            }
        } else if name.starts_with(b"dev-dependencies.") {
            let dep = &name[17..];
            if !self.dev_dependencies.add(dep) || !self.dev_dependency_paths.add(b"") {
                return Err(p.refuse(&[b"too many dev-dependencies"]));
            }
        }
        Ok(())
    }

    pub fn parse(&mut self, text: &[u8]) -> Result<(), Refused> {
        let mut parser = Parser::new(text, 1);
        parser.parse_manifest(self)
    }

    pub fn read(system: &mut System, path: &[u8]) -> Result<Manifest, Refused> {
        let mut text = [0u8; TEXT];
        let f = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Refused::new(0, &[b"cannot read ", path])),
        };
        let mut n = 0;
        let mut ok = true;
        loop {
            if n == text.len() {
                ok = false;
                break;
            }
            match system.read(f, &mut text[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        system.close(f);
        if !ok {
            return Err(Refused::new(
                0,
                &[path, b" cannot be read whole (over 64 KiB?)"],
            ));
        }
        let mut m = Manifest::new();
        m.parse(&text[..n])?;
        Ok(m)
    }
}

impl<'a> Parser<'a> {
    fn new(text: &'a [u8], line: u32) -> Parser<'a> {
        Parser {
            line,
            stream: ByteStream::new(text),
        }
    }

    fn parse_array(&mut self) -> Result<Value, Refused> {
        let _ = self.stream.eat_byte(b'[');
        let start = self.stream.offset();
        loop {
            self.skip_ws(true);
            let d = match self.stream.peek() {
                Some(b) => b,
                None => return Err(self.refuse(&[b"an array or table is not closed"])),
            };
            if d == b']' {
                break;
            }
            if d == b',' {
                let _ = self.stream.next();
                continue;
            }
            let _ = self.parse_value()?;
        }
        let end = self.stream.offset();
        let _ = self.stream.next();
        Ok(Value {
            end,
            kind: Kind::Array,
            start,
        })
    }

    fn parse_inline_table(&mut self) -> Result<Value, Refused> {
        let _ = self.stream.eat_byte(b'{');
        let start = self.stream.offset();
        loop {
            self.skip_ws(true);
            let d = match self.stream.peek() {
                Some(b) => b,
                None => return Err(self.refuse(&[b"an array or table is not closed"])),
            };
            if d == b'}' {
                break;
            }
            if d == b',' {
                let _ = self.stream.next();
                continue;
            }
            let _ = self.parse_key()?;
            self.skip_ws(false);
            if !self.stream.eat_byte(b'=') {
                return Err(self.refuse(&[b"`=` was expected in an inline table"]));
            }
            let _ = self.parse_value()?;
        }
        let end = self.stream.offset();
        let _ = self.stream.next();
        Ok(Value {
            end,
            kind: Kind::Table,
            start,
        })
    }

    fn parse_key(&mut self) -> Result<(usize, usize), Refused> {
        if let Some(c) = self.stream.peek()
            && (c == b'"' || c == b'\'')
        {
            return self.parse_string();
        }
        let start = self.stream.offset();
        self.stream.skip_while(is_bare_key_byte);
        let end = self.stream.offset();
        if end == start {
            return Err(self.refuse(&[b"a key was expected"]));
        }
        Ok((start, end))
    }

    fn parse_manifest(&mut self, manifest: &mut Manifest) -> Result<(), Refused> {
        let mut table = (0usize, 0usize);
        loop {
            self.skip_ws(true);
            if self.stream.is_empty() {
                break;
            }
            if self.stream.peek() == Some(b'[') {
                let (name, array) = self.parse_table_header()?;
                table = name;
                let text = self.stream.bytes();
                manifest.open_table(self, &text[table.0..table.1], array)?;
                continue;
            }
            let ((ks, ke), v) = self.parse_pair()?;
            let text = self.stream.bytes();
            manifest.entry(self, &text[table.0..table.1], &text[ks..ke], v)?;
        }
        let mut i = 0;
        while i < manifest.dependencies.count() {
            if manifest.dependency_paths.get(i).is_empty() {
                return Err(not_path(0, manifest.dependencies.get(i)));
            }
            i += 1;
        }
        i = 0;
        while i < manifest.dev_dependencies.count() {
            if manifest.dev_dependency_paths.get(i).is_empty() {
                return Err(not_path(0, manifest.dev_dependencies.get(i)));
            }
            i += 1;
        }
        Ok(())
    }

    fn parse_pair(&mut self) -> Result<((usize, usize), Value), Refused> {
        let (ks, ke) = self.parse_key()?;
        self.skip_ws(false);
        let text = self.stream.bytes();
        if self.stream.peek() == Some(b'.') {
            return Err(self.refuse(&[
                b"dotted keys (`",
                &text[ks..ke],
                b".x = ...`) are not read; workspace inheritance is not supported",
            ]));
        }
        if !self.stream.eat_byte(b'=') {
            return Err(self.refuse(&[b"`=` was expected after `", &text[ks..ke], b"`"]));
        }
        let v = self.parse_value()?;
        Ok(((ks, ke), v))
    }

    fn parse_string(&mut self) -> Result<(usize, usize), Refused> {
        let quote = match self.stream.peek() {
            Some(q) => q,
            None => return Err(self.refuse(&[b"a string is not closed"])),
        };
        if self.stream.peek_at(1) == Some(quote) && self.stream.peek_at(2) == Some(quote) {
            return Err(self.refuse(&[b"multi-line strings are not read"]));
        }
        let _ = self.stream.next();
        let start = self.stream.offset();
        while let Some(c) = self.stream.peek() {
            if c == quote {
                let end = self.stream.offset();
                let _ = self.stream.next();
                return Ok((start, end));
            }
            if c == b'\n' {
                return Err(self.refuse(&[b"a string is not closed on its line"]));
            }
            let _ = self.stream.next();
            if quote == b'"' && c == b'\\' {
                let _ = self.stream.next();
            }
        }
        Err(self.refuse(&[b"a string is not closed"]))
    }

    fn parse_table_header(&mut self) -> Result<((usize, usize), bool), Refused> {
        let _ = self.stream.eat_byte(b'[');
        let array = self.stream.eat_byte(b'[');
        let name = self.parse_table_name()?;
        if !self.stream.eat_byte(b']') {
            return Err(self.refuse(&[b"a table header is not closed"]));
        }
        if array {
            let _ = self.stream.eat_byte(b']');
        }
        Ok((name, array))
    }

    fn parse_table_name(&mut self) -> Result<(usize, usize), Refused> {
        let start = self.stream.offset();
        while let Some(c) = self.stream.peek() {
            if c == b']' || c == b'\n' {
                break;
            }
            let _ = self.stream.next();
        }
        let mut s = start;
        let mut e = self.stream.offset();
        let text = self.stream.bytes();
        while s < e && text[s] == b' ' {
            s += 1;
        }
        while e > s && text[e - 1] == b' ' {
            e -= 1;
        }
        Ok((s, e))
    }

    fn parse_value(&mut self) -> Result<Value, Refused> {
        self.skip_ws(false);
        let c = match self.stream.peek() {
            Some(c) => c,
            None => return Err(self.refuse(&[b"a value was expected"])),
        };
        if c == b'"' || c == b'\'' {
            let (start, end) = self.parse_string()?;
            return Ok(Value {
                end,
                kind: Kind::Text,
                start,
            });
        }
        if c == b'[' {
            return self.parse_array();
        }
        if c == b'{' {
            return self.parse_inline_table();
        }
        let start = self.stream.offset();
        self.stream.skip_while(is_bare_value_byte);
        Ok(Value {
            end: self.stream.offset(),
            kind: Kind::Other,
            start,
        })
    }

    fn refuse(&self, parts: &[&[u8]]) -> Refused {
        Refused::new(self.line, parts)
    }

    fn skip_ws(&mut self, lines: bool) {
        while let Some(c) = self.stream.peek() {
            if c == b' ' || c == b'\t' || c == b'\r' {
                let _ = self.stream.next();
            } else if c == b'\n' && lines {
                self.line += 1;
                let _ = self.stream.next();
            } else if c == b'#' {
                while let Some(d) = self.stream.peek() {
                    if d == b'\n' {
                        break;
                    }
                    let _ = self.stream.next();
                }
            } else {
                return;
            }
        }
    }
}

fn is_bare_key_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

fn is_bare_value_byte(c: u8) -> bool {
    c != b','
        && c != b']'
        && c != b'}'
        && c != b'\n'
        && c != b'#'
        && c != b' '
        && c != b'\t'
        && c != b'\r'
}

fn not_path(line: u32, name: &[u8]) -> Refused {
    Refused::new(
        line,
        &[
            b"dependency `",
            name,
            b"` is not a path dependency (registry and git dependencies are not supported; no downloads)",
        ],
    )
}

fn parse_dependency<'a>(p: &Parser<'a>, name: &[u8], v: Value) -> Result<&'a [u8], Refused> {
    if v.kind != Kind::Table {
        return Err(not_path(p.line, name));
    }
    let text = p.stream.bytes();
    let mut inner = Parser::new(&text[..v.end], p.line);
    let _ = inner.stream.advance(v.start);
    let mut path: &[u8] = b"";
    loop {
        inner.skip_ws(true);
        if inner.stream.is_empty() {
            break;
        }
        if inner.stream.eat_byte(b',') {
            continue;
        }
        let (ks, ke) = inner.parse_key()?;
        inner.skip_ws(false);
        if inner.stream.peek() == Some(b'.') {
            return Err(inner.refuse(&[b"dotted keys are not read"]));
        }
        let _ = inner.stream.next();
        let value = inner.parse_value()?;
        match &text[ks..ke] {
            b"path" => path = &text[value.start..value.end],
            b"git" | b"registry" => return Err(not_path(p.line, name)),
            b"package" => {
                return Err(
                    inner.refuse(&[b"renamed dependencies (`package =`) are not supported"])
                );
            }
            _ => {}
        }
    }
    if path.is_empty() {
        return Err(not_path(p.line, name));
    }
    Ok(path)
}

pub fn parse_runner(text: &[u8], triple: &[u8], out: &mut List) -> bool {
    let mut p = Parser::new(text, 1);
    let mut table = (0usize, 0usize);
    loop {
        p.skip_ws(true);
        if p.stream.is_empty() {
            return false;
        }
        if p.stream.peek() == Some(b'[') {
            match p.parse_table_header() {
                Ok((name, _)) => table = name,
                Err(_) => return false,
            }
            continue;
        }
        let (ks, ke) = match p.parse_key() {
            Ok(k) => k,
            Err(_) => return false,
        };
        p.skip_ws(false);
        if !p.stream.eat_byte(b'=') {
            return false;
        }
        let v = match p.parse_value() {
            Ok(v) => v,
            Err(_) => return false,
        };
        let name = &text[table.0..table.1];
        let wanted =
            name.len() == triple.len() + 7 && &name[..7] == b"target." && &name[7..] == triple;
        let quoted = name.len() == triple.len() + 9
            && &name[..8] == b"target.'"
            && &name[8..name.len() - 1] == triple;
        if (wanted || quoted) && &text[ks..ke] == b"runner" {
            if v.kind == Kind::Text {
                let words = &text[v.start..v.end];
                let mut i = 0;
                while i < words.len() {
                    while i < words.len() && words[i] == b' ' {
                        i += 1;
                    }
                    let s = i;
                    while i < words.len() && words[i] != b' ' {
                        i += 1;
                    }
                    if i > s && !out.add(&words[s..i]) {
                        return false;
                    }
                }
                return out.count() > 0;
            }
            if v.kind == Kind::Array {
                return parse_string_list(&p, v, out).is_ok() && out.count() > 0;
            }
            return false;
        }
    }
}

fn parse_string_list(p: &Parser, v: Value, out: &mut List) -> Result<(), Refused> {
    let text = p.stream.bytes();
    let mut inner = Parser::new(&text[..v.end], p.line);
    let _ = inner.stream.advance(v.start);
    loop {
        inner.skip_ws(true);
        if inner.stream.is_empty() {
            break;
        }
        if inner.stream.eat_byte(b',') {
            continue;
        }
        match inner.stream.peek() {
            Some(b'"') | Some(b'\'') => {}
            _ => return Err(inner.refuse(&[b"an array of strings was expected"])),
        }
        let (s, e) = inner.parse_string()?;
        if !out.add(&text[s..e]) {
            return Err(inner.refuse(&[b"the list is too long"]));
        }
    }
    Ok(())
}
