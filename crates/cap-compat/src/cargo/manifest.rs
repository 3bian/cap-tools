// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::words::copy;

pub const TEXT: usize = 65536;
pub const NAME: usize = 256;
pub const PATH: usize = 4096;

#[derive(Clone, Copy)]
pub struct List {
    bytes: [u8; 2048],
    ends: [usize; 64],
    count: usize,
}

impl List {
    pub fn new() -> List {
        List {
            bytes: [0; 2048],
            ends: [0; 64],
            count: 0,
        }
    }

    pub fn add(&mut self, word: &[u8]) -> bool {
        let start = self.end_of_last();
        if self.count == self.ends.len() || start + word.len() > self.bytes.len() {
            return false;
        }
        self.bytes[start..start + word.len()].copy_from_slice(word);
        self.ends[self.count] = start + word.len();
        self.count += 1;
        true
    }

    pub fn set_last(&mut self, word: &[u8]) -> bool {
        if self.count == 0 {
            return false;
        }
        self.count -= 1;
        self.add(word)
    }

    fn end_of_last(&self) -> usize {
        if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        }
    }

    pub fn get(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.bytes[start..self.ends[i]]
    }

    pub fn count(&self) -> usize {
        self.count
    }
}

pub struct Refused {
    pub line: u32,
    pub text: [u8; 512],
    pub length: usize,
}

impl Refused {
    fn new(line: u32, parts: &[&[u8]]) -> Refused {
        let mut r = Refused {
            line,
            text: [0; 512],
            length: 0,
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && r.length < r.text.len() {
                r.text[r.length] = p[i];
                r.length += 1;
                i += 1;
            }
            k += 1;
        }
        r
    }

    pub fn reason(&self) -> &[u8] {
        &self.text[..self.length]
    }
}

#[derive(Clone, Copy)]
pub struct Manifest {
    pub package: bool,
    pub name: [u8; NAME],
    pub name_length: usize,
    pub edition: [u8; 8],
    pub edition_length: usize,
    pub lib_path: [u8; PATH],
    pub lib_path_length: usize,
    pub bin_names: List,
    pub bin_paths: List,
    pub dependencies: List,
    pub dependency_paths: List,
    pub dev_dependencies: List,
    pub dev_dependency_paths: List,
    pub members: List,
    pub workspace: bool,
    pub features: List,
    pub feature_lists: List,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Array,
    Table,
    Other,
}

#[derive(Clone, Copy)]
struct Value {
    kind: Kind,
    start: usize,
    end: usize,
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    line: u32,
}

impl<'a> Reader<'a> {
    fn blank(&mut self, lines: bool) {
        while self.at < self.text.len() {
            let c = self.text[self.at];
            if c == b' ' || c == b'\t' || c == b'\r' {
                self.at += 1;
            } else if c == b'\n' && lines {
                self.line += 1;
                self.at += 1;
            } else if c == b'#' {
                while self.at < self.text.len() && self.text[self.at] != b'\n' {
                    self.at += 1;
                }
            } else {
                return;
            }
        }
    }

    fn refuse(&self, parts: &[&[u8]]) -> Refused {
        Refused::new(self.line, parts)
    }

    fn string(&mut self) -> Result<(usize, usize), Refused> {
        let quote = self.text[self.at];
        if self.text.len() >= self.at + 3
            && self.text[self.at + 1] == quote
            && self.text[self.at + 2] == quote
        {
            return Err(self.refuse(&[b"multi-line strings are not read"]));
        }
        self.at += 1;
        let start = self.at;
        while self.at < self.text.len() && self.text[self.at] != quote {
            if self.text[self.at] == b'\n' {
                return Err(self.refuse(&[b"a string is not closed on its line"]));
            }
            if quote == b'"' && self.text[self.at] == b'\\' {
                self.at += 1;
            }
            self.at += 1;
        }
        if self.at >= self.text.len() {
            return Err(self.refuse(&[b"a string is not closed"]));
        }
        let end = self.at;
        self.at += 1;
        Ok((start, end))
    }

