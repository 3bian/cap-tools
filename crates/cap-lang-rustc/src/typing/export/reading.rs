// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader;
use cap_common::text::text_buf::TextBuf;
use cap_common::text::words;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::typing::{NAME, Typing, first_dot, nodes_error};
use crate::tys::{UNKNOWN, put};

use super::{ITEMS, Placing};

impl Typing {
    pub(super) fn collect_regions(
        &mut self,
        index: u32,
        w: &mut TextBuf,
        known: &[u8],
    ) -> Result<(), Problem> {
        if index == NO_NODE {
            return Ok(());
        }
        let n = self.node(index)?;
        if n.kind != Kind::List {
            return Ok(());
        }
        let mut stream = FormStream::from_first(n.first);
        while let Some(at) = self.stream_next(&mut stream)? {
            if self.is(at, b":region")? {
                let r = match self.stream_next(&mut stream)? {
                    Some(v) => v,
                    None => break,
                };
                let mut t = [0u8; NAME];
                let l = self.word(r, &mut t)?;
                let mut tick = [0u8; NAME + 1];
                tick[0] = b'\'';
                tick[1..1 + l].copy_from_slice(&t[..l]);
                let tick = &tick[..1 + l];
                let had = contains_word(w.as_slice(), tick) || contains_word(known, tick);
                if &t[..l] != b"static" && !had {
                    if !w.is_empty() {
                        put(w, b", ");
                    }
                    put(w, tick);
                }
            } else {
                self.collect_regions(at, w, known)?;
            }
        }
        Ok(())
    }

