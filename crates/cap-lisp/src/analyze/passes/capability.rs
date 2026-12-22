// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::{Check, text};
use crate::emit::capabilities::{
    BOOL, BYTES, CAP, CONTAINER, INT, LOADED, NAME, Operation, PERMS, POINTER, PRIVILEGED, PTRADDR,
    SAME, SEALED, SEALED_CAP, TYPE, UNIT, UNSEALED, USIZE,
};
use crate::emit::realisation::Realisation;
use crate::report::Report;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{DECIMAL, INTEGER, Shape, Ty, UNKNOWN};

const NAMES: usize = 16;

impl Check {
    pub(crate) fn capability_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        h: &[u8],
        at_head: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let head = nodes.get(system, at_head)?;
        let op = match self.capabilities.find(h) {
            Some(op) => *op,
            None => return Ok(()),
        };
        let available = op.available(self.realisation);
        if !available {
            let mut m = Message::new();
            m.put(b"`")
                .put(h)
                .put(b"`: ")
                .put(self.realisation.describe())
                .put(b" has no such operation");
            match (h, self.realisation.rules()) {
                (b"cap-seal", Realisation::Rvy) => {
                    m.put(b" (ysealt has no published encoding yet)");
                }
                (b"cap-seal-entry", Realisation::Cheriot) => {
                    m.put(b" (entry capabilities are made by the loader and by cjal and cjalr)");
                }
                _ => {}
            }
            self.error(system, nodes, report, b"F004", at_head, &mut m)?;
        }
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE {
            let kind = if i < op.operand_count {
                op.operands[i]
            } else {
                0
            };
            if kind == PERMS {
                if available {
                    self.permission_list(system, nodes, at, report)?;
                }
            } else if kind == TYPE || kind == NAME || kind == PRIVILEGED {
            } else {
                self.walk(system, nodes, at, report)?;
            }
            at = nodes.get(system, at)?.next;
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn permission_list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List {
            let mut m = Message::new();
            m.put(b"permissions are a list of names, as (load store)");
            return self.error(system, nodes, report, b"E005", index, &mut m);
        }
        let mut words = [[0u8; NAME_BYTES]; NAMES];
        let mut lengths = [0usize; NAMES];
        let mut count = 0;
        let mut at = node.first;
        while at != NO_NODE {
            let p = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let n = if p.kind == Kind::Symbol {
                text(system, nodes, &p, &mut t)?
            } else {
                0
            };
            if n == 0 || !self.capabilities.is_permission(&t[..n]) {
                let mut m = Message::new();
                m.put(b"`").put(&t[..n]).put(b"` is not a permission; they are load, store, execute, load-cap, store-cap, load-mutable and system, and on CHERIoT global, load-global, store-local, seal, unseal and user0");
                return self.error(system, nodes, report, b"E005", at, &mut m);
            }
            if count < NAMES {
                words[count] = t;
                lengths[count] = n;
                count += 1;
            }
            at = p.next;
        }
        let mut names: [&[u8]; NAMES] = [b""; NAMES];
        let mut i = 0;
        while i < count {
            names[i] = &words[i][..lengths[i]];
            i += 1;
        }
        match self.capabilities.field(self.realisation, &names[..count]) {
            Ok(_) => Ok(()),
            Err(which) => {
                let mut m = Message::new();
                match which {
                    Some(name) => {
                        m.put(b"`")
                            .put(name)
                            .put(b"` is not a permission ")
                            .put(self.realisation.describe())
                            .put(b" has");
                    }
                    None => {
                        m.put(self.realisation.describe())
                            .put(b" cannot hold this combination of permissions");
                    }
                }
                self.error(system, nodes, report, b"F003", index, &mut m)
            }
        }
    }