    fn key(&mut self) -> Result<(usize, usize), Refused> {
        if self.at < self.text.len() && (self.text[self.at] == b'"' || self.text[self.at] == b'\'')
        {
            return self.string();
        }
        let start = self.at;
        while self.at < self.text.len() {
            let c = self.text[self.at];
            if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' {
                self.at += 1;
            } else {
                break;
            }
        }
        if self.at == start {
            return Err(self.refuse(&[b"a key was expected"]));
        }
        Ok((start, self.at))
    }

    fn value(&mut self) -> Result<Value, Refused> {
        self.blank(false);
        if self.at >= self.text.len() {
            return Err(self.refuse(&[b"a value was expected"]));
        }
        let c = self.text[self.at];
        if c == b'"' || c == b'\'' {
            let (start, end) = self.string()?;
            return Ok(Value {
                kind: Kind::Text,
                start,
                end,
            });
        }
        if c == b'[' || c == b'{' {
            let close = if c == b'[' { b']' } else { b'}' };
            self.at += 1;
            let start = self.at;
            loop {
                self.blank(true);
                if self.at >= self.text.len() {
                    return Err(self.refuse(&[b"an array or table is not closed"]));
                }
                let d = self.text[self.at];
                if d == close {
                    break;
                }
                if d == b',' {
                    self.at += 1;
                    continue;
                }
                if c == b'{' {
                    self.key()?;
                    self.blank(false);
                    if self.at >= self.text.len() || self.text[self.at] != b'=' {
                        return Err(self.refuse(&[b"`=` was expected in an inline table"]));
                    }
                    self.at += 1;
                }
                self.value()?;
            }
            let end = self.at;
            self.at += 1;
            return Ok(Value {
                kind: if c == b'[' { Kind::Array } else { Kind::Table },
                start,
                end,
            });
        }
        let start = self.at;
        while self.at < self.text.len() {
            let d = self.text[self.at];
            if d == b','
                || d == b']'
                || d == b'}'
                || d == b'\n'
                || d == b'#'
                || d == b' '
                || d == b'\t'
                || d == b'\r'
            {
                break;
            }
            self.at += 1;
        }
        Ok(Value {
            kind: Kind::Other,
            start,
            end: self.at,
        })
    }
}

