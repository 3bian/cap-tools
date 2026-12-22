// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::shape::shape::NAME_BYTES;
use crate::types::types::text;

const WRITTEN: usize = 128;

pub(crate) struct Written {
    names: [[u8; NAME_BYTES]; WRITTEN],
    lengths: [usize; WRITTEN],
    count: usize,
    pub(crate) scanned: bool,
    all: bool,
    c: bool,
}

impl Written {
    pub(crate) fn new() -> Written {
        Written {
            names: [[0; NAME_BYTES]; WRITTEN],
            lengths: [0; WRITTEN],
            count: 0,
            scanned: false,
            all: false,
            c: false,
        }
    }

    pub(crate) fn never(&self, name: &[u8]) -> bool {
        if !self.scanned || self.all {
            return false;
        }
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.lengths[i]] == name {
                return false;
            }
            i += 1;
        }
        true
    }

    pub(crate) fn give_up(&mut self) {
        self.scanned = true;
        self.all = true;
    }

    fn mark(&mut self, name: &[u8]) {
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.lengths[i]] == name {
                return;
            }
            i += 1;
        }
        if self.count == WRITTEN || name.len() > NAME_BYTES {
            self.all = true;
            return;
        }
        self.names[self.count][..name.len()].copy_from_slice(name);
        self.lengths[self.count] = name.len();
        self.count += 1;
    }

    pub(crate) fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        self.scanned = true;
        let root = nodes.get(system, 0)?;
        if root.kind != Kind::List || root.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, root.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut h)?;
        match &h[..hl] {
            b"ns" if head.next != NO_NODE => {
                self.c = map_has(system, nodes, head.next, b":language", b":c")?;
            }
            b"def" => {
                if crate::shape::shape::is_const_def(system, nodes, 0)? {
                    return Ok(());
                }
                let head = nodes.get(system, root.first)?;
                let name_at = head.next;
                if name_at == NO_NODE {
                    return Ok(());
                }
                let nn = nodes.get(system, name_at)?;
                let mut name = [0u8; NAME_BYTES];
                let nl = text(system, nodes, &nn, &mut name)?;
                let mut at = nn.next;
                let mut mutable = false;
                let mut local = false;
                if at != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, at)?) {
                    mutable = map_has(system, nodes, name_at, b":mut", b"true")?;
                    local = map_has(system, nodes, name_at, b":private", b"true")?;
                    at = nodes.get(system, at)?.next;
                }
                if mutable
                    || (self.c && !local)
                    || (at != NO_NODE && self.mutable_type(system, nodes, at)?)
                {
                    self.mark(&name[..nl]);
                }
                if at != NO_NODE {
                    let init = nodes.get(system, at)?.next;
                    if init != NO_NODE {
                        self.walk(system, nodes, init)?;
                    }
                }
            }
            _ => self.walk(system, nodes, 0)?,
        }
        Ok(())
    }

    pub(crate) fn mutable_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, at)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &n, &mut t)?;
            return Ok(matches_word(&t[..l]));
        }
        if n.kind != Kind::List {
            return Ok(false);
        }
        let mut c = n.first;
        while c != NO_NODE {
            if self.mutable_type(system, nodes, c)? {
                return Ok(true);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(false)
    }

    fn walk(&mut self, system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(), Error> {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, n.first)?;
        if n.kind == Kind::List && head.kind == Kind::Symbol {
            let mut h = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &head, &mut h)?;
            let h = &h[..hl];
            if h == b"asm" || h == b"asm-global" || h == b"asm-text" {
                self.all = true;
            }
            let place = if h == b"borrow-mut" || h == b"addr-of" || (hl > 1 && h[hl - 1] == b'!') {
                head.next
            } else {
                NO_NODE
            };
            if place != NO_NODE {
                self.root(system, nodes, place)?;
            }
        }
        let mut c = n.first;
        while c != NO_NODE {
            self.walk(system, nodes, c)?;
            c = nodes.get(system, c)?.next;
        }
        Ok(())
    }

    fn root(&mut self, system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(), Error> {
        let n = nodes.get(system, at)?;
        let mut t = [0u8; NAME_BYTES];
        if n.kind == Kind::Symbol {
            let l = text(system, nodes, &n, &mut t)?;
            self.mark(&t[..l]);
            return Ok(());
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, n.first)?;
        let l = text(system, nodes, &head, &mut t)?;
        let next = match &t[..l] {
            b"field" | b"index" | b"subslice" => head.next,
            b"the" | b"cast" | b"compound-lit" if head.next != NO_NODE => {
                nodes.get(system, head.next)?.next
            }
            _ => NO_NODE,
        };
        if next != NO_NODE {
            self.root(system, nodes, next)?;
        }
        Ok(())
    }
}

fn matches_word(w: &[u8]) -> bool {
    w == b"atom" || w == b"volatile" || w == b"cell" || w == b"mmio"
}

fn map_has(
    system: &mut System,
    nodes: &mut Nodes,
    before: u32,
    key: &[u8],
    value: &[u8],
) -> Result<bool, Error> {
    let b = nodes.get(system, before)?;
    if b.next == NO_NODE {
        return Ok(false);
    }
    let m = nodes.get(system, b.next)?;
    if !crate::shape::shape::is_map(&m) {
        return Ok(false);
    }
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        let mut kt = [0u8; NAME_BYTES];
        let kl = text(system, nodes, &k, &mut kt)?;
        let mut vt = [0u8; NAME_BYTES];
        let vl = text(system, nodes, &v, &mut vt)?;
        if &kt[..kl] == key && &vt[..vl] == value {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}
