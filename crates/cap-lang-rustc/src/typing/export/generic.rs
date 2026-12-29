// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;

use crate::problem::Problem;
use crate::typing::text::Text;
use crate::typing::{NAME, Typing};

use super::Placing;

impl Typing {
    pub(super) fn angled(&mut self, a: &[u8], b: &[u8]) -> Result<(), Problem> {
        if a.is_empty() && b.is_empty() {
            return Ok(());
        }
        self.write(b"<")?;
        self.write(a)?;
        if !a.is_empty() && !b.is_empty() {
            self.write(b", ")?;
        }
        self.write(b)?;
        self.write(b">")
    }

    pub(super) fn bounds_rust(&mut self, bounds: u32, lead: &[u8]) -> Result<(), Problem> {
        if bounds == NO_NODE {
            return Ok(());
        }
        let mut at = self.node(bounds)?.first;
        let mut first = true;
        while at != NO_NODE {
            self.write(if first { lead } else { b" + " })?;
            first = false;
            self.bound_item_rust(at)?;
            at = self.next(at)?;
        }
        Ok(())
    }

    pub(super) fn export_template(&mut self, placing: &mut Placing) -> Result<(), Problem> {
        let name = self.child(0, 1)?;
        let map = self.next(name)?;
        let params = self.next(map)?;
        let body = self.next(params)?;
        if body == NO_NODE {
            self.outside(&[b"a generic form without a body has no Rust spelling"]);
            return Ok(());
        }
        let mut own = Text::new();
        let mut outer = Text::new();
        let mut names = Text::new();
        let mut own_where = Text::new();
        let mut outer_where = Text::new();
        let mut at = self.node(params)?.first;
        while at != NO_NODE {
            let mut kh = [0u8; NAME];
            let kl = self.head(at, &mut kh)?;
            let is_const = &kh[..kl] == b"const-param";
            let pname = self.child(at, 1)?;
            let mut w = [0u8; NAME];
            let l = self.word(pname, &mut w)?;
            let (ptype, pmap) = if is_const {
                let pt = self.next(pname)?;
                (pt, self.next(pt)?)
            } else {
                (NO_NODE, self.next(pname)?)
            };
            let bounds = if is_const {
                NO_NODE
            } else {
                self.map_value(pmap, b":rust/bounds")?
            };
            let default = self.map_value(pmap, b":default")?;
            let clause = if is_const {
                NO_NODE
            } else {
                self.map_value(pmap, b":rust/where")?
            };
            let impl_parameter = self.map_value(pmap, b":rust/impl")? != NO_NODE;
            let mark = self.out.mark();
            if is_const {
                self.write(b"const ")?;
                self.write(&w[..l])?;
                self.write(b": ")?;
                self.rust_type(ptype)?;
                if default != NO_NODE {
                    self.write(b" = ")?;
                    self.expression_rust(default)?;
                }
            } else {
                self.write(&w[..l])?;
                self.bounds_rust(bounds, b": ")?;
                if default != NO_NODE {
                    self.write(b" = ")?;
                    self.rust_type(default)?;
                }
            }
            let parameter = self.taken(mark);
            let predicate = if clause != NO_NODE {
                self.write(&w[..l])?;
                self.bounds_rust(clause, b": ")?;
                self.taken(mark)
            } else {
                Text::new()
            };
            let (t, wt) = if impl_parameter {
                (&mut outer, &mut outer_where)
            } else {
                (&mut own, &mut own_where)
            };
            if t.length > 0 {
                push(t, b", ");
            }
            push(t, parameter.get());
            if clause != NO_NODE {
                if wt.length > 0 {
                    push(wt, b", ");
                }
                push(wt, predicate.get());
            }
            if impl_parameter {
                if names.length > 0 {
                    push(&mut names, b", ");
                }
                push(&mut names, &w[..l]);
            }
            at = self.next(at)?;
        }
        let root = self.node(0)?;
        let form = self.node(body)?;
        self.set_node(0, &form)?;
        self.generic_own = own;
        self.generic_impl = outer;
        self.generic_impl_names = names;
        self.generic_where = own_where;
        self.generic_impl_where = outer_where;
        let r = self.export_item(placing);
        self.generic_own = Text::new();
        self.generic_impl = Text::new();
        self.generic_impl_names = Text::new();
        self.generic_where = Text::new();
        self.generic_impl_where = Text::new();
        self.set_node(0, &root)?;
        r
    }

    fn taken(&mut self, mark: u64) -> Text {
        let mut t = Text::new();
        push(&mut t, self.out.since(mark));
        self.out.truncate(mark);
        t
    }

    pub(super) fn write_generics(&mut self, regions: &[u8]) -> Result<(), Problem> {
        let own = self.generic_own;
        self.angled(regions, own.get())
    }

    pub(super) fn write_param_list(&mut self, params: u32) -> Result<(), Problem> {
        if params == NO_NODE {
            return Ok(());
        }
        let mut at = self.node(params)?.first;
        if at == NO_NODE {
            return Ok(());
        }
        self.write(b"<")?;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                self.write(b", ")?;
            }
            first = false;
            let mut kh = [0u8; NAME];
            let kl = self.head(at, &mut kh)?;
            if &kh[..kl] == b"const-param" {
                let pname = self.child(at, 1)?;
                let ptype = self.next(pname)?;
                let pmap = self.next(ptype)?;
                self.write(b"const ")?;
                self.copy(pname)?;
                self.write(b": ")?;
                self.rust_type(ptype)?;
                let def = self.map_value(pmap, b":default")?;
                if def != NO_NODE {
                    self.write(b" = ")?;
                    self.expression_rust(def)?;
                }
            } else if &kh[..kl] == b"typename" || &kh[..kl] == b"type-param" {
                let pname = self.child(at, 1)?;
                let pmap = self.next(pname)?;
                self.copy(pname)?;
                let bounds = self.map_value(pmap, b":rust/bounds")?;
                self.bounds_rust(bounds, b": ")?;
                let def = self.map_value(pmap, b":default")?;
                if def != NO_NODE {
                    self.write(b" = ")?;
                    self.rust_type(def)?;
                }
            } else if &kh[..kl] == b"region" {
                let rname = self.child(at, 1)?;
                self.write(b"'")?;
                self.copy(rname)?;
            } else {
                self.copy(at)?;
            }
            at = self.next(at)?;
        }
        self.write(b">")
    }

    pub(super) fn write_where(&mut self, impl_block: bool) -> Result<(), Problem> {
        let t = if impl_block {
            self.generic_impl_where
        } else {
            self.generic_where
        };
        if t.length == 0 {
            return Ok(());
        }
        self.write(b" where ")?;
        self.write(t.get())
    }
}

fn push(t: &mut Text, text: &[u8]) {
    let n = text.len().min(t.bytes.len() - t.length);
    t.bytes[t.length..t.length + n].copy_from_slice(&text[..n]);
    t.length += n;
}
