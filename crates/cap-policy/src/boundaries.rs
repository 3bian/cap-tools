// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Policy boundary audits (`POL-006`, `POL-005`):
//! - Cross-check function `:needs` effect rows against compartment capability grants (`P010`)
//! - Enforce physical `specs/` vs `proofs/` module separation (`P012`)
//! - Flag unlinked modules silently escaping proof audit (`P007`)

use cap_common::lisp::position::Position;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_kernel::check::read_token;
use cap_kernel::expr::{skip_sexpr, skip_ws};
use cap_kernel::inspect::sha256_hex;

use crate::options::Options;

const MAX_GRANTS: usize = 64;
const MAX_CAPS_PER_GRANT: usize = 16;
const MAX_MODS: usize = 64;
const MAX_FINDINGS: usize = 128;
const MAX_NAME: usize = 64;
const MAX_MSG: usize = 224;
const MAX_FILE_BYTES: usize = 131_072;

#[derive(Clone, Copy)]
struct ShortName {
    bytes: [u8; MAX_NAME],
    len: usize,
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
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
struct CompGrant {
    comp: ShortName,
    caps: [ShortName; MAX_CAPS_PER_GRANT],
    cap_count: usize,
}

impl CompGrant {
    fn empty() -> CompGrant {
        CompGrant {
            comp: ShortName::empty(),
            caps: [ShortName::empty(); MAX_CAPS_PER_GRANT],
            cap_count: 0,
        }
    }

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
}

#[derive(Clone, Copy)]
pub struct BoundaryFinding {
    /// Policy code index in `CODES` (0=P001 .. 11=P012).
    pub code_idx: u8,
    pub file_idx: usize,
    pub pos: Position,
    pub subject: [u8; MAX_NAME],
    pub subject_len: usize,
    pub msg: [u8; MAX_MSG],
    pub msg_len: usize,
}

impl BoundaryFinding {
    pub fn empty() -> BoundaryFinding {
        BoundaryFinding {
            code_idx: 11,
            file_idx: 0,
            pos: Position::new(),
            subject: [0u8; MAX_NAME],
            subject_len: 0,
            msg: [0u8; MAX_MSG],
            msg_len: 0,
        }
    }

    fn put_msg(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.msg_len < MAX_MSG {
            self.msg[self.msg_len] = s[i];
            self.msg_len += 1;
            i += 1;
        }
    }

    fn set_subject(&mut self, s: &[u8]) {
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        self.subject[..n].copy_from_slice(&s[..n]);
        self.subject_len = n;
    }

    pub fn subject_slice(&self) -> &[u8] {
        &self.subject[..self.subject_len]
    }

    pub fn msg_slice(&self) -> &[u8] {
        &self.msg[..self.msg_len]
    }
}

pub struct BoundaryReport {
    pub findings: [BoundaryFinding; MAX_FINDINGS],
    pub count: usize,
}

impl BoundaryReport {
    pub fn new() -> BoundaryReport {
        BoundaryReport {
            findings: [BoundaryFinding::empty(); MAX_FINDINGS],
            count: 0,
        }
    }

