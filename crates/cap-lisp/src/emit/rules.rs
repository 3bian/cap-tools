// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bad;
pub mod constraint;
pub mod record;
pub mod rule;
pub mod tokens;

use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::lisp::shape::Attributes;
use cap_common::system::system::System;
use cap_common::target::requirement::Requirement;
use cap_common::target::target::Target;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names;
use cap_common::window::store::Store;

pub use crate::emit::rules::bad::Bad;
pub use crate::emit::rules::constraint::Constraint;
pub use crate::emit::rules::record::Record;
pub use crate::emit::rules::rule::Rule;
pub use crate::emit::rules::tokens::Tokens;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::WORD;
use crate::shape::word::Word;

pub const COMBINE: u8 = 2;

pub const CONSTRAINTS: usize = 4;

pub const FILES: [(&[u8], &[u8]); 8] = [
    (
        b"integer.lisp",
        include_bytes!("../../../../tables/select/integer.lisp"),
    ),
    (
        b"control.lisp",
        include_bytes!("../../../../tables/select/control.lisp"),
    ),
    (
        b"float.lisp",
        include_bytes!("../../../../tables/select/float.lisp"),
    ),
    (
        b"wide.lisp",
        include_bytes!("../../../../tables/select/wide.lisp"),
    ),
    (
        b"capability/select.lisp",
        include_bytes!("../../../../tables/capability/select.lisp"),
    ),
    (
        b"vector/integer.lisp",
        include_bytes!("../../../../tables/vector/integer.lisp"),
    ),
    (
        b"vector/float.lisp",
        include_bytes!("../../../../tables/vector/float.lisp"),
    ),
    (
        b"combine/bitmanip.lisp",
        include_bytes!("../../../../tables/combine/bitmanip.lisp"),
    ),
];

pub const IMMEDIATE: u8 = 1;

pub const INTEGER: u8 = 2;

pub const LIST: u8 = 0;

pub const RECORD: usize = 32;

pub const SELECT: u8 = 0;

pub const SHIFT: u8 = 2;

pub const SYMBOL: u8 = 1;

pub const TOKENS: usize = 6;

pub const VECTOR: u8 = 1;

const RULE: usize = 1024;
const SEEN: usize = 2 + WORD + 1;
const W: usize = WORD + 1;

pub struct Rules {
    rules: Store,
    records: Store,
    text: Bytes,
    ops: Names,
    heads: Store,
    seen_names: Names,
    seen: Store,
    directory: [u8; 1024],
    directory_length: usize,
}

impl Rules {
    fn add(&mut self, system: &mut System, mut rule: Rule) -> Result<(), Error> {
        let index = self.rules.length() as u32;
        if rule.usable {
            let directory = self.directory;
            let op = self
                .ops
                .add(system, &directory[..self.directory_length], rule.op.get())
                .map_err(window)?
                .index() as u64;
            while self.heads.length() <= op {
                self.heads
                    .add(system, &u32::MAX.to_le_bytes())
                    .map_err(window)?;
            }
            let mut b = [0u8; 4];
            self.heads.get(system, op, &mut b).map_err(window)?;
            let mut previous = u32::MAX;
            let mut at = u32::from_le_bytes(b);
            while at != u32::MAX {
                let other = self.rule(system, at)?;
                if other.priority < rule.priority {
                    break;
                }
                previous = at;
                at = other.next;
            }
            rule.next = at;
            if previous == u32::MAX {
                self.heads
                    .set(system, op, &index.to_le_bytes())
                    .map_err(window)?;
            } else {
                let mut p = self.rule(system, previous)?;
                p.next = index;
                let mut pb = [0u8; RULE];
                p.write(&mut pb);
                self.rules
                    .set(system, previous as u64, &pb)
                    .map_err(window)?;
            }
        }
        let mut b = [0u8; RULE];
        rule.write(&mut b);
        self.rules.add(system, &b).map_err(window)?;
        Ok(())
    }

    fn bad(file: &'static [u8], parts: &[&[u8]]) -> Option<Bad> {
        let mut b = Bad {
            file,
            message: [0; 128],
            length: 0,
        };
        let mut i = 0;
        while i < parts.len() {
            let mut k = 0;
            while k < parts[i].len() && b.length < 128 {
                b.message[b.length] = parts[i][k];
                b.length += 1;
                k += 1;
            }
            i += 1;
        }
        Some(b)
    }

    pub fn count(&self) -> u64 {
        self.rules.length()
    }

    pub fn finish(&mut self, system: &mut System) {
        self.rules.finish(system);
        self.records.finish(system);
        self.text.finish(system);
        self.ops.finish(system);
        self.heads.finish(system);
        self.seen_names.finish(system);
        self.seen.finish(system);
    }