impl Manifest {
    pub fn new() -> Manifest {
        Manifest {
            package: false,
            name: [0; NAME],
            name_length: 0,
            edition: [0; 8],
            edition_length: 0,
            lib_path: [0; PATH],
            lib_path_length: 0,
            bin_names: List::new(),
            bin_paths: List::new(),
            dependencies: List::new(),
            dependency_paths: List::new(),
            dev_dependencies: List::new(),
            dev_dependency_paths: List::new(),
            members: List::new(),
            workspace: false,
            features: List::new(),
            feature_lists: List::new(),
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn edition(&self) -> &[u8] {
        &self.edition[..self.edition_length]
    }

    pub fn lib_path(&self) -> &[u8] {
        &self.lib_path[..self.lib_path_length]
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

    pub fn parse(&mut self, text: &[u8]) -> Result<(), Refused> {
        let mut r = Reader {
            text,
            at: 0,
            line: 1,
        };
        let mut table = (0usize, 0usize);
        loop {
            r.blank(true);
            if r.at >= text.len() {
                break;
            }
            if text[r.at] == b'[' {
                let array = r.at + 1 < text.len() && text[r.at + 1] == b'[';
                r.at += if array { 2 } else { 1 };
                let start = r.at;
                while r.at < text.len() && text[r.at] != b']' && text[r.at] != b'\n' {
                    r.at += 1;
                }
                if r.at >= text.len() || text[r.at] != b']' {
                    return Err(r.refuse(&[b"a table header is not closed"]));
                }
                let mut s = start;
                let mut e = r.at;
                while s < e && text[s] == b' ' {
                    s += 1;
                }
                while e > s && text[e - 1] == b' ' {
                    e -= 1;
                }
                table = (s, e);
                r.at += if array { 2 } else { 1 };
                self.open_table(&r, &text[s..e], array)?;
                continue;
            }
            let (ks, ke) = r.key()?;
            r.blank(false);
            if r.at < text.len() && text[r.at] == b'.' {
                return Err(r.refuse(&[
                    b"dotted keys (`",
                    &text[ks..ke],
                    b".x = ...`) are not read; workspace inheritance is not supported",
                ]));
            }
            if r.at >= text.len() || text[r.at] != b'=' {
                return Err(r.refuse(&[b"`=` was expected after `", &text[ks..ke], b"`"]));
            }
            r.at += 1;
            let v = r.value()?;
            self.entry(&r, &text[table.0..table.1], &text[ks..ke], v)?;
        }
        let mut i = 0;
        while i < self.dependencies.count() {
            if self.dependency_paths.get(i).is_empty() {
                return Err(not_path(0, self.dependencies.get(i)));
            }
            i += 1;
        }
        i = 0;
        while i < self.dev_dependencies.count() {
            if self.dev_dependency_paths.get(i).is_empty() {
                return Err(not_path(0, self.dev_dependencies.get(i)));
            }
            i += 1;
        }
        Ok(())
    }

    fn open_table(&mut self, r: &Reader, name: &[u8], array: bool) -> Result<(), Refused> {
        if array && name == b"bin" {
            if !self.bin_names.add(b"") || !self.bin_paths.add(b"") {
                return Err(r.refuse(&[b"too many [[bin]] tables"]));
            }
        } else if name == b"package" {
            self.package = true;
        } else if name == b"workspace" {
            self.workspace = true;
        } else if name == b"build-dependencies" || name.starts_with(b"build-dependencies.") {
            return Err(r.refuse(&[b"build dependencies (build scripts) are not supported"]));
        } else if name.starts_with(b"target.") && name.ends_with(b"dependencies") {
            return Err(r.refuse(&[
                b"target-specific dependencies are not supported: `[",
                name,
                b"]`",
            ]));
        } else if name.starts_with(b"dependencies.") {
            let dep = &name[13..];
            if !self.dependencies.add(dep) || !self.dependency_paths.add(b"") {
                return Err(r.refuse(&[b"too many dependencies"]));
            }
        } else if name.starts_with(b"dev-dependencies.") {
            let dep = &name[17..];
            if !self.dev_dependencies.add(dep) || !self.dev_dependency_paths.add(b"") {
                return Err(r.refuse(&[b"too many dev-dependencies"]));
            }
        }
        Ok(())
    }

    fn entry(&mut self, r: &Reader, table: &[u8], key: &[u8], v: Value) -> Result<(), Refused> {
        let text = r.text;
        let inner = &text[v.start..v.end];
        if table == b"package" {
            match key {
                b"name" => self.name_length = copy(&mut self.name, inner),
                b"edition" => self.edition_length = copy(&mut self.edition, inner),
                b"build" if !(v.kind == Kind::Other && inner == b"false") => {
                    return Err(r.refuse(&[b"build scripts are not supported"]));
                }
                _ => {}
            }
        } else if table == b"lib" {
            match key {
                b"path" => self.lib_path_length = copy(&mut self.lib_path, inner),
                b"proc-macro" => {
                    if inner == b"true" {
                        return Err(r.refuse(&[b"proc-macro crates are not base Rust"]));
                    }
                }
                b"crate-type" => {
                    return Err(r.refuse(&[b"[lib] crate-type is not read: a library is an rlib"]));
                }
                _ => {}
            }
        } else if table == b"bin" {
            if key == b"name" && !self.bin_names.set_last(inner) {
                return Err(r.refuse(&[b"a [[bin]] name is too long"]));
            }
            if key == b"path" && !self.bin_paths.set_last(inner) {
                return Err(r.refuse(&[b"a [[bin]] path is too long"]));
            }
        } else if table == b"dependencies" || table == b"dev-dependencies" {
            let dev = table == b"dev-dependencies";
            let path = dependency(r, key, v)?;
            let added = if dev {
                self.dev_dependencies.add(key) && self.dev_dependency_paths.add(path)
            } else {
                self.dependencies.add(key) && self.dependency_paths.add(path)
            };
            if !added {
                return Err(r.refuse(&[b"too many dependencies"]));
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
                        return Err(r.refuse(&[b"a dependency path is too long"]));
                    }
                }
                b"git" | b"registry" => {
                    let name = if dev { &table[17..] } else { &table[13..] };
                    return Err(not_path(r.line, name));
                }
                b"package" => {
                    return Err(
                        r.refuse(&[b"renamed dependencies (`package =`) are not supported"])
                    );
                }
                _ => {}
            }
        } else if table == b"workspace" {
            if key == b"members" {
                if v.kind != Kind::Array {
                    return Err(r.refuse(&[b"workspace members must be an array of strings"]));
                }
                strings(r, v, &mut self.members)?;
            }
        } else if table == b"features" {
            if v.kind != Kind::Array {
                return Err(r.refuse(&[b"a feature must be an array of strings"]));
            }
            let mut list = List::new();
            strings(r, v, &mut list)?;
            let mut joined = [0u8; 4096];
            let mut n = 0;
            let mut i = 0;
            while i < list.count() {
                let w = list.get(i);
                if n + w.len() + 1 > joined.len() {
                    return Err(r.refuse(&[b"a feature list is too long"]));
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
                return Err(r.refuse(&[b"too many features"]));
            }
        }
        Ok(())
    }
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

fn dependency<'a>(r: &Reader<'a>, name: &[u8], v: Value) -> Result<&'a [u8], Refused> {
    if v.kind != Kind::Table {
        return Err(not_path(r.line, name));
    }
    let text = r.text;
    let mut inner = Reader {
        text: &text[..v.end],
        at: v.start,
        line: r.line,
    };
    let mut path: &[u8] = b"";
    loop {
        inner.blank(true);
        if inner.at >= v.end {
            break;
        }
        if text[inner.at] == b',' {
            inner.at += 1;
            continue;
        }
        let (ks, ke) = inner.key()?;
        inner.blank(false);
        if inner.at < v.end && text[inner.at] == b'.' {
            return Err(inner.refuse(&[b"dotted keys are not read"]));
        }
        inner.at += 1;
        let value = inner.value()?;
        match &text[ks..ke] {
            b"path" => path = &text[value.start..value.end],
            b"git" | b"registry" => return Err(not_path(r.line, name)),
            b"package" => {
                return Err(
                    inner.refuse(&[b"renamed dependencies (`package =`) are not supported"])
                );
            }
            _ => {}
        }
    }
    if path.is_empty() {
        return Err(not_path(r.line, name));
    }
    Ok(path)
}

fn strings(r: &Reader, v: Value, out: &mut List) -> Result<(), Refused> {
    let text = r.text;
    let mut inner = Reader {
        text: &text[..v.end],
        at: v.start,
        line: r.line,
    };
    loop {
        inner.blank(true);
        if inner.at >= v.end {
            break;
        }
        let c = text[inner.at];
        if c == b',' {
            inner.at += 1;
            continue;
        }
        if c != b'"' && c != b'\'' {
            return Err(inner.refuse(&[b"an array of strings was expected"]));
        }
        let (s, e) = inner.string()?;
        if !out.add(&text[s..e]) {
            return Err(inner.refuse(&[b"the list is too long"]));
        }
    }
    Ok(())
}

pub fn runner(text: &[u8], triple: &[u8], out: &mut List) -> bool {
    let mut r = Reader {
        text,
        at: 0,
        line: 1,
    };
    let mut table = (0usize, 0usize);
    loop {
        r.blank(true);
        if r.at >= text.len() {
            return false;
        }
        if text[r.at] == b'[' {
            r.at += 1;
            let start = r.at;
            while r.at < text.len() && text[r.at] != b']' && text[r.at] != b'\n' {
                r.at += 1;
            }
            table = (start, r.at);
            while r.at < text.len() && text[r.at] == b']' {
                r.at += 1;
            }
            continue;
        }
        let (ks, ke) = match r.key() {
            Ok(k) => k,
            Err(_) => return false,
        };
        r.blank(false);
        if r.at >= text.len() || text[r.at] != b'=' {
            return false;
        }
        r.at += 1;
        let v = match r.value() {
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
                return strings(&r, v, out).is_ok() && out.count() > 0;
            }
            return false;
        }
    }
}