    pub(crate) fn cheriot_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let attrs_index = nodes.get(system, name)?.next;
        if attrs_index == NO_NODE {
            return Ok(());
        }
        let attrs = nodes.get(system, attrs_index)?;
        if !crate::shape::shape::is_map(&attrs) {
            return Ok(());
        }
        let mut at = attrs.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            if key.next == NO_NODE {
                break;
            }
            let v = nodes.get(system, key.next)?;
            let next = v.next;
            let mut t = [0u8; NAME_BYTES];
            let n = if key.kind == Kind::Symbol {
                text(system, nodes, &key, &mut t)?
            } else {
                0
            };
            let k = &t[..n];
            let known = match k {
                b":compartment" | b":entry" | b":callback" | b":libcall" | b":interrupts"
                | b":min-stack" | b":mmio" | b":shared-object" | b":permissions" | b":sealed"
                | b":subobject-bounds" => true,
                _ => false,
            };
            if !known {
                at = next;
                continue;
            }
            if self.realisation != Realisation::Cheriot {
                let mut m = Message::new();
                m.put(b"`")
                    .put(k)
                    .put(b"` is a CHERIoT attribute; ")
                    .put(self.realisation.describe())
                    .put(b" has no compartments");
                self.error(system, nodes, report, b"F004", at, &mut m)?;
                at = next;
                continue;
            }
            let good = match k {
                b":entry" | b":callback" | b":libcall" => nodes.is(system, &v, b"true")?,
                b":compartment" | b":mmio" | b":shared-object" => v.kind == Kind::Text,
                b":permissions" => self.permission_letters(system, nodes, &v)?,
                b":subobject-bounds" => nodes.is(system, &v, b"false")?,
                b":sealed" => {
                    let mut good = crate::shape::shape::is_vector(&v);
                    let mut count = 0;
                    let mut e = v.first;
                    while good && e != NO_NODE {
                        let n = nodes.get(system, e)?;
                        good = n.kind == Kind::Text;
                        count += 1;
                        e = n.next;
                    }
                    good && count == 2
                }
                b":min-stack" => v.kind == Kind::Integer && !v.negative,
                b":interrupts" => {
                    nodes.is(system, &v, b":enabled")?
                        || nodes.is(system, &v, b":disabled")?
                        || nodes.is(system, &v, b":inherit")?
                }
                _ => false,
            };
            if !good {
                let mut m = Message::new();
                m.put(b"write :compartment \"name\", :entry true, :callback true, :libcall true, :interrupts :enabled|:disabled|:inherit, :min-stack bytes, :mmio \"device\", :shared-object \"name\", :permissions \"RWcmg\" (in that order, each at most once), :sealed [\"compartment\" \"key\"] or :subobject-bounds false");
                self.error(system, nodes, report, b"E002", at, &mut m)?;
            }
            at = next;
        }
        Ok(())
    }

    pub(crate) fn note_import(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        attrs: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if attrs == NO_NODE || !crate::shape::shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(());
        }
        if let Some(sv) = crate::shape::shape::get(system, nodes, attrs, b":sealed")? {
            let sn = nodes.get(system, sv)?;
            if crate::shape::shape::is_vector(&sn) && sn.first != NO_NODE {
                let c_node = nodes.get(system, sn.first)?;
                if c_node.kind == Kind::Text && c_node.next != NO_NODE {
                    let k_node = nodes.get(system, c_node.next)?;
                    if k_node.kind == Kind::Text {
                        let mut comp = [0u8; NAME_BYTES];
                        let mut key = [0u8; NAME_BYTES];
                        let cl = nodes.text(system, &c_node, &mut comp)?;
                        let kl = nodes.text(system, &k_node, &mut key)?;
                        let n = nodes.get(system, name)?;
                        let mut g = [0u8; NAME_BYTES];
                        let gl = text(system, nodes, &n, &mut g)?;
                        self.declarations
                            .add_sealed(&g[..gl], &comp[..cl], &key[..kl]);
                    }
                }
            }
        }
        let mut target = [0u8; NAME_BYTES];
        let mut shared = false;
        let tl = match crate::shape::shape::attr_text(system, nodes, attrs, b":mmio", &mut target)?
        {
            Some(n) => n,
            None => match crate::shape::shape::attr_text(
                system,
                nodes,
                attrs,
                b":shared-object",
                &mut target,
            )? {
                Some(n) => {
                    shared = true;
                    n
                }
                None => return Ok(()),
            },
        };
        let parent = nodes.get(system, name)?.parent;
        if !crate::shape::shape::is_extern_def(system, nodes, parent)? {
            let mut m = Message::new();
            m.put(b":mmio and :shared-object name an import: write them on a `(def ^{:extern true ...} c/name T)` with no value");
            return self.error(system, nodes, report, b"E002", attrs, &mut m);
        }
        let mut letters = [0u8; NAME_BYTES];
        let ll = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs,
            b":permissions",
            &mut letters,
        )? {
            Some(n) => n,
            None => {
                letters[..2].copy_from_slice(b"RW");
                2
            }
        };
        if ll == 0 || (letters[0] != b'R' && letters[0] != b'W') {
            let mut m = Message::new();
            m.put(b"an import needs R or W in its :permissions");
            return self.error(system, nodes, report, b"E002", attrs, &mut m);
        }
        let n = nodes.get(system, name)?;
        let mut g = [0u8; NAME_BYTES];
        let gl = text(system, nodes, &n, &mut g)?;
        if !self
            .declarations
            .add_import(&g[..gl], &target[..tl], shared, &letters[..ll])
        {
            let mut m = Message::new();
            m.put(b"more than 64 imports in one unit, a device or shared object name over 64 bytes, or more than 5 permission letters");
            return self.error(system, nodes, report, b"R010", name, &mut m);
        }
        Ok(())
    }

    fn permission_letters(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: &Node,
    ) -> Result<bool, Error> {
        if v.kind != Kind::Text {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, v, &mut t)?;
        Ok(permission_order(&t[..n]))
    }

    pub(crate) fn type_permissions(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, node.first)?;
        let is_cap = nodes.is(system, &head, b"cap")?;
        let mut at = head.next;
        while at != NO_NODE {
            let child = nodes.get(system, at)?;
            if is_cap && nodes.is(system, &child, b":permissions")? && child.next != NO_NODE {
                self.permission_list(system, nodes, child.next, report)?;
                at = nodes.get(system, child.next)?.next;
                continue;
            }
            self.type_permissions(system, nodes, at, report)?;
            at = child.next;
        }
        Ok(())
    }

    fn container_field(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        record: Ty,
        at: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if record == UNKNOWN {
            return Ok(false);
        }
        let info = self.types.info(system, record)?;
        if info.shape != Shape::Record {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                at,
                &[b"container-of needs a record type"],
            )?;
            return Ok(false);
        }
        let name = nodes.get(system, at)?;
        let mut t = [0u8; NAME_BYTES];
        let n = if name.kind == Kind::Symbol {
            text(system, nodes, &name, &mut t)?
        } else {
            0
        };
        let mut i = 0;
        while i < info.fields as u64 {
            let f = self.types.field(system, info.first + i)?;
            if f.name == self.types.find_word(system, &t[..n])? {
                if !f.whole {
                    self.type_error(system, nodes, report, b"E005", at, &[b"field `", &t[..n], b"` is narrowed to its own bounds; container-of needs (:no-subobject-bounds) on it"])?;
                    return Ok(false);
                }
                return Ok(true);
            }
            i += 1;
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            at,
            &[b"the record has no field `", &t[..n], b"`"],
        )?;
        Ok(false)
    }

    fn capability_like(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN {
            return Ok(true);
        }
        if ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.types.info(system, ty)?;
        if !self.types.capabilities {
            return Ok(matches_capability_type(info.shape));
        }
        Ok(info.caps
            && match info.shape {
                Shape::Ptr
                | Shape::Cap
                | Shape::Own
                | Shape::Lease
                | Shape::Sealed
                | Shape::Fn
                | Shape::Signed
                | Shape::Unsigned => true,
                _ => false,
            })
    }

    pub(crate) fn capability_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let op: Operation = match self.capabilities.find(h) {
            Some(op) => *op,
            None => return Ok(UNKNOWN),
        };
        let head = nodes.get(system, node.first)?;
        let passed = node.children as usize - 1;
        let privileged = op.operand_count > 0 && op.operands[op.operand_count - 1] == PRIVILEGED;
        if privileged && passed + 1 == op.operand_count {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[
                    b"`",
                    h,
                    b"` needs :privileged, since it makes authority from a root capability: (",
                    h,
                    b" ROOT ADDRESS LENGTH :privileged)",
                ],
            )?;
            return Ok(UNKNOWN);
        }
        if privileged && self.unsafe_depth == 0 {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[
                    b"`",
                    h,
                    b"` is unsafe; write it inside (unsafe {:safety \"...\"} ...)",
                ],
            )?;
        }
        if passed != op.operand_count {
            let mut want = crate::types::key::Key::new();
            want.number(op.operand_count as u128, false);
            let mut got = crate::types::key::Key::new();
            got.number(passed as u128, false);
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                node.first,
                &[
                    b"`",
                    h,
                    b"` takes ",
                    want.get(),
                    b" operands; this call passes ",
                    got.get(),
                ],
            )?;
            return Ok(UNKNOWN);
        }
        let mut first = UNKNOWN;
        let mut container = UNKNOWN;
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE {
            let kind = op.operands[i];
            if kind == TYPE {
                container = self.read_type(system, nodes, at, report)?;
            } else if kind == NAME {
                if !self.container_field(system, nodes, container, at, report)? {
                    container = UNKNOWN;
                }
            } else if kind == PRIVILEGED {
                let p = nodes.get(system, at)?;
                if !nodes.is(system, &p, b":privileged")? {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E002",
                        at,
                        &[b"`", h, b"` ends with :privileged"],
                    )?;
                }
            } else if kind != PERMS {
                let have = self.type_of(system, nodes, at, report)?;
                if i == 0 {
                    first = have;
                }
                let fits = match kind {
                    CAP => self.capability_like(system, have)?,
                    POINTER => {
                        have == UNKNOWN
                            || (have != INTEGER
                                && have != DECIMAL
                                && match self.types.info(system, have)?.shape {
                                    Shape::Ptr | Shape::Cap | Shape::Own | Shape::Lease => true,
                                    _ => false,
                                })
                    }
                    SEALED_CAP => {
                        have == UNKNOWN || self.types.info(system, have)?.shape == Shape::Sealed
                    }
                    INT => {
                        have == UNKNOWN
                            || have == INTEGER
                            || (have != DECIMAL && self.types.info(system, have)?.integral())
                    }
                    _ => true,
                };
                if !fits {
                    let what: &[u8] = match kind {
                        CAP => b"a capability",
                        POINTER => b"a pointer",
                        SEALED_CAP => b"a sealed capability",
                        _ => b"an integer",
                    };
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        at,
                        &[b"`", h, b"` needs ", what, b" here"],
                    )?;
                    first = UNKNOWN;
                }
            }
            at = nodes.get(system, at)?.next;
            i += 1;
        }
        let element = if first == UNKNOWN || first == INTEGER || first == DECIMAL {
            UNKNOWN
        } else {
            self.types.info(system, first)?.element
        };
        Ok(match op.result {
            SAME => first,
            UNSEALED if element != UNKNOWN => self.types.capability(system, element, false)?,
            SEALED if element != UNKNOWN => self.types.capability(system, element, true)?,
            LOADED => {
                if element != UNKNOWN && !self.capability_like(system, element)? {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        head.next,
                        &[
                            b"`",
                            h,
                            b"` loads a capability; this points to something else",
                        ],
                    )?;
                    UNKNOWN
                } else {
                    element
                }
            }
            CONTAINER if container != UNKNOWN => self.types.pointer_to(system, container)?,
            BYTES => self.types.pointer_to(system, crate::types::types::U8)?,
            PTRADDR => crate::types::types::PTRADDR,
            USIZE => crate::types::types::USIZE,
            BOOL => crate::types::types::BOOL,
            UNIT => crate::types::types::UNIT,
            _ => UNKNOWN,
        })
    }
}

fn matches_capability_type(shape: Shape) -> bool {
    match shape {
        Shape::Cap | Shape::Own | Shape::Lease | Shape::Sealed => true,
        _ => false,
    }
}

pub fn permission_order(letters: &[u8]) -> bool {
    let order: &[u8] = b"RWcmg";
    let mut o = 0;
    let mut i = 0;
    while i < letters.len() {
        while o < order.len() && order[o] != letters[i] {
            o += 1;
        }
        if o == order.len() {
            return false;
        }
        o += 1;
        i += 1;
    }
    true
}
