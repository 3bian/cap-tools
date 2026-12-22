// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::shape::{Attribute, Attributes};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use cap_query::problem::{Problem, window};

use crate::data::Data;
use crate::derive::{Deriver, Items, Samples, Text};
use crate::ebnf::{Grammar, SOURCE};
use cap_common::text::field::Field;
use cap_common::text::number::signed;

pub const ITEM: usize = 224;
pub const KIND: usize = 32;
pub const PATH: usize = 1024;
const RECORD: usize = 4 + KIND + ITEM;
const OVERRIDES: usize = 64;
const OPERANDS: usize = 512;
const NOTS: usize = 8;
const VALUES: usize = 32;
const CROSS: usize = 16;
const LENGTHS: usize = 8;
const EXCEPT: usize = 64;
const LETTERS: usize = 32;
const KINDS: usize = 5;
const KIND_NAMES: [&[u8]; KINDS] = [b"grammar", b"opcode", b"rule", b"relocation", b"flag"];

fn shape(parts: &[&[u8]]) -> Problem {
    Problem::new(b"E002", parts)
}

fn unknown(parts: &[&[u8]]) -> Problem {
    Problem::new(b"E003", parts)
}

#[derive(Clone, Copy)]
struct Operand {
    name: [u8; 32],
    name_length: usize,
    width: u32,
    signed: bool,
    scale: i64,
    nots: [i64; NOTS],
    not_count: usize,
    range: Option<(i64, i64)>,
    values: [i64; VALUES],
    value_count: usize,
    part_of: [u8; 32],
    part_of_length: usize,
    low: u32,
}

#[derive(Clone, Copy)]
struct Override {
    item: [u8; 96],
    item_length: usize,
    text: [u8; 256],
    text_length: usize,
    none: bool,
}

pub struct Generator {
    pub items: Store,
    package: [u8; 32],
    package_length: usize,
    root: [u8; PATH],
    root_length: usize,
    directory: [u8; PATH],
    directory_length: usize,
    out: [u8; PATH],
    out_length: usize,
    files: [Option<File>; KINDS],
    outputs: [Option<Output>; KINDS],
    covers: Option<Output>,
    covers_file: Option<File>,
    last: [u8; ITEM],
    last_length: usize,
    last_kind: usize,
}

pub fn quote(out: &mut Text, text: &[u8]) {
    out.put(b"\"");
    let mut i = 0;
    while i < text.len() {
        let b = text[i];
        if b == b'"' || b == b'\\' {
            out.put(&[b'\\', b]);
        } else if b == b'\n' {
            out.put(b"\\n");
        } else if b == b'\t' {
            out.put(b"\\t");
        } else if b == b'\r' {
            out.put(b"\\r");
        } else if b < 0x20 || b == 0x7f {
            let hex = b"0123456789abcdef";
            out.put(&[
                b'\\',
                b'x',
                hex[(b >> 4) as usize],
                hex[(b & 15) as usize],
                b';',
            ]);
        } else {
            out.put(&[b]);
        }
        i += 1;
    }
    out.put(b"\"");
}

pub fn number(out: &mut Text, v: i64) {
    let mut digits = [0u8; 21];
    let n = signed(v, &mut digits);
    out.put(&digits[..n]);
}

impl Generator {
    pub fn new(system: &mut System, root: &[u8], directory: &[u8]) -> Result<Generator, Problem> {
        if root.len() > PATH || directory.len() > PATH {
            return Err(shape(&[b"path too long"]));
        }
        let items = match Store::new(system, directory, RECORD, 4) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let mut g = Generator {
            items,
            package: [0; 32],
            package_length: 0,
            root: [0; PATH],
            root_length: root.len(),
            directory: [0; PATH],
            directory_length: directory.len(),
            out: [0; PATH],
            out_length: 0,
            files: [None; KINDS],
            outputs: [None, None, None, None, None],
            covers: None,
            covers_file: None,
            last: [0; ITEM],
            last_length: 0,
            last_kind: KINDS,
        };
        g.root[..root.len()].copy_from_slice(root);
        g.directory[..directory.len()].copy_from_slice(directory);
        Ok(g)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.items.finish(system);
    }

    pub fn package(&self) -> &[u8] {
        &self.package[..self.package_length]
    }

    pub fn item(
        &mut self,
        system: &mut System,
        index: u64,
        kind: &mut [u8; KIND],
        item: &mut [u8; ITEM],
    ) -> Result<(usize, usize), Problem> {
        let mut r = [0u8; RECORD];
        if let Err(e) = self.items.get(system, index, &mut r) {
            return Err(window(e));
        }
        let (k, i) = (Field::get(&r, 0, 2) as usize, Field::get(&r, 2, 2) as usize);
        kind[..k].copy_from_slice(&r[4..4 + k]);
        item[..i].copy_from_slice(&r[4 + KIND..4 + KIND + i]);
        Ok((k, i))
    }

    fn path(&self, relative: &[u8], out: &mut [u8; PATH]) -> Result<usize, Problem> {
        if !relative.is_empty() && relative[0] == b'/' {
            if relative.len() > PATH {
                return Err(shape(&[b"path too long: ", relative]));
            }
            out[..relative.len()].copy_from_slice(relative);
            return Ok(relative.len());
        }
        let n = self.root_length;
        if n + 1 + relative.len() > PATH {
            return Err(shape(&[b"path too long: ", relative]));
        }
        out[..n].copy_from_slice(&self.root[..n]);
        out[n] = b'/';
        out[n + 1..n + 1 + relative.len()].copy_from_slice(relative);
        Ok(n + 1 + relative.len())
    }

    fn open(&self, system: &mut System, relative: &[u8]) -> Result<Data, Problem> {
        let mut p = [0u8; PATH];
        let n = self.path(relative, &mut p)?;
        Data::open(system, &p[..n], &self.directory[..self.directory_length])
    }