    fn push(&mut self, f: BoundaryFinding) {
        if self.count < MAX_FINDINGS {
            self.findings[self.count] = f;
            self.count += 1;
        }
    }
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
    path.starts_with(trimmed)
        && (path.len() == trimmed.len() || path[trimmed.len()] == b'/')
}

fn ends_with(hay: &[u8], suffix: &[u8]) -> bool {
    hay.len() >= suffix.len() && &hay[hay.len() - suffix.len()..] == suffix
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

fn parse_cap_list(src: &[u8], start: usize, end: usize, out: &mut [ShortName; MAX_CAPS_PER_GRANT]) -> usize {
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

fn add_grant(grants: &mut [CompGrant; MAX_GRANTS], count: &mut usize, comp: &[u8], caps: &[ShortName], cap_n: usize) {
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

fn pos_at_offset(src: &[u8], offset: usize) -> Position {
    let mut p = Position::new();
    let mut i = 0;
    let lim = if offset < src.len() { offset } else { src.len() };
    while i < lim {
        p = p.next(src[i]);
        i += 1;
    }
    p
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

/// Run `POL-006` (`:needs` vs compartment capability grants) and `POL-005` (`specs/` vs `proofs/`
/// separation and unlinked module detection) across all policy inputs and rules files.
pub fn audit_boundaries(system: &mut System, o: &Options, report: &mut BoundaryReport) {
    let mut grants = [CompGrant::empty(); MAX_GRANTS];
    let mut grant_count = 0usize;
    let mut proof_mods = [ShortName::empty(); MAX_MODS];
    let mut proof_mod_count = 0usize;
    let mut buf = [0u8; MAX_FILE_BYTES];

    // 1. Collect compartment capability grants from `--rules` files and all input files,
    //    and collect namespace names of modules located under `proofs/` (or `--proofs-dir`).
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
            let is_proof_file = starts_with_dir(path, o.proofs_dir())
                || path_has_segment(path, b"proofs");
            if is_proof_file {
                // Record declared `(ns NAME ...)` and file stem as proof-internal modules.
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

    // 2. Audit every input file for:
    //    (a) `:needs` vs compartment grants (`POL-006`, P010)
    //    (b) `specs/` importing from `proofs/` (`POL-005`, P012)
    //    (c) unlinked source modules omitted from `--linked` (`POL-005`, P007)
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
                            f.code_idx = 11; // P012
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
                                        f.code_idx = 9; // P010: over-broad CHERIoT compartment authority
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

        // Unlinked-module audit (`POL-005`): if `--linked` was provided, every non-exempt
        // source `.lisp` input must appear in the verified linked set.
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
                f.code_idx = 6; // P007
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

fn unquote(tok: &[u8]) -> &[u8] {
    if tok.len() >= 2 && tok[0] == b'"' && tok[tok.len() - 1] == b'"' {
        &tok[1..tok.len() - 1]
    } else {
        tok
    }
}

fn is_overbroad_cap(cap: &[u8]) -> bool {
    cap == b":unrestricted"
        || cap == b"unrestricted"
        || cap == b":all"
        || cap == b"all"
        || cap == b":root"
        || cap == b"root"
        || cap == b":host-all"
        || cap == b"host-all"
        || cap == b":ambient"
        || cap == b"ambient"
}

fn eq_hex(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn verify_file_sha256(
    system: &mut System,
    sbom_path: &[u8],
    rel_or_abs: &[u8],
    expected_hex: &[u8],
) -> Result<(), bool> {
    if expected_hex.len() != 64 {
        return Err(false);
    }
    let mut fbuf = [0u8; MAX_FILE_BYTES];
    let mut flen = read_bytes(system, rel_or_abs, &mut fbuf);
    let mut opened = flen > 0 || system.size(rel_or_abs).is_ok();
    if !opened && !rel_or_abs.starts_with(b"/") {
        // Try relative to the directory containing the SBOM file.
        let mut dir_end = sbom_path.len();
        while dir_end > 0 && sbom_path[dir_end - 1] != b'/' {
            dir_end -= 1;
        }
        if dir_end > 0 && dir_end + rel_or_abs.len() <= 512 {
            let mut joined = [0u8; 512];
            joined[..dir_end].copy_from_slice(&sbom_path[..dir_end]);
            joined[dir_end..dir_end + rel_or_abs.len()].copy_from_slice(rel_or_abs);
            let jp = &joined[..dir_end + rel_or_abs.len()];
            if system.size(jp).is_ok() {
                flen = read_bytes(system, jp, &mut fbuf);
                opened = true;
            }
        }
    }
    if !opened {
        return Err(false);
    }
    let mut got = [0u8; 64];
    sha256_hex(&fbuf[..flen], &mut got);
    if eq_hex(&got, expected_hex) {
        Ok(())
    } else {
        Err(true)
    }
}

fn cap_in_list(list: &[ShortName], n: usize, cap: &[u8]) -> bool {
    let mut i = 0;
    while i < n {
        if list[i].slice() == cap {
            return true;
        }
        i += 1;
    }
    false
}

fn find_grant(grants: &[CompGrant; MAX_GRANTS], grant_count: usize, name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < grant_count {
        if grants[i].comp.slice() == name {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn check_sbom_caps(
    fi: usize,
    src: &[u8],
    offset: usize,
    subject: &[u8],
    caps: &[ShortName],
    cap_n: usize,
    top_caps: &[ShortName],
    top_cap_n: usize,
    grants: &[CompGrant; MAX_GRANTS],
    grant_count: usize,
    report: &mut BoundaryReport,
) {
    let explicit_grant = find_grant(grants, grant_count, subject);
    let mut i = 0;
    while i < cap_n {
        let cap = caps[i].slice();
        let overbroad = is_overbroad_cap(cap);
        let exceeds_top = top_cap_n > 0 && !cap_in_list(top_caps, top_cap_n, cap);
        let exceeds_grant = match explicit_grant {
            Some(gi) => !grants[gi].allows(cap),
            None => false,
        };
        if overbroad || exceeds_top || exceeds_grant {
            let mut f = BoundaryFinding::empty();
            f.code_idx = 9; // P010
            f.file_idx = fi;
            f.pos = pos_at_offset(src, offset);
            f.set_subject(subject);
            f.put_msg(b"SBOM entry `");
            f.put_msg(subject);
            f.put_msg(b"` requests unauthorized or over-broad capability `");
            f.put_msg(cap);
            f.put_msg(b"`");
            report.push(f);
        }
        i += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_sbom_form(
    system: &mut System,
    fi: usize,
    sbom_path: &[u8],
    src: &[u8],
    fs: usize,
    fe: usize,
    grants: &[CompGrant; MAX_GRANTS],
    grant_count: usize,
    report: &mut BoundaryReport,
) {
    let mut p = fs + 1;
    let _ = read_token(src, &mut p); // "sbom"
    skip_ws(src, &mut p);
    if p >= fe || src[p] != b'{' {
        return;
    }
    let map_start = p + 1;
    let mut top_caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
    let mut top_cap_n = 0usize;
    let mut output_path: &[u8] = b"";
    let mut output_sha: &[u8] = b"";
    let mut packages_span = (0usize, 0usize);
    let mut comps_span = (0usize, 0usize);
    let mut units_span = (0usize, 0usize);

    let mut mp = map_start;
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
        if k == b":caps" {
            top_cap_n = parse_cap_list(src, vs, mp, &mut top_caps);
            let mut ci = 0;
            while ci < top_cap_n {
                if is_overbroad_cap(top_caps[ci].slice()) {
                    let mut f = BoundaryFinding::empty();
                    f.code_idx = 9; // P010
                    f.file_idx = fi;
                    f.pos = pos_at_offset(src, vs);
                    f.set_subject(b"sbom");
                    f.put_msg(b"SBOM declares forbidden ambient capability `");
                    f.put_msg(top_caps[ci].slice());
                    f.put_msg(b"`");
                    report.push(f);
                }
                ci += 1;
            }
        } else if k == b":output" {
            output_path = unquote(&src[vs..mp]);
        } else if k == b":sha256" {
            output_sha = unquote(&src[vs..mp]);
        } else if k == b":packages" {
            packages_span = (vs, mp);
        } else if k == b":compartments" {
            comps_span = (vs, mp);
        } else if k == b":units" {
            units_span = (vs, mp);
        }
    }

    if !output_path.is_empty() && !output_sha.is_empty() && verify_file_sha256(system, sbom_path, output_path, output_sha).is_err() {
        let mut f = BoundaryFinding::empty();
        f.code_idx = 11; // P012
        f.file_idx = fi;
        f.pos = pos_at_offset(src, fs);
        f.set_subject(output_path);
        f.put_msg(b"SBOM output artifact `");
        f.put_msg(output_path);
        f.put_msg(b"` failed SHA-256 verification");
        report.push(f);
    }

    // Verify `:packages` vector entries.
    if packages_span.1 > packages_span.0 && src[packages_span.0] == b'[' {
        let mut vp = packages_span.0 + 1;
        while vp < packages_span.1 {
            skip_ws(src, &mut vp);
            if vp >= packages_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut pkg_name: &[u8] = b"package";
            let mut pkg_path: &[u8] = b"";
            let mut pkg_sha: &[u8] = b"";
            let mut pkg_caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
            let mut pkg_cap_n = 0usize;
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":name" {
                    pkg_name = unquote(&src[vs..ep]);
                } else if k == b":path" {
                    pkg_path = unquote(&src[vs..ep]);
                } else if k == b":sha256" {
                    pkg_sha = unquote(&src[vs..ep]);
                } else if k == b":caps" {
                    pkg_cap_n = parse_cap_list(src, vs, ep, &mut pkg_caps);
                }
            }
            if !pkg_path.is_empty() && verify_file_sha256(system, sbom_path, pkg_path, pkg_sha).is_err() {
                let mut f = BoundaryFinding::empty();
                f.code_idx = 11; // P012
                f.file_idx = fi;
                f.pos = pos_at_offset(src, es);
                f.set_subject(pkg_name);
                f.put_msg(b"SBOM package `");
                f.put_msg(pkg_name);
                f.put_msg(b"` failed SHA-256 pin verification");
                report.push(f);
            }
            check_sbom_caps(
                fi,
                src,
                es,
                pkg_name,
                &pkg_caps,
                pkg_cap_n,
                &top_caps,
                top_cap_n,
                grants,
                grant_count,
                report,
            );
        }
    }

    // Verify `:compartments` capability budgets.
    if comps_span.1 > comps_span.0 && src[comps_span.0] == b'[' {
        let mut vp = comps_span.0 + 1;
        while vp < comps_span.1 {
            skip_ws(src, &mut vp);
            if vp >= comps_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut cname: &[u8] = b"compartment";
            let mut ccaps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
            let mut ccap_n = 0usize;
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":name" {
                    cname = unquote(&src[vs..ep]);
                } else if k == b":caps" {
                    ccap_n = parse_cap_list(src, vs, ep, &mut ccaps);
                }
            }
            check_sbom_caps(
                fi,
                src,
                es,
                cname,
                &ccaps,
                ccap_n,
                &top_caps,
                top_cap_n,
                grants,
                grant_count,
                report,
            );
        }
    }

    // Verify `:units` object SHA-256 when present on disk.
    if units_span.1 > units_span.0 && src[units_span.0] == b'[' {
        let mut vp = units_span.0 + 1;
        while vp < units_span.1 {
            skip_ws(src, &mut vp);
            if vp >= units_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut obj_path: &[u8] = b"";
            let mut obj_sha: &[u8] = b"";
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":object" {
                    obj_path = unquote(&src[vs..ep]);
                } else if k == b":sha256" {
                    obj_sha = unquote(&src[vs..ep]);
                }
            }
            if !obj_path.is_empty() && !obj_sha.is_empty() && verify_file_sha256(system, sbom_path, obj_path, obj_sha).is_err() {
                let mut f = BoundaryFinding::empty();
                f.code_idx = 11; // P012
                f.file_idx = fi;
                f.pos = pos_at_offset(src, es);
                f.set_subject(obj_path);
                f.put_msg(b"SBOM unit object `");
                f.put_msg(obj_path);
                f.put_msg(b"` failed SHA-256 verification");
                report.push(f);
            }
        }
    }
}
