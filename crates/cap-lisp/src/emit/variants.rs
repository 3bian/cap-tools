// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};
use crate::types::types::{tag_bytes, text};

use super::{Lower, Place, Value};

impl Lower {
    pub(super) fn keyword_case(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        ty: Ty,
    ) -> Result<Option<i128>, Error> {
        if node.kind != Kind::Symbol || ty == UNKNOWN {
            return Ok(None);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, node, &mut t)?;
        if n < 2 || t[0] != b':' {
            return Ok(None);
        }
        let variant = match self.check.types.tag_variant(system, ty)? {
            Some(v) => v,
            None => return Ok(None),
        };
        Ok(
            match self.check.types.variant_case(system, variant, &t[1..n])? {
                Some(c) => Some(c.0 as i128),
                None => None,
            },
        )
    }

    fn made_zero(&mut self, system: &mut System, out: &mut Output, ty: Ty) -> Result<Value, Error> {
        let dst = self.made_zero_at(system, out, ty)?;
        self.load_place(system, out, Place::new(dst, 0, ty))
    }

    fn made_zero_at(
        &mut self,
        system: &mut System,
        out: &mut Output,
        ty: Ty,
    ) -> Result<u32, Error> {
        let info = self.info(system, ty)?;
        let align = if info.align < self.xlen {
            self.xlen
        } else {
            info.align
        };
        let dst = self.temporary(system, out, info.size, align)?;
        self.zero_fill(system, out, dst, info.size, align)?;
        Ok(dst)
    }

