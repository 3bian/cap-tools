// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::lisp::shape;
use crate::system::system::System;

use super::BYTES;
use super::ENTRIES;
use super::Named;
use super::TYPE;
use super::field_key;
use super::symbol_text;
use super::type_text;

pub struct Types {
    pub(super) bytes: [u8; BYTES],
    pub(super) used: usize,
    pub(super) named: [Named; ENTRIES],
    pub(super) starts: [u32; ENTRIES],
    pub(super) names: [u32; ENTRIES],
    pub(super) types: [u32; ENTRIES],
    pub(super) count: usize,
}

impl Types {
    pub fn define(&mut self, named: Named, name: &[u8], ty: &[u8]) -> bool {
        if self.count == ENTRIES || self.used + name.len() + ty.len() > BYTES {
            return false;
        }
        let at = self.used;
        self.bytes[at..at + name.len()].copy_from_slice(name);
        self.bytes[at + name.len()..at + name.len() + ty.len()].copy_from_slice(ty);
        self.used += name.len() + ty.len();
        self.named[self.count] = named;
        self.starts[self.count] = at as u32;
        self.names[self.count] = name.len() as u32;
        self.types[self.count] = ty.len() as u32;
        self.count += 1;
        true
    }

    pub fn field(&self, record: &[u8], field: &[u8]) -> Option<&[u8]> {
        let mut key = [0u8; 2 * TYPE + 1];
        let l = field_key(record, field, &mut key);
        if l == 0 {
            return None;
        }
        self.find(Named::Field, &key[..l])
    }

    pub fn find(&self, named: Named, name: &[u8]) -> Option<&[u8]> {
        let mut i = self.count;
        while i > 0 {
            i -= 1;
            let at = self.starts[i] as usize;
            let n = self.names[i] as usize;
            if self.named[i] == named && &self.bytes[at..at + n] == name {
                return Some(&self.bytes[at + n..at + n + self.types[i] as usize]);
            }
        }
        None
    }

    pub fn mark(&self) -> usize {
        self.count
    }

    pub fn new() -> Types {
        Types {
            bytes: [0; BYTES],
            used: 0,
            named: [Named::Local; ENTRIES],
            starts: [0; ENTRIES],
            names: [0; ENTRIES],
            types: [0; ENTRIES],
            count: 0,
        }
    }

    pub fn note(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        root: u32,
    ) -> Result<bool, Error> {
        let r = nodes.get(system, root)?;
        if r.kind != Kind::List || r.first == NO_NODE {
            return Ok(true);
        }
        let h = nodes.get(system, r.first)?;
        let mut w = [0u8; 16];
        let wl = nodes.text(system, &h, &mut w)?;
        if h.kind != Kind::Symbol || wl > w.len() {
            return Ok(true);
        }
        let mut name = [0u8; TYPE];
        let mut ty = [0u8; TYPE];
        match &w[..wl] {
            b"record" | b"union" => {
                let nl = symbol_text(system, nodes, h.next, &mut name)?;
                let mut v = NO_NODE;
                let mut at = h.next;
                while at != NO_NODE {
                    let n = nodes.get(system, at)?;
                    if shape::is_vector(&n) {
                        v = at;
                    }
                    at = n.next;
                }
                if nl == 0 || v == NO_NODE {
                    return Ok(true);
                }
                let mut f = nodes.get(system, v)?.first;
                while f != NO_NODE {
                    let t = nodes.get(system, f)?.next;
                    if t == NO_NODE {
                        break;
                    }
                    let mut field = [0u8; TYPE];
                    let fl = symbol_text(system, nodes, f, &mut field)?;
                    let tl = type_text(system, nodes, t, &mut ty)?;
                    let mut key = [0u8; 2 * TYPE + 1];
                    let kl = field_key(&name[..nl], &field[..fl], &mut key);
                    if fl > 0
                        && tl > 0
                        && kl > 0
                        && !self.define(Named::Field, &key[..kl], &ty[..tl])
                    {
                        return Ok(false);
                    }
                    f = nodes.get(system, t)?.next;
                }
                Ok(true)
            }
            b"def" | b"defglobal" | b"defconst" => {
                let mut at = h.next;
                let mut nl = 0;
                while at != NO_NODE && nl == 0 {
                    let n = nodes.get(system, at)?;
                    let named = if n.kind == Kind::List && n.first != NO_NODE {
                        let mh = nodes.get(system, n.first)?;
                        if nodes.is(system, &mh, b"meta")? {
                            n.last
                        } else {
                            NO_NODE
                        }
                    } else {
                        at
                    };
                    nl = symbol_text(system, nodes, named, &mut name)?;
                    at = n.next;
                }
                while at != NO_NODE && shape::is_map(&nodes.get(system, at)?) {
                    at = nodes.get(system, at)?.next;
                }
                let tl = type_text(system, nodes, at, &mut ty)?;
                if nl == 0 || tl == 0 {
                    return Ok(true);
                }
                Ok(self.define(Named::Static, &name[..nl], &ty[..tl]))
            }
            _ => Ok(true),
        }
    }

    pub fn release(&mut self, mark: usize) {
        if mark < self.count {
            self.used = self.starts[mark] as usize;
            self.count = mark;
        }
    }
}
