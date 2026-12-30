// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::text::words::one_of;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{Ty, UNKNOWN};

use super::{NAME, Typing, line_of, nodes_error};

const CRATE_VISIBLE: [&[u8]; 8] = [
    b"declare",
    b"defn",
    b"defconst",
    b"defglobal",
    b"record",
    b"union",
    b"variant",
    b"enum",
];

const INTERFACE: [&[u8]; 12] = [
    b"defglobal",
    b"ns",
    b"declare",
    b"extern",
    b"union",
    b"record",
    b"variant",
    b"enum",
    b"deftype",
    b"defconst",
    b"trait",
    b"defmacro-rules",
];

const ORDERED: [&[u8]; 9] = [
    b"defconst",
    b"declare",
    b"defn",
    b"defglobal",
    b"record",
    b"union",
    b"variant",
    b"enum",
    b"deftype",
];

impl Typing {
    pub fn contracts(&mut self, directory: &[u8], bytes: &[u8]) -> Result<(), Problem> {
        let mut reader =
            match cap_common::lisp::builtin::Builtin::open(&mut self.system, directory, bytes) {
                Ok(r) => r,
                Err(e) => return Err(nodes_error(e)),
            };
        self.origin = UNKNOWN;
        self.own = false;
        let result = self.gather_all(&mut reader);
        reader.input.finish();
        self.system.close(reader.input.source());
        result
    }