    fn require(&mut self, system: &mut System, kind: &[u8], item: &[u8]) -> Result<(), Problem> {
        if kind.len() > KIND || item.len() > ITEM {
            return Err(shape(&[b"item name too long: ", item]));
        }
        let mut r = [0u8; RECORD];
        Field::set(&mut r, 0, 2, kind.len() as u64);
        Field::set(&mut r, 2, 2, item.len() as u64);
        r[4..4 + kind.len()].copy_from_slice(kind);
        r[4 + KIND..4 + KIND + item.len()].copy_from_slice(item);
        match self.items.add(system, &r) {
            Ok(_) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    fn write(system: &mut System, output: &mut Output, bytes: &[u8]) -> Result<(), Problem> {
        match output.write(system, bytes) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    fn create(&self, system: &mut System, name: &[u8]) -> Result<(File, Output), Problem> {
        let mut p = [0u8; PATH];
        let n = self.out_length;
        p[..n].copy_from_slice(&self.out[..n]);
        p[n] = b'/';
        p[n + 1..n + 1 + name.len()].copy_from_slice(name);
        let path = &p[..n + 1 + name.len()];
        let file = match system.open(path, Access::Write) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot write `", path, b"`"])),
        };
        match Output::new(system, file, 4) {
            Ok(o) => Ok((file, o)),
            Err(e) => {
                system.close(file);
                Err(window(e))
            }
        }
    }

    fn case(
        &mut self,
        system: &mut System,
        kind: usize,
        item: &[u8],
        rest: &[u8],
    ) -> Result<(), Problem> {
        if self.out_length == 0 {
            return Ok(());
        }
        if self.outputs[kind].is_none() {
            let mut name = [0u8; 48];
            let k = KIND_NAMES[kind];
            name[..k.len()].copy_from_slice(k);
            name[k.len()..k.len() + 5].copy_from_slice(b".lisp");
            let (file, mut output) = self.create(system, &name[..k.len() + 5])?;
            let mut t = Text::new();
            t.put(b";; Copyright 3bian Limited and Contributors.\n;; SPDX-License-Identifier: MIT\n\n");
            Generator::write(system, &mut output, t.get())?;
            self.files[kind] = Some(file);
            self.outputs[kind] = Some(output);
        }
        let mut t = Text::new();
        t.put(b"(case ");
        t.put(KIND_NAMES[kind]);
        t.put(b" ");
        quote(&mut t, item);
        if !rest.is_empty() {
            t.put(b" ");
            t.put(rest);
        }
        t.put(b")\n");
        if t.bad {
            return Err(shape(&[b"a case is too long: ", item]));
        }
        if let Some(o) = self.outputs[kind].as_mut() {
            Generator::write(system, o, t.get())?;
        }
        if kind != self.last_kind || &self.last[..self.last_length] != item {
            self.last_kind = kind;
            self.last[..item.len()].copy_from_slice(item);
            self.last_length = item.len();
            let mut row = Text::new();
            row.put(b"\n  [");
            row.put(self.package());
            row.put(b" ");
            row.put(KIND_NAMES[kind]);
            row.put(b" ");
            quote(&mut row, item);
            row.put(b" 1 \"generated/");
            row.put(KIND_NAMES[kind]);
            row.put(b".lisp\"]");
            if let Some(o) = self.covers.as_mut() {
                Generator::write(system, o, row.get())?;
            }
        }
        Ok(())
    }

    pub fn run(
        &mut self,
        system: &mut System,
        coverage: &[u8],
        out: Option<&[u8]>,
    ) -> Result<(), Problem> {
        if let Some(o) = out {
            if o.len() > PATH - 64 {
                return Err(shape(&[b"path too long"]));
            }
            self.out[..o.len()].copy_from_slice(o);
            self.out_length = o.len();
        }
        let mut data = self.open(system, coverage)?;
        let result = self.coverage(system, &mut data);
        data.close(system);
        let mut finished = Ok(());
        let mut k = 0;
        while k < KINDS {
            if let Some(mut o) = self.outputs[k].take()
                && let Err(e) = o.finish(system)
            {
                finished = Err(window(e));
            }
            if let Some(f) = self.files[k].take() {
                system.close(f);
            }
            k += 1;
        }
        if let Some(mut o) = self.covers.take() {
            let end = Generator::write(system, &mut o, b")\n");
            if let Err(e) = o.finish(system) {
                finished = Err(window(e));
            }
            if end.is_err() {
                finished = end;
            }
        }
        if let Some(f) = self.covers_file.take() {
            system.close(f);
        }
        result?;
        finished
    }

    fn coverage(&mut self, system: &mut System, data: &mut Data) -> Result<(), Problem> {
        if !data.next(system)? {
            return Err(shape(&[b"coverage.lisp is empty"]));
        }
        let mut word = [0u8; 32];
        let h = data.head(system, 0, &mut word)?;
        if &word[..h] != b"coverage" {
            return Err(shape(&[
                b"coverage.lisp must be (coverage PACKAGE entry...)",
            ]));
        }
        let package = match data.child(system, 0, 1)? {
            Some(p) => p,
            None => return Err(shape(&[b"coverage.lisp names no package"])),
        };
        let mut name = [0u8; 32];
        match data.text(system, &package, &mut name)? {
            Some(n) => {
                self.package[..n].copy_from_slice(&name[..n]);
                self.package_length = n;
            }
            None => return Err(shape(&[b"bad package name"])),
        }
        if self.out_length > 0 {
            let (file, mut output) = self.create(system, b"covers.lisp")?;
            let mut t = Text::new();
            t.put(b";; Copyright 3bian Limited and Contributors.\n;; SPDX-License-Identifier: MIT\n\n");
            t.put(b"(relation test_covers [package sym, kind sym, item str, covered u64, test str])\n(facts test_covers");
            Generator::write(system, &mut output, t.get())?;
            self.covers = Some(output);
            self.covers_file = Some(file);
        }
        let mut at = package.next;
        while at != NO_NODE {
            let entry = data.get(system, at)?;
            let before = self.items.length();
            let mut w = [0u8; 32];
            let n = data.head(system, at, &mut w)?;
            match &w[..n] {
                b"grammar" => self.grammar(system, data, at)?,
                b"opcodes" => self.opcodes(system, data, at)?,
                b"rules" => self.rules(system, data, at)?,
                b"relocations" => self.relocations(system, data, at)?,
                b"flags" => self.flags(system, data, at)?,
                b"codes" => self.codes(system, data, at)?,
                b"list" => self.list(system, data, at)?,
                b"covers" => {
                    self.hand(system, data, at)?;
                    at = entry.next;
                    continue;
                }
                _ => return Err(shape(&[b"unknown coverage entry `", &w[..n], b"`"])),
            }
            if self.items.length() == before {
                return Err(shape(&[
                    b"a `",
                    &w[..n],
                    b"` entry of coverage.lisp yields no items",
                ]));
            }
            at = entry.next;
        }
        Ok(())
    }

    fn word(
        system: &mut System,
        data: &mut Data,
        index: u32,
        n: u32,
        out: &mut [u8],
    ) -> Result<usize, Problem> {
        match data.child(system, index, n)? {
            Some(c) => match data.text(system, &c, out)? {
                Some(k) => Ok(k),
                None => Err(shape(&[b"expected a name or string"])),
            },
            None => Err(shape(&[b"an entry is missing a part"])),
        }
    }

    fn hand(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut kind = [0u8; KIND];
        let kl = Generator::word(system, data, index, 1, &mut kind)?;
        let mut item = [0u8; ITEM];
        let il = Generator::word(system, data, index, 2, &mut item)?;
        let mut file = [0u8; 128];
        let fl = Generator::word(system, data, index, 3, &mut file)?;
        let mut function = [0u8; 96];
        let nl = Generator::word(system, data, index, 4, &mut function)?;
        let mut row = Text::new();
        row.put(b"\n  [");
        row.put(self.package());
        row.put(b" ");
        row.put(&kind[..kl]);
        row.put(b" ");
        quote(&mut row, &item[..il]);
        row.put(b" 1 ");
        let mut test = Text::new();
        test.put(&file[..fl]);
        test.put(b"::");
        test.put(&function[..nl]);
        quote(&mut row, test.get());
        row.put(b"]");
        if let Some(o) = self.covers.as_mut() {
            Generator::write(system, o, row.get())?;
        }
        Ok(())
    }

    fn grammar(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut name = [0u8; 32];
        let nl = Generator::word(system, data, index, 1, &mut name)?;
        let mut file = [0u8; PATH];
        let fl = Generator::word(system, data, index, 2, &mut file)?;
        let mut start = [0u8; 64];
        let sl = Generator::word(system, data, index, 3, &mut start)?;
        let mut samples = Samples::new();
        let mut deriver = Deriver::new();
        let mut accepts = [Override {
            item: [0; 96],
            item_length: 0,
            text: [0; 256],
            text_length: 0,
            none: false,
        }; OVERRIDES];
        let mut rejects = accepts;
        let (mut na, mut nr) = (0, 0);
        let mut at = data.get(system, index)?.first;
        let mut i = 0;
        while i < 4 && at != NO_NODE {
            at = data.get(system, at)?.next;
            i += 1;
        }
        while at != NO_NODE {
            let option = data.get(system, at)?;
            let mut w = [0u8; 32];
            let n = data.head(system, at, &mut w)?;
            let mut a = [0u8; 96];
            let mut b = [0u8; 256];
            match &w[..n] {
                b"separator" => {
                    let k = Generator::word(system, data, at, 1, &mut b)?;
                    if k > 8 {
                        return Err(shape(&[b"separator too long"]));
                    }
                    deriver.separator[..k].copy_from_slice(&b[..k]);
                    deriver.separator_length = k;
                }
                b"sample" => {
                    let ka = Generator::word(system, data, at, 1, &mut a)?;
                    let kb = Generator::word(system, data, at, 2, &mut b)?;
                    if !samples.add(&a[..ka], &b[..kb]) {
                        return Err(shape(&[b"too many samples, or one too long"]));
                    }
                }
                b"accept" | b"reject" => {
                    let ka = Generator::word(system, data, at, 1, &mut a)?;
                    let value = match data.child(system, at, 2)? {
                        Some(v) => v,
                        None => return Err(shape(&[b"an override needs text or none"])),
                    };
                    let mut o = Override {
                        item: [0; 96],
                        item_length: ka,
                        text: [0; 256],
                        text_length: 0,
                        none: false,
                    };
                    o.item[..ka].copy_from_slice(&a[..ka]);
                    if value.kind == Kind::Symbol {
                        o.none = true;
                    } else {
                        let kb = Generator::word(system, data, at, 2, &mut b)?;
                        o.text[..kb].copy_from_slice(&b[..kb]);
                        o.text_length = kb;
                    }
                    if w[0] == b'a' {
                        if na == OVERRIDES {
                            return Err(shape(&[b"too many overrides"]));
                        }
                        accepts[na] = o;
                        na += 1;
                    } else {
                        if nr == OVERRIDES {
                            return Err(shape(&[b"too many overrides"]));
                        }
                        rejects[nr] = o;
                        nr += 1;
                    }
                }
                _ => return Err(shape(&[b"unknown grammar option `", &w[..n], b"`"])),
            }
            at = option.next;
        }
        let mut grammar = Grammar::new();
        let mut text = [0u8; SOURCE];
        let length = self.read_all(system, &file[..fl], &mut text)?;
        if let Err(offset) = grammar.parse(&text[..length]) {
            let mut t = Text::new();
            number(&mut t, offset as i64);
            return Err(shape(&[
                b"`",
                &file[..fl],
                b"` is not valid EBNF at byte ",
                t.get(),
            ]));
        }
        let start_rule = match grammar.find(&start[..sl]) {
            Some(r) => r,
            None => return Err(unknown(&[b"no start rule `", &start[..sl], b"`"])),
        };
        deriver.run(&grammar, &samples, start_rule);
        let mut accepted = match Store::new(system, &self.directory[..self.directory_length], 8, 2)
        {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let result = self.grammar_cases(
            system,
            &grammar,
            &deriver,
            &samples,
            &name[..nl],
            &accepts[..na],
            &rejects[..nr],
            &mut accepted,
        );
        accepted.finish(system);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn grammar_cases(
        &mut self,
        system: &mut System,
        grammar: &Grammar,
        deriver: &Deriver,
        samples: &Samples,
        name: &[u8],
        accepts: &[Override],
        rejects: &[Override],
        accepted: &mut Store,
    ) -> Result<(), Problem> {
        let mut pass = 0;
        while pass < 2 {
            self.grammar_pass(
                system, grammar, deriver, samples, name, accepts, rejects, accepted, pass,
            )?;
            pass += 1;
        }
        let mut i = 0;
        while i < accepts.len() + rejects.len() {
            let o = if i < accepts.len() {
                &accepts[i]
            } else {
                &rejects[i - accepts.len()]
            };
            if !self.named(system, &o.item[..o.item_length])? {
                return Err(unknown(&[
                    b"an override names no item: ",
                    &o.item[..o.item_length],
                ]));
            }
            i += 1;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn grammar_pass(
        &mut self,
        system: &mut System,
        grammar: &Grammar,
        deriver: &Deriver,
        samples: &Samples,
        name: &[u8],
        accepts: &[Override],
        rejects: &[Override],
        accepted: &mut Store,
        pass: u32,
    ) -> Result<(), Problem> {
        let (na, nr, nl) = (accepts.len(), rejects.len(), name.len());
        let mut r = 0;
        while r < grammar.rule_count {
            let mut items = Items::new();
            items.gather(grammar, r);
            if items.overflow {
                return Err(shape(&[
                    b"rule `",
                    grammar.rule_name(r),
                    b"` has more than 512 alternatives and bodies",
                ]));
            }
            let mut k = 0;
            while k < items.count {
                let target = items.targets[k];
                let mut item = Text::new();
                item.put(&name[..nl]);
                item.put(b":");
                item.put(grammar.rule_name(r));
                item.put(b"/");
                number(&mut item, items.tops[k] as i64);
                if items.subs[k] > 0 {
                    item.put(b".");
                    number(&mut item, items.subs[k] as i64);
                }
                let mut accept = Text::new();
                match find(&accepts[..na], item.get()) {
                    Some(o) => accept.put(&o.text[..o.text_length]),
                    None => deriver.accept(grammar, samples, r, target, &mut accept),
                }
                if accept.bad {
                    return Err(shape(&[
                        b"cannot derive a sentence for ",
                        item.get(),
                        b"; add (accept \"",
                        item.get(),
                        b"\" \"TEXT\") or a sample",
                    ]));
                }
                if pass == 0 {
                    if let Err(e) = accepted.add(system, &hash(accept.get()).to_le_bytes()) {
                        return Err(window(e));
                    }
                    k += 1;
                    continue;
                }
                self.require(system, b"grammar", item.get())?;
                let mut rest = Text::new();
                rest.put(b"accept ");
                quote(&mut rest, accept.get());
                self.case(system, 0, item.get(), rest.get())?;
                let mut reject = Text::new();
                let have = match find(&rejects[..nr], item.get()) {
                    Some(o) => {
                        reject.put(&o.text[..o.text_length]);
                        !o.none
                    }
                    None => {
                        deriver.reject(grammar, samples, r, target, &mut reject)
                            && !reject.bad
                            && !Generator::contains(system, accepted, hash(reject.get()))?
                    }
                };
                if have {
                    let mut rest = Text::new();
                    rest.put(b"reject ");
                    quote(&mut rest, reject.get());
                    self.case(system, 0, item.get(), rest.get())?;
                }
                k += 1;
            }
            r += 1;
        }
        Ok(())
    }

    fn contains(system: &mut System, store: &mut Store, h: u64) -> Result<bool, Problem> {
        let count = store.length();
        let mut i = 0;
        while i < count {
            let mut b = [0u8; 8];
            if let Err(e) = store.get(system, i, &mut b) {
                return Err(window(e));
            }
            if u64::from_le_bytes(b) == h {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn named(&mut self, system: &mut System, item: &[u8]) -> Result<bool, Problem> {
        let count = self.items.length();
        let mut i = 0;
        while i < count {
            let mut k = [0u8; KIND];
            let mut t = [0u8; ITEM];
            let (_, n) = self.item(system, i, &mut k, &mut t)?;
            if &t[..n] == item {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn read_all(
        &self,
        system: &mut System,
        relative: &[u8],
        out: &mut [u8],
    ) -> Result<usize, Problem> {
        let mut p = [0u8; PATH];
        let n = self.path(relative, &mut p)?;
        let file = match system.open(&p[..n], Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot open `", relative, b"`"])),
        };
        let mut input = match Input::new(system, file, None, 4) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let result = input.history(system, 0, out.len() as u64, out);
        input.finish();
        system.close(file);
        match result {
            Ok(k) if k < out.len() => Ok(k),
            Ok(_) => Err(shape(&[b"`", relative, b"` is too large"])),
            Err(e) => Err(window(e)),
        }
    }

    fn opcodes(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut operands = [Operand {
            name: [0; 32],
            name_length: 0,
            width: 0,
            signed: false,
            scale: 1,
            nots: [0; NOTS],
            not_count: 0,
            range: None,
            values: [0; VALUES],
            value_count: 0,
            part_of: [0; 32],
            part_of_length: 0,
            low: 64,
        }; OPERANDS];
        let mut count = 0;
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 1, &mut path)?;
        let mut file = self.open(system, &path[..pl])?;
        let result = read_operands(system, &mut file, &mut operands, &mut count);
        file.close(system);
        result?;
        let mut k = 2;
        while let Some(c) = data.child(system, index, k)? {
            let mut t = [0u8; PATH];
            let tl = match data.text(system, &c, &mut t)? {
                Some(n) => n,
                None => return Err(shape(&[b"opcodes lists table files as strings"])),
            };
            let mut table = self.open(system, &t[..tl])?;
            let result = self.table(system, &mut table, &operands[..count]);
            table.close(system);
            result?;
            k += 1;
        }
        Ok(())
    }

    fn table(
        &mut self,
        system: &mut System,
        data: &mut Data,
        operands: &[Operand],
    ) -> Result<(), Problem> {
        let mut table = [0u8; 64];
        let mut table_length = 0;
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            match &w[..h] {
                b"table" => {
                    table_length = Generator::word(system, data, 0, 1, &mut table)?;
                }
                b"insn" | b"alias" => {
                    let mut name = [0u8; 96];
                    let nl = Generator::word(system, data, 0, 1, &mut name)?;
                    let mut item = Text::new();
                    item.put(&table[..table_length]);
                    item.put(b"::");
                    item.put(&name[..nl]);
                    self.require(system, b"opcode", item.get())?;
                    self.case(system, 1, item.get(), b"encode")?;
                    self.case(system, 1, item.get(), b"roundtrip")?;
                    self.case(system, 1, item.get(), b"absent")?;
                    let mut wholes = [[0u8; 32]; 4];
                    let mut whole_widths = [0u32; 4];
                    let mut whole_lows = [64u32; 4];
                    let mut whole_count = 0;
                    let list = match data.child(system, 0, 2)? {
                        Some(l) => l,
                        None => return Err(shape(&[b"row ", item.get(), b" has no operand list"])),
                    };
                    let mut at = list.first;
                    while at != NO_NODE {
                        let o = data.get(system, at)?;
                        let mut on = [0u8; 32];
                        let ol = match data.text(system, &o, &mut on)? {
                            Some(n) => n,
                            None => {
                                return Err(shape(&[b"row ", item.get(), b" has a bad operand"]));
                            }
                        };
                        let operand = match find_operand(operands, &on[..ol]) {
                            Some(x) => x,
                            None => {
                                return Err(unknown(&[
                                    b"row ",
                                    item.get(),
                                    b" uses unknown operand `",
                                    &on[..ol],
                                    b"`",
                                ]));
                            }
                        };
                        if operand.part_of_length > 0 {
                            let whole = &operand.part_of[..operand.part_of_length];
                            let mut w = 0;
                            while w < whole_count && !seen(&wholes[w..w + 1], whole) {
                                w += 1;
                            }
                            if w == whole_count {
                                if whole_count == wholes.len() {
                                    return Err(shape(&[
                                        b"row ",
                                        item.get(),
                                        b" has too many split operands",
                                    ]));
                                }
                                wholes[whole_count][..whole.len()].copy_from_slice(whole);
                                whole_widths[whole_count] = 0;
                                whole_lows[whole_count] = 64;
                                whole_count += 1;
                            }
                            whole_widths[w] += operand.width;
                            if operand.low < whole_lows[w] {
                                whole_lows[w] = operand.low;
                            }
                        } else {
                            self.operand_cases(system, item.get(), &operand)?;
                        }
                        at = o.next;
                    }
                    let mut w = 0;
                    while w < whole_count {
                        let mut length = 0;
                        while length < 32 && wholes[w][length] != 0 {
                            length += 1;
                        }
                        if let Some(mut whole) = find_operand(operands, &wholes[w][..length]) {
                            whole.width = whole_widths[w];
                            let low = whole_lows[w];
                            if low < 63 && (1i64 << low) > whole.scale {
                                whole.scale = 1i64 << low;
                            }
                            self.operand_cases(system, item.get(), &whole)?;
                        }
                        w += 1;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn operand_cases(
        &mut self,
        system: &mut System,
        item: &[u8],
        o: &Operand,
    ) -> Result<(), Problem> {
        let name = &o.name[..o.name_length];
        if o.value_count > 0 {
            let mut i = 0;
            while i < o.value_count {
                let mut rest = Text::new();
                rest.put(b"operand ");
                rest.put(name);
                rest.put(b" allowed ");
                number(&mut rest, o.values[i]);
                self.case(system, 1, item, rest.get())?;
                i += 1;
            }
            let w = if o.width > 62 { 62 } else { o.width };
            let mut v = 0i64;
            while v < (1i64 << w) {
                let mut listed = false;
                let mut k = 0;
                while k < o.value_count {
                    if o.values[k] == v {
                        listed = true;
                    }
                    k += 1;
                }
                if !listed {
                    let mut rest = Text::new();
                    rest.put(b"operand ");
                    rest.put(name);
                    rest.put(b" forbidden ");
                    number(&mut rest, v);
                    self.case(system, 1, item, rest.get())?;
                    break;
                }
                v += 1;
            }
            return Ok(());
        }
        let w = if o.width > 62 { 62 } else { o.width };
        let (mut min, mut max) = if o.signed {
            (-(1i64 << (w - 1)), (1i64 << (w - 1)) - 1)
        } else {
            (0, (1i64 << w) - 1)
        };
        min *= o.scale;
        max *= o.scale;
        if let Some((lo, hi)) = o.range {
            min = lo;
            max = hi;
        }
        let values = [
            (b"min" as &[u8], min),
            (b"max", max),
            (b"below", min - o.scale),
            (b"above", max + o.scale),
        ];
        let mut i = 0;
        while i < values.len() {
            let mut rest = Text::new();
            rest.put(b"operand ");
            rest.put(name);
            rest.put(b" ");
            rest.put(values[i].0);
            rest.put(b" ");
            number(&mut rest, values[i].1);
            self.case(system, 1, item, rest.get())?;
            i += 1;
        }
        i = 0;
        while i < o.not_count {
            let mut rest = Text::new();
            rest.put(b"operand ");
            rest.put(name);
            rest.put(b" forbidden ");
            number(&mut rest, o.nots[i]);
            self.case(system, 1, item, rest.get())?;
            i += 1;
        }
        Ok(())
    }

    fn rules(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 1, &mut path)?;
        let mut lengths = [0i64; LENGTHS];
        let mut length_count = 0;
        if let Some(v) = data.child(system, index, 2)? {
            if v.kind != Kind::List || v.first == NO_NODE {
                return Err(shape(&[b"rules takes (vlen N...)"]));
            }
            let head = data.get(system, v.first)?;
            let a = Attribute {
                key: [0; 32],
                key_length: 0,
                first: head.next,
                count: v.children - 1,
                node: v.first,
            };
            length_count = integers(system, data, &a, &mut lengths, b"vlen")?;
        }
        if length_count == 0 {
            lengths[0] = 128;
            lengths[1] = 512;
            length_count = 2;
        }
        let mut file = self.open(system, &path[..pl])?;
        let result = self.rule_rows(system, &mut file, &lengths[..length_count]);
        file.close(system);
        result
    }

    fn rule_rows(
        &mut self,
        system: &mut System,
        data: &mut Data,
        lengths: &[i64],
    ) -> Result<(), Problem> {
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            let kind = match &w[..h] {
                b"select-rule" => 0,
                b"combine-rule" => 1,
                b"vector-row" => 2,
                _ => continue,
            };
            let mut name = [0u8; 96];
            let nl = Generator::word(system, data, 0, 1, &mut name)?;
            let item = &name[..nl];
            self.require(system, b"rule", item)?;
            let mut features = Text::new();
            requires(system, data, &mut features)?;
            if features.length > 0 {
                let mut rest = Text::new();
                rest.put(b"fires ");
                rest.put(features.get());
                self.case(system, 2, item, rest.get())?;
                let mut rest = Text::new();
                rest.put(b"fallback ");
                rest.put(features.get());
                self.case(system, 2, item, rest.get())?;
            } else {
                self.case(system, 2, item, b"fires")?;
            }
            if kind == 1 {
                self.case(system, 2, item, b"equal")?;
            }
            if kind == 2 {
                let mut i = 0;
                while i < lengths.len() {
                    let mut rest = Text::new();
                    rest.put(b"vlen ");
                    number(&mut rest, lengths[i]);
                    self.case(system, 2, item, rest.get())?;
                    i += 1;
                }
            }
        }
        Ok(())
    }

    fn relocations(
        &mut self,
        system: &mut System,
        data: &mut Data,
        index: u32,
    ) -> Result<(), Problem> {
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 1, &mut path)?;
        let mut file = self.open(system, &path[..pl])?;
        let result = self.relocation_rows(system, &mut file);
        file.close(system);
        result
    }

    fn relocation_rows(&mut self, system: &mut System, data: &mut Data) -> Result<(), Problem> {
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            if &w[..h] != b"relocation" {
                continue;
            }
            let mut name = [0u8; 96];
            let nl = Generator::word(system, data, 0, 1, &mut name)?;
            let mut kind = [0u8; 32];
            let kl = Generator::word(system, data, 0, 3, &mut kind)?;
            let item = &name[..nl];
            self.require(system, b"relocation", item)?;
            match &kind[..kl] {
                b"static" => {
                    self.case(system, 3, item, b"in-range")?;
                    self.case(system, 3, item, b"out-of-range")?;
                }
                b"dynamic" => self.case(system, 3, item, b"written")?,
                b"marker" => self.case(system, 3, item, b"accepted")?,
                _ => {
                    return Err(shape(&[
                        b"relocation ",
                        item,
                        b" must be static, dynamic or marker",
                    ]));
                }
            }
        }
        Ok(())
    }

    fn flags(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 1, &mut path)?;
        let mut file = self.open(system, &path[..pl])?;
        let result = self.flag_rows(system, &mut file);
        file.close(system);
        result
    }

    fn flag_rows(&mut self, system: &mut System, data: &mut Data) -> Result<(), Problem> {
        let mut program = [0u8; 64];
        let mut program_length = 0;
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            match &w[..h] {
                b"program" => {
                    program_length = Generator::word(system, data, 0, 1, &mut program)?;
                    let mut item = Text::new();
                    item.put(&program[..program_length]);
                    item.put(b" unknown-flag");
                    self.require(system, b"flag", item.get())?;
                    self.case(system, 4, item.get(), b"reject \"--cap-no-such-flag\"")?;
                }
                b"flag" => {
                    let mut flag = [0u8; 64];
                    let fl = Generator::word(system, data, 0, 1, &mut flag)?;
                    let mut takes = [0u8; 32];
                    let tl = Generator::word(system, data, 0, 2, &mut takes)?;
                    let mut item = Text::new();
                    item.put(&program[..program_length]);
                    item.put(b" ");
                    item.put(&flag[..fl]);
                    self.require(system, b"flag", item.get())?;
                    let mut rest = Text::new();
                    rest.put(b"accept ");
                    quote(&mut rest, &flag[..fl]);
                    if &takes[..tl] == b"value" {
                        let mut v = [0u8; 64];
                        let vl = Generator::word(system, data, 0, 3, &mut v)?;
                        rest.put(b" value ");
                        quote(&mut rest, &v[..vl]);
                    }
                    self.case(system, 4, item.get(), rest.get())?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn codes(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 1, &mut path)?;
        let mut letters = [0u8; LETTERS];
        let mut letter_count = 0;
        let mut except = [[0u8; 8]; EXCEPT];
        let mut except_count = 0;
        let mut k = 2;
        while let Some(c) = data.child(system, index, k)? {
            let mut l = [0u8; 8];
            if c.kind == Kind::List {
                let mut at = data.get(system, c.first)?.next;
                while at != NO_NODE {
                    let v = data.get(system, at)?;
                    if except_count == EXCEPT {
                        return Err(shape(&[b"too many codes in (except ...)"]));
                    }
                    match data.text(system, &v, &mut except[except_count])? {
                        Some(4) => except_count += 1,
                        _ => return Err(shape(&[b"(except ...) takes codes such as C005"])),
                    }
                    at = v.next;
                }
            } else {
                match data.text(system, &c, &mut l)? {
                    Some(1) if letter_count < LETTERS => {
                        letters[letter_count] = l[0];
                        letter_count += 1;
                    }
                    _ => return Err(shape(&[b"codes takes single code letters"])),
                }
            }
            k += 1;
        }
        let mut file = self.open(system, &path[..pl])?;
        let result = self.code_rows(
            system,
            &mut file,
            &letters[..letter_count],
            &except[..except_count],
        );
        file.close(system);
        result
    }

    fn code_rows(
        &mut self,
        system: &mut System,
        data: &mut Data,
        letters: &[u8],
        except: &[[u8; 8]],
    ) -> Result<(), Problem> {
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            if &w[..h] != b"code" {
                continue;
            }
            let mut name = [0u8; 16];
            let nl = Generator::word(system, data, 0, 1, &mut name)?;
            let mut i = 0;
            while i < letters.len() {
                if nl > 0 && name[0] == letters[i] && !excepted(except, &name[..nl]) {
                    self.require(system, b"code", &name[..nl])?;
                }
                i += 1;
            }
        }
        Ok(())
    }

    fn list(&mut self, system: &mut System, data: &mut Data, index: u32) -> Result<(), Problem> {
        let mut kind = [0u8; KIND];
        let kl = Generator::word(system, data, index, 1, &mut kind)?;
        let mut cross = [[0u8; 32]; CROSS];
        let mut cross_lengths = [0usize; CROSS];
        let mut cross_count = 0;
        let mut k = 2;
        while let Some(c) = data.child(system, index, k)? {
            let mut w = [0u8; 32];
            if c.kind == Kind::List {
                let n = {
                    let first = data.get(system, c.first)?;
                    data.text(system, &first, &mut w)?.unwrap_or(0)
                };
                if &w[..n] == b"cross" {
                    let mut at = data.get(system, c.first)?.next;
                    while at != NO_NODE {
                        let v = data.get(system, at)?;
                        if cross_count == CROSS {
                            return Err(shape(&[b"too many values in (cross ...)"]));
                        }
                        match data.text(system, &v, &mut cross[cross_count])? {
                            Some(l) => {
                                cross_lengths[cross_count] = l;
                                cross_count += 1;
                            }
                            None => return Err(shape(&[b"(cross ...) takes names"])),
                        }
                        at = v.next;
                    }
                }
            }
            k += 1;
        }
        let source = match data.child(system, index, 2)? {
            Some(s) => s,
            None => return Err(shape(&[b"a list needs a file or (items ...)"])),
        };
        if source.kind == Kind::List {
            let mut at = data.get(system, source.first)?.next;
            while at != NO_NODE {
                let v = data.get(system, at)?;
                let mut t = [0u8; ITEM];
                match data.text(system, &v, &mut t)? {
                    Some(l) => self.crossed(
                        system,
                        &kind[..kl],
                        &t[..l],
                        &cross,
                        &cross_lengths,
                        cross_count,
                    )?,
                    None => return Err(shape(&[b"list items are names or strings"])),
                }
                at = v.next;
            }
            return Ok(());
        }
        let mut path = [0u8; PATH];
        let pl = Generator::word(system, data, index, 2, &mut path)?;
        let mut head = [0u8; 32];
        let hl = Generator::word(system, data, index, 3, &mut head)?;
        let element = match data.child(system, index, 4)? {
            Some(n) if n.kind == Kind::Integer => n.value as u32,
            _ => 1,
        };
        let mut file = self.open(system, &path[..pl])?;
        let result = self.list_rows(
            system,
            &mut file,
            &kind[..kl],
            &head[..hl],
            element,
            &cross,
            &cross_lengths,
            cross_count,
        );
        file.close(system);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn list_rows(
        &mut self,
        system: &mut System,
        data: &mut Data,
        kind: &[u8],
        head: &[u8],
        element: u32,
        cross: &[[u8; 32]; CROSS],
        cross_lengths: &[usize; CROSS],
        cross_count: usize,
    ) -> Result<(), Problem> {
        while data.next(system)? {
            let mut w = [0u8; 32];
            let h = data.head(system, 0, &mut w)?;
            if &w[..h] != head {
                continue;
            }
            let mut t = [0u8; ITEM];
            let l = Generator::word(system, data, 0, element, &mut t)?;
            self.crossed(system, kind, &t[..l], cross, cross_lengths, cross_count)?;
        }
        Ok(())
    }

    fn crossed(
        &mut self,
        system: &mut System,
        kind: &[u8],
        item: &[u8],
        cross: &[[u8; 32]; CROSS],
        lengths: &[usize; CROSS],
        count: usize,
    ) -> Result<(), Problem> {
        if count == 0 {
            return self.require(system, kind, item);
        }
        let mut i = 0;
        while i < count {
            let mut t = Text::new();
            t.put(item);
            t.put(b"/");
            t.put(&cross[i][..lengths[i]]);
            self.require(system, kind, t.get())?;
            i += 1;
        }
        Ok(())
    }
}

fn hash(bytes: &[u8]) -> u64 {
    let mut h = Hash::new();
    h.add(bytes);
    h.finish()
}

fn excepted(except: &[[u8; 8]], code: &[u8]) -> bool {
    let mut i = 0;
    while i < except.len() {
        if code.len() == 4 && &except[i][..4] == code {
            return true;
        }
        i += 1;
    }
    false
}

fn find<'a>(overrides: &'a [Override], item: &[u8]) -> Option<&'a Override> {
    let mut i = 0;
    while i < overrides.len() {
        if &overrides[i].item[..overrides[i].item_length] == item {
            return Some(&overrides[i]);
        }
        i += 1;
    }
    None
}

fn seen(list: &[[u8; 32]], name: &[u8]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if list[i].len() >= name.len()
            && &list[i][..name.len()] == name
            && (name.len() == 32 || list[i][name.len()] == 0)
        {
            return true;
        }
        i += 1;
    }
    false
}

fn find_operand(operands: &[Operand], name: &[u8]) -> Option<Operand> {
    let mut i = 0;
    while i < operands.len() {
        if &operands[i].name[..operands[i].name_length] == name {
            return Some(operands[i]);
        }
        i += 1;
    }
    None
}

fn attribute(
    system: &mut System,
    data: &mut Data,
    attributes: &mut Attributes,
) -> Result<Option<Attribute>, Problem> {
    match attributes.next(system, &mut data.nodes) {
        Ok(Some(a)) if a.key_length == 0 => {
            let n = data.get(system, a.node)?;
            if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
                let h = data.get(system, n.first)?;
                let mut t = [0u8; 64];
                let l = data.text(system, &h, &mut t)?.unwrap_or(0);
                if l > 1 && t[0] == b':' {
                    return Err(shape(&[
                        b"a table row: attributes are one map, {:key VALUE, ...}, several values a vector",
                    ]));
                }
            }
            Ok(Some(a))
        }
        Ok(a) => Ok(a),
        Err(e) => Err(shape(&[b"a table row: ", e.message().as_bytes()])),
    }
}

fn requires(system: &mut System, data: &mut Data, out: &mut Text) -> Result<(), Problem> {
    let root = data.get(system, 0)?;
    let mut attributes = Attributes::new(root.first);
    while let Some(a) = attribute(system, data, &mut attributes)? {
        if a.key() == b":requires" {
            let mut f = a.first;
            let mut left = a.count;
            while left > 0 {
                let v = data.get(system, f)?;
                let mut t = [0u8; 64];
                if let Some(l) = data.text(system, &v, &mut t)? {
                    out.join(&t[..l], b" ");
                }
                f = v.next;
                left -= 1;
            }
        }
    }
    Ok(())
}

fn integer(node: &Node) -> Result<i64, Problem> {
    if node.kind != Kind::Integer {
        return Err(shape(&[b"expected an integer"]));
    }
    if node.negative {
        Ok(-(node.value as i64))
    } else {
        Ok(node.value as i64)
    }
}

fn integers(
    system: &mut System,
    data: &mut Data,
    a: &Attribute,
    out: &mut [i64],
    what: &[u8],
) -> Result<usize, Problem> {
    let mut n = 0;
    let mut v = a.first;
    while n < a.count as usize {
        let node = data.get(system, v)?;
        if n == out.len() {
            return Err(shape(&[b"too many values in ", what]));
        }
        out[n] = integer(&node)?;
        n += 1;
        v = node.next;
    }
    Ok(n)
}

fn read_operands(
    system: &mut System,
    data: &mut Data,
    operands: &mut [Operand; OPERANDS],
    count: &mut usize,
) -> Result<(), Problem> {
    while data.next(system)? {
        let mut w = [0u8; 32];
        let h = data.head(system, 0, &mut w)?;
        if &w[..h] != b"operand" {
            continue;
        }
        if *count == OPERANDS {
            return Err(shape(&[b"too many operands"]));
        }
        let mut o = Operand {
            name: [0; 32],
            name_length: 0,
            width: 0,
            signed: false,
            scale: 1,
            nots: [0; NOTS],
            not_count: 0,
            range: None,
            values: [0; VALUES],
            value_count: 0,
            part_of: [0; 32],
            part_of_length: 0,
            low: 64,
        };
        o.name_length = Generator::word(system, data, 0, 1, &mut o.name)?;
        let name = o.name;
        let name = &name[..o.name_length];
        let mut at = match data.child(system, 0, 2)? {
            Some(_) => {
                let root = data.get(system, 0)?;
                let first = data.get(system, root.first)?;
                first.next
            }
            None => NO_NODE,
        };
        if at != NO_NODE {
            at = data.get(system, at)?.next;
        }
        let mut attributes = Attributes::new(at);
        while let Some(part) = attribute(system, data, &mut attributes)? {
            let k = part.key;
            let kl = part.key_length;
            if kl == 0 {
                return Err(shape(&[b"operand `", name, b"` has a bad attribute"]));
            }
            let mut numbers = [0i64; VALUES];
            match &k[..kl] {
                b":bits" => {
                    let mut v = part.first;
                    let mut left = part.count;
                    let single = left > 0 && data.get(system, v)?.kind == Kind::Integer;
                    while left > 0 {
                        let field = data.get(system, v)?;
                        let (mut c, count) = if single {
                            (v, left)
                        } else {
                            (field.first, field.children)
                        };
                        if (!single && field.kind != Kind::List) || (count != 2 && count != 4) {
                            return Err(shape(&[
                                b"operand `",
                                name,
                                b"`: :bits takes [HI LO] or [HI LO VHI VLO]",
                            ]));
                        }
                        let mut bits = [0i64; 4];
                        let mut b = 0;
                        while (b as u32) < count {
                            let node = data.get(system, c)?;
                            bits[b] = integer(&node)?;
                            b += 1;
                            c = node.next;
                        }
                        let (hi, lo) = (bits[0], bits[1]);
                        if hi < lo
                            || hi > 63
                            || (b == 4 && (bits[2] - bits[3] != hi - lo || bits[3] < 0))
                        {
                            return Err(shape(&[b"operand `", name, b"`: bad bit range"]));
                        }
                        o.width += (hi - lo + 1) as u32;
                        if b == 4 && (bits[3] as u32) < o.low {
                            o.low = bits[3] as u32;
                        }
                        if single {
                            left = 0;
                        } else {
                            v = field.next;
                            left -= 1;
                        }
                    }
                }
                b":width" => {
                    let n = integers(system, data, &part, &mut numbers[..1], b":width")?;
                    if n != 1 || numbers[0] < 1 || numbers[0] > 63 {
                        return Err(shape(&[b"operand `", name, b"`: :width takes one width"]));
                    }
                    o.width = numbers[0] as u32;
                }
                b":signed" => o.signed = true,
                b":scale" => {
                    let n = integers(system, data, &part, &mut numbers[..1], b":scale")?;
                    if n != 1 || numbers[0] < 1 {
                        return Err(shape(&[
                            b"operand `",
                            name,
                            b"`: :scale takes one positive number",
                        ]));
                    }
                    o.scale = numbers[0];
                }
                b":not" => o.not_count = integers(system, data, &part, &mut o.nots, b":not")?,
                b":values" => {
                    o.value_count = integers(system, data, &part, &mut o.values, b":values")?
                }
                b":range" => {
                    let n = integers(system, data, &part, &mut numbers[..2], b":range")?;
                    if n != 2 || numbers[0] > numbers[1] {
                        return Err(shape(&[b"operand `", name, b"`: :range takes LO HI"]));
                    }
                    o.range = Some((numbers[0], numbers[1]));
                }
                b":part-of" => {
                    let v = data.get(system, part.first)?;
                    o.part_of_length = match data.text(system, &v, &mut o.part_of)? {
                        Some(n) => n,
                        None => {
                            return Err(shape(&[b"operand `", name, b"`: :part-of takes a name"]));
                        }
                    };
                }
                _ => return Err(shape(&[b"unknown operand attribute `", &k[..kl], b"`"])),
            }
        }
        if o.width == 0 && o.part_of_length == 0 {
            return Err(shape(&[
                b"operand `",
                name,
                b"` has neither :bits nor :width",
            ]));
        }
        operands[*count] = o;
        *count += 1;
    }
    let mut i = 0;
    while i < *count {
        let o = operands[i];
        if o.part_of_length > 0
            && find_operand(&operands[..*count], &o.part_of[..o.part_of_length]).is_none()
        {
            return Err(unknown(&[
                b"operand `",
                &o.name[..o.name_length],
                b"` is part of unknown `",
                &o.part_of[..o.part_of_length],
                b"`",
            ]));
        }
        i += 1;
    }
    Ok(())
}
