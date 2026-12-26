// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Controlled opaque-by-default definition unfolding (`:unfold`) and digest-keyed
//! declaration-level proof caching with `--no-cache` fail-closed standalone kernel
//! re-checking (`PRV-007`, `HYG-012`).

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_kernel::check::read_token;
use cap_kernel::expr::{MAX_NAME, skip_sexpr, skip_ws, write_bytes};
use cap_kernel::inspect::sha256_hex;

use crate::lisp::{DefnSpan, MAX_FUNCS};

const MAX_UNFOLD_PARAMS: usize = 4;

#[derive(Clone, Copy)]
pub struct UnfoldDef {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub params: [[u8; MAX_NAME]; MAX_UNFOLD_PARAMS],
    pub param_lens: [usize; MAX_UNFOLD_PARAMS],
    pub param_count: usize,
    pub body_start: usize,
    pub body_end: usize,
    pub span_start: usize,
    pub span_end: usize,
    pub marked_unfold: bool,
}

impl UnfoldDef {
    pub fn empty() -> UnfoldDef {
        UnfoldDef {
            name: [0u8; MAX_NAME],
            name_len: 0,
            params: [[0u8; MAX_NAME]; MAX_UNFOLD_PARAMS],
            param_lens: [0usize; MAX_UNFOLD_PARAMS],
            param_count: 0,
            body_start: 0,
            body_end: 0,
            span_start: 0,
            span_end: 0,
            marked_unfold: false,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

fn slice_has(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// Extract single-expression helper definitions and record whether each carries `:unfold true`.
pub fn collect_unfold_defs(
    src: &[u8],
    defns: &[DefnSpan],
    fn_count: usize,
    out: &mut [UnfoldDef; MAX_FUNCS],
) -> usize {
    let mut count = 0usize;
    let mut i = 0;
    while i < fn_count && count < MAX_FUNCS {
        let sp = defns[i];
        let mut p = sp.start;
        skip_ws(src, &mut p);
        if p < sp.end && src[p] == b'(' {
            p += 1;
            let _head = read_token(src, &mut p);
            let _name = read_token(src, &mut p);
            skip_ws(src, &mut p);
            let mut marked = false;
            if p < sp.end && src[p] == b'{' {
                let ms = p;
                if skip_sexpr(src, &mut p).is_some() {
                    let map = &src[ms..p];
                    if slice_has(map, b":unfold true") {
                        marked = true;
                    }
                }
            }
            skip_ws(src, &mut p);
            let mut u = UnfoldDef::empty();
            u.name[..sp.name_len].copy_from_slice(&sp.name[..sp.name_len]);
            u.name_len = sp.name_len;
            u.span_start = sp.start;
            u.span_end = sp.end;
            u.marked_unfold = marked;

            if p < sp.end && src[p] == b'[' {
                let vs = p;
                if skip_sexpr(src, &mut p).is_some() {
                    let ve = p;
                    let mut vp = vs + 1;
                    while vp + 1 < ve && u.param_count < MAX_UNFOLD_PARAMS {
                        skip_ws(src, &mut vp);
                        if vp >= ve || src[vp] == b']' {
                            break;
                        }
                        if let Some(pn) = read_token(src, &mut vp) {
                            let take = if pn.len() > MAX_NAME {
                                MAX_NAME
                            } else {
                                pn.len()
                            };
                            u.params[u.param_count][..take].copy_from_slice(&pn[..take]);
                            u.param_lens[u.param_count] = take;
                            u.param_count += 1;
                            // skip parameter type
                            let _ = skip_sexpr(src, &mut vp);
                        } else {
                            break;
                        }
                    }
                }
                // skip return type
                let _ = skip_sexpr(src, &mut p);
                skip_ws(src, &mut p);
                let bs = p;
                if skip_sexpr(src, &mut p).is_some() {
                    u.body_start = bs;
                    u.body_end = p;
                    out[count] = u;
                    count += 1;
                }
            }
        }
        i += 1;
    }
    count
}

fn caller_allows_unfold(caller_src: &[u8], callee_name: &[u8], callee: &UnfoldDef) -> bool {
    if callee.marked_unfold {
        return true;
    }
    // Check if caller's attribute map explicitly requests `:unfold [callee]` or `:unfold callee`.
    let mut p = 0usize;
    while p < caller_src.len() && caller_src[p] != b'{' {
        p += 1;
    }
    if p >= caller_src.len() {
        return false;
    }
    let ms = p;
    let mut me = p;
    if skip_sexpr(caller_src, &mut me).is_none() {
        return false;
    }
    let map = &caller_src[ms..me];
    let mut mp = 1usize;
    while mp + 1 < map.len() {
        skip_ws(map, &mut mp);
        if mp >= map.len() || map[mp] == b'}' {
            break;
        }
        let key = match read_token(map, &mut mp) {
            Some(k) => k,
            None => break,
        };
        skip_ws(map, &mut mp);
        let vs = mp;
        if skip_sexpr(map, &mut mp).is_none() {
            break;
        }
        let ve = mp;
        if key == b":unfold" {
            let val = &map[vs..ve];
            if val == callee_name {
                return true;
            }
            if val.len() >= 2 && val[0] == b'[' {
                let mut vp = 1usize;
                while vp + 1 < val.len() {
                    skip_ws(val, &mut vp);
                    if vp >= val.len() || val[vp] == b']' {
                        break;
                    }
                    if let Some(tok) = read_token(val, &mut vp)
                        && tok == callee_name
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Expand calls to `:unfold`-permitted helper definitions inside a single `defn` span,
/// leaving all non-`:unfold` definitions strictly opaque (`PRV-007`).
pub fn unfold_defn_calls(
    full_src: &[u8],
    caller_span: &DefnSpan,
    defs: &[UnfoldDef],
    def_count: usize,
    out: &mut [u8],
) -> (usize, bool) {
    let caller = &full_src[caller_span.start..caller_span.end];
    let mut pos = 0usize;
    let mut opos = 0usize;
    let mut did_unfold = false;

    while pos < caller.len() {
        if caller[pos] == b'(' {
            let mut p = pos + 1;
            if let Some(head) = read_token(caller, &mut p) {
                let mut matched: Option<usize> = None;
                let mut di = 0;
                while di < def_count {
                    if defs[di].name_slice() == head
                        && head != caller_span.name_slice()
                        && caller_allows_unfold(caller, head, &defs[di])
                    {
                        matched = Some(di);
                        break;
                    }
                    di += 1;
                }
                if let Some(di) = matched {
                    let def = &defs[di];
                    let mut arg_spans = [(0usize, 0usize); MAX_UNFOLD_PARAMS];
                    let mut argc = 0usize;
                    let mut ap = p;
                    let mut ok = true;
                    while argc < def.param_count {
                        skip_ws(caller, &mut ap);
                        let a_s = ap;
                        if skip_sexpr(caller, &mut ap).is_none() {
                            ok = false;
                            break;
                        }
                        arg_spans[argc] = (a_s, ap);
                        argc += 1;
                    }
                    skip_ws(caller, &mut ap);
                    if ok && argc == def.param_count && ap < caller.len() && caller[ap] == b')' {
                        // Substitute parameters into the helper body.
                        let body = &full_src[def.body_start..def.body_end];
                        let mut bp = 0usize;
                        while bp < body.len() {
                            if !cap_kernel::expr::is_delim(body[bp]) {
                                let ts = bp;
                                while bp < body.len() && !cap_kernel::expr::is_delim(body[bp]) {
                                    bp += 1;
                                }
                                let tok = &body[ts..bp];
                                let mut replaced = false;
                                let mut k = 0;
                                while k < def.param_count {
                                    if tok == &def.params[k][..def.param_lens[k]] {
                                        let (a_s, a_e) = arg_spans[k];
                                        let _ = write_bytes(&caller[a_s..a_e], out, &mut opos);
                                        replaced = true;
                                        break;
                                    }
                                    k += 1;
                                }
                                if !replaced {
                                    let _ = write_bytes(tok, out, &mut opos);
                                }
                            } else {
                                let _ = write_bytes(&body[bp..bp + 1], out, &mut opos);
                                bp += 1;
                            }
                        }
                        did_unfold = true;
                        pos = ap + 1;
                        continue;
                    }
                }
            }
        }
        let _ = write_bytes(&caller[pos..pos + 1], out, &mut opos);
        pos += 1;
    }
    (opos, did_unfold)
}

/// Compute transitive SHA-256 content digest for a declaration + any unfolded dependencies (`PRV-007`).
pub fn decl_digest_hex(
    defn_bytes: &[u8],
    allow_axioms: bool,
    out_hex: &mut [u8; 64],
) {
    let mut payload = [0u8; 32_768];
    let mut pos = 0usize;
    let _ = write_bytes(b"cap-prove-v1:", &mut payload, &mut pos);
    let _ = write_bytes(
        if allow_axioms { b"ax1:" } else { b"ax0:" },
        &mut payload,
        &mut pos,
    );
    let take = if defn_bytes.len() > payload.len() - pos {
        payload.len() - pos
    } else {
        defn_bytes.len()
    };
    payload[pos..pos + take].copy_from_slice(&defn_bytes[..take]);
    pos += take;
    sha256_hex(&payload[..pos], out_hex);
}

fn cache_entry_path(cache_dir: &[u8], hex: &[u8; 64], out: &mut [u8; 512]) -> usize {
    let mut pos = 0usize;
    let _ = write_bytes(cache_dir, out, &mut pos);
    if pos > 0 && out[pos - 1] != b'/' {
        let _ = write_bytes(b"/", out, &mut pos);
    }
    let _ = write_bytes(hex, out, &mut pos);
    let _ = write_bytes(b".proof.lisp", out, &mut pos);
    pos
}

/// Load a cached declaration certificate if present under `cache_dir`.
pub fn load_cached_proof(
    system: &mut System,
    cache_dir: &[u8],
    hex: &[u8; 64],
    out: &mut [u8],
) -> Option<usize> {
    let mut path = [0u8; 512];
    let plen = cache_entry_path(cache_dir, hex, &mut path);
    let fd = system.open(&path[..plen], Access::Read).ok()?;
    let mut total = 0usize;
    loop {
        if total >= out.len() {
            system.close(fd);
            return None;
        }
        match system.read(fd, &mut out[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => {
                system.close(fd);
                return None;
            }
        }
    }
    system.close(fd);
    if total == 0 { None } else { Some(total) }
}

/// Store a kernel-checked declaration certificate under `cache_dir`.
pub fn store_cached_proof(
    system: &mut System,
    cache_dir: &[u8],
    hex: &[u8; 64],
    cert: &[u8],
) -> bool {
    let mut path = [0u8; 512];
    let plen = cache_entry_path(cache_dir, hex, &mut path);
    let fd = match system.open(&path[..plen], Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = system.write(fd, cert).is_ok();
    system.close(fd);
    ok
}