    pub(super) fn make_variant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        dst: u32,
        ty: Ty,
        part: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let vector = nodes.get(system, part)?;
        let case_node = nodes.get(system, vector.first)?;
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &case_node, &mut t)?;
        let (number, at, width) = match self.check.types.variant_case(system, ty, &t[1..n])? {
            Some(c) => c,
            None => return Ok(true),
        };
        let info = self.info(system, ty)?;
        if number != 0 {
            let r = self.li(system, out, number as i128)?;
            self.raw_store(system, out, tag_bytes(info.count), r, dst, 0)?;
        }
        let first = info.first + at + 1;
        let values = case_node.next;
        let map = if values == NO_NODE {
            None
        } else {
            let v = nodes.get(system, values)?;
            if cap_common::lisp::shape::is_map(&v) && width > 0 {
                Some(v)
            } else {
                None
            }
        };
        let mut j = 0u64;
        let mut value = match map {
            Some(m) => m.first,
            None => values,
        };
        while value != NO_NODE {
            let mut f = None;
            if map.is_some() {
                let key = nodes.get(system, value)?;
                let mut k = [0u8; NAME_BYTES];
                let kl = text(system, nodes, &key, &mut k)?;
                let mut i = 0u64;
                while i < width as u64 {
                    let field = self.check.types.case(system, first + i)?;
                    if kl > 1 && field.name == self.check.types.find_word(system, &k[1..kl])? {
                        f = Some(field);
                        break;
                    }
                    i += 1;
                }
                value = key.next;
            } else if j < width as u64 {
                f = Some(self.check.types.case(system, first + j)?);
            }
            let next = nodes.get(system, value)?.next;
            if let Some(field) = f {
                let place = Place::new(dst, field.offset / 8, field.ty);
                let v = self.expression(system, nodes, out, value, field.ty, report)?;
                if v == Value::Never {
                    return Ok(false);
                }
                if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = v {
                    self.store_place(system, out, place, v)?;
                }
            }
            j += 1;
            value = next;
        }
        Ok(true)
    }

    pub(super) fn question(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, index)?.first;
        let e = nodes.get(system, head)?.next;
        let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
        if et == UNKNOWN {
            return Ok(Value::Unit);
        }
        let einfo = self.info(system, et)?;
        let result = self.result;
        let rinfo = self.info(system, result)?;
        if einfo.shape == Shape::Option {
            let (a, flag, _) = match self.option_flag(system, nodes, out, e, false, report)? {
                Some(x) => x,
                None => return Ok(Value::Never),
            };
            let inner = einfo.element;
            let i = self.info(system, inner)?;
            let offset = if einfo.size == i.size {
                0
            } else if i.align < 1 {
                1
            } else {
                i.align
            };
            let empty = self.label();
            let done = self.label();
            self.branch_zero(system, out, flag, empty)?;
            let value = self.load_place(system, out, Place::new(a, offset, inner))?;
            self.jump(system, out, done)?;
            self.put_label(system, out, empty)?;
            let none = self.made_zero(system, out, result)?;
            self.return_with(system, out, none)?;
            self.put_label(system, out, done)?;
            return Ok(value);
        }
        let base = match self.aggregate(system, nodes, out, e, report)? {
            Some(b) => b,
            None => {
                self.unsupported(system, nodes, report, e, b"a result not in memory here")?;
                return Ok(Value::Unit);
            }
        };
        let ok = self.check.types.case(system, einfo.first + 1)?;
        let err = self.check.types.case(system, einfo.first + 3)?;
        let mut tag_place = base;
        tag_place.ty = self.check.types.tag_type(system, et)?;
        let tag = match self.load_place(system, out, tag_place)? {
            Value::Reg(r) => r,
            _ => return Ok(Value::Never),
        };
        let good = self.label();
        self.branch_zero(system, out, tag, good)?;
        let dst = self.made_zero_at(system, out, result)?;
        let one = self.li(system, out, 1)?;
        self.raw_store(system, out, 1, one, dst, 0)?;
        let rerr = self.check.types.case(system, rinfo.first + 3)?;
        let mut from = base;
        from.ty = err.ty;
        from.offset += err.offset / 8;
        let v = self.load_place(system, out, from)?;
        if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = v {
            self.store_place(system, out, Place::new(dst, rerr.offset / 8, err.ty), v)?;
        }
        let made = self.load_place(system, out, Place::new(dst, 0, result))?;
        self.return_with(system, out, made)?;
        self.put_label(system, out, good)?;
        let mut p = base;
        p.ty = ok.ty;
        p.offset += ok.offset / 8;
        self.load_place(system, out, p)
    }

    pub(super) fn tag_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        let head = nodes.get(system, index)?.first;
        let e = nodes.get(system, head)?.next;
        if ty == UNKNOWN {
            return Ok(Value::Unit);
        }
        let mut base = match self.aggregate(system, nodes, out, e, report)? {
            Some(b) => b,
            None => {
                self.unsupported(system, nodes, report, e, b"a variant not in memory here")?;
                return Ok(Value::Unit);
            }
        };
        base.ty = ty;
        self.load_place(system, out, base)
    }

    pub(super) fn variant_field(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: Place,
        selector: &[u8],
    ) -> Result<Option<Place>, Error> {
        let (_, f) = match self.check.types.select(system, base.ty, selector)? {
            Some(x) => x,
            None => return Ok(None),
        };
        let mut dot = 0;
        while dot < selector.len() && selector[dot] != b'.' {
            dot += 1;
        }
        let number = match self
            .check
            .types
            .variant_case(system, base.ty, &selector[..dot])?
        {
            Some(c) => c.0,
            None => return Ok(None),
        };
        let tag_ty = self.check.types.tag_type(system, base.ty)?;
        let mut tag_place = base;
        tag_place.ty = tag_ty;
        if let Value::Reg(tag) = self.load_place(system, out, tag_place)? {
            let k = if number == 0 {
                0
            } else {
                self.li(system, out, number as i128)?
            };
            self.trap_branch(system, out, b"bne", tag, k, Trap::T11)?;
        }
        let mut p = base;
        p.ty = f.ty;
        p.offset += f.offset / 8;
        Ok(Some(p))
    }
}