    pub fn contracts_file(&mut self, path: &[u8], pages: u32) -> Result<bool, Problem> {
        let file = match self.system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };
        let input = match cap_common::window::input::Input::new(&mut self.system, file, None, pages)
        {
            Ok(i) => i,
            Err(_) => return Ok(false),
        };
        let mut scan = Reader::new(input, 0, cap_common::lisp::limits::Limits::new());
        self.contract_index += 1;
        self.scanning = true;
        let scanned = self.gather_all(&mut scan);
        self.scanning = false;
        scan.input.finish();
        self.system.close(file);
        scanned?;
        let file = match self.system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };
        let input = match cap_common::window::input::Input::new(&mut self.system, file, None, pages)
        {
            Ok(i) => i,
            Err(_) => return Ok(false),
        };
        let mut reader = Reader::new(input, 0, cap_common::lisp::limits::Limits::new());
        self.contract_pages = pages;
        let at = self.contract_paths_length;
        if !self.refixing && at + path.len() < self.contract_paths.len() {
            self.contract_paths[at..at + path.len()].copy_from_slice(path);
            self.contract_paths[at + path.len()] = b'\n';
            self.contract_paths_length = at + path.len() + 1;
        }
        self.origin = UNKNOWN;
        self.in_contract = true;
        let result = self.gather_all(&mut reader);
        self.in_contract = false;
        reader.input.finish();
        self.system.close(file);
        match result {
            Ok(()) => Ok(true),
            Err(p) => Err(p),
        }
    }

    fn crate_visible(&mut self, mark: u64) -> Result<(), Problem> {
        let key: &[u8] = b":private true";
        let found = {
            let text = self.out.since(mark);
            let mut i = 0;
            let mut spaces = 0;
            if text.starts_with(b"(def ^{") {
                i = 6;
                spaces = 2;
            }
            while i < text.len() && spaces < 2 {
                if text[i] == b' ' {
                    spaces += 1;
                }
                i += 1;
            }
            let mut found = None;
            if spaces == 2 && i < text.len() && text[i] == b'{' {
                let end = match cap_common::text::words::find(&text[i..], b"}") {
                    Some(e) => i + e,
                    None => text.len(),
                };
                if let Some(j) = cap_common::text::words::find(&text[i..end], key) {
                    found = Some((i + j) as u64);
                }
            }
            found
        };
        match found {
            Some(at) => {
                self.out.remove(mark + at, key.len());
                self.out.insert(mark + at, b":rust/pub :crate")
            }
            None => Ok(()),
        }
    }

    pub fn first(&mut self, reader: &mut Reader) -> Result<(), Problem> {
        self.origin = UNKNOWN;
        self.own = true;
        self.unit = UNKNOWN;
        self.const_resolved = false;
        self.const_unresolved = false;
        let r = self.gather_all(reader);
        self.own = false;
        r?;
        self.refix_contracts()
    }

    pub fn first_constants(&mut self, reader: &mut Reader) -> Result<bool, Problem> {
        self.origin = UNKNOWN;
        self.own = true;
        self.const_resolved = false;
        self.const_unresolved = false;
        let mut h = [0u8; NAME];
        loop {
            match reader.run(&mut self.system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => {
                    self.own = false;
                    return Ok(self.const_resolved);
                }
                Err(e) => {
                    self.own = false;
                    return Err(nodes_error(e));
                }
            }
            let hl = match self.head(0, &mut h) {
                Ok(l) => l,
                Err(p) => {
                    self.own = false;
                    return Err(p);
                }
            };
            if &h[..hl] == b"defconst"
                && let Err(p) = self.gather(0)
            {
                self.own = false;
                return Err(p);
            }
        }
    }

    fn gather_all(&mut self, reader: &mut Reader) -> Result<(), Problem> {
        loop {
            match reader.run(&mut self.system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                Err(e) => return Err(nodes_error(e)),
            }
            self.gather(0)?;
        }
    }

    fn hold_interface_at(&mut self, text: &[u8], at: usize) -> Result<(), Problem> {
        let l = self.iface_hold_length;
        if l + text.len() > self.iface_hold.len() {
            self.release_interface()?;
            return self.write_interface(text);
        }
        let at = at.min(l);
        if at < l {
            let mut i = l;
            while i > at {
                self.iface_hold[i - 1 + text.len()] = self.iface_hold[i - 1];
                i -= 1;
            }
        }
        self.iface_hold[at..at + text.len()].copy_from_slice(text);
        self.iface_hold_length = l + text.len();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn order_constant(
        &mut self,
        mark: u64,
        defines: bool,
        constant: bool,
        declare: bool,
        waiting: &mut Option<u64>,
        waiting_front: &mut u64,
        waiting_declare: &mut bool,
        waits: &mut [u8; 4096],
        waits_length: &mut usize,
        front_waits: &mut [u8; 4096],
        front_waits_length: &mut usize,
    ) -> Result<u8, Problem> {
        let name_node = self.child(0, 1)?;
        let mut name = [0u8; NAME];
        let nl = self.word(name_node, &mut name)?;
        let value = self.node(name_node)?.next;
        let held = *waiting;
        let in_front =
            defines && held.is_some() && remove_line(front_waits, front_waits_length, &name[..nl]);
        let removed_main =
            defines && held.is_some() && remove_line(waits, waits_length, &name[..nl]);
        let mut in_main = removed_main
            || (defines
                && !declare
                && !name[..nl].contains(&b'.')
                && held.is_some()
                && *waiting_declare
                && !in_front);
        if in_main && !in_front && self.waits_on_seen(value, constant)? {
            in_main = false;
        }
        let mut moved = 0u8;
        if in_front || in_main {
            self.set_mark(b"W/", &name[..nl])?;
            self.set_mark(b"S/", &name[..nl])?;
            let mut text = [0u8; 32768];
            let l = {
                let t = self.out.since(mark);
                if t.len() <= text.len() {
                    text[..t.len()].copy_from_slice(t);
                    t.len()
                } else {
                    0
                }
            };
            if l > 0 {
                self.out.truncate(mark);
                let mut waits_too =
                    self.unwritten_constants(value, constant, front_waits, front_waits_length)?;
                if constant {
                    waits_too |=
                        self.unwritten_const_fns(&text[..l], front_waits, front_waits_length)?;
                }
                if in_front {
                    self.out.insert(*waiting_front, &text[..l])?;
                    if !waits_too {
                        *waiting_front += l as u64;
                        moved = 2;
                    } else {
                        moved = 3;
                    }
                    if let Some(w) = *waiting {
                        *waiting = Some(w + l as u64);
                    }
                } else if let Some(w) = *waiting {
                    self.out.insert(w, &text[..l])?;
                    let next_w = w + l as u64;
                    *waiting = Some(next_w);
                    if !waits_too && *front_waits_length == 0 {
                        *waiting_front = next_w;
                        moved = 4;
                    } else {
                        moved = 1;
                    }
                }
            }
        } else {
            let before = *waits_length;
            let mut waits_too = self.unwritten_constants(value, constant, waits, waits_length)?;
            if constant {
                let mut text = [0u8; 32768];
                let l = {
                    let t = self.out.since(mark);
                    if t.len() <= text.len() {
                        text[..t.len()].copy_from_slice(t);
                        t.len()
                    } else {
                        0
                    }
                };
                if l > 0 {
                    waits_too |= self.unwritten_const_fns(&text[..l], waits, waits_length)?;
                }
            }
            if declare && self.local_types_length > 0 {
                let mut i = 0;
                while i < self.local_types_length {
                    let mut end = i;
                    while end < self.local_types_length && self.local_types[end] != b'\n' {
                        end += 1;
                    }
                    let mut tn = [0u8; NAME];
                    let tl = (end - i).min(NAME);
                    tn[..tl].copy_from_slice(&self.local_types[i..i + tl]);
                    if tl > 0
                        && !self.marked(b"W/", &tn[..tl])?
                        && !self.marked(b"S/", &tn[..tl])?
                    {
                        waits_too = true;
                        if !line_of(&waits[..*waits_length], &tn[..tl])
                            && *waits_length + tl < waits.len()
                        {
                            waits[*waits_length..*waits_length + tl].copy_from_slice(&tn[..tl]);
                            waits[*waits_length + tl] = b'\n';
                            *waits_length += tl + 1;
                        }
                    }
                    i = end + 1;
                }
            }
            if (*waits_length > before || waits_too) && waiting.is_none() {
                *waiting = Some(mark);
                *waiting_front = mark;
                *waiting_declare = declare;
            }
            if defines {
                self.set_mark(b"S/", &name[..nl])?;
                if waiting.is_none() {
                    self.set_mark(b"W/", &name[..nl])?;
                }
            }
        }
        if *waits_length == 0 && *front_waits_length == 0 {
            *waiting = None;
            *waiting_front = 0;
            *waiting_declare = false;
        }
        Ok(moved)
    }

    fn refix_contracts(&mut self) -> Result<(), Problem> {
        let mut i = 0;
        self.refixing = true;
        let mut result = Ok(());
        while i < self.contract_paths_length && result.is_ok() {
            let mut end = i;
            while end < self.contract_paths_length && self.contract_paths[end] != b'\n' {
                end += 1;
            }
            let mut path = [0u8; 1024];
            if end - i <= path.len() {
                path[..end - i].copy_from_slice(&self.contract_paths[i..end]);
                result = match self.contracts_file(&path[..end - i], self.contract_pages) {
                    Ok(_) => Ok(()),
                    Err(p) => Err(p),
                };
            }
            i = end + 1;
        }
        self.refixing = false;
        self.origin = UNKNOWN;
        result
    }

    pub(super) fn refix_name(
        &mut self,
        name: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let mut n = 0;
        while n < name.len() && name[n] != b'.' {
            n += 1;
        }
        if n == 0 || n + 2 > NAME || self.origin == UNKNOWN {
            return Ok(0);
        }
        let y = self.renamed_from_origin(&name[..n])?;
        if y != UNKNOWN {
            let x = self.text(y);
            let yl = x.length;
            if yl + name.len() - n > NAME {
                return Ok(0);
            }
            out[..yl].copy_from_slice(x.get());
            out[yl..yl + name.len() - n].copy_from_slice(&name[n..]);
            return Ok(yl + name.len() - n);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"A/");
        key[2..2 + n].copy_from_slice(&name[..n]);
        if self.scope.item(&mut self.system, &key[..2 + n])?.item != Item::None {
            return Ok(0);
        }
        key[..2].copy_from_slice(b"L/");
        let e = self.scope.item(&mut self.system, &key[..2 + n])?;
        if e.item != Item::Value || e.ty != self.origin || e.ty == UNKNOWN {
            return Ok(0);
        }
        out[..name.len()].copy_from_slice(name);
        Ok(name.len())
    }

    fn release_interface(&mut self) -> Result<(), Problem> {
        let l = self.iface_hold_length;
        if l > 0 {
            self.iface_hold_length = 0;
            let mut i = 0;
            while i < l {
                let end = if i + 4096 < l { i + 4096 } else { l };
                let mut chunk = [0u8; 4096];
                chunk[..end - i].copy_from_slice(&self.iface_hold[i..end]);
                self.write_interface(&chunk[..end - i])?;
                i = end;
            }
        }
        Ok(())
    }

    pub(super) fn renamed_from_origin(&mut self, n: &[u8]) -> Result<Ty, Problem> {
        let o = self.text(self.origin);
        if 3 + o.length + n.len() > NAME {
            return Ok(UNKNOWN);
        }
        let mut r = [0u8; NAME];
        r[..2].copy_from_slice(b"R/");
        r[2..2 + o.length].copy_from_slice(o.get());
        r[2 + o.length] = b'.';
        r[3 + o.length..3 + o.length + n.len()].copy_from_slice(n);
        let e = self
            .scope
            .item(&mut self.system, &r[..3 + o.length + n.len()])?;
        if e.item != Item::Value {
            return Ok(UNKNOWN);
        }
        Ok(e.ty)
    }

    pub fn second(&mut self, reader: &mut Reader) -> Result<(), Problem> {
        let mut held: Option<u64> = None;
        let mut waiting: Option<u64> = None;
        let mut waiting_front: u64 = 0;
        let mut waiting_declare = false;
        let mut iface_front: usize = 0;
        let mut iface_split: usize = 0;
        let mut waits = [0u8; 4096];
        let mut waits_length = 0;
        let mut front_waits = [0u8; 4096];
        let mut front_waits_length = 0;
        loop {
            match reader.run(&mut self.system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => {
                    self.release_interface()?;
                    return self.interface_imports();
                }
                Err(e) => return Err(nodes_error(e)),
            }
            let mark = match held {
                Some(m) => m,
                None => self.out.mark(),
            };
            let mut h = [0u8; NAME];
            let hl = self.head(0, &mut h)?;
            let form_mark = self.out.mark();
            self.form(0)?;
            if self.has_child_files && one_of(&h[..hl], &CRATE_VISIBLE) {
                self.crate_visible(form_mark)?;
            }
            if self.out.mark() > form_mark {
                self.write(b"\n")?;
            }
            if &h[..hl] == b"loc" {
                held = Some(mark);
                continue;
            }
            held = None;
            let mut face = [0u8; 32768];
            let mut face_length = 0;
            let in_face = self.interface.is_some() && one_of(&h[..hl], &INTERFACE);
            if in_face {
                self.words_used(form_mark)?;
                let t = self.out.since(form_mark);
                if t.len() <= face.len() {
                    face[..t.len()].copy_from_slice(t);
                    face_length = t.len();
                } else if let Some(o) = self.interface.as_mut()
                    && o.write(&mut self.system, t).is_err()
                {
                    return Err(Problem::Full);
                }
            }
            let before_pending = self.out.mark();
            if &h[..hl] != b"ns" {
                self.write_instances(mark)?;
            }
            if self.interface.is_some() && &h[..hl] != b"ns" && self.qualifying_length > 0 {
                self.hold_qualifying()?;
            }
            self.declare_pending(mark)?;
            let form_mark = form_mark + (self.out.mark() - before_pending);
            if &h[..hl] == b"import" && waiting.is_some() {
                let path = self.child(0, 1)?;
                let list = if path == NO_NODE {
                    NO_NODE
                } else {
                    self.next(path)?
                };
                let non_empty = list != NO_NODE
                    && self.node(list)?.kind == Kind::List
                    && self.node(list)?.first != NO_NODE;
                if non_empty {
                    if self.interface.is_some() {
                        self.hold_import(form_mark)?;
                    }
                    let mut text = [0u8; 32768];
                    let l = {
                        let t = self.out.since(mark);
                        if t.len() <= text.len() {
                            text[..t.len()].copy_from_slice(t);
                            t.len()
                        } else {
                            0
                        }
                    };
                    if l > 0 {
                        self.out.truncate(mark);
                        self.out.insert(waiting_front, &text[..l])?;
                        waiting_front += l as u64;
                        if let Some(w) = waiting {
                            waiting = Some(w + l as u64);
                        }
                    }
                    continue;
                }
            }
            let mut moved = 0u8;
            if one_of(&h[..hl], &ORDERED) {
                let constant = &h[..hl] == b"defconst";
                let declare = &h[..hl] == b"declare";
                let defines = constant
                    || declare
                    || &h[..hl] == b"record"
                    || &h[..hl] == b"union"
                    || &h[..hl] == b"variant"
                    || &h[..hl] == b"enum"
                    || &h[..hl] == b"deftype";
                moved = self.order_constant(
                    mark,
                    defines,
                    constant,
                    declare,
                    &mut waiting,
                    &mut waiting_front,
                    &mut waiting_declare,
                    &mut waits,
                    &mut waits_length,
                    &mut front_waits,
                    &mut front_waits_length,
                )?;
            }
            if face_length > 0 {
                if waiting.is_none() && self.iface_hold_length == 0 {
                    self.write_interface(&face[..face_length])?;
                } else if moved == 2 || moved == 3 {
                    let at = iface_front.min(self.iface_hold_length);
                    self.hold_interface_at(&face[..face_length], at)?;
                    if moved == 2 {
                        iface_front = at + face_length;
                    }
                    iface_split += face_length;
                } else if moved == 1 || moved == 4 {
                    let at = iface_split.min(self.iface_hold_length);
                    self.hold_interface_at(&face[..face_length], at)?;
                    iface_split = at + face_length;
                    if moved == 4 {
                        iface_front = iface_split;
                    }
                } else {
                    let end = self.iface_hold_length;
                    self.hold_interface_at(&face[..face_length], end)?;
                }
            }
            if waiting.is_some()
                && self.out.mark() - waiting_front > (crate::printer::SIZE / 2) as u64
            {
                waiting = None;
                waiting_front = 0;
                waiting_declare = false;
                iface_front = 0;
                iface_split = 0;
                waits_length = 0;
                front_waits_length = 0;
            }
            if waiting.is_none() {
                iface_front = 0;
                iface_split = 0;
                self.release_interface()?;
            }
            if self.interface.is_some() && &h[..hl] == b"import" {
                self.hold_import(form_mark)?;
            }
            if waiting.is_none() {
                self.out.flush(&mut self.system, true)?;
            }
        }
    }

    fn unwritten_const_fns(
        &mut self,
        text: &[u8],
        waits: &mut [u8; 4096],
        waits_length: &mut usize,
    ) -> Result<bool, Problem> {
        let mut any = false;
        let mut i = 0;
        let mut in_str = false;
        while i < text.len() {
            let b = text[i];
            if in_str {
                if b == b'\\' && i + 1 < text.len() {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
                i += 1;
                continue;
            }
            if b == b'"' {
                in_str = true;
                i += 1;
                continue;
            }
            if b == b'(' {
                i += 1;
                let start = i;
                while i < text.len() && !b" \t\n\r()[]{}".contains(&text[i]) {
                    i += 1;
                }
                let word = &text[start..i];
                if !word.is_empty()
                    && word.len() <= NAME
                    && self.marked(b"F/", word)?
                    && !self.marked(b"W/", word)?
                {
                    any = true;
                    if !line_of(&waits[..*waits_length], word)
                        && *waits_length + word.len() < waits.len()
                    {
                        waits[*waits_length..*waits_length + word.len()].copy_from_slice(word);
                        waits[*waits_length + word.len()] = b'\n';
                        *waits_length += word.len() + 1;
                    }
                }
                continue;
            }
            i += 1;
        }
        Ok(any)
    }

    fn unwritten_constants(
        &mut self,
        first: u32,
        include_const_fns: bool,
        waits: &mut [u8; 4096],
        waits_length: &mut usize,
    ) -> Result<bool, Problem> {
        let mut any = false;
        let mut at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                let mut w = [0u8; NAME];
                let wl = self.word(at, &mut w)?;
                let mut unwritten = (self.marked(b"C/", &w[..wl])?
                    || (include_const_fns && self.marked(b"F/", &w[..wl])?))
                    && !self.marked(b"W/", &w[..wl])?
                    && !self.marked(b"S/", &w[..wl])?;
                let _ = &mut unwritten;
                any |= unwritten;
                if unwritten
                    && !line_of(&waits[..*waits_length], &w[..wl])
                    && *waits_length + wl < waits.len()
                {
                    waits[*waits_length..*waits_length + wl].copy_from_slice(&w[..wl]);
                    waits[*waits_length + wl] = b'\n';
                    *waits_length += wl + 1;
                }
            } else if n.first != NO_NODE {
                any |= self.unwritten_constants(n.first, include_const_fns, waits, waits_length)?;
            }
            at = self.next(at)?;
        }
        Ok(any)
    }

    fn waits_on_seen(&mut self, first: u32, include_const_fns: bool) -> Result<bool, Problem> {
        let mut at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                let mut w = [0u8; NAME];
                let wl = self.word(at, &mut w)?;
                if (self.marked(b"C/", &w[..wl])?
                    || (include_const_fns && self.marked(b"F/", &w[..wl])?))
                    && !self.marked(b"W/", &w[..wl])?
                    && self.marked(b"S/", &w[..wl])?
                {
                    return Ok(true);
                }
            } else if n.first != NO_NODE && self.waits_on_seen(n.first, include_const_fns)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn write_interface(&mut self, text: &[u8]) -> Result<(), Problem> {
        if let Some(o) = self.interface.as_mut()
            && o.write(&mut self.system, text).is_err()
        {
            return Err(Problem::Full);
        }
        Ok(())
    }
}

fn remove_line(lines: &mut [u8; 4096], length: &mut usize, name: &[u8]) -> bool {
    let mut i = 0;
    while i < *length {
        let mut end = i;
        while end < *length && lines[end] != b'\n' {
            end += 1;
        }
        if lines[i..end] == *name {
            let gone = end + 1 - i;
            let mut k = i;
            while k + gone < *length {
                lines[k] = lines[k + gone];
                k += 1;
            }
            *length -= gone;
            return true;
        }
        i = end + 1;
    }
    false
}
