// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::Check;
use crate::report::Report;
use crate::shape::shape;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{DECIMAL, INTEGER, Shape, Ty, UNKNOWN};
use crate::types::types::{NEVER, UNIT, text};

pub(crate) fn keyword(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    t: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    if node.kind != Kind::Symbol {
        return Ok(0);
    }
    let n = text(system, nodes, node, t)?;
    if n < 2 || t[0] != b':' {
        return Ok(0);
    }
    t.copy_within(1..n, 0);
    Ok(n - 1)
}

impl Check {
    pub(crate) fn is_result(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(false);
        }
        if self.types.info(system, ty)?.shape != Shape::Variant {
            return Ok(false);
        }
        let mut t = [0u8; 512];
        let n = self.types.text(system, ty, &mut t)?;
        Ok(n > 8 && &t[..8] == b"(result ")
    }

    pub(crate) fn case_keyword(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        variant: Ty,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<u64>, Error> {
        let node = nodes.get(system, index)?;
        let mut k = [0u8; NAME_BYTES];
        let n = keyword(system, nodes, &node, &mut k)?;
        let mut vt = [0u8; 512];
        let vn = self.types.text(system, variant, &mut vt)?;
        if n == 0 {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                index,
                &[b"a case of `", &vt[..vn], b"` is a keyword, as :name"],
            )?;
            return Ok(None);
        }
        match self.types.variant_case(system, variant, &k[..n])? {
            Some((number, _, _)) => Ok(Some(number)),
            None => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    index,
                    &[b"`", &vt[..vn], b"` has no case `:", &k[..n], b"`"],
                )?;
                Ok(None)
            }
        }
    }

    pub(crate) fn tag_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if head.next == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"`tag` takes one variant, (tag v)"],
            )?;
            return Ok(UNKNOWN);
        }
        let t = self.type_of(system, nodes, head.next, report)?;
        let rest = nodes.get(system, head.next)?.next;
        if rest != NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"`tag` takes one variant, (tag v)"],
            )?;
        }
        if t == UNKNOWN || t == NEVER {
            return Ok(UNKNOWN);
        }
        let v = self.pointee(system, t)?;
        if v != UNKNOWN
            && v != INTEGER
            && v != DECIMAL
            && self.types.info(system, v)?.shape == Shape::Variant
        {
            return self.types.tag_type(system, v);
        }
        let mut tt = [0u8; 512];
        let tn = self.type_name(system, t, &mut tt)?;
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            head.next,
            &[b"`tag` takes a variant; this is ", &tt[..tn]],
        )?;
        Ok(UNKNOWN)
    }

    pub(crate) fn compare_keywords(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<(), Error> {
        let variant = self.types.tag_variant(system, ty)?;
        let mut at = first;
        while at != NO_NODE {
            let node = nodes.get(system, at)?;
            let mut k = [0u8; NAME_BYTES];
            if keyword(system, nodes, &node, &mut k)? > 0 {
                match variant {
                    Some(v) => {
                        self.case_keyword(system, nodes, v, at, report)?;
                    }
                    None => {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            at,
                            &[b"a keyword compares only with a variant's tag, as (eq (tag v) :case)"],
                        )?;
                    }
                }
            }
            at = node.next;
        }
        Ok(())
    }

    pub(crate) fn make_variant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        ty: Ty,
        first: u32,
        count: u64,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let mut tt = [0u8; 512];
        let tn = self.types.text(system, ty, &mut tt)?;
        let part = if count == 1 {
            nodes.get(system, first)?
        } else {
            nodes.get(system, head.parent)?
        };
        if count != 1 || !shape::is_vector(&part) || part.first == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                if count == 1 { first } else { head.parent },
                &[
                    b"a variant is made from a vector, (make ",
                    &tt[..tn],
                    b" [:case {:field value, ...}]) or [:case value ...]",
                ],
            )?;
            let mut at = first;
            while at != NO_NODE {
                self.type_from(system, nodes, at, report)?;
                at = nodes.get(system, at)?.next;
            }
            return Ok(ty);
        }
        let case_index = part.first;
        let case_node = nodes.get(system, case_index)?;
        let mut k = [0u8; NAME_BYTES];
        let kn = keyword(system, nodes, &case_node, &mut k)?;
        let found = if kn == 0 {
            None
        } else {
            self.types.variant_case(system, ty, &k[..kn])?
        };
        let (at_entry, width) = match found {
            Some((_, at, width)) => (at, width),
            None => {
                self.case_keyword(system, nodes, ty, case_index, report)?;
                self.type_from(system, nodes, case_node.next, report)?;
                return Ok(ty);
            }
        };
        let base = self.types.info(system, ty)?.first + at_entry + 1;
        let values = case_node.next;
        let mut given = 0u64;
        let mut at = values;
        while at != NO_NODE {
            given += 1;
            at = nodes.get(system, at)?.next;
        }
        let map = if values == NO_NODE {
            None
        } else {
            let v = nodes.get(system, values)?;
            if given == 1 && shape::is_map(&v) {
                Some(v)
            } else {
                None
            }
        };
        if let Some(m) = map {
            let mut seen = 0u64;
            let mut at = m.first;
            while at != NO_NODE {
                let name = nodes.get(system, at)?;
                let value = name.next;
                let mut f = [0u8; NAME_BYTES];
                let fl = keyword(system, nodes, &name, &mut f)?;
                let mut j = 0u64;
                let mut fty = UNKNOWN;
                while fl > 0 && j < width as u64 {
                    let field = self.types.case(system, base + j)?;
                    if field.name == self.types.find_word(system, &f[..fl])? {
                        fty = field.ty;
                        break;
                    }
                    j += 1;
                }
                if fty == UNKNOWN {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        at,
                        &[b"case `:", &k[..kn], b"` has no field `", &f[..fl], b"`"],
                    )?;
                } else if j < 64 && seen & (1 << j) != 0 {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        at,
                        &[b"field `", &f[..fl], b"` is given twice"],
                    )?;
                } else if j < 64 {
                    seen |= 1 << j;
                }
                if value != NO_NODE {
                    let have = self.type_of(system, nodes, value, report)?;
                    self.expect(system, nodes, value, have, fty, report)?;
                }
                at = shape::next_pair(system, nodes, at)?;
            }
            let all = if width >= 64 {
                u64::MAX
            } else {
                (1u64 << width) - 1
            };
            if seen != all {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    first,
                    &[b"case `:", &k[..kn], b"` needs a value for every field"],
                )?;
            }
            return Ok(ty);
        }
        if given != width as u64 {
            let mut m = crate::types::key::Key::new();
            m.put(b"case `:")
                .put(&k[..kn])
                .put(b"` takes ")
                .number(width as u128, false)
                .put(if width == 1 { b" value" } else { b" values" })
                .put(b"; this gives ")
                .number(given as u128, false);
            let mut message = crate::shape::message::Message::new();
            message.put(m.get());
            self.error(system, nodes, report, b"E005", first, &mut message)?;
        }
        let mut j = 0u64;
        let mut at = values;
        while at != NO_NODE {
            let fty = if j < width as u64 {
                self.types.case(system, base + j)?.ty
            } else {
                UNKNOWN
            };
            let have = self.type_of(system, nodes, at, report)?;
            self.expect(system, nodes, at, have, fty, report)?;
            j += 1;
            at = nodes.get(system, at)?.next;
        }
        Ok(ty)
    }

    pub(crate) fn switch_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if head.next == NO_NODE {
            return Ok(UNIT);
        }
        let st = self.type_of(system, nodes, head.next, report)?;
        let variant = self.types.tag_variant(system, st)?;
        let mut covered = [0u64; 4];
        let mut cases = 0u64;
        let mut has_default = false;
        let mut ty = NEVER;
        let mut agree = true;
        let mut clause = nodes.get(system, head.next)?.next;
        while clause != NO_NODE {
            let c = nodes.get(system, clause)?;
            if c.kind != Kind::List || c.first == NO_NODE {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E002",
                    clause,
                    &[b"a switch clause is (case V body...) or (default body...)"],
                )?;
                clause = c.next;
                continue;
            }
            let ch = nodes.get(system, c.first)?;
            let body = if nodes.is(system, &ch, b"default")? {
                has_default = true;
                ch.next
            } else if ch.next == NO_NODE {
                NO_NODE
            } else {
                let value = ch.next;
                let vn = nodes.get(system, value)?;
                let mut k = [0u8; NAME_BYTES];
                let is_keyword = keyword(system, nodes, &vn, &mut k)? > 0;
                match variant {
                    Some(v) => {
                        if let Some(n) = self.case_keyword(system, nodes, v, value, report)?
                            && n < 256
                            && covered[(n / 64) as usize] & (1 << (n % 64)) == 0
                        {
                            covered[(n / 64) as usize] |= 1 << (n % 64);
                            cases += 1;
                        }
                    }
                    None if is_keyword => {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            value,
                            &[b"a keyword case needs a switch on a variant's tag, (switch (tag v) ...)"],
                        )?;
                    }
                    None => {
                        self.type_of(system, nodes, value, report)?;
                    }
                }
                vn.next
            };
            let bt = if body == NO_NODE {
                UNIT
            } else {
                self.type_from(system, nodes, body, report)?
            };
            ty = if ty == NEVER {
                bt
            } else if bt == NEVER || bt == ty {
                ty
            } else if ty == INTEGER && bt != UNKNOWN {
                bt
            } else if bt == INTEGER && ty != UNKNOWN {
                ty
            } else {
                agree = false;
                ty
            };
            clause = c.next;
        }
        let exhaustive = has_default
            || match variant {
                Some(v) => cases == self.types.info(system, v)?.count,
                None => false,
            };
        let mut breaks = false;
        let mut clause = nodes.get(system, head.next)?.next;
        while clause != NO_NODE && !breaks {
            breaks = self.breaks_out(system, nodes, clause)?;
            clause = nodes.get(system, clause)?.next;
        }
        let real = ty != NEVER && ty != UNIT && ty != UNKNOWN;
        self.partial_switch = if agree && real && !breaks && !exhaustive {
            head.parent
        } else {
            NO_NODE
        };
        Ok(if agree && exhaustive && !breaks {
            ty
        } else {
            UNIT
        })
    }

    fn breaks_out(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, node.first)?;
        if nodes.is(system, &head, b"break")? {
            return Ok(true);
        }
        if nodes.is(system, &head, b"while")?
            || nodes.is(system, &head, b"loop")?
            || nodes.is(system, &head, b"switch")?
        {
            return Ok(false);
        }
        let mut at = node.first;
        while at != NO_NODE {
            if self.breaks_out(system, nodes, at)? {
                return Ok(true);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    pub(crate) fn question(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let e = head.next;
        if e == NO_NODE || nodes.get(system, e)?.next != NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"`?` takes one option or result, (? e)"],
            )?;
            if e != NO_NODE {
                self.type_from(system, nodes, e, report)?;
            }
            return Ok(UNKNOWN);
        }
        let t = self.type_of(system, nodes, e, report)?;
        if t == UNKNOWN || t == NEVER || t == INTEGER || t == DECIMAL {
            return Ok(UNKNOWN);
        }
        let r = self.result;
        let mut rt = [0u8; 512];
        let rn = if r == UNKNOWN {
            0
        } else {
            self.type_name(system, r, &mut rt)?
        };
        let info = self.types.info(system, t)?;
        if info.shape == Shape::Option {
            let ok = r != UNKNOWN && self.types.info(system, r)?.shape == Shape::Option;
            if !ok && r != UNKNOWN {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head.parent,
                    &[
                        b"`?` on an option returns none, so the function must return an option; it returns ",
                        &rt[..rn],
                    ],
                )?;
            }
            return Ok(info.element);
        }
        if self.is_result(system, t)? {
            let error = self.types.case(system, info.first + 3)?.ty;
            let matches = r != UNKNOWN && self.is_result(system, r)? && {
                let ri = self.types.info(system, r)?;
                self.types.case(system, ri.first + 3)?.ty == error
            };
            if !matches && r != UNKNOWN {
                let mut et = [0u8; 512];
                let en = self.type_name(system, error, &mut et)?;
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head.parent,
                    &[
                        b"`?` on a result returns its error, so the function must return a result with error type ",
                        &et[..en],
                        b"; it returns ",
                        &rt[..rn],
                    ],
                )?;
            }
            return Ok(info.element);
        }
        let mut tt = [0u8; 512];
        let tn = self.type_name(system, t, &mut tt)?;
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            e,
            &[b"`?` takes an option or a result; this is ", &tt[..tn]],
        )?;
        Ok(UNKNOWN)
    }
}
