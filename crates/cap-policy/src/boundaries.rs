// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod boundary_finding;
pub mod boundary_report;

mod sbom;

use cap_common::lisp::position::Position;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_kernel::check::read_token;
use cap_kernel::expr::{skip_sexpr, skip_ws};

pub use crate::boundaries::boundary_finding::BoundaryFinding;
pub use crate::boundaries::boundary_report::BoundaryReport;
use crate::boundaries::sbom::audit_sbom_form;
use crate::options::Options;

const MAX_CAPS_PER_GRANT: usize = 16;
const MAX_FILE_BYTES: usize = 131_072;
const MAX_FINDINGS: usize = 128;
const MAX_GRANTS: usize = 64;
const MAX_MODS: usize = 64;
const MAX_MSG: usize = 224;
const MAX_NAME: usize = 64;

#[derive(Clone, Copy)]
struct CompGrant {
    comp: ShortName,
    caps: [ShortName; MAX_CAPS_PER_GRANT],
    cap_count: usize,
}

#[derive(Clone, Copy)]
struct ShortName {
    bytes: [u8; MAX_NAME],
    len: usize,
}

impl CompGrant {
    fn allows(&self, cap: &[u8]) -> bool {
        let mut i = 0;
        while i < self.cap_count {
            if self.caps[i].slice() == cap {
                return true;
            }
            i += 1;
        }
        false
    }

    fn empty() -> CompGrant {
        CompGrant {
            comp: ShortName::empty(),
            caps: [ShortName::empty(); MAX_CAPS_PER_GRANT],
            cap_count: 0,
        }
    }
}

