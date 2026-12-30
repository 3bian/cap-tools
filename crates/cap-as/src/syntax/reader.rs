// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::system::System;
use cap_common::text::names::Names;
use cap_common::window::input::Input;
use crate::fault::Fault;
use super::shape::{PAIRS, attributes, old_shape};
use super::statement::{
    Expr, Form, HERE, Kind as OperandKind, NO_SYMBOL, Operand, Operator, Statement,
};

pub struct Reader {
    pub lisp: Lisp,
    pub nodes: Nodes,
    pending: u32,
}

impl Reader {
    pub fn expr(
        &mut self,
        system: &mut System,
        names: &mut Names,
        directory: &[u8],
        node: &Node,
    ) -> Result<Expr, Fault> {
        match node.kind {
            Kind::Integer => {
                let v = node.value as i64;
                Ok(Expr::number(if node.negative {
                    v.wrapping_neg()
                } else {
                    v
                }))
            }
            Kind::Symbol => {
                let mut t = [0u8; 1024];
                let n = self.text(system, node, &mut t)?;
                Ok(Expr::symbol(intern(system, names, directory, &t[..n])?))
            }
            Kind::List => {
                if node.first == NO_NODE {
                    return Err(bad(node, b"expected an expression"));
                }
                let head = self.node(system, node.first)?;
                if head.kind != Kind::Symbol {
                    return Err(bad(node, b"expected an expression"));
                }
                let mut t = [0u8; 64];
                let n = self.text(system, &head, &mut t)?;
                let word = &t[..n];
                if word == b"here" {
                    if head.next != NO_NODE {
                        return Err(bad(node, b"(here) takes nothing"));
                    }
                    return Ok(Expr::symbol(HERE));
                }
                if word == b"+" || word == b"-" {
                    if head.next == NO_NODE {
                        return Err(bad(node, b"expected (+ A B) or (- A B)"));
                    }
                    let a = self.node(system, head.next)?;
                    let left = self.expr(system, names, directory, &a)?;
                    if a.next == NO_NODE {
                        if word == b"-" {
                            return match Expr::number(0).combine(left, true) {
                                Some(e) => Ok(e),
                                None => Err(bad(node, b"cannot negate this expression")),
                            };
                        }
                        return Ok(left);
                    }
                    let b = self.node(system, a.next)?;
                    if b.next != NO_NODE {
                        return Err(bad(node, b"expected (+ A B) or (- A B)"));
                    }
                    let right = self.expr(system, names, directory, &b)?;
                    return match left.combine(right, word == b"-") {
                        Some(e) => Ok(e),
                        None => Err(bad(node, b"the expression has too many symbols")),
                    };
                }
                if n > 1 && word[0] == b'%' {
                    let operator = match Operator::parse(&word[1..]) {
                        Some(o) => o,
                        None => {
                            return Err(Fault::new(
                                b"A004",
                                &[b"unknown relocation operator ", word],
                                node.start,
                                node.length,
                            ));
                        }
                    };
                    if head.next == NO_NODE {
                        return Err(bad(node, b"expected (%OPERATOR SYMBOL [ADDEND])"));
                    }
                    let s = self.node(system, head.next)?;
                    let mut e = self.expr(system, names, directory, &s)?;
                    if s.next != NO_NODE {
                        let a = self.node(system, s.next)?;
                        if a.next != NO_NODE || a.kind != Kind::Integer {
                            return Err(bad(node, b"expected (%OPERATOR SYMBOL [ADDEND])"));
                        }
                        let v = a.value as i64;
                        e.addend =
                            e.addend
                                .wrapping_add(if a.negative { v.wrapping_neg() } else { v });
                    }
                    if e.operator != Operator::None {
                        return Err(bad(node, b"relocation operators do not nest"));
                    }
                    e.operator = operator;
                    return Ok(e);
                }
                Err(bad(node, b"expected an expression"))
            }
            _ => Err(bad(node, b"expected an operand")),
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.lisp.input.finish();
    }

    fn holder(
        &mut self,
        system: &mut System,
        names: &mut Names,
        directory: &[u8],
        at: u32,
        out: &mut Statement,
    ) -> Result<bool, Fault> {
        let old = match old_shape(system, &mut self.nodes, at) {
            Ok(o) => o,
            Err(e) => return Err(reading(e, self.lisp.position)),
        };
        if old {
            let n = self.node(system, at)?;
            return Err(bad(
                &n,
                b"attributes are a map, {:flags \"ax\" :type \"nobits\"}, and none is {} (task 7.19.2)",
            ));
        }
        let mut pairs = [(0u32, 0u32); PAIRS];
        let count = match attributes(system, &mut self.nodes, at, &mut pairs) {
            Ok(Some(c)) => c,
            Ok(None) => return Ok(false),
            Err(e) => return Err(reading(e, self.lisp.position)),
        };
        let mut i = 0;
        while i < count {
            let k = self.node(system, pairs[i].0)?;
            let mut t = [0u8; 64];
            let kn = self.text(system, &k, &mut t)?;
            let key = intern(system, names, directory, &t[..kn])?;
            let pushed = if pairs[i].1 == NO_NODE {
                let mut o = Operand::expr(Expr::number(1));
                o.key = key;
                out.push(o)
            } else {
                let v = self.node(system, pairs[i].1)?;
                if v.kind == Kind::Text {
                    let mut s = [0u8; 1024];
                    let sn = self.text(system, &v, &mut s)?;
                    out.push_text(&s[..sn], key)
                } else if v.kind == Kind::List {
                    let mut item = v.first;
                    let mut ok = true;
                    while item != NO_NODE && ok {
                        let x = self.node(system, item)?;
                        let mut o = self.operand(system, names, directory, &x)?;
                        o.key = key;
                        ok = out.push(o);
                        item = x.next;
                    }
                    ok
                } else {
                    let mut o = self.operand(system, names, directory, &v)?;
                    o.key = key;
                    out.push(o)
                }
            };
            if !pushed {
                return Err(bad(&k, b"too many attributes"));
            }
            i += 1;
        }
        Ok(true)
    }

    fn is(&mut self, system: &mut System, node: &Node, word: &[u8]) -> Result<bool, Fault> {
        match self.nodes.is(system, node, word) {
            Ok(b) => Ok(b),
            Err(e) => Err(reading(e, node.start)),
        }
    }

    pub fn new(system: &mut System, directory: &[u8], input: Input) -> Result<Reader, Fault> {
        let nodes = match Nodes::new(system, directory, 4) {
            Ok(n) => n,
            Err(e) => return Err(reading(e, Position::new())),
        };
        Ok(Reader {
            lisp: Lisp::new(input, 0, Limits::new()),
            nodes,
            pending: NO_NODE,
        })
    }

    pub fn next(
        &mut self,
        system: &mut System,
        names: &mut Names,
        directory: &[u8],
        out: &mut Statement,
    ) -> Result<bool, Fault> {
        if self.pending != NO_NODE {
            let idx = self.pending;
            let form_node = self.node(system, idx)?;
            self.pending = form_node.next;
            self.read_form(system, names, directory, form_node, out)?;
            return Ok(true);
        }
        loop {
            match self.lisp.run(system, &mut self.nodes) {
                Ok(true) => {}
                Ok(false) => return Ok(false),
                Err(e) => return Err(reading(e, self.lisp.at)),
            }
            let root = self.node(system, 0)?;
            if root.kind == Kind::List && root.first != NO_NODE {
                let head = self.node(system, root.first)?;
                if head.kind == Kind::Symbol {
                    let mut word = [0u8; 16];
                    if let Ok(n) = self.text(system, &head, &mut word)
                        && &word[..n] == b"ns"
                    {
                        continue;
                    }
                }
            }
            self.read_form(system, names, directory, root, out)?;
            return Ok(true);
        }
    }

    fn node(&mut self, system: &mut System, index: u32) -> Result<Node, Fault> {
        match self.nodes.get(system, index) {
            Ok(n) => Ok(n),
            Err(e) => Err(reading(e, self.lisp.position)),
        }
    }

    fn operand(
        &mut self,
        system: &mut System,
        names: &mut Names,
        directory: &[u8],
        node: &Node,
    ) -> Result<Operand, Fault> {
        if node.kind == Kind::List && node.first != NO_NODE {
            let head = self.node(system, node.first)?;
            if head.kind == Kind::Symbol && self.is(system, &head, b"mem")? {
                if head.next == NO_NODE {
                    return Err(bad(node, b"expected (mem BASE OFFSET)"));
                }
                let base = self.node(system, head.next)?;
                let b = self.expr(system, names, directory, &base)?;
                if !b.is_name() {
                    return Err(bad(&base, b"the base of mem must be a register"));
                }
                let offset = if base.next == NO_NODE {
                    Expr::number(0)
                } else {
                    let o = self.node(system, base.next)?;
                    if o.next != NO_NODE {
                        return Err(bad(node, b"expected (mem BASE OFFSET)"));
                    }
                    self.expr(system, names, directory, &o)?
                };
                let mut op = Operand::expr(offset);
                op.kind = OperandKind::Mem;
                op.base = b.plus;
                return Ok(op);
            }
        }
        Ok(Operand::expr(self.expr(system, names, directory, node)?))
    }

    fn read_form(
        &mut self,
        system: &mut System,
        names: &mut Names,
        directory: &[u8],
        root: Node,
        out: &mut Statement,
    ) -> Result<(), Fault> {
        out.clear(Form::Instruction);
        out.at = root.start;
        out.length = root.length;
        out.node = root.id;
        if root.kind != Kind::List || root.first == NO_NODE {
            if root.start.line == 1 {
                let mut tok = [0u8; 32];
                if let Ok(len) = self.text(system, &root, &mut tok)
                    && len > 0
                    && (tok[0] == b'.' || tok[0] == b'#')
                {
                    return Err(bad(
                        &root,
                        b"expected a CAP LISP form (looks like GNU assembly; pass --gnu or use cap-cc / cap-lang-asm)",
                    ));
                }
            }
            return Err(bad(&root, b"expected a label, directive or instruction"));
        }
        let head = self.node(system, root.first)?;
        if head.kind != Kind::Symbol {
            return Err(bad(&head, b"expected a mnemonic or directive name"));
        }
        let mut word = [0u8; 64];
        let n = self.text(system, &head, &mut word)?;
        let name = &word[..n];
        if name == b"asm-section" {
            out.form = Form::Directive;
            let _ = out.set_name(b".section");
            let mut at = head.next;
            if at == NO_NODE {
                return Err(bad(&root, b"expected (asm-section NAME [ATTRS] FORM...)"));
            }
            let sec_node = self.node(system, at)?;
            if sec_node.kind == Kind::Text {
                let mut t = [0u8; crate::syntax::statement::TEXT];
                let k = self.text(system, &sec_node, &mut t)?;
                if !out.push_text(&t[..k], NO_SYMBOL) {
                    return Err(bad(&sec_node, b"too many operands"));
                }
            } else {
                let o = self.operand(system, names, directory, &sec_node)?;
                if !out.push(o) {
                    return Err(bad(&sec_node, b"too many operands"));
                }
            }
            at = sec_node.next;
            if at != NO_NODE && self.holder(system, names, directory, at, out)? {
                at = self.node(system, at)?.next;
            }
            self.pending = at;
            return Ok(());
        }
        if !out.set_name(name) {
            return Err(bad(&head, b"the name is too long"));
        }
        let form = if name == b"label" {
            Form::Label
        } else if name == b"asm-text" {
            Form::AsmText
        } else if n > 1 && name[0] == b'.' {
            Form::Directive
        } else {
            Form::Instruction
        };
        out.form = form;
        let mut at = head.next;
        while at != NO_NODE {
            let item = self.node(system, at)?;
            if form != Form::Instruction && self.holder(system, names, directory, at, out)? {
                at = item.next;
                continue;
            }
            if item.kind == Kind::Text {
                let mut t = [0u8; crate::syntax::statement::TEXT];
                let k = self.text(system, &item, &mut t)?;
                if !out.push_text(&t[..k], NO_SYMBOL) {
                    return Err(bad(&item, b"too many operands"));
                }
            } else {
                let o = self.operand(system, names, directory, &item)?;
                if !out.push(o) {
                    return Err(bad(&item, b"too many operands"));
                }
            }
            at = item.next;
        }
        if form == Form::Label && (out.count != 1 || !out.operands[0].expr.is_name()) {
            return Err(bad(&root, b"expected (label NAME)"));
        }
        if name == b".file" {
            return Err(bad(
                &root,
                b"assembly LISP names the file in each line row: (.loc \"FILE\" LINE COL)",
            ));
        }
        if name == b".loc" && (out.count == 0 || out.operands[0].kind != OperandKind::Text) {
            return Err(bad(&root, b"expected (.loc \"FILE\" LINE COL)"));
        }
        Ok(())
    }

    pub fn rewind(&mut self) {
        self.lisp.restart();
        self.pending = NO_NODE;
    }

    fn text(&mut self, system: &mut System, node: &Node, out: &mut [u8]) -> Result<usize, Fault> {
        match self.nodes.text(system, node, out) {
            Ok(n) if n <= out.len() => Ok(n),
            Ok(_) => Err(bad(node, b"text is too long")),
            Err(e) => Err(reading(e, node.start)),
        }
    }
}

fn bad(node: &Node, text: &[u8]) -> Fault {
    Fault::new(b"E002", &[text], node.start, node.length)
}

pub fn intern(
    system: &mut System,
    names: &mut Names,
    directory: &[u8],
    text: &[u8],
) -> Result<u32, Fault> {
    match names.add(system, directory, text) {
        Ok(n) => Ok(n.index),
        Err(e) => Err(Fault::bare(
            e.code().as_bytes(),
            &[b"names could not be stored"],
        )),
    }
}

fn reading(e: Error, at: Position) -> Fault {
    Fault::new(e.code().as_bytes(), &[e.message().as_bytes()], at, 1)
}
