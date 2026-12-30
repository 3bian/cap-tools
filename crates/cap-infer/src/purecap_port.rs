// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::report::Report;
use crate::report::ReportEntry;

const MAX_LOCALS: usize = 64;
const NAME_MAX: usize = 64;

pub struct PurecapPort {
    pointer_bytes: u64,
    ptr_locals: [[u8; NAME_MAX]; MAX_LOCALS],
    ptr_local_lens: [usize; MAX_LOCALS],
    ptr_local_count: usize,
}

impl PurecapPort {
    pub fn new(pointer_bytes: u64) -> PurecapPort {
        PurecapPort {
            pointer_bytes,
            ptr_locals: [[0; NAME_MAX]; MAX_LOCALS],
            ptr_local_lens: [0; MAX_LOCALS],
            ptr_local_count: 0,
        }
    }

    pub fn scan_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        file: &[u8],
        root_id: u32,
        report: &mut Report,
    ) {
        let Ok(root) = nodes.get(system, root_id) else {
            return;
        };
        if root.kind != Kind::List || root.first == NO_NODE {
            return;
        }
        let mut head = [0u8; NAME_MAX];
        let hlen = read_text(system, nodes, root.first, &mut head);
        if &head[..hlen] == b"defn" {
            self.ptr_local_count = 0;
            let Ok(hnode) = nodes.get(system, root.first) else {
                return;
            };
            if hnode.next == NO_NODE {
                return;
            }
            let mut fname = [0u8; NAME_MAX];
            let flen = read_text(system, nodes, hnode.next, &mut fname);
            let Ok(nnode) = nodes.get(system, hnode.next) else {
                return;
            };
            let mut at = nnode.next;
            while at != NO_NODE {
                let Ok(cur) = nodes.get(system, at) else {
                    break;
                };
                if cur.kind == Kind::List && cur.bracket == Bracket::Square {
                    self.collect_param_ptrs(system, nodes, cur.first);
                    at = cur.next;
                    break;
                }
                at = cur.next;
            }
            while at != NO_NODE {
                self.walk_expr(system, nodes, file, &fname[..flen], at, report, 0);
                let Ok(cur) = nodes.get(system, at) else {
                    break;
                };
                at = cur.next;
            }
        } else if &head[..hlen] == b"defglobal" {
            self.scan_global(system, nodes, file, root.first, report);
        }
    }

    fn collect_param_ptrs(&mut self, system: &mut System, nodes: &mut Nodes, first: u32) {
        let mut at = first;
        while at != NO_NODE {
            let Ok(pnode) = nodes.get(system, at) else {
                break;
            };
            let mut pname = [0u8; NAME_MAX];
            let plen = read_text(system, nodes, at, &mut pname);
            let tnode_id = pnode.next;
            if tnode_id == NO_NODE {
                break;
            }
            if is_pointer_type(system, nodes, tnode_id) {
                self.record_ptr_local(&pname[..plen]);
            }
            let Ok(tnode) = nodes.get(system, tnode_id) else {
                break;
            };
            at = tnode.next;
        }
    }

    fn is_ptr_expr(&self, system: &mut System, nodes: &mut Nodes, id: u32) -> bool {
        let Ok(node) = nodes.get(system, id) else {
            return false;
        };
        if node.kind == Kind::Symbol {
            let mut name = [0u8; NAME_MAX];
            let len = read_text(system, nodes, id, &mut name);
            return self.is_ptr_local(&name[..len]);
        }
        if node.kind == Kind::List && node.first != NO_NODE {
            let mut h = [0u8; NAME_MAX];
            let hl = read_text(system, nodes, node.first, &mut h);
            let head = &h[..hl];
            if head == b"addr-of"
                || head == b"borrow"
                || head == b"borrow-mut"
                || head == b"cap-add"
                || head == b"cap-with-address"
                || head == b"cap-narrow"
                || head == b"cap-restrict"
                || head == b"alloca"
            {
                return true;
            }
            if head == b"cast" || head == b"bitcast" || head == b"the" {
                let Ok(hn) = nodes.get(system, node.first) else {
                    return false;
                };
                if hn.next != NO_NODE && is_pointer_type(system, nodes, hn.next) {
                    return true;
                }
            }
        }
        false
    }

    fn is_ptr_local(&self, name: &[u8]) -> bool {
        let mut i = 0;
        while i < self.ptr_local_count {
            if &self.ptr_locals[i][..self.ptr_local_lens[i]] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn record_ptr_local(&mut self, name: &[u8]) {
        if name.is_empty() || self.is_ptr_local(name) || self.ptr_local_count >= MAX_LOCALS {
            return;
        }
        let n = if name.len() > NAME_MAX {
            NAME_MAX
        } else {
            name.len()
        };
        self.ptr_locals[self.ptr_local_count][..n].copy_from_slice(&name[..n]);
        self.ptr_local_lens[self.ptr_local_count] = n;
        self.ptr_local_count += 1;
    }

    fn scan_global(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        file: &[u8],
        first: u32,
        report: &mut Report,
    ) {
        let Ok(hnode) = nodes.get(system, first) else {
            return;
        };
        if hnode.next == NO_NODE {
            return;
        }
        let mut gname = [0u8; NAME_MAX];
        let glen = read_text(system, nodes, hnode.next, &mut gname);
        let Ok(nnode) = nodes.get(system, hnode.next) else {
            return;
        };
        let mut read_only = false;
        let mut has_ptr_init = false;
        let mut at = nnode.next;
        while at != NO_NODE {
            let Ok(cur) = nodes.get(system, at) else {
                break;
            };
            if cur.kind == Kind::List && cur.bracket == Bracket::Curly {
                let mut m = cur.first;
                while m != NO_NODE {
                    let mut k = [0u8; NAME_MAX];
                    let kl = read_text(system, nodes, m, &mut k);
                    let Ok(kn) = nodes.get(system, m) else {
                        break;
                    };
                    if kn.next == NO_NODE {
                        break;
                    }
                    let mut v = [0u8; NAME_MAX];
                    let vl = read_text(system, nodes, kn.next, &mut v);
                    if &k[..kl] == b":read-only" && &v[..vl] == b"true" {
                        read_only = true;
                    }
                    let Ok(vn) = nodes.get(system, kn.next) else {
                        break;
                    };
                    m = vn.next;
                }
            } else if is_pointer_type(system, nodes, at) || self.is_ptr_expr(system, nodes, at) {
                has_ptr_init = true;
            }
            at = cur.next;
        }
        if read_only && has_ptr_init && self.pointer_bytes == 16 {
            report.push(ReportEntry::new(
                file,
                u64::from(nnode.start.line),
                &gname[..glen],
                b"purecap",
                b"rodata-cap-global",
                b"warning",
                b"hazard",
                b"hardware",
                &gname[..glen],
                b"read-only global carries capability pointer initializer",
                b"place capability-holding globals in writable data/relro on hosted RV64Y",
            ));
        }
    }

    fn walk_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        file: &[u8],
        func: &[u8],
        id: u32,
        report: &mut Report,
        depth: u32,
    ) {
        if id == NO_NODE || depth > 96 {
            return;
        }
        let Ok(node) = nodes.get(system, id) else {
            return;
        };
        if node.kind != Kind::List || node.first == NO_NODE {
            return;
        }
        let mut h = [0u8; NAME_MAX];
        let hl = read_text(system, nodes, node.first, &mut h);
        let head = &h[..hl];
        let Ok(hnode) = nodes.get(system, node.first) else {
            return;
        };

        if head == b"let" && hnode.next != NO_NODE {
            if let Ok(bindings) = nodes.get(system, hnode.next)
                && bindings.kind == Kind::List
                && bindings.bracket == Bracket::Square
            {
                let mut b = bindings.first;
                while b != NO_NODE {
                    let mut bname = [0u8; NAME_MAX];
                    let bl = read_text(system, nodes, b, &mut bname);
                    let Ok(bn) = nodes.get(system, b) else {
                        break;
                    };
                    let val_id = bn.next;
                    if val_id == NO_NODE {
                        break;
                    }
                    if self.is_ptr_expr(system, nodes, val_id) {
                        self.record_ptr_local(&bname[..bl]);
                    }
                    self.walk_expr(system, nodes, file, func, val_id, report, depth + 1);
                    let Ok(vn) = nodes.get(system, val_id) else {
                        break;
                    };
                    b = vn.next;
                }
            }
        } else if (head == b"cast" || head == b"bitcast") && hnode.next != NO_NODE {
            let ty_id = hnode.next;
            if let Ok(ty_node) = nodes.get(system, ty_id)
                && ty_node.next != NO_NODE
            {
                let val_id = ty_node.next;
                if is_plain_int_type(system, nodes, ty_id)
                    && self.is_ptr_expr(system, nodes, val_id)
                {
                    report.push(ReportEntry::new(
                        file,
                        u64::from(node.start.line),
                        func,
                        b"purecap",
                        b"ptr-to-int-cast",
                        b"warning",
                        b"hazard",
                        b"hardware",
                        head,
                        b"pointer/capability cast to plain integer drops provenance",
                        b"use cap-address / ptraddr_t or retain capability pointer type",
                    ));
                } else if is_pointer_type(system, nodes, ty_id)
                    && !self.is_ptr_expr(system, nodes, val_id)
                    && !is_zero_literal(system, nodes, val_id)
                {
                    report.push(ReportEntry::new(
                        file,
                        u64::from(node.start.line),
                        func,
                        b"purecap",
                        b"int-to-ptr-forge",
                        b"warning",
                        b"hazard",
                        b"hardware",
                        head,
                        b"non-zero integer cast to pointer produces untagged capability",
                        b"derive pointer from a valid capability via cap-with-address or cap-add",
                    ));
                }
            }
        } else if head == b"bit-and" || head == b"bit-or" || head == b"bit-xor" {
            let mut arg = hnode.next;
            while arg != NO_NODE {
                if self.is_ptr_expr(system, nodes, arg) {
                    report.push(ReportEntry::new(
                        file,
                        u64::from(node.start.line),
                        func,
                        b"purecap",
                        b"ptr-bitwise-tag-clear",
                        b"warning",
                        b"hazard",
                        b"hardware",
                        head,
                        b"bitwise operation on pointer risks clearing capability tag",
                        b"use cap-low-bits / cap-address / cap-with-address",
                    ));
                    break;
                }
                let Ok(an) = nodes.get(system, arg) else {
                    break;
                };
                arg = an.next;
            }
        }

        let mut child = hnode.next;
        while child != NO_NODE {
            self.walk_expr(system, nodes, file, func, child, report, depth + 1);
            let Ok(cn) = nodes.get(system, child) else {
                break;
            };
            child = cn.next;
        }
    }
}

