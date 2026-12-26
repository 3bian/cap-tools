// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Compositional refinement `.verdict.axioms` manifest emission (`LD-007`).
//!
//! Matches the exact Clojure schema produced by `cap-prove compose`:
//! `(verdict-axioms {:status ..., :proved-symbols [...], :missing-symbols [...], :objects [...], :axioms [...], :axiom-count N, :sha256 "..."})`.

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, concat, dirname};
use cap_common_elf::symbol::Symbol;

use crate::linker::{Linker, NAME, NONE, Stop};
use crate::options::PATH;
use crate::symbols::IN_SECTION;

const MAX_SYMS: usize = 128;
const MAX_OBJS: usize = 64;
const MAX_AXIOMS: usize = 64;
const MAX_CERT: usize = 65_536;
const MAX_OUT: usize = 32_768;

#[derive(Clone, Copy)]
struct NameBuf {
    bytes: [u8; 128],
    len: usize,
}

impl NameBuf {
    fn empty() -> NameBuf {
        NameBuf {
            bytes: [0u8; 128],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> NameBuf {
        let mut b = NameBuf::empty();
        let n = if s.len() > 128 { 128 } else { s.len() };
        b.bytes[..n].copy_from_slice(&s[..n]);
        b.len = n;
        b
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
struct PathBuf256 {
    bytes: [u8; 256],
    len: usize,
}

impl PathBuf256 {
    fn empty() -> PathBuf256 {
        PathBuf256 {
            bytes: [0u8; 256],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> PathBuf256 {
        let mut b = PathBuf256::empty();
        let n = if s.len() > 256 { 256 } else { s.len() };
        b.bytes[..n].copy_from_slice(&s[..n]);
        b.len = n;
        b
    }

    fn slice(&self) -> &[u8] {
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

fn push_unique_path(arr: &mut [PathBuf256], count: &mut usize, p: &[u8]) {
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
    arr[*count] = PathBuf256::from_slice(p);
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

fn strip_obj_suffix(path: &[u8]) -> &[u8] {
    let base = basename(path);
    let dir_len = path.len() - base.len();
    let suffixes: [&[u8]; 4] = [b".cap.o", b".obj", b".rlib", b".o"];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if base.len() > s.len() && &base[base.len() - s.len()..] == s {
            return &path[..dir_len + base.len() - s.len()];
        }
        k += 1;
    }
    path
}

fn find_proof_companion(
    system: &mut System,
    obj: &[u8],
    lisp_dir: &[u8],
    out: &mut [u8; PATH],
) -> usize {
    let stem = strip_obj_suffix(obj);
    let suffix = b".proof.lisp";
    if stem.len() + suffix.len() <= PATH {
        out[..stem.len()].copy_from_slice(stem);
        out[stem.len()..stem.len() + suffix.len()].copy_from_slice(suffix);
        let n = stem.len() + suffix.len();
        if system.size(&out[..n]).is_ok() {
            return n;
        }
    }
    if !lisp_dir.is_empty() {
        let base = basename(stem);
        if let Some(n) = concat(&[lisp_dir, b"/", base, suffix], out)
            && system.size(&out[..n]).is_ok()
        {
            return n;
        }
    }
    0
}

fn skip_ws(src: &[u8], pos: &mut usize) {
    while *pos < src.len() {
        let b = src[*pos];
        if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b',' {
            *pos += 1;
        } else if b == b';' {
            while *pos < src.len() && src[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

fn read_token<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    if *pos >= src.len() {
        return None;
    }
    let start = *pos;
    let b = src[start];
    if b == b'(' || b == b')' || b == b'[' || b == b']' || b == b'{' || b == b'}' {
        return None;
    }
    if b == b'"' {
        *pos += 1;
        while *pos < src.len() {
            let c = src[*pos];
            *pos += 1;
            if c == b'\\' && *pos < src.len() {
                *pos += 1;
            } else if c == b'"' {
                break;
            }
        }
        return Some(&src[start..*pos]);
    }
    while *pos < src.len() {
        let c = src[*pos];
        if c == b' '
            || c == b'\t'
            || c == b'\n'
            || c == b'\r'
            || c == b','
            || c == b'('
            || c == b')'
            || c == b'['
            || c == b']'
            || c == b'{'
            || c == b'}'
            || c == b';'
        {
            break;
        }
        *pos += 1;
    }
    if *pos > start {
        Some(&src[start..*pos])
    } else {
        None
    }
}

fn skip_sexpr(src: &[u8], pos: &mut usize) -> bool {
    skip_ws(src, pos);
    if *pos >= src.len() {
        return false;
    }
    let b = src[*pos];
    if b == b'(' || b == b'[' || b == b'{' {
        let mut depth = 0u32;
        while *pos < src.len() {
            let c = src[*pos];
            if c == b';' {
                while *pos < src.len() && src[*pos] != b'\n' {
                    *pos += 1;
                }
                continue;
            }
            if c == b'"' {
                *pos += 1;
                while *pos < src.len() {
                    let s = src[*pos];
                    *pos += 1;
                    if s == b'\\' && *pos < src.len() {
                        *pos += 1;
                    } else if s == b'"' {
                        break;
                    }
                }
                continue;
            }
            *pos += 1;
            if c == b'(' || c == b'[' || c == b'{' {
                depth += 1;
            } else if c == b')' || c == b']' || c == b'}' {
                if depth <= 1 {
                    return true;
                }
                depth -= 1;
            }
        }
        return false;
    }
    read_token(src, pos).is_some()
}

fn scan_cert_metadata(
    src: &[u8],
    proved_syms: &mut [NameBuf],
    proved_count: &mut usize,
    objects: &mut [PathBuf256],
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
        if !skip_sexpr(src, &mut form_end) {
            break;
        }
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
                } else if head == b"rv64-refines"
                    || head == b"rv64-equiv"
                    || head == b"asm-refines"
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
                        if !skip_sexpr(src, &mut p) {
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

fn sha256_hex(data: &[u8], out: &mut [u8; 64]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let total_bits = (data.len() as u64) * 8;
    let total_blocks = (data.len() + 9).div_ceil(64);
    let mut bi = 0usize;
    while bi < total_blocks {
        let mut block = [0u8; 64];
        let base = bi * 64;
        let mut j = 0usize;
        while j < 64 {
            let idx = base + j;
            if idx < data.len() {
                block[j] = data[idx];
            } else if idx == data.len() {
                block[j] = 0x80;
            }
            j += 1;
        }
        if bi + 1 == total_blocks {
            block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        }
        let mut w = [0u32; 64];
        let mut t = 0usize;
        while t < 16 {
            w[t] = u32::from_be_bytes([
                block[t * 4],
                block[t * 4 + 1],
                block[t * 4 + 2],
                block[t * 4 + 3],
            ]);
            t += 1;
        }
        while t < 64 {
            let s0 = w[t - 15].rotate_right(7) ^ w[t - 15].rotate_right(18) ^ (w[t - 15] >> 3);
            let s1 = w[t - 2].rotate_right(17) ^ w[t - 2].rotate_right(19) ^ (w[t - 2] >> 10);
            w[t] = w[t - 16]
                .wrapping_add(s0)
                .wrapping_add(w[t - 7])
                .wrapping_add(s1);
            t += 1;
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        t = 0;
        while t < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[t])
                .wrapping_add(w[t]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
            t += 1;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
        bi += 1;
    }
    let digits = b"0123456789abcdef";
    let mut i = 0usize;
    while i < 8 {
        let bytes = h[i].to_be_bytes();
        let mut k = 0usize;
        while k < 4 {
            out[i * 8 + k * 2] = digits[(bytes[k] >> 4) as usize];
            out[i * 8 + k * 2 + 1] = digits[(bytes[k] & 0x0f) as usize];
            k += 1;
        }
        i += 1;
    }
}

fn push_bytes(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
    let mut i = 0;
    while i < s.len() && *pos < buf.len() {
        buf[*pos] = s[i];
        *pos += 1;
        i += 1;
    }
}

fn verify_cert_with_kernel(system: &mut System, cert_path: &[u8]) -> Option<bool> {
    let mut exe_buf = [0u8; PATH];
    let mut self_path = [0u8; PATH];
    let kernel_len = if let Some(sp) = system.program(&mut self_path) {
        let len = sp.min(PATH);
        let dir = dirname(&self_path[..len]);
        if !dir.is_empty() && dir != b"." {
            concat(&[dir, b"/cap-kernel"], &mut exe_buf).unwrap_or(0)
        } else {
            0
        }
    } else {
        0
    };
    let prog: &[u8] = if kernel_len > 0 && system.size(&exe_buf[..kernel_len]).is_ok() {
        &exe_buf[..kernel_len]
    } else {
        b"cap-kernel"
    };
    let args: [&[u8]; 1] = [cert_path];
    match system.spawn(prog, &args) {
        Ok(0) => Some(true),
        Ok(_) => Some(false),
        Err(_) => None,
    }
}

pub fn write_verdict_axioms(linker: &mut Linker, output: &[u8]) -> Result<(), Stop> {
    let explicit = linker.options.verdict_axioms_length > 0;
    if !explicit
        && (linker.options.no_lisp
            || linker.options.image == crate::image::Image::Relocatable
            || dirname(output) == b"/dev")
    {
        return Ok(());
    }

    let mut ldir = [0u8; PATH];
    let llen = linker.options.lisp_dir_length;
    ldir[..llen].copy_from_slice(&linker.options.lisp_dir[..llen]);
    let lisp_dir = &ldir[..llen];

    let obj_count = linker.objects.length() as u32;
    let mut cert_paths = [PathBuf256::empty(); MAX_OBJS];
    let mut cert_count = 0usize;
    let mut objects = [PathBuf256::empty(); MAX_OBJS];
    let mut object_count = 0usize;
    let mut proved_syms = [NameBuf::empty(); MAX_SYMS];
    let mut proved_count = 0usize;
    let mut missing_syms = [NameBuf::empty(); MAX_SYMS];
    let mut missing_count = 0usize;
    let mut axioms = [NameBuf::empty(); MAX_AXIOMS];
    let mut axiom_count = 0usize;
    let mut kernel_failed = false;

    let mut idx = 0u32;
    while idx < obj_count {
        let o = match linker.object(idx) {
            Ok(o) => o,
            Err(_) => {
                idx += 1;
                continue;
            }
        };
        let mut opath = [0u8; PATH];
        let on = if o.member == 0 {
            linker.options.input(&mut linker.system, o.file, &mut opath)
        } else {
            linker.object_name(&o, &mut opath)
        };
        if on > 0 {
            push_unique_path(&mut objects, &mut object_count, &opath[..on]);
            if o.member == 0 {
                let mut cbuf = [0u8; PATH];
                let cn = find_proof_companion(&mut linker.system, &opath[..on], lisp_dir, &mut cbuf);
                if cn > 0 {
                    push_unique_path(&mut cert_paths, &mut cert_count, &cbuf[..cn]);
                }
            }
        }
        idx += 1;
    }

    if !explicit && cert_count == 0 {
        // Keep unproved C/Linux Kbuild outputs completely clean.
        return Ok(());
    }

    let mut out_path = [0u8; PATH];
    let out_len = if explicit {
        let n = linker.options.verdict_axioms_length;
        out_path[..n].copy_from_slice(&linker.options.verdict_axioms[..n]);
        n
    } else {
        match concat(&[output, b".verdict.axioms"], &mut out_path) {
            Some(n) => n,
            None => return Ok(()),
        }
    };

    let mut buf = [0u8; MAX_CERT];
    let mut ci = 0usize;
    while ci < cert_count {
        let mut pbuf = [0u8; 256];
        let plen = cert_paths[ci].len;
        pbuf[..plen].copy_from_slice(cert_paths[ci].slice());
        if let Ok(fd) = linker.system.open(&pbuf[..plen], Access::Read) {
            let mut total = 0usize;
            loop {
                if total >= buf.len() {
                    break;
                }
                match linker.system.read(fd, &mut buf[total..]) {
                    Ok(0) => break,
                    Ok(n) => total += n,
                    Err(_) => break,
                }
            }
            linker.system.close(fd);
            scan_cert_metadata(
                &buf[..total],
                &mut proved_syms,
                &mut proved_count,
                &mut objects,
                &mut object_count,
                &mut axioms,
                &mut axiom_count,
            );
            if let Some(false) = verify_cert_with_kernel(&mut linker.system, &pbuf[..plen]) {
                kernel_failed = true;
            }
        } else {
            kernel_failed = true;
        }
        ci += 1;
    }

    // Check defined global function symbols from linked objects against proved_syms
    let mut sid = 0u32;
    while sid < linker.symbols.length() {
        if let Ok(g) = linker.global(sid)
            && g.def == IN_SECTION
            && g.kind == Symbol::FUNCTION
            && g.object != NONE
        {
            let mut sname = [0u8; NAME];
            let sl = linker.symbols.name(&mut linker.system, sid, &mut sname);
            if sl > 0 && !sname[..sl].starts_with(b"__riscv_") && !has_name(&proved_syms, proved_count, &sname[..sl]) {
                push_unique_name(&mut missing_syms, &mut missing_count, &sname[..sl]);
            }
        }
        sid += 1;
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

    let mut body = [0u8; MAX_OUT];
    let mut bpos = 0usize;
    push_bytes(&mut body, &mut bpos, b"(verdict-axioms {:status ");
    push_bytes(&mut body, &mut bpos, status);
    push_bytes(&mut body, &mut bpos, b", :proved-symbols [");
    let mut i = 0;
    while i < proved_count {
        if i > 0 {
            push_bytes(&mut body, &mut bpos, b" ");
        }
        push_bytes(&mut body, &mut bpos, proved_syms[i].slice());
        i += 1;
    }
    push_bytes(&mut body, &mut bpos, b"], :missing-symbols [");
    let mut m = 0;
    while m < missing_count {
        if m > 0 {
            push_bytes(&mut body, &mut bpos, b" ");
        }
        push_bytes(&mut body, &mut bpos, missing_syms[m].slice());
        m += 1;
    }
    push_bytes(&mut body, &mut bpos, b"], :objects [");
    let mut o = 0;
    while o < object_count {
        if o > 0 {
            push_bytes(&mut body, &mut bpos, b" ");
        }
        push_bytes(&mut body, &mut bpos, b"\"");
        push_bytes(&mut body, &mut bpos, objects[o].slice());
        push_bytes(&mut body, &mut bpos, b"\"");
        o += 1;
    }
    push_bytes(&mut body, &mut bpos, b"], :axioms [");
    let mut a = 0;
    while a < axiom_count {
        if a > 0 {
            push_bytes(&mut body, &mut bpos, b" ");
        }
        push_bytes(&mut body, &mut bpos, axioms[a].slice());
        a += 1;
    }
    let mut nbuf = [0u8; 16];
    let nlen = decimal(axiom_count as u64, &mut nbuf);
    push_bytes(&mut body, &mut bpos, b"], :axiom-count ");
    push_bytes(&mut body, &mut bpos, &nbuf[..nlen]);
    let mut hash_hex = [0u8; 64];
    sha256_hex(&body[..bpos], &mut hash_hex);
    push_bytes(&mut body, &mut bpos, b", :sha256 \"");
    push_bytes(&mut body, &mut bpos, &hash_hex);
    push_bytes(&mut body, &mut bpos, b"\"})\n");

    let parent = dirname(&out_path[..out_len]);
    if !parent.is_empty() && parent != b"." {
        let _ = linker.system.make_directory(parent);
    }
    let f = match linker.system.open(&out_path[..out_len], Access::Write) {
        Ok(fd) => fd,
        Err(_) => {
            return Err(linker.error(b"C006", &[&out_path[..out_len], b": cannot be written"]));
        }
    };
    let ok = linker.system.write(f, &body[..bpos]).is_ok();
    linker.system.close(f);
    if !ok {
        let _ = linker.system.remove(&out_path[..out_len]);
        return Err(linker.error(b"C006", &[&out_path[..out_len], b": cannot be written"]));
    }
    Ok(())
}
