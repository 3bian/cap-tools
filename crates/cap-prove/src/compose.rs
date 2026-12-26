// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Whole-program compositional refinement linker emitting `<NAME>.verdict.axioms`
//! (`PRV-006`, `KRN-006`).

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_kernel::check::read_token;
use cap_kernel::expr::{MAX_NAME, skip_sexpr, skip_ws, write_bytes};
use cap_kernel::inspect::sha256_hex;
use cap_kernel::program::check_script;

pub const MAX_COMPOSE_CERTS: usize = 32;
pub const MAX_COMPOSE_SYMS: usize = 128;
pub const MAX_COMPOSE_OBJECTS: usize = 32;
pub const MAX_COMPOSE_AXIOMS: usize = 64;
const MAX_CERT_FILE: usize = 262_144;
const MAX_MANIFEST: usize = 65_536;

#[derive(Clone, Copy)]
pub struct NameBuf {
    pub bytes: [u8; MAX_NAME],
    pub len: usize,
}

impl NameBuf {
    pub fn empty() -> NameBuf {
        NameBuf {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> NameBuf {
        let mut b = NameBuf::empty();
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        b.bytes[..n].copy_from_slice(&s[..n]);
        b.len = n;
        b
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
pub struct PathItem {
    pub bytes: [u8; 256],
    pub len: usize,
}

impl PathItem {
    pub fn empty() -> PathItem {
        PathItem {
            bytes: [0u8; 256],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> PathItem {
        let mut p = PathItem::empty();
        let n = if s.len() > 256 { 256 } else { s.len() };
        p.bytes[..n].copy_from_slice(&s[..n]);
        p.len = n;
        p
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

fn push_unique_name(arr: &mut [NameBuf], count: &mut usize, name: &[u8]) {
    if name.is_empty() || *count >= arr.len() {
        return;
    }
    let mut i = 0;
    while i < *count {
        if arr[i].slice() == name {
            return;
        }
        i += 1;
    }
    arr[*count] = NameBuf::from_slice(name);
    *count += 1;
}

fn push_unique_path(arr: &mut [PathItem], count: &mut usize, p: &[u8]) {
    if p.is_empty() || *count >= arr.len() {
        return;
    }
    let mut i = 0;
    while i < *count {
        if arr[i].slice() == p {
            return;
        }
        i += 1;
    }
    arr[*count] = PathItem::from_slice(p);
    *count += 1;
}

fn has_name(arr: &[NameBuf], count: usize, name: &[u8]) -> bool {
    let mut i = 0;
    while i < count {
        if arr[i].slice() == name {
            return true;
        }
        i += 1;
    }
    false
}

fn scan_cert_metadata(
    src: &[u8],
    proved_syms: &mut [NameBuf],
    proved_count: &mut usize,
    objects: &mut [PathItem],
    object_count: &mut usize,
    axioms: &mut [NameBuf],
    axiom_count: &mut usize,
) {
    let mut pos = 0usize;
    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            break;
        }
        let form_start = pos;
        let mut form_end = pos;
        if skip_sexpr(src, &mut form_end).is_none() {
            break;
        }
        // Scan any `(axiom NAME)` inside the form.
        let mut scan = form_start;
        while scan < form_end {
            if src[scan] == b'(' {
                let mut sp = scan + 1;
                if let Some(tok) = read_token(src, &mut sp)
                    && tok == b"axiom"
                    && let Some(ax) = read_token(src, &mut sp)
                {
                    push_unique_name(axioms, axiom_count, ax);
                }
            }
            scan += 1;
        }

        if src[form_start] == b'(' {
            let mut p = form_start + 1;
            if let Some(head) = read_token(src, &mut p) {
                if head == b"theorem" {
                    if let Some(nm) = read_token(src, &mut p) {
                        push_unique_name(proved_syms, proved_count, nm);
                    }
                } else if head == b"rv64-refines" || head == b"rv64-equiv" || head == b"asm-refines"
                {
                    while p < form_end {
                        skip_ws(src, &mut p);
                        if p >= form_end || src[p] == b')' {
                            break;
                        }
                        let key = match read_token(src, &mut p) {
                            Some(k) => k,
                            None => break,
                        };
                        skip_ws(src, &mut p);
                        let vs = p;
                        if skip_sexpr(src, &mut p).is_none() {
                            break;
                        }
                        let ve = p;
                        if key == b":symbol" {
                            push_unique_name(proved_syms, proved_count, &src[vs..ve]);
                        } else if key == b":object" && ve >= vs + 2 && src[vs] == b'"' {
                            push_unique_path(objects, object_count, &src[vs + 1..ve - 1]);
                        }
                    }
                }
            }
        }
        pos = form_end;
    }
}

fn read_all(system: &mut System, path: &[u8], buf: &mut [u8]) -> Option<usize> {
    let fd = system.open(path, Access::Read).ok()?;
    let mut total = 0usize;
    loop {
        if total >= buf.len() {
            system.close(fd);
            return None;
        }
        match system.read(fd, &mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => {
                system.close(fd);
                return None;
            }
        }
    }
    system.close(fd);
    Some(total)
}

fn write_all(system: &mut System, path: &[u8], data: &[u8]) -> bool {
    let fd = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = system.write(fd, data).is_ok();
    system.close(fd);
    ok
}

/// Link and verify multiple per-function `.proof.lisp` certificates through standalone
/// `cap-kernel` and emit a deterministic `<NAME>.verdict.axioms` manifest (`PRV-006`).
pub fn run_compose(
    system: &mut System,
    cert_paths: &[PathItem],
    required_syms: &[NameBuf],
    out_path: &[u8],
    allow_axioms: bool,
) -> i32 {
    let mut proved_syms = [NameBuf::empty(); MAX_COMPOSE_SYMS];
    let mut proved_count = 0usize;
    let mut objects = [PathItem::empty(); MAX_COMPOSE_OBJECTS];
    let mut object_count = 0usize;
    let mut axioms = [NameBuf::empty(); MAX_COMPOSE_AXIOMS];
    let mut axiom_count = 0usize;
    let mut kernel_failed = false;

    let mut buf = [0u8; MAX_CERT_FILE];
    let mut ci = 0usize;
    while ci < cert_paths.len() {
        let p = cert_paths[ci].slice();
        let len = match read_all(system, p, &mut buf) {
            Some(n) => n,
            None => {
                let _ = system.write(File::ERROR, b"error[V002]: cannot read certificate `");
                let _ = system.write(File::ERROR, p);
                let _ = system.write(File::ERROR, b"`\n");
                return 2;
            }
        };
        // Always re-check every certificate directly in standalone cap-kernel!
        if let Err(rej) = check_script(system, &buf[..len], allow_axioms) {
            kernel_failed = true;
            let _ = system.write(File::ERROR, b"error[V002]: certificate `");
            let _ = system.write(File::ERROR, p);
            let _ = system.write(File::ERROR, b"` rejected by cap-kernel: ");
            let _ = system.write(File::ERROR, rej.message());
            let _ = system.write(File::ERROR, b"\n");
        }
        scan_cert_metadata(
            &buf[..len],
            &mut proved_syms,
            &mut proved_count,
            &mut objects,
            &mut object_count,
            &mut axioms,
            &mut axiom_count,
        );
        ci += 1;
    }

    let mut missing = [NameBuf::empty(); MAX_COMPOSE_SYMS];
    let mut missing_count = 0usize;
    let mut ri = 0usize;
    while ri < required_syms.len() {
        let sym = required_syms[ri].slice();
        if !has_name(&proved_syms, proved_count, sym) {
            push_unique_name(&mut missing, &mut missing_count, sym);
            let _ = system.write(
                File::ERROR,
                b"error[V003]: missing refinement certificate for required symbol `",
            );
            let _ = system.write(File::ERROR, sym);
            let _ = system.write(File::ERROR, b"`\n");
        }
        ri += 1;
    }

    let status: &[u8] = if kernel_failed {
        b":rejected"
    } else if missing_count > 0 {
        b":incomplete"
    } else if axiom_count > 0 {
        b":axioms-present"
    } else {
        b":proved"
    };

    let mut body = [0u8; MAX_MANIFEST];
    let mut bpos = 0usize;
    let _ = write_bytes(b"(verdict-axioms {:status ", &mut body, &mut bpos);
    let _ = write_bytes(status, &mut body, &mut bpos);
    let _ = write_bytes(b", :proved-symbols [", &mut body, &mut bpos);
    let mut i = 0;
    while i < proved_count {
        if i > 0 {
            let _ = write_bytes(b" ", &mut body, &mut bpos);
        }
        let _ = write_bytes(proved_syms[i].slice(), &mut body, &mut bpos);
        i += 1;
    }
    let _ = write_bytes(b"], :missing-symbols [", &mut body, &mut bpos);
    let mut m = 0;
    while m < missing_count {
        if m > 0 {
            let _ = write_bytes(b" ", &mut body, &mut bpos);
        }
        let _ = write_bytes(missing[m].slice(), &mut body, &mut bpos);
        m += 1;
    }
    let _ = write_bytes(b"], :objects [", &mut body, &mut bpos);
    let mut o = 0;
    while o < object_count {
        if o > 0 {
            let _ = write_bytes(b" ", &mut body, &mut bpos);
        }
        let _ = write_bytes(b"\"", &mut body, &mut bpos);
        let _ = write_bytes(objects[o].slice(), &mut body, &mut bpos);
        let _ = write_bytes(b"\"", &mut body, &mut bpos);
        o += 1;
    }
    let _ = write_bytes(b"], :axioms [", &mut body, &mut bpos);
    let mut a = 0;
    while a < axiom_count {
        if a > 0 {
            let _ = write_bytes(b" ", &mut body, &mut bpos);
        }
        let _ = write_bytes(axioms[a].slice(), &mut body, &mut bpos);
        a += 1;
    }
    let mut nbuf = [0u8; 16];
    let nlen = decimal(axiom_count as u64, &mut nbuf);
    let _ = write_bytes(b"], :axiom-count ", &mut body, &mut bpos);
    let _ = write_bytes(&nbuf[..nlen], &mut body, &mut bpos);

    let mut hash_hex = [0u8; 64];
    sha256_hex(&body[..bpos], &mut hash_hex);
    let _ = write_bytes(b", :sha256 \"", &mut body, &mut bpos);
    let _ = write_bytes(&hash_hex, &mut body, &mut bpos);
    let _ = write_bytes(b"\"})\n", &mut body, &mut bpos);

    if !out_path.is_empty() {
        if !write_all(system, out_path, &body[..bpos]) {
            let _ = system.write(File::ERROR, b"error[V004]: cannot write .verdict.axioms\n");
            return 2;
        }
    } else {
        let _ = system.write(File::OUTPUT, &body[..bpos]);
    }

    if kernel_failed || missing_count > 0 || (!allow_axioms && axiom_count > 0) {
        1
    } else {
        0
    }
}