fn is_plain_int_type(system: &mut System, nodes: &mut Nodes, id: u32) -> bool {
    let mut t = [0u8; NAME_MAX];
    let n = read_text(system, nodes, id, &mut t);
    match &t[..n] {
        b"i8" | b"u8" | b"i16" | b"u16" | b"i32" | b"u32" | b"i64" | b"u64" | b"isize"
        | b"usize" => true,
        _ => false,
    }
}

fn is_pointer_type(system: &mut System, nodes: &mut Nodes, id: u32) -> bool {
    let Ok(node) = nodes.get(system, id) else {
        return false;
    };
    if node.kind != Kind::List || node.first == NO_NODE {
        return false;
    }
    let mut h = [0u8; NAME_MAX];
    let n = read_text(system, nodes, node.first, &mut h);
    match &h[..n] {
        b"ptr" | b"cap" | b"lease" | b"own" | b"fn" => true,
        _ => false,
    }
}

fn is_zero_literal(system: &mut System, nodes: &mut Nodes, id: u32) -> bool {
    let Ok(node) = nodes.get(system, id) else {
        return false;
    };
    if node.kind == Kind::Integer && node.value == 0 {
        return true;
    }
    if node.kind == Kind::Symbol {
        let mut t = [0u8; NAME_MAX];
        let n = read_text(system, nodes, id, &mut t);
        return &t[..n] == b"null" || &t[..n] == b"nil";
    }
    false
}

fn read_text(system: &mut System, nodes: &mut Nodes, id: u32, out: &mut [u8; NAME_MAX]) -> usize {
    let Ok(node) = nodes.get(system, id) else {
        return 0;
    };
    match nodes.text(system, &node, out) {
        Ok(n) if n <= NAME_MAX => n,
        _ => 0,
    }
}
