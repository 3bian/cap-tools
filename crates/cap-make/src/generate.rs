// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::plan::Operation;
use crate::print::Out;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{NONE, Stop, Store};
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::path::basename;

pub fn run(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
    target: &[u8],
) -> Result<bool, Stop> {
    let id = op.id();
    if id == b"generate.kconfig" {
        return crate::zephyr::generate_kconfig(system, store, problems, resolved, op);
    }
    if id == b"generate.version" {
        return crate::zephyr::generate_version(system, store, problems, resolved, op);
    }
    if id == b"generate.dts" {
        return crate::zephyr::generate_dts(system, store, problems, resolved, op);
    }
    if id == b"generate.strerror" {
        return crate::zephyr::generate_strerror(system, store, problems, op);
    }
    if id == b"generate.syscalls" {
        return crate::zephyr::generate_syscalls(system, store, problems, resolved, op);
    }
    if id == b"generate.offsets" {
        return crate::zephyr::generate_offsets(system, store, problems, op);
    }
    if id == b"generate.isr_tables" {
        return crate::zephyr::generate_isr_tables(system, store, problems, resolved, op, target);
    }
    if id == b"generate.headers" {
        return crate::freebsd::generate_headers(system, store, problems, resolved, op);
    }
    if id == b"generate.links" {
        return crate::freebsd::generate_links(system, store, problems, resolved, op);
    }
    if id == b"generate.kobj" {
        return crate::freebsd::generate_kobj(system, store, problems, resolved, op);
    }
    let path = op.outputs.get(0);
    let file = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            problems.parts(
                system,
                store,
                NONE,
                b"B011",
                &[op.id(), b": cannot write ", path],
            );
            return Ok(false);
        }
    };
    let mut out = Out::new(file);
    let name = basename(path);
    if name == b"board.lisp" {
        board(system, store, resolved, &mut out);
    } else if name == b"tests.lisp" {
        tests(system, store, resolved, &mut out);
    }
    out.flush(system);
    let failed = out.failed;
    system.close(file);
    if failed {
        problems.parts(
            system,
            store,
            NONE,
            b"B011",
            &[op.id(), b": cannot write ", path],
        );
    }
    Ok(!failed)
}

fn header(system: &mut System, out: &mut Out, unit: &[u8], what: &[u8]) {
    out.put(
        system,
        b";; Written by cap-make from the resolved project: ",
    );
    out.put(system, what);
    out.put(system, b".\n(ns ");
    out.put(system, unit);
    out.put(system, b" {:language :c})\n");
}

fn board(system: &mut System, store: &Store, resolved: &Resolved, out: &mut Out) {
    header(system, out, b"board", b"the board's interrupt names");
    let list = if resolved.board == NONE {
        NONE
    } else {
        let body = Resolved::body(store, resolved.board);
        store.lookup(body, b":interrupts")
    };
    out.put(system, b"(enum InterruptName {:cpp/fixed true} u16 [");
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    let mut first = true;
    while e != NONE {
        let name = store.lookup(e, b":name");
        let number = store.lookup(e, b":number");
        if name != NONE && number != NONE {
            if !first {
                out.put(system, b", ");
            }
            first = false;
            out.put(system, store.text(name));
            out.put(system, b" (the i32 ");
            out.value(system, store, number);
            out.put(system, b")");
        }
        e = store.next(e);
    }
    out.put(system, b"])\n");
}

fn tests(system: &mut System, store: &Store, resolved: &Resolved, out: &mut Out) {
    header(system, out, b"tests", b"the firmware's tests");
    out.put(
        system,
        b"(deftype char u8)\n(extern run_test_started [msg (ptr char)] unit)\n",
    );
    out.put(
        system,
        b"(extern run_test_finished [msg (ptr char), result i32] unit)\n",
    );
    let body = Resolved::body(store, resolved.firmware);
    let list = store.lookup(body, b":tests");
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    let mut n = 0;
    while e != NONE {
        let name = store.lookup(e, b":name");
        if name != NONE {
            if flag(store, e, b":enabled-only") {
                let enabled = store.lookup(e, b":enabled");
                let on = enabled == NONE || flag(store, e, b":enabled");
                out.put(system, b"(def ^:const TestEnabled_");
                out.put(system, store.text(name));
                out.put(system, if on { b" i32 1)\n" } else { b" i32 0)\n" });
            } else {
                let compartment = store.lookup(e, b":compartment");
                out.put(system, b"(extern test_");
                out.put(system, store.text(name));
                if compartment != NONE && !flag(store, e, b":absorbed") {
                    out.put(system, b" {:compartment ");
                    out.string(system, store.text(compartment));
                    out.put(system, b", :entry true}");
                }
                out.put(system, b" [] i32)\n");
                n += 1;
                title(system, store, e, name, n, out);
            }
        }
        e = store.next(e);
    }
    out.put(system, b"(defn run_all_tests {:private true} [] unit");
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    let mut n = 0;
    while e != NONE {
        let name = store.lookup(e, b":name");
        if name != NONE && !flag(store, e, b":enabled-only") {
            n += 1;
            let mut t = [0u8; 24];
            let tn = title_name(n, &mut t);
            out.put(
                system,
                b"\n  (run_test_started (cast (ptr char) (addr-of (index ",
            );
            out.put(system, &t[..tn]);
            out.put(
                system,
                b" 0))))\n  (run_test_finished (cast (ptr char) (addr-of (index ",
            );
            out.put(system, &t[..tn]);
            out.put(system, b" 0))) (test_");
            out.put(system, store.text(name));
            out.put(system, b"))");
        }
        e = store.next(e);
    }
    out.put(system, b")\n");
}

fn flag(store: &Store, e: u32, key: &[u8]) -> bool {
    let v = store.lookup(e, key);
    v != NONE && store.shape(v) == crate::value::Shape::Boolean && store.get(v).value == 1
}

fn title_name(n: usize, out: &mut [u8; 24]) -> usize {
    let mut k = cap_common::text::words::copy(out, b"str.");
    k += cap_common::text::number::decimal(n as u64, &mut out[k..]);
    k
}

fn title(system: &mut System, store: &Store, e: u32, name: u32, n: usize, out: &mut Out) {
    let t = store.lookup(e, b":title");
    let text = if t != NONE {
        store.text(t)
    } else {
        store.text(name)
    };
    let mut b = [0u8; 24];
    let bn = title_name(n, &mut b);
    out.put(system, b"(def ^{:private true} ");
    out.put(system, &b[..bn]);
    out.put(system, b" (array u8 ");
    out.number(system, text.len() as u64 + 1);
    out.put(system, b") (make (array u8 ");
    out.number(system, text.len() as u64 + 1);
    out.put(system, b")");
    let mut i = 0;
    while i < text.len() {
        out.put(system, b" ");
        out.number(system, text[i] as u64);
        i += 1;
    }
    out.put(system, b" 0))\n");
}