impl ShortName {
    fn empty() -> ShortName {
        ShortName {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> ShortName {
        let mut out = ShortName::empty();
        let n = if s.len() > MAX_NAME {
            MAX_NAME
        } else {
            s.len()
        };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

fn add_grant(
    grants: &mut [CompGrant; MAX_GRANTS],
    count: &mut usize,
    comp: &[u8],
    caps: &[ShortName],
    cap_n: usize,
) {
    let mut idx: Option<usize> = None;
    let mut i = 0;
    while i < *count {
        if grants[i].comp.slice() == comp {
            idx = Some(i);
            break;
        }
        i += 1;
    }
    let gi = match idx {
        Some(k) => k,
        None => {
            if *count >= MAX_GRANTS {
                return;
            }
            let k = *count;
            grants[k] = CompGrant::empty();
            grants[k].comp = ShortName::from_slice(comp);
            *count += 1;
            k
        }
    };
    let mut c = 0;
    while c < cap_n && grants[gi].cap_count < MAX_CAPS_PER_GRANT {
        if !grants[gi].allows(caps[c].slice()) {
            let slot = grants[gi].cap_count;
            grants[gi].caps[slot] = caps[c];
            grants[gi].cap_count += 1;
        }
        c += 1;
    }
}

pub fn audit_boundaries(system: &mut System, o: &Options, report: &mut BoundaryReport) {
    let mut grants = [CompGrant::empty(); MAX_GRANTS];
    let mut grant_count = 0usize;
    let mut proof_mods = [ShortName::empty(); MAX_MODS];
    let mut proof_mod_count = 0usize;
    let mut buf = [0u8; MAX_FILE_BYTES];

    let mut ri = 0;
    while ri < o.policy_rules.count() {
        let len = read_bytes(system, o.policy_rules.get(ri), &mut buf);
        if len > 0 {
            scan_grants_in_buf(&buf[..len], &mut grants, &mut grant_count);
        }
        ri += 1;
    }

    let mut fi = 0;
    while fi < o.inputs.count() {
        let path = o.inputs.get(fi);
        let len = read_bytes(system, path, &mut buf);
        if len > 0 {
            scan_grants_in_buf(&buf[..len], &mut grants, &mut grant_count);
            let is_proof_file =
                starts_with_dir(path, o.proofs_dir()) || path_has_segment(path, b"proofs");
            if is_proof_file {
                let mut pos = 0usize;
                while pos < len {
                    skip_ws(&buf[..len], &mut pos);
                    if pos >= len {
                        break;
                    }
                    let fs = pos;
                    let mut fe = pos;
                    if skip_sexpr(&buf[..len], &mut fe).is_none() {
                        break;
                    }
                    if buf[fs] == b'(' {
                        let mut p = fs + 1;
                        if let Some(h) = read_token(&buf[..len], &mut p)
                            && h == b"ns"
                            && let Some(ns_name) = read_token(&buf[..len], &mut p)
                            && proof_mod_count < MAX_MODS
                        {
                            proof_mods[proof_mod_count] = ShortName::from_slice(ns_name);
                            proof_mod_count += 1;
                        }
                    }
                    pos = fe;
                }
            }
        }
        fi += 1;
    }

    let mut fi = 0;
    while fi < o.inputs.count() {
        let path = o.inputs.get(fi);
        let len = read_bytes(system, path, &mut buf);
        if len == 0 {
            fi += 1;
            continue;
        }
        let src = &buf[..len];
        let is_spec_file =
            starts_with_dir(path, o.specs_dir()) || path_has_segment(path, b"specs");
        let is_proof_cert = ends_with(path, b".proof.lisp")
            || ends_with(path, b".facts")
            || ends_with(path, b".sbom.lisp");
        let mut file_comp = ShortName::empty();
        let mut is_exempt = false;

        let mut pos = 0usize;
        while pos < len {
            skip_ws(src, &mut pos);
            if pos >= len {
                break;
            }
            let fs = pos;
            let mut fe = pos;
            if skip_sexpr(src, &mut fe).is_none() {
                break;
            }
            if src[fs] == b'(' {
                let mut p = fs + 1;
                if let Some(head) = read_token(src, &mut p) {
                    if head == b"ns" {
                        let _ns = read_token(src, &mut p);
                        skip_ws(src, &mut p);
                        if p < fe && src[p] == b'{' {
                            let mut mp = p + 1;
                            while mp < fe {
                                skip_ws(src, &mut mp);
                                if mp >= fe || src[mp] == b'}' {
                                    break;
                                }
                                let k = match read_token(src, &mut mp) {
                                    Some(k) => k,
                                    None => break,
                                };
                                skip_ws(src, &mut mp);
                                let vs = mp;
                                if skip_sexpr(src, &mut mp).is_none() {
                                    break;
                                }
                                if k == b":compartment" {
                                    let mut cv = &src[vs..mp];
                                    if cv.len() >= 2 && cv[0] == b'"' {
                                        cv = &cv[1..cv.len() - 1];
                                    }
                                    file_comp = ShortName::from_slice(cv);
                                } else if k == b":exempt" && &src[vs..mp] == b"true" {
                                    is_exempt = true;
                                }
                            }
                        }
                    } else if (head == b"import" || head == b"require")
                        && is_spec_file
                        && let Some(target) = read_token(src, &mut p)
                    {
                        let mut target_clean = target;
                        if target_clean.len() >= 2 && target_clean[0] == b'[' {
                            let mut tp = 1;
                            if let Some(inner) = read_token(target_clean, &mut tp) {
                                target_clean = inner;
                            }
                        }
                        let mut forbidden = target_clean.starts_with(b"proofs.")
                            || target_clean.starts_with(b"proofs/");
                        let mut pm = 0;
                        while !forbidden && pm < proof_mod_count {
                            if proof_mods[pm].slice() == target_clean {
                                forbidden = true;
                            }
                            pm += 1;
                        }
                        if forbidden {
                            let mut f = BoundaryFinding::empty();
                            f.code_idx = 11;
                            f.file_idx = fi;
                            f.pos = pos_at_offset(src, fs);
                            f.set_subject(target_clean);
                            f.put_msg(b"specification module under `specs/` must not import proof-internal module `");
                            f.put_msg(target_clean);
                            f.put_msg(b"`");
                            report.push(f);
                        }
                    } else if head == b"sbom" {
                        audit_sbom_form(
                            system,
                            fi,
                            path,
                            src,
                            fs,
                            fe,
                            &grants,
                            grant_count,
                            report,
                        );
                    } else if head == b"defn"
                        && let Some(fname) = read_token(src, &mut p)
                    {
                        skip_ws(src, &mut p);
                        if p < fe && src[p] == b'{' {
                            let mut fn_comp = file_comp;
                            let mut needs = [ShortName::empty(); MAX_CAPS_PER_GRANT];
                            let mut needs_count = 0usize;
                            let mut mp = p + 1;
                            while mp < fe {
                                skip_ws(src, &mut mp);
                                if mp >= fe || src[mp] == b'}' {
                                    break;
                                }
                                let k = match read_token(src, &mut mp) {
                                    Some(k) => k,
                                    None => break,
                                };
                                skip_ws(src, &mut mp);
                                let vs = mp;
                                if skip_sexpr(src, &mut mp).is_none() {
                                    break;
                                }
                                if k == b":compartment" {
                                    let mut cv = &src[vs..mp];
                                    if cv.len() >= 2 && cv[0] == b'"' {
                                        cv = &cv[1..cv.len() - 1];
                                    }
                                    fn_comp = ShortName::from_slice(cv);
                                } else if k == b":needs" {
                                    needs_count = parse_cap_list(src, vs, mp, &mut needs);
                                }
                            }
                            if needs_count > 0 && (fn_comp.len > 0 || grant_count > 0) {
                                let mut found_grant: Option<usize> = None;
                                let mut gi = 0;
                                while gi < grant_count {
                                    if grants[gi].comp.slice() == fn_comp.slice() {
                                        found_grant = Some(gi);
                                        break;
                                    }
                                    gi += 1;
                                }
                                let mut ni = 0;
                                while ni < needs_count {
                                    let cap = needs[ni].slice();
                                    let allowed = match found_grant {
                                        Some(gidx) => grants[gidx].allows(cap),
                                        None => false,
                                    };
                                    if !allowed {
                                        let mut f = BoundaryFinding::empty();
                                        f.code_idx = 9;
                                        f.file_idx = fi;
                                        f.pos = pos_at_offset(src, fs);
                                        f.set_subject(fname);
                                        f.put_msg(b"function `");
                                        f.put_msg(fname);
                                        if fn_comp.len > 0 {
                                            f.put_msg(b"` in compartment `");
                                            f.put_msg(fn_comp.slice());
                                        }
                                        f.put_msg(b"` declares undeclared `:needs` capability `");
                                        f.put_msg(cap);
                                        f.put_msg(b"`");
                                        report.push(f);
                                    }
                                    ni += 1;
                                }
                            }
                        }
                    }
                }
            }
            pos = fe;
        }

        if o.linked_modules.count() > 0 && !is_proof_cert && !is_exempt {
            let mut linked = false;
            let mut li = 0;
            let base = basename(path);
            while li < o.linked_modules.count() {
                let lp = o.linked_modules.get(li);
                if lp == path || basename(lp) == base {
                    linked = true;
                    break;
                }
                li += 1;
            }
            if !linked {
                let mut f = BoundaryFinding::empty();
                f.code_idx = 6;
                f.file_idx = fi;
                f.pos = Position::new();
                f.set_subject(base);
                f.put_msg(b"unlinked module `");
                f.put_msg(base);
                f.put_msg(b"` omitted from verified build linkage without `:exempt true`");
                report.push(f);
            }
        }

        fi += 1;
    }
}

fn basename(path: &[u8]) -> &[u8] {
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'/' {
            return &path[i + 1..];
        }
    }
    path
}

fn ends_with(hay: &[u8], suffix: &[u8]) -> bool {
    hay.len() >= suffix.len() && &hay[hay.len() - suffix.len()..] == suffix
}

fn parse_cap_list(
    src: &[u8],
    start: usize,
    end: usize,
    out: &mut [ShortName; MAX_CAPS_PER_GRANT],
) -> usize {
    let mut count = 0usize;
    let mut p = start;
    if p < end && (src[p] == b'[' || src[p] == b'{') {
        p += 1;
    } else if p + 1 < end && src[p] == b'#' && src[p + 1] == b'{' {
        p += 2;
    }
    while p < end && count < MAX_CAPS_PER_GRANT {
        skip_ws(src, &mut p);
        if p >= end || src[p] == b']' || src[p] == b'}' {
            break;
        }
        if let Some(tok) = read_token(src, &mut p) {
            out[count] = ShortName::from_slice(tok);
            count += 1;
        } else {
            break;
        }
    }
    count
}

fn path_has_segment(path: &[u8], seg: &[u8]) -> bool {
    if seg.is_empty() || path.len() < seg.len() {
        return false;
    }
    if path.starts_with(seg) && (path.len() == seg.len() || path[seg.len()] == b'/') {
        return true;
    }
    let mut i = 0;
    while i + seg.len() < path.len() {
        if path[i] == b'/'
            && &path[i + 1..i + 1 + seg.len()] == seg
            && (i + 1 + seg.len() == path.len() || path[i + 1 + seg.len()] == b'/')
        {
            return true;
        }
        i += 1;
    }
    false
}

fn pos_at_offset(src: &[u8], offset: usize) -> Position {
    let mut p = Position::new();
    let mut i = 0;
    let lim = if offset < src.len() {
        offset
    } else {
        src.len()
    };
    while i < lim {
        p = p.next(src[i]);
        i += 1;
    }
    p
}

fn read_bytes(system: &mut System, path: &[u8], buf: &mut [u8]) -> usize {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut total = 0usize;
    while total < buf.len() {
        match system.read(fd, &mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => break,
        }
    }
    system.close(fd);
    total
}

fn scan_grants_in_buf(buf: &[u8], grants: &mut [CompGrant; MAX_GRANTS], grant_count: &mut usize) {
    let mut pos = 0usize;
    loop {
        skip_ws(buf, &mut pos);
        if pos >= buf.len() {
            break;
        }
        let fs = pos;
        let mut fe = pos;
        if skip_sexpr(buf, &mut fe).is_none() {
            break;
        }
        if buf[fs] == b'(' {
            let mut p = fs + 1;
            if let Some(head) = read_token(buf, &mut p) {
                if head == b"grant-compartment" || head == b"grant-package" {
                    if let Some(comp) = read_token(buf, &mut p) {
                        skip_ws(buf, &mut p);
                        let vs = p;
                        if skip_sexpr(buf, &mut p).is_some() {
                            let mut caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
                            let n = parse_cap_list(buf, vs, p, &mut caps);
                            add_grant(grants, grant_count, comp, &caps, n);
                        }
                    }
                } else if head == b"compartment"
                    && let Some(comp) = read_token(buf, &mut p)
                {
                    skip_ws(buf, &mut p);
                    if p < fe && buf[p] == b'{' {
                        let mut mp = p + 1;
                        while mp < fe {
                            skip_ws(buf, &mut mp);
                            if mp >= fe || buf[mp] == b'}' {
                                break;
                            }
                            let k = match read_token(buf, &mut mp) {
                                Some(k) => k,
                                None => break,
                            };
                            skip_ws(buf, &mut mp);
                            let vs = mp;
                            if skip_sexpr(buf, &mut mp).is_none() {
                                break;
                            }
                            if k == b":allow-needs"
                                || k == b":grants"
                                || k == b":capabilities"
                                || k == b":caps"
                            {
                                let mut caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
                                let n = parse_cap_list(buf, vs, mp, &mut caps);
                                add_grant(grants, grant_count, comp, &caps, n);
                            }
                        }
                    }
                }
            }
        }
        pos = fe;
    }
}

fn starts_with_dir(path: &[u8], dir: &[u8]) -> bool {
    if dir.is_empty() {
        return false;
    }
    let trimmed = if dir[dir.len() - 1] == b'/' {
        &dir[..dir.len() - 1]
    } else {
        dir
    };
    if trimmed.is_empty() {
        return false;
    }
    path.starts_with(trimmed) && (path.len() == trimmed.len() || path[trimmed.len()] == b'/')
}
