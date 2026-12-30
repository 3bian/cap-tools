// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod scr;

use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape::{Attribute, Attributes, is_map, is_vector};
use cap_common::system::system::System;
use cap_common::target::problem::Problem;
use cap_common::target::target::Target;
use cap_common::text::number::decimal;

use crate::compress::{Compress, PARTS, SP};
pub use crate::tables::set::scr::Scr;

use super::bits::Field;
use super::name::Name;
use super::operand::{Class, NOTS, Operand, VALUES};
use super::row::{NONE, REQUIRES, ROW_OPERANDS, Row, SAME};
use super::status::Status;
use super::table::{MODULES, RV32, RV32E, RV32Y, RV64, RV64Y, Table, VERSION};

pub const COMPRESSES: usize = 128;
pub const IMPORTS: usize = 256;
pub const OPERANDS: usize = 256;
pub const ROWS: usize = 2048;
pub const SCRS: usize = 32;
pub const TABLES: usize = 160;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contents {
    Operands,
    Tables,
    Counts,
}

struct Form<'a> {
    nodes: &'a mut Nodes,
    what: &'a [u8],
    number: u32,
}

pub struct Set {
    pub tables: [Table; TABLES],
    pub table_count: usize,
    pub rows: [Row; ROWS],
    pub row_count: usize,
    pub operands: [Operand; OPERANDS],
    pub operand_count: usize,
    pub imports: [(Name, Name); IMPORTS],
    pub import_count: usize,
    pub scrs: [Scr; SCRS],
    pub scr_count: usize,
    pub modified: [(Name, Name); 64],
    pub modified_count: usize,
    pub partial: bool,
    pub separated: usize,
    pub compresses: [Compress; COMPRESSES],
    pub compress_count: usize,
}

impl Form<'_> {
    fn attribute(
        &mut self,
        system: &mut System,
        attributes: &mut Attributes,
    ) -> Result<Option<Attribute>, Problem> {
        match attributes.next(system, self.nodes) {
            Ok(Some(a)) if a.key_length == 0 => {
                Err(self.bad(b"attributes are one map, {:key VALUE, ...}, several values a vector"))
            }
            Ok(a) => Ok(a),
            Err(e) => Err(reading(e, self.what, self.number)),
        }
    }

    fn bad(&self, text: &[u8]) -> Problem {
        let mut n = [0u8; 12];
        let k = decimal(self.number as u64, &mut n);
        shape(&[self.what, b", form ", &n[..k], b": ", text])
    }

    fn get(&mut self, system: &mut System, index: u32) -> Result<Node, Problem> {
        match self.nodes.get(system, index) {
            Ok(n) => Ok(n),
            Err(e) => Err(reading(e, self.what, self.number)),
        }
    }

    fn integer(&self, node: &Node) -> Result<i64, Problem> {
        if node.kind != Kind::Integer || node.value > i64::MAX as u128 {
            return Err(self.bad(b"expected an integer"));
        }
        if node.negative {
            Ok(-(node.value as i64))
        } else {
            Ok(node.value as i64)
        }
    }

    fn keyword(
        &mut self,
        system: &mut System,
        node: &Node,
        out: &mut [u8; 24],
    ) -> Result<usize, Problem> {
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(0);
        }
        let head = self.get(system, node.first)?;
        if head.kind != Kind::Symbol || head.text_length > 24 {
            return Ok(0);
        }
        self.text(system, &head, out)
    }

    fn name(&mut self, system: &mut System, node: &Node) -> Result<Name, Problem> {
        if node.kind != Kind::Symbol && node.kind != Kind::Text {
            return Err(self.bad(b"expected a name"));
        }
        let mut t = [0u8; 64];
        let n = match self.nodes.text(system, node, &mut t) {
            Ok(n) => n,
            Err(e) => return Err(reading(e, self.what, self.number)),
        };
        if n > 64 {
            return Err(self.bad(b"a name is too long"));
        }
        match Name::new(&t[..n]) {
            Some(x) => Ok(x),
            None => Err(self.bad(b"a name is longer than 24 bytes")),
        }
    }

    fn text(&mut self, system: &mut System, node: &Node, out: &mut [u8]) -> Result<usize, Problem> {
        match self.nodes.text(system, node, out) {
            Ok(n) if n <= out.len() => Ok(n),
            Ok(_) => Err(self.bad(b"text is too long")),
            Err(e) => Err(reading(e, self.what, self.number)),
        }
    }
}

impl Set {
    pub fn check_counts(
        &mut self,
        system: &mut System,
        directory: &[u8],
        bytes: &[u8],
    ) -> Result<(), Problem> {
        let mut t = 0;
        while t < self.table_count {
            self.tables[t].counted = false;
            t += 1;
        }
        self.forms(
            system,
            directory,
            bytes,
            b"tables/summary.lisp",
            Contents::Counts,
        )?;
        t = 0;
        while t < self.table_count {
            if !self.tables[t].counted {
                return Err(shape(&[
                    b"table ",
                    self.tables[t].name.get(),
                    b" is not in tables/summary.lisp",
                ]));
            }
            t += 1;
        }
        Ok(())
    }

