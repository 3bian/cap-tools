// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::Text;

use crate::typing::fault::Fault;
use crate::typing::source::next;
use crate::typing::types::{BOOL, Kind, USIZE, VOID};

use super::Typing;

const BUILTINS: [(&[u8], Op, usize); 37] = [
    (b"__atomic_load_n", Op::Load, 2),
    (b"__atomic_load", Op::LoadAt, 3),
    (b"__atomic_store_n", Op::Store, 3),
    (b"__atomic_store", Op::StoreAt, 3),
    (b"__atomic_exchange_n", Op::Exchange, 3),
    (b"__atomic_exchange", Op::ExchangeAt, 4),
    (b"__atomic_compare_exchange_n", Op::CompareExchange, 6),
    (b"__atomic_compare_exchange", Op::CompareExchangeAt, 6),
    (b"__atomic_fetch_add", Op::FetchThen(b"add.wrap"), 3),
    (b"__atomic_fetch_sub", Op::FetchThen(b"sub.wrap"), 3),
    (b"__atomic_fetch_and", Op::FetchThen(b"and"), 3),
    (b"__atomic_fetch_or", Op::FetchThen(b"or"), 3),
    (b"__atomic_fetch_xor", Op::FetchThen(b"xor"), 3),
    (b"__atomic_add_fetch", Op::ThenFetch(b"add.wrap"), 3),
    (b"__atomic_sub_fetch", Op::ThenFetch(b"sub.wrap"), 3),
    (b"__atomic_and_fetch", Op::ThenFetch(b"and"), 3),
    (b"__atomic_or_fetch", Op::ThenFetch(b"or"), 3),
    (b"__atomic_xor_fetch", Op::ThenFetch(b"xor"), 3),
    (b"__atomic_thread_fence", Op::Fence, 1),
    (b"__atomic_signal_fence", Op::CompilerFence, 1),
    (b"__atomic_is_lock_free", Op::IsLockFree, 2),
    (b"__atomic_always_lock_free", Op::IsLockFree, 2),
    (b"__c11_atomic_load", Op::Load, 2),
    (b"__c11_atomic_store", Op::Store, 3),
    (b"__c11_atomic_init", Op::Store, 2),
    (b"__c11_atomic_exchange", Op::Exchange, 3),
    (
        b"__c11_atomic_compare_exchange_strong",
        Op::CompareExchange,
        5,
    ),
    (
        b"__c11_atomic_compare_exchange_weak",
        Op::CompareExchange,
        5,
    ),
    (b"__c11_atomic_fetch_add", Op::FetchThen(b"add.wrap"), 3),
    (b"__c11_atomic_fetch_sub", Op::FetchThen(b"sub.wrap"), 3),
    (b"__c11_atomic_fetch_and", Op::FetchThen(b"and"), 3),
    (b"__c11_atomic_fetch_or", Op::FetchThen(b"or"), 3),
    (b"__c11_atomic_fetch_xor", Op::FetchThen(b"xor"), 3),
    (b"__c11_atomic_thread_fence", Op::Fence, 1),
    (b"__c11_atomic_signal_fence", Op::CompilerFence, 1),
    (b"__c11_atomic_is_lock_free", Op::IsLockFree, 1),
    (b"__sync_synchronize", Op::Fence, 0),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Load,
    LoadAt,
    Store,
    StoreAt,
    Exchange,
    ExchangeAt,
    CompareExchange,
    CompareExchangeAt,
    FetchThen(&'static [u8]),
    ThenFetch(&'static [u8]),
    Fence,
    CompilerFence,
    IsLockFree,
}

impl Typing {
    pub fn atomic_builtin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        a: u32,
    ) -> Result<(), Fault> {
        let (op, count) = match atomic(name) {
            Some(x) => x,
            None => return Err(self.uncovered(&[b"builtin `", name, b"`"])),
        };
        let mut operands = [NO_NODE; 6];
        let mut n = 0;
        let mut at = a;
        while at != NO_NODE {
            if n == operands.len() {
                return Err(self.uncovered(&[b"`", name, b"` with too many operands"]));
            }
            operands[n] = at;
            n += 1;
            at = next(system, nodes, at)?;
        }
        if n != count {
            return Err(self.uncovered(&[b"`", name, b"` with the wrong number of operands"]));
        }
        if op == Op::Fence || op == Op::CompilerFence {
            let ord = if count == 0 {
                b":seq-cst"
            } else {
                if !self.pure(system, nodes, operands[0])? {
                    return Err(self.uncovered(&[
                        b"`",
                        name,
                        b"` with a memory order that has effects",
                    ]));
                }
                self.atomic_order(system, nodes, operands[0])?
            };
            self.w(
                system,
                if op == Op::Fence {
                    b"(atomic-fence "
                } else {
                    b"(compiler-fence "
                },
            )?;
            self.w(system, ord)?;
            return self.w(system, b")");
        }
        if op == Op::IsLockFree {
            self.w(system, b"(atomic-is-lock-free? ")?;
            self.value(system, nodes, operands[0], USIZE)?;
            return self.w(system, b")");
        }
        let orders = match op {
            Op::Load => 1,
            Op::LoadAt | Op::StoreAt => 2,
            Op::ExchangeAt => 3,
            Op::CompareExchange | Op::CompareExchangeAt => 3,
            _ => 2,
        };
        let orders = if orders > count { count } else { orders };
        let mut k = orders;
        while k < count {
            if !self.pure(system, nodes, operands[k])? {
                return Err(self.uncovered(&[
                    b"`",
                    name,
                    b"` with a memory order that has effects",
                ]));
            }
            k += 1;
        }
        let order: &'static [u8] = match op {
            Op::Load => self.atomic_order(system, nodes, operands[1])?,
            Op::LoadAt | Op::StoreAt => self.atomic_order(system, nodes, operands[2])?,
            Op::ExchangeAt => self.atomic_order(system, nodes, operands[3])?,
            Op::Store if count == 2 => b":seq-cst",
            Op::Store | Op::Exchange | Op::FetchThen(_) | Op::ThenFetch(_) => {
                self.atomic_order(system, nodes, operands[2])?
            }
            Op::CompareExchange | Op::CompareExchangeAt => {
                self.atomic_order(system, nodes, operands[count - 2])?
            }
            Op::Fence | Op::CompilerFence | Op::IsLockFree => b":seq-cst",
        };
        let t = self.atomic_pointee(system, nodes, name, a)?;
        let t = self.types.unqualified(t)?;
        let arithmetic = match op {
            Op::FetchThen(_) | Op::ThenFetch(_) => true,
            _ => false,
        };
        if arithmetic && self.types.get(t).kind != Kind::Int {
            return Err(self.uncovered(&[b"`", name, b"` on a type that is not an integer"]));
        }
        let mut view = Text::new();
        view.put(b"(cast (ptr (atom ");
        self.types.spell(t, &mut view);
        view.put(b")) ");
        match op {
            Op::Load => {
                self.write_order_meta(system, order, b":seq-cst")?;
                self.w(system, b"(deref (deref ")?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b"))")
            }
            Op::LoadAt => {
                let pt = self.types.pointer(t)?;
                self.w(system, b"(set! (deref ")?;
                self.value(system, nodes, operands[1], pt)?;
                self.w(system, b") ")?;
                self.write_order_meta(system, order, b":seq-cst")?;
                self.w(system, b"(deref (deref ")?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b")))")
            }
            Op::Store | Op::Exchange => {
                self.write_order_meta(system, order, b":seq-cst")?;
                self.w(
                    system,
                    if op == Op::Store {
                        b"(reset! "
                    } else {
                        b"(reset-vals! "
                    },
                )?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b" ")?;
                self.value(system, nodes, operands[1], t)?;
                self.w(system, b")")
            }
            Op::StoreAt => {
                let pt = self.types.pointer(t)?;
                self.write_order_meta(system, order, b":seq-cst")?;
                self.w(system, b"(reset! ")?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b" (deref ")?;
                self.value(system, nodes, operands[1], pt)?;
                self.w(system, b"))")
            }
            Op::ExchangeAt => {
                let pt = self.types.pointer(t)?;
                self.w(system, b"(set! (deref ")?;
                self.value(system, nodes, operands[2], pt)?;
                self.w(system, b") ")?;
                self.write_order_meta(system, order, b":seq-cst")?;
                self.w(system, b"(reset-vals! ")?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b" (deref ")?;
                self.value(system, nodes, operands[1], pt)?;
                self.w(system, b")))")
            }
            Op::FetchThen(f) | Op::ThenFetch(f) => {
                let old = match op {
                    Op::FetchThen(_) => true,
                    _ => false,
                };
                if old {
                    self.w(system, b"(field ")?;
                    self.write_order_meta(system, order, b":seq-cst")?;
                    self.w(system, b"(swap-vals! ")?;
                } else {
                    self.write_order_meta(system, order, b":seq-cst")?;
                    self.w(system, b"(swap! ")?;
                }
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b" ")?;
                self.w(system, f)?;
                self.w(system, b" ")?;
                self.value(system, nodes, operands[1], t)?;
                self.w(system, if old { b") 0)" } else { b")" })
            }
            Op::CompareExchange | Op::CompareExchangeAt => {
                let pt = self.types.pointer(t)?;
                let pure_expected = self.pure(system, nodes, operands[1])?;
                let exp_local = if !pure_expected {
                    let e = self.tag(b"__cap_exp", b"");
                    self.w(system, b"(let [")?;
                    self.w(system, e.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, operands[1], pt)?;
                    self.w(system, b"] ")?;
                    e
                } else {
                    cap_infer::text::ShortName::new()
                };
                let fail_order = self.atomic_order(system, nodes, operands[count - 1])?;
                let weak = if name == b"__c11_atomic_compare_exchange_weak" {
                    true
                } else if count == 6 {
                    match self.constant_value(system, nodes, operands[3])? {
                        Some(v) => v != 0,
                        None => false,
                    }
                } else {
                    false
                };
                let by_pointer = op == Op::CompareExchangeAt;
                let seen = self.tag(b"__cap_cas", b"");
                self.w(system, b"(let [")?;
                if weak && by_pointer {
                    self.w(system, b"^{:c/weak true, :c/by-pointer true} ")?;
                } else if weak {
                    self.w(system, b"^{:c/weak true} ")?;
                } else if by_pointer {
                    self.w(system, b"^{:c/by-pointer true} ")?;
                }
                self.w(system, seen.get())?;
                self.w(system, b" ")?;
                self.write_order_meta(system, order, fail_order)?;
                self.w(system, b"(compare-and-set-vals! ")?;
                self.atomic_view(system, nodes, &view, a)?;
                self.w(system, b" (deref ")?;
                if pure_expected {
                    self.value(system, nodes, operands[1], pt)?;
                } else {
                    self.w(system, exp_local.get())?;
                }
                self.w(system, b") ")?;
                if op == Op::CompareExchangeAt {
                    self.w(system, b"(deref ")?;
                    self.value(system, nodes, operands[2], pt)?;
                    self.w(system, b")")?;
                } else {
                    self.value(system, nodes, operands[2], t)?;
                }
                self.w(system, b")] (if (field ")?;
                self.w(system, seen.get())?;
                self.w(system, b" 0) true (begin (set! (deref ")?;
                if pure_expected {
                    self.value(system, nodes, operands[1], pt)?;
                } else {
                    self.w(system, exp_local.get())?;
                }
                self.w(system, b") (field ")?;
                self.w(system, seen.get())?;
                self.w(system, b" 1)) false)))")?;
                if !pure_expected {
                    self.w(system, b")")?;
                }
                Ok(())
            }
            Op::Fence | Op::CompilerFence | Op::IsLockFree => Ok(()),
        }
    }

    pub fn atomic_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        a: u32,
    ) -> Result<u32, Fault> {
        let (op, _) = match atomic(name) {
            Some(x) => x,
            None => return Ok(VOID),
        };
        match op {
            Op::LoadAt | Op::Store | Op::StoreAt | Op::ExchangeAt | Op::Fence | Op::CompilerFence => {
                Ok(VOID)
            }
            Op::CompareExchange | Op::CompareExchangeAt | Op::IsLockFree => Ok(BOOL),
            _ => {
                let t = self.atomic_pointee(system, nodes, name, a)?;
                self.types.unqualified(t)
            }
        }
    }

    fn atomic_order(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        operand: u32,
    ) -> Result<&'static [u8], Fault> {
        Ok(match self.constant_value(system, nodes, operand)? {
            Some(v) => order_keyword(v),
            None => b":seq-cst",
        })
    }

    fn atomic_pointee(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        a: u32,
    ) -> Result<u32, Fault> {
        if a == NO_NODE {
            return Err(self.uncovered(&[b"`", name, b"` without operands"]));
        }
        let t = self.type_of(system, nodes, a)?;
        let t = self.decay(t)?;
        let e = self.types.get(t);
        if e.kind != Kind::Pointer {
            return Err(self.uncovered(&[b"`", name, b"` on an operand that is not a pointer"]));
        }
        let inner = self.types.get(e.inner);
        let scalar =
            inner.kind == Kind::Int || inner.kind == Kind::Bool || inner.kind == Kind::Pointer;
        let cap_width = inner.size == 16 && (inner.kind == Kind::Pointer || inner.intcap);
        if !scalar
            || !(inner.size == 1
                || inner.size == 2
                || inner.size == 4
                || inner.size == 8
                || cap_width)
        {
            return Err(self.uncovered(&[
                b"`",
                name,
                b"` on a type that is not a 1-, 2-, 4- or 8-byte scalar or capability",
            ]));
        }
        Ok(e.inner)
    }

    fn atomic_view(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        view: &Text,
        a: u32,
    ) -> Result<(), Fault> {
        self.w(system, view.get())?;
        self.emit(system, nodes, a)?;
        self.w(system, b")")
    }

    fn write_order_meta(
        &mut self,
        system: &mut System,
        order: &[u8],
        fail_order: &[u8],
    ) -> Result<(), Fault> {
        if order == b":seq-cst" && fail_order == b":seq-cst" {
            return Ok(());
        }
        self.w(system, b"^{:order ")?;
        self.w(system, order)?;
        if fail_order != b":seq-cst" && fail_order != order {
            self.w(system, b", :failure-order ")?;
            self.w(system, fail_order)?;
        }
        self.w(system, b"} ")
    }
}

pub(crate) fn atomic(name: &[u8]) -> Option<(Op, usize)> {
    let mut i = 0;
    while i < BUILTINS.len() {
        if BUILTINS[i].0 == name {
            return Some((BUILTINS[i].1, BUILTINS[i].2));
        }
        i += 1;
    }
    None
}

fn order_keyword(v: i128) -> &'static [u8] {
    match v {
        0 => b":relaxed",
        1 | 2 => b":acquire",
        3 => b":release",
        4 => b":acq-rel",
        _ => b":seq-cst",
    }
}

pub(crate) fn spelling(op: Op) -> &'static [u8] {
    let mut i = 0;
    while i < BUILTINS.len() {
        if BUILTINS[i].1 == op {
            return BUILTINS[i].0;
        }
        i += 1;
    }
    b""
}