    pub fn first(&mut self, system: &mut System, op: &[u8]) -> Result<u32, Error> {
        let index = match self.ops.find(system, op).map_err(window)? {
            Some(n) => n.index() as u64,
            None => return Ok(u32::MAX),
        };
        if index >= self.heads.length() {
            return Ok(u32::MAX);
        }
        let mut b = [0u8; 4];
        self.heads.get(system, index, &mut b).map_err(window)?;
        Ok(u32::from_le_bytes(b))
    }

    fn mentions(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        word: &[u8],
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            return nodes.is(system, &node, word);
        }
        let mut at = node.first;
        while at != NO_NODE {
            if Rules::mentions(system, nodes, at, word)? {
                return Ok(true);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn negates(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, node.first)?;
        if nodes.is(system, &head, b"not")? {
            return Ok(true);
        }
        if nodes.is(system, &head, b"version")? {
            return Ok(false);
        }
        let mut at = head.next;
        while at != NO_NODE {
            if Rules::negates(system, nodes, at)? {
                return Ok(true);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Rules, Error> {
        let mut r = Rules {
            rules: Store::new(system, directory, RULE, 2).map_err(window)?,
            records: Store::new(system, directory, RECORD, 2).map_err(window)?,
            text: Bytes::new(system, directory, 2).map_err(window)?,
            ops: Names::new(system, directory, 2).map_err(window)?,
            heads: Store::new(system, directory, 4, 2).map_err(window)?,
            seen_names: Names::new(system, directory, 2).map_err(window)?,
            seen: Store::new(system, directory, SEEN, 2).map_err(window)?,
            directory: [0; 1024],
            directory_length: 0,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        r.directory[..n].copy_from_slice(&directory[..n]);
        r.directory_length = n;
        Ok(r)
    }

    fn note(
        &mut self,
        system: &mut System,
        kind: u8,
        op: &Word,
        fallback: bool,
    ) -> Result<(), Error> {
        let directory = self.directory;
        let index = self
            .seen_names
            .add(system, &directory[..self.directory_length], op.get())
            .map_err(window)?
            .index() as u64;
        let mut b = [0u8; SEEN];
        if index < self.seen.length() {
            self.seen.get(system, index, &mut b).map_err(window)?;
            if fallback {
                b[1] = 1;
                self.seen.set(system, index, &b).map_err(window)?;
            }
            return Ok(());
        }
        b[0] = kind;
        b[1] = fallback as u8;
        put_word(&mut b, 2, op);
        self.seen.add(system, &b).map_err(window)?;
        Ok(())
    }

    pub fn read(
        &mut self,
        system: &mut System,
        directory: &[u8],
        target: &Target,
    ) -> Result<Option<Bad>, Error> {
        self.read_sources(system, directory, &FILES, target)
    }

    fn read_file(
        &mut self,
        system: &mut System,
        reader: &mut cap_common::lisp::reader::Reader,
        nodes: &mut Nodes,
        target: &Target,
        file: u8,
        file_name: &'static [u8],
    ) -> Result<Option<Bad>, Error> {
        while reader.run(system, nodes)? {
            let root = nodes.get(system, 0)?;
            if root.kind != Kind::List || root.first == NO_NODE {
                continue;
            }
            let head = nodes.get(system, root.first)?;
            let kind = if nodes.is(system, &head, b"select-rule")? {
                SELECT
            } else if nodes.is(system, &head, b"vector-row")? {
                VECTOR
            } else if nodes.is(system, &head, b"combine-rule")? {
                COMBINE
            } else {
                continue;
            };
            if head.next == NO_NODE {
                return Ok(Rules::bad(file_name, &[b"a rule needs a name"]));
            }
            let name = nodes.get(system, head.next)?;
            let mut t = [0u8; NAME_BYTES];
            let nl = short(nodes.text(system, &name, &mut t)?);
            let mut rule = Rule::new();
            rule.file = file;
            rule.kind = kind;
            rule.name = match Word::new(&t[..nl]) {
                Some(w) => w,
                None => return Ok(Rules::bad(file_name, &[b"a rule name is at most 32 bytes"])),
            };
            let n = rule.name;
            let mut saw_match = false;
            let mut fallback = false;
            let mut attributes = Attributes::new(name.next);
            while let Some(attribute) = attributes.next(system, nodes)? {
                if attribute.key_length == 0 {
                    return Ok(Rules::bad(
                        file_name,
                        &[
                            b"rule ",
                            n.get(),
                            b": each part is :key VALUE in a {...} map",
                        ],
                    ));
                }
                let k = attribute.key;
                let kl = attribute.key_length;
                let value = attribute.first;
                let count = attribute.count;
                if count == 0 && &k[..kl] != b":dead" {
                    return Ok(Rules::bad(
                        file_name,
                        &[b"rule ", n.get(), b": ", &k[..kl], b" needs a value"],
                    ));
                }
                match (kind, &k[..kl]) {
                    (_, b":priority") => {
                        let v = nodes.get(system, value)?;
                        if v.kind != Kind::Integer {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": :priority is a number"],
                            ));
                        }
                        rule.priority = if v.negative {
                            -(v.value as i32)
                        } else {
                            v.value as i32
                        };
                    }
                    (_, b":requires") => {
                        if Rules::negates(system, nodes, value)? {
                            return Ok(Rules::bad(
                                file_name,
                                &[
                                    b"rule ",
                                    n.get(),
                                    b": a rule may not require a feature's absence",
                                ],
                            ));
                        }
                        rule.requires = true;
                        match Requirement::holds(system, nodes, value, target)? {
                            Some(b) => rule.usable = rule.usable && b,
                            None => {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": :requires is not a requirement"],
                                ));
                            }
                        }
                    }
                    (SELECT, b":match") => {
                        let p = nodes.get(system, value)?;
                        if p.kind != Kind::List || p.first == NO_NODE {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": :match is (OPERATION ...)"],
                            ));
                        }
                        let op = nodes.get(system, p.first)?;
                        let mut o = [0u8; NAME_BYTES];
                        let ol = short(nodes.text(system, &op, &mut o)?);
                        rule.op = match Word::new(&o[..ol]) {
                            Some(w) => w,
                            None => {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": bad operation"],
                                ));
                            }
                        };
                        rule.pattern = self.records.length();
                        self.store(system, nodes, value)?;
                        saw_match = true;
                    }
                    (COMBINE, b":match") => {
                        let p = nodes.get(system, value)?;
                        if p.kind != Kind::List || p.first == NO_NODE {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": :match is (INSTRUCTION ...)..."],
                            ));
                        }
                        let op = nodes.get(system, p.first)?;
                        let mut o = [0u8; NAME_BYTES];
                        let ol = short(nodes.text(system, &op, &mut o)?);
                        let mut chained = [0u8; NAME_BYTES];
                        chained[..8].copy_from_slice(b"combine/");
                        let cl = (8 + ol).min(NAME_BYTES);
                        chained[8..cl].copy_from_slice(&o[..cl - 8]);
                        rule.op = match Word::new(&chained[..cl]) {
                            Some(w) => w,
                            None => {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": bad instruction"],
                                ));
                            }
                        };
                        rule.pattern = self.records.length();
                        let mut s = value;
                        let mut left = count;
                        while left > 0 {
                            left -= 1;
                            if rule.pattern_count == 127 {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": too many instructions"],
                                ));
                            }
                            self.store(system, nodes, s)?;
                            rule.pattern_count += 1;
                            s = nodes.get(system, s)?.next;
                        }
                        saw_match = true;
                    }
                    (VECTOR, b":key") => {
                        let mut joined = [0u8; NAME_BYTES];
                        let mut jl = 0;
                        let mut tokens = Tokens::new();
                        let mut s = value;
                        let mut left = count;
                        let mut count = 0;
                        while left > 0 {
                            left -= 1;
                            let tn = nodes.get(system, s)?;
                            let mut tt = [0u8; NAME_BYTES];
                            let tl = short(nodes.text(system, &tn, &mut tt)?);
                            if count > 0 && jl < 64 {
                                joined[jl] = b'/';
                                jl += 1;
                            }
                            let take = tl.min(64 - jl);
                            joined[jl..jl + take].copy_from_slice(&tt[..take]);
                            jl += take;
                            tokens.add(&tt[..tl]);
                            count += 1;
                            s = tn.next;
                        }
                        let mask = tokens.words[3].get();
                        if count != 4 || (mask != b"masked" && mask != b"unmasked") {
                            return Ok(Rules::bad(
                                file_name,
                                &[
                                    b"rule ",
                                    n.get(),
                                    b": :key is [OPERATION ELEMENT SHAPE masked|unmasked]",
                                ],
                            ));
                        }
                        rule.op = match Word::new(&joined[..jl]) {
                            Some(w) => w,
                            None => {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": a key is at most 32 bytes joined"],
                                ));
                            }
                        };
                        rule.types = tokens;
                        saw_match = true;
                    }
                    (VECTOR, b":vtype") => {
                        rule.pattern = self.records.length();
                        let v = nodes.get(system, attribute.node)?;
                        if !shape::is_map(&v) {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": :vtype is {:sew N, :lmul L}"],
                            ));
                        }
                        self.store_vtype(system, nodes, attribute.node)?;
                    }
                    (COMBINE, b":dead") => {
                        let mut s = value;
                        let mut left = count;
                        while left > 0 {
                            left -= 1;
                            let tn = nodes.get(system, s)?;
                            let mut tt = [0u8; NAME_BYTES];
                            let tl = short(nodes.text(system, &tn, &mut tt)?);
                            if !rule.any.add(&tt[..tl]) {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": at most 6 dead variables"],
                                ));
                            }
                            s = tn.next;
                        }
                    }
                    (_, b":emit") => {
                        if Rules::mentions(system, nodes, attribute.node, b"vsetvli")? {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": vsetvli comes from :vtype, not :emit"],
                            ));
                        }
                        let first = nodes.get(system, value)?;
                        if first.kind == Kind::List && first.first != NO_NODE {
                            let h = nodes.get(system, first.first)?;
                            fallback = nodes.is(system, &h, b"scalar-loop")? && count == 1;
                        }
                        rule.steps = self.records.length();
                        let mut s = value;
                        let mut left = count;
                        while left > 0 {
                            left -= 1;
                            self.store(system, nodes, s)?;
                            rule.step_count += 1;
                            s = nodes.get(system, s)?.next;
                        }
                    }
                    (SELECT, b":type") | (SELECT, b":type-any") | (SELECT, b":result") => {
                        let mut tokens = Tokens::new();
                        let mut s = value;
                        let mut left = count;
                        while left > 0 {
                            left -= 1;
                            let tn = nodes.get(system, s)?;
                            let mut tt = [0u8; NAME_BYTES];
                            let tl = short(nodes.text(system, &tn, &mut tt)?);
                            if !tokens.add(&tt[..tl]) {
                                return Ok(Rules::bad(
                                    file_name,
                                    &[b"rule ", n.get(), b": at most 6 tokens"],
                                ));
                            }
                            s = tn.next;
                        }
                        match &k[..kl] {
                            b":type" => rule.types = tokens,
                            b":type-any" => rule.any = tokens,
                            _ => rule.results = tokens,
                        }
                    }
                    (SELECT, b":immediate") | (SELECT, b":shift") => {
                        if rule.constraint_count == CONSTRAINTS {
                            return Ok(Rules::bad(
                                file_name,
                                &[b"rule ", n.get(), b": at most 4 constraints"],
                            ));
                        }
                        let v = nodes.get(system, value)?;
                        let mut vt = [0u8; NAME_BYTES];
                        let vl = short(nodes.text(system, &v, &mut vt)?);
                        let bits = if count > 1 {
                            nodes.get(system, v.next)?.value as u32
                        } else {
                            0
                        };
                        let variable = match Word::new(&vt[..vl]) {
                            Some(w) => w,
                            None => Word::empty(),
                        };
                        rule.constraints[rule.constraint_count] = Constraint {
                            variable,
                            kind: if &k[..kl] == b":shift" {
                                SHIFT
                            } else {
                                IMMEDIATE
                            },
                            bits,
                        };
                        rule.constraint_count += 1;
                    }
                    _ => {
                        return Ok(Rules::bad(
                            file_name,
                            &[b"rule ", n.get(), b": unknown part ", &k[..kl]],
                        ));
                    }
                }
            }
            if !saw_match || rule.step_count == 0 {
                let need: &[u8] = match kind {
                    VECTOR => b" needs :key and :emit",
                    _ => b" needs :match and :emit",
                };
                return Ok(Rules::bad(file_name, &[b"rule ", n.get(), need]));
            }
            let based = match kind {
                SELECT => !rule.requires,
                VECTOR => !rule.requires && fallback,
                _ => true,
            };
            let op = rule.op;
            self.note(system, kind, &op, based)?;
            self.add(system, rule)?;
        }
        Ok(None)
    }

    pub fn read_sources(
        &mut self,
        system: &mut System,
        directory: &[u8],
        files: &[(&'static [u8], &[u8])],
        target: &Target,
    ) -> Result<Option<Bad>, Error> {
        let mut f = 0;
        while f < files.len() {
            let mut reader = Builtin::open(system, directory, files[f].1)?;
            let mut nodes = Nodes::new(system, directory, 2)?;
            let result =
                self.read_file(system, &mut reader, &mut nodes, target, f as u8, files[f].0);
            nodes.finish(system);
            reader.input.finish();
            system.close(reader.input.source());
            if let Some(bad) = result? {
                return Ok(Some(bad));
            }
            f += 1;
        }
        self.validate(system)
    }

    pub fn record(&mut self, system: &mut System, index: u64) -> Result<Record, Error> {
        let mut b = [0u8; RECORD];
        self.records.get(system, index, &mut b).map_err(window)?;
        Ok(Record::read(&b))
    }

    pub fn rule(&mut self, system: &mut System, index: u32) -> Result<Rule, Error> {
        let mut b = [0u8; RULE];
        self.rules
            .get(system, index as u64, &mut b)
            .map_err(window)?;
        Ok(Rule::read(&b))
    }

    fn store(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let at = self.records.length();
        let mut r = Record {
            kind: match node.kind {
                Kind::List => LIST,
                Kind::Integer => INTEGER,
                _ => SYMBOL,
            },
            negative: node.negative,
            children: node.children,
            size: 1,
            text: 0,
            text_length: 0,
            value: node.value as u64,
        };
        if node.kind != Kind::List {
            let mut t = [0u8; NAME_BYTES];
            let n = short(nodes.text(system, &node, &mut t)?);
            r.text = self.text.add(system, &t[..n]).map_err(window)?;
            r.text_length = n as u32;
        }
        let mut b = [0u8; RECORD];
        r.write(&mut b);
        self.records.add(system, &b).map_err(window)?;
        let mut size = 1;
        let mut child = node.first;
        while child != NO_NODE {
            size += self.store(system, nodes, child)?;
            child = nodes.get(system, child)?.next;
        }
        r.size = size;
        r.write(&mut b);
        self.records.set(system, at, &b).map_err(window)?;
        Ok(size)
    }

    fn store_vtype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<(), Error> {
        let m = nodes.get(system, map)?;
        let pairs = m.children / 2;
        let root = Record {
            kind: LIST,
            negative: false,
            children: 1 + pairs,
            size: 2 + 3 * pairs,
            text: 0,
            text_length: 0,
            value: 0,
        };
        let mut b = [0u8; RECORD];
        root.write(&mut b);
        self.records.add(system, &b).map_err(window)?;
        let head = Record {
            kind: SYMBOL,
            negative: false,
            children: 0,
            size: 1,
            text: self.text.add(system, b":vtype").map_err(window)?,
            text_length: 6,
            value: 0,
        };
        head.write(&mut b);
        self.records.add(system, &b).map_err(window)?;
        let mut at = m.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            if key.next == NO_NODE {
                break;
            }
            let pair = Record {
                kind: LIST,
                negative: false,
                children: 2,
                size: 3,
                text: 0,
                text_length: 0,
                value: 0,
            };
            pair.write(&mut b);
            self.records.add(system, &b).map_err(window)?;
            self.store(system, nodes, at)?;
            self.store(system, nodes, key.next)?;
            at = nodes.get(system, key.next)?.next;
        }
        Ok(())
    }

    pub fn text(
        &mut self,
        system: &mut System,
        r: &Record,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let n = if r.text_length as usize > out.len() {
            out.len()
        } else {
            r.text_length as usize
        };
        self.text
            .copy(system, r.text, &mut out[..n])
            .map_err(window)
    }

    fn validate(&mut self, system: &mut System) -> Result<Option<Bad>, Error> {
        let mut i = 0;
        while i < self.seen.length() {
            let mut b = [0u8; SEEN];
            self.seen.get(system, i, &mut b).map_err(window)?;
            let name = read_word(&b, 2);
            if b[1] == 0 {
                if b[0] == SELECT {
                    return Ok(Rules::bad(
                        b"",
                        &[b"operation ", name.get(), b" has no rule without :requires"],
                    ));
                }
                if b[0] == VECTOR {
                    return Ok(Rules::bad(
                        b"",
                        &[
                            b"vector key ",
                            name.get(),
                            b" has no scalar-loop row without :requires",
                        ],
                    ));
                }
            }
            i += 1;
        }
        Ok(None)
    }
}

fn put_word(b: &mut [u8], at: usize, w: &Word) {
    let t = w.get();
    b[at] = t.len() as u8;
    b[at + 1..at + 1 + t.len()].copy_from_slice(t);
}

fn read_word(b: &[u8], at: usize) -> Word {
    let n = b[at] as usize;
    match Word::new(&b[at + 1..at + 1 + n]) {
        Some(w) => w,
        None => Word::empty(),
    }
}

fn short(n: usize) -> usize {
    if n > NAME_BYTES { NAME_BYTES } else { n }
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