    pub fn compression(&self, i: usize) -> Option<Compress> {
        if i < self.compress_count {
            Some(self.compresses[i])
        } else {
            None
        }
    }

    pub fn find(&self, table: &[u8], name: &[u8]) -> Option<usize> {
        let t = self.table(table)?;
        let first = self.tables[t].first_row;
        let mut i = first;
        while i < first + self.tables[t].row_count {
            if self.rows[i].name.get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn missing_import(&self, out: &mut [u8; 24]) -> Option<usize> {
        let mut i = 0;
        while i < self.import_count {
            let table = self.imports[i].0.get();
            if self.table(table).is_none() {
                let len = table.len();
                out[..len].copy_from_slice(table);
                return Some(len);
            }
            i += 1;
        }
        let mut r = 0;
        while r < self.row_count {
            if self.rows[r].alias && !self.rows[r].of_table.is_empty() {
                let table = self.rows[r].of_table.get();
                if self.table(table).is_none() {
                    let len = table.len();
                    out[..len].copy_from_slice(table);
                    return Some(len);
                }
            }
            r += 1;
        }
        None
    }

    pub const fn new() -> Set {
        Set {
            tables: [Table::new(); TABLES],
            table_count: 0,
            rows: [Row::new(); ROWS],
            row_count: 0,
            operands: [Operand::empty(); OPERANDS],
            operand_count: 0,
            imports: [(Name::empty(), Name::empty()); IMPORTS],
            import_count: 0,
            scrs: [Scr {
                insn: Name::empty(),
                name: Name::empty(),
                number: 0,
            }; SCRS],
            scr_count: 0,
            modified: [(Name::empty(), Name::empty()); 64],
            modified_count: 0,
            partial: false,
            separated: 0,
            compresses: [Compress::new(Name::empty(), Name::empty()); COMPRESSES],
            compress_count: 0,
        }
    }

    pub fn operand(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.operand_count {
            if self.operands[i].name.get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn read(
        &mut self,
        system: &mut System,
        directory: &[u8],
        bytes: &[u8],
        what: &[u8],
    ) -> Result<(), Problem> {
        if self.operand_count == 0 {
            return Err(shape(&[what, b": the operands must be read first"]));
        }
        self.forms(system, directory, bytes, what, Contents::Tables)
    }

    pub fn read_operands(
        &mut self,
        system: &mut System,
        directory: &[u8],
        bytes: &[u8],
    ) -> Result<(), Problem> {
        self.forms(
            system,
            directory,
            bytes,
            b"tables/operands.lisp",
            Contents::Operands,
        )?;
        let mut i = 0;
        while i < self.operand_count {
            let p = self.operands[i].part_of;
            if !p.is_empty() && self.operand(p.get()).is_none() {
                return Err(unknown(&[
                    b"operand `",
                    self.operands[i].name.get(),
                    b"` is part of unknown `",
                    p.get(),
                    b"`",
                ]));
            }
            i += 1;
        }
        Ok(())
    }

    pub fn select(&mut self, target: &Target) -> Result<(), Problem> {
        let mut y_version = [0u8; VERSION];
        let mut y_length = 0;
        let mut t = 0;
        while t < self.table_count {
            let table = self.tables[t];
            let mut enabled = true;
            if table.status.gated() {
                let mut i = 0;
                while i < table.module_count || (table.y() && i == 0) {
                    let key: &[u8] = if table.y() {
                        b"y"
                    } else {
                        table.modules[i].get()
                    };
                    match target.allowed_version(key) {
                        None => enabled = false,
                        Some(given) => {
                            if given != table.version() {
                                return Err(Problem::new(
                                    b"C005",
                                    &[
                                        b"--allow-draft ",
                                        key,
                                        b"=",
                                        given,
                                        b" does not match the tables, which are version ",
                                        table.spec_version(),
                                    ],
                                ));
                            }
                        }
                    }
                    if table.y() {
                        break;
                    }
                    i += 1;
                }
                if table.y() && y_length == 0 {
                    y_length = table.version().len();
                    y_version[..y_length].copy_from_slice(table.version());
                }
            }
            self.tables[t].usable = enabled && self.fits(t, target);
            t += 1;
        }
        if target.capabilities.y_hardware() && target.allowed_version(b"y").is_none() {
            return Err(Problem::new(
                b"C005",
                &[
                    b"module y is a draft; enable it with --allow-draft y=",
                    &y_version[..y_length],
                ],
            ));
        }
        let mut r = 0;
        while r < self.row_count {
            let usable = self.tables[self.rows[r].table as usize].usable && self.holds(r, target);
            self.rows[r].usable = usable;
            self.rows[r].replaced_by = NONE;
            r += 1;
        }
        t = 0;
        while t < self.table_count {
            if self.tables[t].usable {
                let first = self.tables[t].first_import;
                let mut i = first;
                while i < first + self.tables[t].import_count {
                    let (table, row) = self.imports[i];
                    match self.find(table.get(), row.get()) {
                        Some(x) => {
                            if self.holds(x, target) {
                                self.rows[x].usable = true;
                            }
                        }
                        None => {
                            return Err(unknown(&[
                                b"table ",
                                self.tables[t].name.get(),
                                b" imports unknown row ",
                                table.get(),
                                b"::",
                                row.get(),
                            ]));
                        }
                    }
                    i += 1;
                }
            }
            t += 1;
        }
        r = 0;
        while r < self.row_count {
            if self.rows[r].usable && !self.rows[r].slot.is_empty() {
                let slot = self.rows[r].slot;
                let mut x = 0;
                while x < self.row_count {
                    if x != r && self.rows[x].usable && self.rows[x].name == slot {
                        self.rows[x].usable = false;
                        self.rows[x].replaced_by = r as u16;
                    }
                    x += 1;
                }
            }
            r += 1;
        }
        self.resolve_aliases()
    }

    pub fn table(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.table_count {
            if self.tables[i].name.get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn table_matches_target(bytes: &[u8], target: &Target) -> bool {
        let mut i = 0;
        let len = bytes.len();
        while i < len {
            skip_ws_and_comments(bytes, &mut i);
            if i >= len || bytes[i] != b'(' {
                return true;
            }
            i += 1;
            skip_ws_and_comments(bytes, &mut i);
            let head = next_token(bytes, &mut i);
            if head != b"table" {
                return true;
            }
            skip_ws_and_comments(bytes, &mut i);
            let _name = next_token(bytes, &mut i);
            skip_ws_and_comments(bytes, &mut i);
            if i >= len || bytes[i] != b'{' {
                return true;
            }
            i += 1;
            let mut bases: u8 = 0;
            let mut has_bases = false;
            let mut has_modules = false;
            let mut modules_ok = true;
            let bits = target.isa.bits;
            let y = target.capabilities.y_hardware();
            while i < len {
                skip_ws_and_comments(bytes, &mut i);
                if i >= len || bytes[i] == b'}' {
                    break;
                }
                let key = next_token(bytes, &mut i);
                skip_ws_and_comments(bytes, &mut i);
                if key == b":bases" {
                    has_bases = true;
                    if i < len && bytes[i] == b'[' {
                        i += 1;
                        while i < len {
                            skip_ws_and_comments(bytes, &mut i);
                            if i >= len || bytes[i] == b']' {
                                if i < len {
                                    i += 1;
                                }
                                break;
                            }
                            bases |= base_bit(next_token(bytes, &mut i));
                        }
                    } else {
                        bases |= base_bit(next_token(bytes, &mut i));
                    }
                } else if key == b":modules" {
                    has_modules = true;
                    if i < len && bytes[i] == b'[' {
                        i += 1;
                        while i < len {
                            skip_ws_and_comments(bytes, &mut i);
                            if i >= len || bytes[i] == b']' {
                                if i < len {
                                    i += 1;
                                }
                                break;
                            }
                            if !module_held(next_token(bytes, &mut i), target, y) {
                                modules_ok = false;
                            }
                        }
                    } else if !module_held(next_token(bytes, &mut i), target, y) {
                        modules_ok = false;
                    }
                } else {
                    skip_value(bytes, &mut i);
                }
            }
            if !has_bases || !has_modules {
                return true;
            }
            let base_ok = (bases & RV32 != 0 && bits == 32)
                || (bases & RV64 != 0 && bits == 64)
                || (bases & RV32E != 0 && bits == 32 && target.isa.embedded)
                || (bases & RV64Y != 0 && bits == 64 && y)
                || (bases & RV32Y != 0 && bits == 32 && y);
            return base_ok && modules_ok;
        }
        true
    }

    pub fn usable(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.row_count {
            if self.rows[i].usable && self.rows[i].name.get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn usable_count(&self) -> usize {
        let mut n = 0;
        let mut r = 0;
        while r < self.row_count {
            if self.rows[r].usable {
                n += 1;
            }
            r += 1;
        }
        n
    }

    fn compress_part(
        &mut self,
        system: &mut System,
        form: &mut Form,
        key: &[u8],
        first: u32,
        count: u32,
        c: usize,
    ) -> Result<(), Problem> {
        if count as usize > PARTS || (key == b":equal" && count != 2) {
            return Err(form.bad(b":from and :fixed take at most three values, :equal two"));
        }
        let mut at = first;
        let mut i = 0;
        while i < count as usize {
            let node = form.get(system, at)?;
            at = node.next;
            if key == b":fixed" {
                if !is_vector(&node) || node.children != 2 {
                    return Err(form.bad(b":fixed holds [OPERAND VALUE] pairs"));
                }
                let operand = form.get(system, node.first)?;
                let value = form.get(system, operand.next)?;
                let index = Set::operand_number(form, &operand)?;
                self.compresses[c].fixed[i] = (index, form.integer(&value)?);
            } else if key == b":from" && node.kind == Kind::Symbol {
                let n = form.name(system, &node)?;
                if n.get() != b"sp" {
                    return Err(form.bad(b":from holds operand numbers or sp"));
                }
                self.compresses[c].from[i] = SP;
            } else if key == b":from" {
                self.compresses[c].from[i] = Set::operand_number(form, &node)?;
            } else if i == 0 {
                self.compresses[c].equal.0 = Set::operand_number(form, &node)?;
            } else {
                self.compresses[c].equal.1 = Set::operand_number(form, &node)?;
            }
            i += 1;
        }
        Ok(())
    }

    fn count_form(&mut self, system: &mut System, form: &mut Form) -> Result<(), Problem> {
        let root = form.get(system, 0)?;
        let mut word = [0u8; 24];
        let k = form.keyword(system, &root, &mut word)?;
        if &word[..k] != b"count" || root.children != 4 {
            return Err(form.bad(b"expected (count TABLE ROWS ALIASES)"));
        }
        let head = form.get(system, root.first)?;
        let name_node = form.get(system, head.next)?;
        let rows_node = form.get(system, name_node.next)?;
        let aliases_node = form.get(system, rows_node.next)?;
        let name = form.name(system, &name_node)?;
        let rows = form.integer(&rows_node)?;
        let aliases = form.integer(&aliases_node)?;
        let t = match self.table(name.get()) {
            Some(t) => t,
            None => {
                return Err(shape(&[
                    b"tables/summary.lisp counts table ",
                    name.get(),
                    b", which is not loaded",
                ]));
            }
        };
        let table = &mut self.tables[t];
        table.counted = true;
        let have_rows = (table.row_count - table.alias_count) as i64;
        let have_aliases = table.alias_count as i64;
        if have_rows != rows || have_aliases != aliases {
            let mut a = [0u8; 12];
            let mut b = [0u8; 12];
            let mut c = [0u8; 12];
            let mut d = [0u8; 12];
            let na = decimal(have_rows as u64, &mut a);
            let nb = decimal(have_aliases as u64, &mut b);
            let nc = decimal(rows as u64, &mut c);
            let nd = decimal(aliases as u64, &mut d);
            return Err(shape(&[
                b"table ",
                name.get(),
                b" has ",
                &a[..na],
                b" rows and ",
                &b[..nb],
                b" aliases; tables/summary.lisp says ",
                &c[..nc],
                b" and ",
                &d[..nd],
            ]));
        }
        Ok(())
    }

    fn fits(&self, t: usize, target: &Target) -> bool {
        let table = &self.tables[t];
        let bits = target.isa.bits;
        let y = target.capabilities.y_hardware();
        let base = (table.bases & RV32 != 0 && bits == 32)
            || (table.bases & RV64 != 0 && bits == 64)
            || (table.bases & RV32E != 0 && bits == 32 && target.isa.embedded)
            || (table.bases & RV64Y != 0 && bits == 64 && y)
            || (table.bases & RV32Y != 0 && bits == 32 && y);
        if !base {
            return false;
        }
        let mut i = 0;
        while i < table.module_count {
            let m = table.modules[i].get();
            let held = match m {
                b"i" => true,
                b"y" => y,
                b"zcy" => y && target.has(b"zcy"),
                b"v" => {
                    target.has(b"v")
                        || target.has(b"zve32x")
                        || target.has(b"zve32f")
                        || target.has(b"zve64x")
                        || target.has(b"zve64f")
                        || target.has(b"zve64d")
                }
                b"system" | b"s" | b"aliases" => true,
                b"xcheriot" => target.capabilities.cheriot_hardware(),
                _ => target.has(m),
            };
            if !held {
                return false;
            }
            i += 1;
        }
        true
    }

    fn forms(
        &mut self,
        system: &mut System,
        directory: &[u8],
        bytes: &[u8],
        what: &[u8],
        contents: Contents,
    ) -> Result<(), Problem> {
        let mut reader = match Builtin::open(system, directory, bytes) {
            Ok(r) => r,
            Err(e) => return Err(reading(e, what, 0)),
        };
        let mut nodes = match Nodes::new(system, directory, 4) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                system.close(reader.input.source());
                return Err(reading(e, what, 0));
            }
        };
        let mut number = 0;
        let mut result = Ok(());
        loop {
            number += 1;
            match reader.run(system, &mut nodes) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(reading(e, what, number));
                    break;
                }
            }
            let mut form = Form {
                nodes: &mut nodes,
                what,
                number,
            };
            let r = match contents {
                Contents::Operands => self.operand_form(system, &mut form),
                Contents::Tables => self.table_form(system, &mut form),
                Contents::Counts => self.count_form(system, &mut form),
            };
            if r.is_err() {
                result = r;
                break;
            }
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(reader.input.source());
        result
    }

    fn header(&mut self, system: &mut System, form: &mut Form, root: &Node) -> Result<(), Problem> {
        if self.table_count == TABLES {
            return Err(form.bad(b"too many tables"));
        }
        let head = form.get(system, root.first)?;
        if head.next == NO_NODE {
            return Err(form.bad(b"a table needs a name"));
        }
        let name_node = form.get(system, head.next)?;
        let mut t = Table::new();
        t.name = form.name(system, &name_node)?;
        if self.table(t.name.get()).is_some() {
            return Err(form.bad(b"a table is defined twice"));
        }
        t.first_row = self.row_count;
        t.first_import = self.import_count;
        let mut seen = 0u8;
        let mut attributes = Attributes::new(name_node.next);
        while let Some(a) = form.attribute(system, &mut attributes)? {
            let mut v = a.first;
            let mut left = a.count;
            match a.key() {
                b":bases" => {
                    seen |= 1;
                    while left > 0 {
                        let node = form.get(system, v)?;
                        let n = form.name(system, &node)?;
                        t.bases |= match n.get() {
                            b"rv32" => RV32,
                            b"rv64" => RV64,
                            b"rv32e" => RV32E,
                            b"rv64y" => RV64Y,
                            b"rv32y" => RV32Y,
                            _ => return Err(form.bad(b"unknown base")),
                        };
                        v = node.next;
                        left -= 1;
                    }
                }
                b":modules" => {
                    seen |= 2;
                    while left > 0 {
                        let node = form.get(system, v)?;
                        if t.module_count == MODULES {
                            return Err(form.bad(b"too many modules"));
                        }
                        t.modules[t.module_count] = form.name(system, &node)?;
                        t.module_count += 1;
                        v = node.next;
                        left -= 1;
                    }
                }
                b":status" => {
                    seen |= 4;
                    let node = form.get(system, v)?;
                    let n = form.name(system, &node)?;
                    t.status = match Status::parse(n.get()) {
                        Some(s) => s,
                        None => return Err(form.bad(b"unknown status")),
                    };
                }
                b":source" => {
                    seen |= 8;
                    let node = form.get(system, v)?;
                    t.source = form.name(system, &node)?;
                }
                b":spec-version" => {
                    let node = form.get(system, v)?;
                    let mut text = [0u8; VERSION];
                    t.spec_version_length = form.text(system, &node, &mut text)?;
                    t.spec_version = text;
                }
                b":imports" => {
                    while left > 0 {
                        let node = form.get(system, v)?;
                        let (table, row) = Set::qualified(system, form, &node)?;
                        if self.import_count == IMPORTS {
                            return Err(form.bad(b"too many imports"));
                        }
                        self.imports[self.import_count] = (table, row);
                        self.import_count += 1;
                        t.import_count += 1;
                        v = node.next;
                        left -= 1;
                    }
                }
                _ => return Err(form.bad(b"unknown table attribute")),
            }
        }
        if seen != 15 {
            return Err(form.bad(b"a table needs :bases, :modules, :status and :source"));
        }
        if t.status.gated() && t.spec_version_length == 0 {
            return Err(form.bad(b"a draft or unratified table needs :spec-version"));
        }
        self.tables[self.table_count] = t;
        self.table_count += 1;
        Ok(())
    }

    fn hex(form: &mut Form, node: &Node) -> Result<(u32, bool), Problem> {
        if node.kind != Kind::Integer || node.negative || node.value > u32::MAX as u128 {
            return Err(form.bad(b"MATCH and MASK are #x numbers"));
        }
        match node.length {
            6 if node.value <= 0xffff => Ok((node.value as u32, false)),
            10 => Ok((node.value as u32, true)),
            _ => Err(form.bad(b"MATCH and MASK have four or eight hex digits")),
        }
    }

    fn holds(&self, r: usize, target: &Target) -> bool {
        let row = &self.rows[r];
        let mut i = 0;
        while i < row.requires_count {
            if !target.has(row.requires[i].get()) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn modified_form(
        &mut self,
        system: &mut System,
        form: &mut Form,
        root: &Node,
    ) -> Result<(), Problem> {
        let head = form.get(system, root.first)?;
        if head.next == NO_NODE {
            return Err(form.bad(b"(modified TABLE [NAME...])"));
        }
        let table_node = form.get(system, head.next)?;
        let table = form.name(system, &table_node)?;
        let mut at = table_node.next;
        if at == NO_NODE {
            return Err(form.bad(b"(modified TABLE [NAME...])"));
        }
        let v = form.get(system, at)?;
        if !is_vector(&v) || v.next != NO_NODE {
            return Err(form.bad(b"(modified TABLE [NAME...])"));
        }
        at = v.first;
        while at != NO_NODE {
            let node = form.get(system, at)?;
            if self.modified_count == self.modified.len() {
                return Err(form.bad(b"too many modified rows"));
            }
            self.modified[self.modified_count] = (table, form.name(system, &node)?);
            self.modified_count += 1;
            at = node.next;
        }
        Ok(())
    }

    fn operand_form(&mut self, system: &mut System, form: &mut Form) -> Result<(), Problem> {
        let root = form.get(system, 0)?;
        let mut word = [0u8; 24];
        let k = form.keyword(system, &root, &mut word)?;
        if &word[..k] != b"operand" {
            return Err(form.bad(b"expected (operand NAME ...)"));
        }
        if self.operand_count == OPERANDS {
            return Err(form.bad(b"too many operands"));
        }
        let head = form.get(system, root.first)?;
        if head.next == NO_NODE {
            return Err(form.bad(b"an operand needs a name"));
        }
        let name_node = form.get(system, head.next)?;
        let mut o = Operand::empty();
        o.name = form.name(system, &name_node)?;
        o.class = Class::of(o.name.get());
        if self.operand(o.name.get()).is_some() {
            return Err(form.bad(b"an operand is defined twice"));
        }
        let mut attributes = Attributes::new(name_node.next);
        while let Some(a) = form.attribute(system, &mut attributes)? {
            let mut v = a.first;
            let mut left = a.count;
            match a.key() {
                b":bits" => {
                    let single = left > 0 && form.get(system, v)?.kind == Kind::Integer;
                    while left > 0 {
                        let field = form.get(system, v)?;
                        let (mut c, count) = if single {
                            (v, left)
                        } else {
                            (field.first, field.children)
                        };
                        if (!single && !is_vector(&field)) || (count != 2 && count != 4) {
                            return Err(form.bad(b":bits takes [HI LO] or [HI LO VHI VLO]"));
                        }
                        let mut n = [0i64; 4];
                        let mut i = 0;
                        while (i as u32) < count {
                            let node = form.get(system, c)?;
                            n[i] = form.integer(&node)?;
                            i += 1;
                            c = node.next;
                        }
                        if i == 2 {
                            n[3] = o.width as i64;
                            n[2] = n[3] + n[0] - n[1];
                        }
                        if n[0] < n[1]
                            || n[0] > 31
                            || n[1] < 0
                            || n[2] - n[3] != n[0] - n[1]
                            || n[3] < 0
                            || n[2] > 63
                        {
                            return Err(form.bad(b"a bad bit range"));
                        }
                        let f = Field {
                            hi: n[0] as u8,
                            lo: n[1] as u8,
                            vhi: n[2] as u8,
                            vlo: n[3] as u8,
                        };
                        if !o.bits.add(f) {
                            return Err(form.bad(b"too many fields"));
                        }
                        o.width += (n[0] - n[1] + 1) as u32;
                        if single {
                            left = 0;
                        } else {
                            v = field.next;
                            left -= 1;
                        }
                    }
                }
                b":width" => {
                    let node = form.get(system, v)?;
                    let w = form.integer(&node)?;
                    if !(1..=63).contains(&w) {
                        return Err(form.bad(b":width takes 1-63"));
                    }
                    o.width = w as u32;
                }
                b":signed" => o.signed = true,
                b":scale" => {
                    let node = form.get(system, v)?;
                    let s = form.integer(&node)?;
                    if !(1..=4096).contains(&s) {
                        return Err(form.bad(b":scale takes a positive number"));
                    }
                    o.scale = s as u32;
                }
                b":not" => {
                    while left > 0 {
                        let node = form.get(system, v)?;
                        if o.not_count == NOTS {
                            return Err(form.bad(b"too many values in :not"));
                        }
                        o.nots[o.not_count] = form.integer(&node)?;
                        o.not_count += 1;
                        v = node.next;
                        left -= 1;
                    }
                }
                b":values" => {
                    while left > 0 {
                        let node = form.get(system, v)?;
                        if o.value_count == VALUES {
                            return Err(form.bad(b"too many values in :values"));
                        }
                        o.values[o.value_count] = form.integer(&node)?;
                        o.value_count += 1;
                        v = node.next;
                        left -= 1;
                    }
                }
                b":range" => {
                    let lo = form.get(system, v)?;
                    if left < 2 {
                        return Err(form.bad(b":range takes LO HI"));
                    }
                    let hi = form.get(system, lo.next)?;
                    o.range = Some((form.integer(&lo)?, form.integer(&hi)?));
                }
                b":part-of" => {
                    let node = form.get(system, v)?;
                    o.part_of = form.name(system, &node)?;
                }
                _ => return Err(form.bad(b"unknown operand attribute")),
            }
        }
        if o.width == 0 {
            return Err(form.bad(b"an operand needs :bits or :width"));
        }
        self.operands[self.operand_count] = o;
        self.operand_count += 1;
        Ok(())
    }

    fn operand_number(form: &mut Form, node: &Node) -> Result<u8, Problem> {
        let v = form.integer(node)?;
        if v < 0 || v > 7 {
            return Err(form.bad(b"an operand number is 0 to 7"));
        }
        Ok(v as u8)
    }

    fn qualified(
        system: &mut System,
        form: &mut Form,
        node: &Node,
    ) -> Result<(Name, Name), Problem> {
        let mut text = [0u8; 64];
        if node.kind != Kind::Symbol {
            return Err(form.bad(b"expected TABLE::NAME"));
        }
        let n = form.text(system, node, &mut text)?;
        let t = &text[..n];
        let mut i = 0;
        while i + 1 < t.len() && !(t[i] == b':' && t[i + 1] == b':') {
            i += 1;
        }
        if i == 0 || i + 2 >= t.len() {
            return Err(form.bad(b"expected TABLE::NAME"));
        }
        match (Name::new(&t[..i]), Name::new(&t[i + 2..])) {
            (Some(a), Some(b)) => Ok((a, b)),
            _ => Err(form.bad(b"a name is longer than 24 bytes")),
        }
    }

    fn row(
        &mut self,
        system: &mut System,
        form: &mut Form,
        root: &Node,
        alias: bool,
    ) -> Result<(), Problem> {
        if self.table_count == 0 {
            return Err(form.bad(b"a row before any table"));
        }
        if self.row_count == ROWS {
            return Err(form.bad(b"too many rows"));
        }
        let t = self.table_count - 1;
        let mut r = Row::new();
        r.table = t as u16;
        r.alias = alias;
        let head = form.get(system, root.first)?;
        if root.children < 5 {
            return Err(form.bad(b"a row is (insn NAME (OPERANDS) MATCH MASK ...)"));
        }
        let name_node = form.get(system, head.next)?;
        r.name = form.name(system, &name_node)?;
        let list = form.get(system, name_node.next)?;
        if list.kind != Kind::List {
            return Err(form.bad(b"a row needs an operand list"));
        }
        let mut at = list.first;
        while at != NO_NODE {
            let node = form.get(system, at)?;
            let n = form.name(system, &node)?;
            let index = match self.operand(n.get()) {
                Some(i) => i,
                None => {
                    return Err(unknown(&[
                        b"row ",
                        self.tables[t].name.get(),
                        b"::",
                        r.name.get(),
                        b" uses unknown operand `",
                        n.get(),
                        b"`",
                    ]));
                }
            };
            if r.operand_count == ROW_OPERANDS {
                return Err(form.bad(b"too many operands in a row"));
            }
            r.operands[r.operand_count] = index as u16;
            r.operand_count += 1;
            at = node.next;
        }
        let matched = form.get(system, list.next)?;
        let mask = form.get(system, matched.next)?;
        let (m, wide) = Set::hex(form, &matched)?;
        let (k, wide2) = Set::hex(form, &mask)?;
        if wide != wide2 || m & !k != 0 {
            return Err(form
                .bad(b"MATCH and MASK must have the same width, and MATCH no bits outside MASK"));
        }
        r.matched = m;
        r.mask = k;
        r.wide = wide;
        let mut attributes = Attributes::new(mask.next);
        while let Some(a) = form.attribute(system, &mut attributes)? {
            let v = a.first;
            if a.count == 0 {
                return Err(form.bad(b"a row attribute needs a value"));
            }
            let value = form.get(system, v)?;
            match a.key() {
                b":of" => {
                    let (table, row) = Set::qualified(system, form, &value)?;
                    r.of_table = table;
                    r.of_row = row;
                }
                b":same" => {
                    if a.count != 2 || r.same_count == SAME {
                        return Err(form.bad(b":same takes two operands"));
                    }
                    let other = form.get(system, value.next)?;
                    let a = form.name(system, &value)?;
                    let b = form.name(system, &other)?;
                    match (self.operand(a.get()), self.operand(b.get())) {
                        (Some(x), Some(y)) => {
                            r.same[r.same_count] = (x as u16, y as u16);
                            r.same_count += 1;
                        }
                        _ => {
                            return Err(unknown(&[
                                b"row ",
                                r.name.get(),
                                b": :same names an unknown operand",
                            ]));
                        }
                    }
                }
                b":slot" => r.slot = form.name(system, &value)?,
                b":requires" => {
                    let mut f = v;
                    let mut left = a.count;
                    while left > 0 {
                        let node = form.get(system, f)?;
                        if r.requires_count == REQUIRES {
                            return Err(form.bad(b"too many features in :requires"));
                        }
                        r.requires[r.requires_count] = form.name(system, &node)?;
                        r.requires_count += 1;
                        f = node.next;
                        left -= 1;
                    }
                }
                b":compresses" => {
                    if self.compress_count == COMPRESSES {
                        return Err(form.bad(b"too many :compresses maps"));
                    }
                    if r.wide || a.count != 1 {
                        return Err(form.bad(b":compresses names one full row, on a 16-bit row"));
                    }
                    let long = form.name(system, &value)?;
                    self.compresses[self.compress_count] = Compress::new(long, r.name);
                    self.compress_count += 1;
                }
                b":from" | b":equal" | b":fixed" => {
                    if self.compress_count == 0
                        || self.compresses[self.compress_count - 1].short != r.name
                    {
                        return Err(form.bad(b":from, :equal and :fixed follow :compresses"));
                    }
                    let c = self.compress_count - 1;
                    self.compress_part(system, form, a.key(), v, a.count, c)?;
                }
                _ => return Err(form.bad(b"unknown row attribute")),
            }
        }
        if alias && r.of_row.is_empty() {
            return Err(form.bad(b"an alias needs {:of TABLE::NAME}"));
        }
        self.rows[self.row_count] = r;
        self.row_count += 1;
        self.tables[t].row_count += 1;
        if alias {
            self.tables[t].alias_count += 1;
        }
        Ok(())
    }

    fn scr(&mut self, system: &mut System, form: &mut Form, root: &Node) -> Result<(), Problem> {
        let head = form.get(system, root.first)?;
        if head.next == NO_NODE {
            return Err(form.bad(b"(scr INSN {NAME NUMBER, ...})"));
        }
        let insn_node = form.get(system, head.next)?;
        let insn = form.name(system, &insn_node)?;
        let at = insn_node.next;
        if at == NO_NODE {
            return Err(form.bad(b"(scr INSN {NAME NUMBER, ...})"));
        }
        let m = form.get(system, at)?;
        if !is_map(&m) || m.next != NO_NODE {
            return Err(form.bad(b"(scr INSN {NAME NUMBER, ...})"));
        }
        let mut map = m.first;
        while map != NO_NODE {
            let n = form.get(system, map)?;
            if n.next == NO_NODE {
                return Err(form.bad(b"(scr INSN {NAME NUMBER, ...})"));
            }
            let number = form.get(system, n.next)?;
            map = number.next;
            if self.scr_count == SCRS {
                return Err(form.bad(b"too many special registers"));
            }
            let value = form.integer(&number)?;
            if !(0..=31).contains(&value) {
                return Err(form.bad(b"a special register number is 0-31"));
            }
            self.scrs[self.scr_count] = Scr {
                insn,
                name: form.name(system, &n)?,
                number: value as u32,
            };
            self.scr_count += 1;
        }
        Ok(())
    }

    fn table_form(&mut self, system: &mut System, form: &mut Form) -> Result<(), Problem> {
        let root = form.get(system, 0)?;
        let mut word = [0u8; 24];
        let k = form.keyword(system, &root, &mut word)?;
        match &word[..k] {
            b"table" => self.header(system, form, &root),
            b"insn" | b"alias" => self.row(system, form, &root, word[0] == b'a'),
            b"scr" => self.scr(system, form, &root),
            b"modified" => self.modified_form(system, form, &root),
            _ => Err(form.bad(b"expected table, insn, alias, scr or modified")),
        }
    }
}

fn base_bit(name: &[u8]) -> u8 {
    match name {
        b"rv32" => RV32,
        b"rv64" => RV64,
        b"rv32e" => RV32E,
        b"rv64y" => RV64Y,
        b"rv32y" => RV32Y,
        _ => 0,
    }
}

fn code(e: Error) -> &'static [u8] {
    e.code().as_bytes()
}

fn is_delim(b: u8) -> bool {
    b <= b' '
        || b == b','
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
}

fn module_held(m: &[u8], target: &Target, y: bool) -> bool {
    match m {
        b"i" => true,
        b"y" => y,
        b"zcy" => y && target.has(b"zcy"),
        b"v" => {
            target.has(b"v")
                || target.has(b"zve32x")
                || target.has(b"zve32f")
                || target.has(b"zve64x")
                || target.has(b"zve64f")
                || target.has(b"zve64d")
        }
        b"system" | b"s" | b"aliases" => true,
        b"xcheriot" => target.capabilities.cheriot_hardware(),
        _ => target.has(m),
    }
}

fn next_token<'a>(bytes: &'a [u8], i: &mut usize) -> &'a [u8] {
    let start = *i;
    while *i < bytes.len() && !is_delim(bytes[*i]) {
        *i += 1;
    }
    &bytes[start..*i]
}

fn reading(e: Error, what: &[u8], form: u32) -> Problem {
    match e {
        Error::Window(_) => Problem::new(b"C006", &[b"cannot read ", what]),
        _ => {
            let mut n = [0u8; 12];
            let k = decimal(form as u64, &mut n);
            Problem::new(
                code(e),
                &[what, b", form ", &n[..k], b": ", e.message().as_bytes()],
            )
        }
    }
}

fn shape(parts: &[&[u8]]) -> Problem {
    Problem::new(b"E002", parts)
}

fn skip_value(bytes: &[u8], i: &mut usize) {
    let len = bytes.len();
    skip_ws_and_comments(bytes, i);
    if *i >= len {
        return;
    }
    let ch = bytes[*i];
    if ch == b'"' {
        *i += 1;
        while *i < len {
            if bytes[*i] == b'\\' && *i + 1 < len {
                *i += 2;
            } else if bytes[*i] == b'"' {
                *i += 1;
                break;
            } else {
                *i += 1;
            }
        }
    } else if ch == b'[' || ch == b'(' || ch == b'{' {
        let mut depth = 0usize;
        while *i < len {
            let b = bytes[*i];
            if b == b'"' {
                skip_value(bytes, i);
                continue;
            }
            if b == b';' {
                skip_ws_and_comments(bytes, i);
                continue;
            }
            if b == b'[' || b == b'(' || b == b'{' {
                depth += 1;
            } else if b == b']' || b == b')' || b == b'}' {
                depth = depth.saturating_sub(1);
                *i += 1;
                if depth == 0 {
                    break;
                }
                continue;
            }
            *i += 1;
        }
    } else {
        let _ = next_token(bytes, i);
    }
}

fn skip_ws_and_comments(bytes: &[u8], i: &mut usize) {
    let len = bytes.len();
    while *i < len {
        let b = bytes[*i];
        if b <= b' ' || b == b',' {
            *i += 1;
        } else if b == b';' {
            while *i < len && bytes[*i] != b'\n' {
                *i += 1;
            }
        } else {
            break;
        }
    }
}

fn unknown(parts: &[&[u8]]) -> Problem {
    Problem::new(b"E003", parts)
}