    pub fn export_first(
        &mut self,
        reader: &mut Reader,
        placing: &mut Placing,
    ) -> Result<(), Problem> {
        self.exporting = true;
        loop {
            match reader.run(&mut self.system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                Err(e) => return Err(nodes_error(e)),
            }
            let start = self.node(0)?.start;
            let mut h = [0u8; NAME];
            let hl = self.head(0, &mut h)?;
            let name_node = self.child(0, 1)?;
            let mut name = [0u8; NAME];
            let nl = self.word(name_node, &mut name)?;
            if &h[..hl] != b"import"
                && &h[..hl] != b"reexport"
                && &h[..hl] != b"ns"
                && &h[..hl] != b"impl"
                && nl > 0
            {
                if name[0].is_ascii_lowercase()
                    && let Some(d) = first_dot(&name[..nl])
                {
                    let key = self.key(b"M/", &name[..d]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Value, 0, 0)?;
                } else if first_dot(&name[..nl]).is_none() {
                    let key = self.key(b"S/", &name[..nl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Value, 0, 0)?;
                }
            }
            if &h[..hl] == b"import" {
                self.mark_aliases(name_node)?;
            }
            match self.places.note(&mut self.system, &mut self.nodes, 0) {
                Ok(true) => {}
                Ok(false) => return Err(Problem::Full),
                Err(e) => return Err(nodes_error(e)),
            }
            let generic_function = &h[..hl] == b"template" && {
                let last = self.node(0)?.last;
                let mut lh = [0u8; NAME];
                let ll = self.head(last, &mut lh)?;
                &lh[..ll] == b"defn"
            };
            let numbered = &h[..hl] == b"defn"
                || &h[..hl] == b"defglobal"
                || &h[..hl] == b"impl"
                || &h[..hl] == b"defmacro-rules"
                || &h[..hl] == b"macro-item"
                || generic_function;
            match &h[..hl] {
                _ if numbered => {
                    if placing.count == ITEMS {
                        return Err(Problem::Full);
                    }
                    placing.places[placing.count] = start;
                    placing.ids[placing.count] = self.node(0)?.id;
                    let last = self.node(0)?.last;
                    let mut lh = [0u8; NAME];
                    let ll = self.head(last, &mut lh)?;
                    let included = &h[..hl] == b"defglobal" && &lh[..ll] == b"include-bytes";
                    placing.statics[placing.count] = &h[..hl] == b"defglobal";
                    if &h[..hl] != b"impl"
                        && &h[..hl] != b"defmacro-rules"
                        && &h[..hl] != b"macro-item"
                    {
                        let key = self.key(b"f/", &name[..nl]);
                        self.scope.define(
                            &mut self.system,
                            &key.0[..key.1],
                            Item::Function,
                            placing.count as u32,
                            if included { 1 } else { 0 },
                        )?;
                    }
                    placing.count += 1;
                }
                b"record" => {
                    let fields = self.last_vector(0)?;
                    let kind = self.field_kind(fields)?;
                    let regions = self.regions_of(fields)?;
                    let key = self.key(b"r/", &name[..nl]);
                    self.scope.define(
                        &mut self.system,
                        &key.0[..key.1],
                        Item::Record,
                        regions,
                        kind,
                    )?;
                    let key = self.key(b"t/", &name[..nl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Record, 0, 0)?;
                    let map = self.child(0, 2)?;
                    let d = self.map_value(map, b":destructor")?;
                    if d != NO_NODE {
                        let mut f = [0u8; NAME];
                        let fl = self.word(d, &mut f)?;
                        let key = self.key(b"E/", &f[..fl]);
                        self.scope.define(
                            &mut self.system,
                            &key.0[..key.1],
                            Item::Function,
                            0,
                            0,
                        )?;
                    }
                }
                b"variant" => {
                    let owner = self.tys.intern(&mut self.system, &name[..nl])?;
                    let cases = self.last_vector(0)?;
                    if let Some(mut stream) = self.enter_stream(cases)? {
                        while let Some((at, fields)) = self.stream_pair(&mut stream)? {
                            let mut c = [0u8; NAME];
                            let cl = self.word(at, &mut c)?;
                            let kind = self.field_kind(fields)?;
                            let key = self.key(b"c/", &c[..cl]);
                            let before = self.scope.item(&mut self.system, &key.0[..key.1])?;
                            let kind = if before.item == Item::Variant {
                                3
                            } else {
                                kind
                            };
                            self.scope.define(
                                &mut self.system,
                                &key.0[..key.1],
                                Item::Variant,
                                owner,
                                kind,
                            )?;
                        }
                    }
                    let key = self.key(b"t/", &name[..nl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Variant, 0, 0)?;
                }
                b"enum" | b"deftype" | b"union" | b"trait" => {
                    let key = self.key(b"t/", &name[..nl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Enum, 0, 0)?;
                }
                _ => {}
            }
        }
    }

    pub fn export_second(
        &mut self,
        reader: &mut Reader,
        jump: &mut Reader,
        placing: &mut Placing,
    ) -> Result<(), Problem> {
        self.exporting = true;
        loop {
            match reader.run(&mut self.system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => return Err(nodes_error(e)),
            }
            let mut h = [0u8; NAME];
            let hl = self.head(0, &mut h)?;
            let name_node = self.child(0, 1)?;
            let mut name = [0u8; NAME];
            let nl = self.word(name_node, &mut name)?;
            match &h[..hl] {
                b"loc" => {}
                b"declare" => {
                    let key = self.key(b"f/", &name[..nl]);
                    let e = self.scope.item(&mut self.system, &key.0[..key.1])?;
                    if e.item == Item::Function {
                        let last = e.ty as usize;
                        let mut k = 0;
                        while k < placing.count && (k <= last || placing.statics[k]) {
                            if !placing.done[k] {
                                placing.done[k] = true;
                                self.at = placing.places[k];
                                self.jump_to(jump, placing.places[k].offset, placing.ids[k])?;
                                self.export_item(placing)?;
                            }
                            k += 1;
                        }
                    }
                }
                b"impl" | b"defmacro-rules" | b"macro-item" => {
                    let id = self.node(0)?.id;
                    let mut k = 0;
                    while k < placing.count && placing.ids[k] != id {
                        k += 1;
                    }
                    if k < placing.count {
                        if !placing.done[k] {
                            placing.done[k] = true;
                            self.at = placing.places[k];
                            self.export_item(placing)?;
                        }
                    } else {
                        self.at = self.node(0)?.start;
                        self.export_item(placing)?;
                    }
                }
                b"defn" | b"defglobal" | b"template" => {
                    let key = self.key(b"f/", &name[..nl]);
                    let e = self.scope.item(&mut self.system, &key.0[..key.1])?;
                    let k = e.ty as usize;
                    if &h[..hl] == b"template" && e.item != Item::Function {
                        self.at = self.node(0)?.start;
                        self.export_item(placing)?;
                    } else if e.item == Item::Function && k < ITEMS && !placing.done[k] {
                        placing.done[k] = true;
                        self.at = placing.places[k];
                        self.export_item(placing)?;
                    }
                }
                _ => {
                    self.at = self.node(0)?.start;
                    self.export_item(placing)?
                }
            }
            self.out.flush(&mut self.system, true)?;
        }
        self.close_blocks(placing)?;
        self.write(b"\n")?;
        self.out.flush(&mut self.system, true)
    }

    pub(super) fn field_kind(&mut self, fields: u32) -> Result<u32, Problem> {
        if fields == NO_NODE {
            return Ok(0);
        }
        let first = self.node(fields)?.first;
        if first == NO_NODE {
            return Ok(0);
        }
        let mut w = [0u8; NAME];
        let l = self.word(first, &mut w)?;
        Ok(if l >= 1 && w[0].is_ascii_digit() {
            1
        } else {
            2
        })
    }

    fn jump_to(&mut self, jump: &mut Reader, offset: u64, id: u64) -> Result<(), Problem> {
        jump.position = Position {
            offset,
            line: 1,
            column: 1,
        };
        jump.input.replay(offset);
        jump.number_from(id);
        match jump.run(&mut self.system, &mut self.nodes) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Problem::Unread),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub(crate) fn key(&self, prefix: &[u8], name: &[u8]) -> ([u8; NAME + 4], usize) {
        let mut k = [0u8; NAME + 4];
        let n = if name.len() > NAME { NAME } else { name.len() };
        k[..prefix.len()].copy_from_slice(prefix);
        k[prefix.len()..prefix.len() + n].copy_from_slice(&name[..n]);
        (k, prefix.len() + n)
    }

    pub(super) fn last_vector(&mut self, form: u32) -> Result<u32, Problem> {
        let mut found = NO_NODE;
        if let Some(mut stream) = self.enter_stream(form)? {
            while let Some(at) = self.stream_next(&mut stream)? {
                let n = self.node(at)?;
                if n.kind == Kind::List && n.bracket == Bracket::Square {
                    found = at;
                }
            }
        }
        Ok(found)
    }

    pub(super) fn region_pairs(&mut self, at: u32) -> Result<bool, Problem> {
        if at == NO_NODE {
            return Ok(false);
        }
        let mut stream = FormStream::from_first(at);
        while !stream.is_empty() {
            let (k, v) = match self.stream_pair(&mut stream)? {
                Some(pair) => pair,
                None => return Ok(false),
            };
            if self.node(v)?.kind != Kind::Symbol
                || !(self.is(k, b":region")? || self.is(k, b":from")?)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn regions_of(&mut self, fields: u32) -> Result<u32, Problem> {
        let mut text = [0u8; NAME];
        let mut w = TextBuf::new(&mut text);
        self.collect_regions(fields, &mut w, &[])?;
        let l = w.len();
        if l == 0 {
            return Ok(UNKNOWN);
        }
        self.tys.intern(&mut self.system, &text[..l])
    }
}

fn contains_word(list: &[u8], word: &[u8]) -> bool {
    let mut i = 0;
    let mut start = 0;
    while i <= list.len() {
        if i == list.len() || list[i] == b',' {
            if words::trim(&list[start..i]) == word {
                return true;
            }
            start = i + 1;
        }
        i += 1;
    }
    false
}
