// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Transitive cone-digest hashing and affected-only test/proof selection (`CTST-006`).

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::output::Output;

pub const MAX_CONE_FILES: usize = 32;
pub const MAX_CONE_NODES: usize = 256;
pub const MAX_REFS_PER_NODE: usize = 32;
pub const MAX_SYM_LEN: usize = 64;
const MAX_FILE_BYTES: usize = 131_072;

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
    0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
    0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
    0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
    0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
    0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
    0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
    0xc671_78f2,
];

fn read_be32(b: &[u8]) -> u32 {
    ((b[0] as u32) << 24) | ((b[1] as u32) << 16) | ((b[2] as u32) << 8) | (b[3] as u32)
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    let mut i = 0usize;
    while i < 16 {
        w[i] = read_be32(&block[i * 4..i * 4 + 4]);
        i += 1;
    }
    while i < 64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
        i += 1;
    }
    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];
    let mut f = state[5];
    let mut g = state[6];
    let mut h = state[7];
    let mut r = 0usize;
    while r < 64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[r])
            .wrapping_add(w[r]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
        r += 1;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

pub fn sha256_hex(data: &[u8], out: &mut [u8; 64]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let mut offset = 0usize;
    let mut block = [0u8; 64];
    while offset + 64 <= data.len() {
        block.copy_from_slice(&data[offset..offset + 64]);
        sha256_compress(&mut state, &block);
        offset += 64;
    }
    let rem = data.len() - offset;
    let mut i = 0usize;
    while i < 64 {
        block[i] = 0;
        i += 1;
    }
    if rem > 0 {
        block[..rem].copy_from_slice(&data[offset..]);
    }
    block[rem] = 0x80;
    if rem >= 56 {
        sha256_compress(&mut state, &block);
        let mut j = 0usize;
        while j < 64 {
            block[j] = 0;
            j += 1;
        }
    }
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut k = 0usize;
    while k < 8 {
        block[56 + k] = ((bit_len >> (56 - k * 8)) & 0xff) as u8;
        k += 1;
    }
    sha256_compress(&mut state, &block);

    let mut w = 0usize;
    while w < 8 {
        let b0 = ((state[w] >> 24) & 0xff) as usize;
        let b1 = ((state[w] >> 16) & 0xff) as usize;
        let b2 = ((state[w] >> 8) & 0xff) as usize;
        let b3 = (state[w] & 0xff) as usize;
        out[w * 8] = HEX[b0 >> 4];
        out[w * 8 + 1] = HEX[b0 & 0x0f];
        out[w * 8 + 2] = HEX[b1 >> 4];
        out[w * 8 + 3] = HEX[b1 & 0x0f];
        out[w * 8 + 4] = HEX[b2 >> 4];
        out[w * 8 + 5] = HEX[b2 & 0x0f];
        out[w * 8 + 6] = HEX[b3 >> 4];
        out[w * 8 + 7] = HEX[b3 & 0x0f];
        w += 1;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Def,
    Test,
    Proof,
}

impl NodeKind {
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            NodeKind::Def => b"def",
            NodeKind::Test => b"test",
            NodeKind::Proof => b"proof",
        }
    }
}

#[derive(Clone, Copy)]
pub struct SymName {
    pub bytes: [u8; MAX_SYM_LEN],
    pub len: usize,
}

impl SymName {
    pub fn empty() -> SymName {
        SymName {
            bytes: [0u8; MAX_SYM_LEN],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> SymName {
        let mut out = SymName::empty();
        let n = if s.len() > MAX_SYM_LEN {
            MAX_SYM_LEN
        } else {
            s.len()
        };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
pub struct ConeNode {
    pub name: SymName,
    pub kind: NodeKind,
    pub self_hash: [u8; 64],
    pub refs: [SymName; MAX_REFS_PER_NODE],
    pub ref_count: usize,
}

impl ConeNode {
    pub fn empty() -> ConeNode {
        ConeNode {
            name: SymName::empty(),
            kind: NodeKind::Def,
            self_hash: [b'0'; 64],
            refs: [SymName::empty(); MAX_REFS_PER_NODE],
            ref_count: 0,
        }
    }

    fn add_ref(&mut self, sym: &[u8]) {
        if sym.is_empty() || sym == self.name.slice() || self.ref_count >= MAX_REFS_PER_NODE {
            return;
        }
        let mut i = 0;
        while i < self.ref_count {
            if self.refs[i].slice() == sym {
                return;
            }
            i += 1;
        }
        self.refs[self.ref_count] = SymName::from_slice(sym);
        self.ref_count += 1;
    }
}

pub struct ConeIndex {
    pub nodes: [ConeNode; MAX_CONE_NODES],
    pub count: usize,
}

fn is_delim(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'\r'
        || b == b'\n'
        || b == b','
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

fn skip_ws(src: &[u8], pos: &mut usize) {
    while *pos < src.len() {
        let b = src[*pos];
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b',' {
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

fn read_tok<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    let s = *pos;
    while *pos < src.len() && !is_delim(src[*pos]) {
        *pos += 1;
    }
    if *pos == s {
        None
    } else {
        Some(&src[s..*pos])
    }
}

fn skip_sexpr(src: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    if depth >= 64 {
        return None;
    }
    skip_ws(src, pos);
    if *pos >= src.len() {
        return None;
    }
    let b = src[*pos];
    if b == b'(' || b == b'[' || b == b'{' {
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        };
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return None;
            }
            if src[*pos] == close {
                *pos += 1;
                return Some(());
            }
            skip_sexpr(src, pos, depth + 1)?;
        }
    } else if b == b'"' {
        *pos += 1;
        while *pos < src.len() {
            if src[*pos] == b'\\' && *pos + 1 < src.len() {
                *pos += 2;
            } else if src[*pos] == b'"' {
                *pos += 1;
                return Some(());
            } else {
                *pos += 1;
            }
        }
        None
    } else {
        let s = *pos;
        while *pos < src.len() && !is_delim(src[*pos]) {
            *pos += 1;
        }
        if *pos == s { None } else { Some(()) }
    }
}

fn is_builtin(tok: &[u8]) -> bool {
    tok.is_empty()
        || tok[0] == b':'
        || tok[0].is_ascii_digit()
        || tok[0] == b'-'
        || tok == b"defn"
        || tok == b"def"
        || tok == b"let"
        || tok == b"if"
        || tok == b"while"
        || tok == b"set!"
        || tok == b"the"
        || tok == b"return"
        || tok == b"begin"
        || tok == b"true"
        || tok == b"false"
        || tok == b"u32"
        || tok == b"i32"
        || tok == b"u64"
        || tok == b"i64"
        || tok == b"bool"
        || tok == b"unit"
}

impl ConeIndex {
    pub fn new() -> ConeIndex {
        ConeIndex {
            nodes: [ConeNode::empty(); MAX_CONE_NODES],
            count: 0,
        }
    }

    /// Scan all top-level definitions, tests, and proof certificates from a LISP buffer.
    pub fn index_buffer(&mut self, src: &[u8]) {
        let mut pos = 0usize;
        while pos < src.len() && self.count < MAX_CONE_NODES {
            skip_ws(src, &mut pos);
            if pos >= src.len() {
                break;
            }
            let fs = pos;
            let mut fe = pos;
            if skip_sexpr(src, &mut fe, 0).is_none() {
                break;
            }
            if src[fs] == b'(' {
                let mut p = fs + 1;
                if let Some(head) = read_tok(src, &mut p) {
                    let kind_opt = if head == b"deftest" || head == b"test" {
                        Some(NodeKind::Test)
                    } else if head == b"theorem"
                        || head == b"rv64-refines"
                        || head == b"asm-refines"
                    {
                        Some(NodeKind::Proof)
                    } else if head == b"defn" || head == b"def" {
                        Some(NodeKind::Def)
                    } else {
                        None
                    };
                    if let Some(mut kind) = kind_opt {
                        let mut node = ConeNode::empty();
                        if head == b"rv64-refines" || head == b"asm-refines" {
                            // Find `:symbol NAME`
                            let mut sp = p;
                            while sp < fe {
                                skip_ws(src, &mut sp);
                                if sp >= fe || src[sp] == b')' {
                                    break;
                                }
                                let k = match read_tok(src, &mut sp) {
                                    Some(k) => k,
                                    None => break,
                                };
                                skip_ws(src, &mut sp);
                                let vs = sp;
                                if skip_sexpr(src, &mut sp, 0).is_none() {
                                    break;
                                }
                                if k == b":symbol" {
                                    node.name = SymName::from_slice(&src[vs..sp]);
                                    node.add_ref(&src[vs..sp]);
                                }
                            }
                        } else if let Some(nm) = read_tok(src, &mut p) {
                            let mut name_tok = nm;
                            if name_tok.starts_with(b"^")
                                && let Some(real_nm) = read_tok(src, &mut p)
                            {
                                name_tok = real_nm;
                            }
                            node.name = SymName::from_slice(name_tok);
                            if kind == NodeKind::Def
                                && (name_tok.starts_with(b"test_")
                                    || name_tok.starts_with(b"test-"))
                            {
                                kind = NodeKind::Test;
                            }
                        }
                        node.kind = kind;
                        sha256_hex(&src[fs..fe], &mut node.self_hash);
                        // Collect every symbol token referenced inside the form body.
                        let mut tp = p;
                        while tp < fe {
                            if src[tp] == b';' {
                                while tp < fe && src[tp] != b'\n' {
                                    tp += 1;
                                }
                                continue;
                            }
                            if src[tp] == b'"' {
                                tp += 1;
                                while tp < fe {
                                    if src[tp] == b'\\' && tp + 1 < fe {
                                        tp += 2;
                                    } else if src[tp] == b'"' {
                                        tp += 1;
                                        break;
                                    } else {
                                        tp += 1;
                                    }
                                }
                                continue;
                            }
                            if is_delim(src[tp]) {
                                tp += 1;
                                continue;
                            }
                            let ts = tp;
                            while tp < fe && !is_delim(src[tp]) {
                                tp += 1;
                            }
                            let tok = &src[ts..tp];
                            if !is_builtin(tok) {
                                node.add_ref(tok);
                            }
                        }
                        if node.name.len > 0 {
                            self.nodes[self.count] = node;
                            self.count += 1;
                        }
                    }
                }
            }
            pos = fe;
        }
    }

    pub fn index_file(&mut self, system: &mut System, path: &[u8]) -> bool {
        let fd = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let mut buf = [0u8; MAX_FILE_BYTES];
        let mut len = 0usize;
        while len < buf.len() {
            match system.read(fd, &mut buf[len..]) {
                Ok(0) => break,
                Ok(n) => len += n,
                Err(_) => break,
            }
        }
        system.close(fd);
        self.index_buffer(&buf[..len]);
        true
    }

    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.nodes[i].name.slice() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Returns true if `from_idx` transitively reaches `target_sym` via call/reference edges.
    pub fn reaches(&self, from_idx: usize, target_sym: &[u8]) -> bool {
        if from_idx >= self.count {
            return false;
        }
        if self.nodes[from_idx].name.slice() == target_sym {
            return true;
        }
        let mut visited = [false; MAX_CONE_NODES];
        let mut queue = [0usize; MAX_CONE_NODES];
        let mut qh = 0usize;
        let mut qt = 0usize;
        visited[from_idx] = true;
        queue[qt] = from_idx;
        qt += 1;

        while qh < qt {
            let cur = queue[qh];
            qh += 1;
            let mut r = 0;
            while r < self.nodes[cur].ref_count {
                let rname = self.nodes[cur].refs[r].slice();
                if rname == target_sym {
                    return true;
                }
                if let Some(next_idx) = self.find(rname)
                    && !visited[next_idx]
                    && qt < MAX_CONE_NODES
                {
                    visited[next_idx] = true;
                    queue[qt] = next_idx;
                    qt += 1;
                }
                r += 1;
            }
        }
        false
    }

    /// Compute the deterministic transitive cone SHA-256 hex digest of node `root_idx`.
    pub fn cone_digest(&self, root_idx: usize, out_hex: &mut [u8; 64]) {
        let mut visited = [false; MAX_CONE_NODES];
        let mut queue = [0usize; MAX_CONE_NODES];
        let mut qh = 0usize;
        let mut qt = 0usize;
        visited[root_idx] = true;
        queue[qt] = root_idx;
        qt += 1;

        while qh < qt {
            let cur = queue[qh];
            qh += 1;
            let mut r = 0;
            while r < self.nodes[cur].ref_count {
                if let Some(next_idx) = self.find(self.nodes[cur].refs[r].slice())
                    && !visited[next_idx]
                    && qt < MAX_CONE_NODES
                {
                    visited[next_idx] = true;
                    queue[qt] = next_idx;
                    qt += 1;
                }
                r += 1;
            }
        }

        // Canonical order by index so digest is completely deterministic.
        let mut payload = [0u8; 16_384];
        let mut pos = 0usize;
        let mut i = 0;
        while i < self.count {
            if visited[i] && pos + 65 <= payload.len() {
                payload[pos..pos + 64].copy_from_slice(&self.nodes[i].self_hash);
                payload[pos + 64] = b'\n';
                pos += 65;
            }
            i += 1;
        }
        sha256_hex(&payload[..pos], out_hex);
    }
}

fn cache_verdict_path(cache_dir: &[u8], hex: &[u8; 64], out: &mut [u8; 512]) -> usize {
    let mut p = 0usize;
    let dlen = if cache_dir.len() > 400 {
        400
    } else {
        cache_dir.len()
    };
    out[..dlen].copy_from_slice(&cache_dir[..dlen]);
    p += dlen;
    if p > 0 && out[p - 1] != b'/' {
        out[p] = b'/';
        p += 1;
    }
    out[p..p + 64].copy_from_slice(hex);
    p += 64;
    let suf = b".cone-ok";
    out[p..p + suf.len()].copy_from_slice(suf);
    p += suf.len();
    p
}

pub fn is_cone_cached(system: &mut System, cache_dir: &[u8], hex: &[u8; 64]) -> bool {
    if cache_dir.is_empty() {
        return false;
    }
    let mut path = [0u8; 512];
    let plen = cache_verdict_path(cache_dir, hex, &mut path);
    match system.open(&path[..plen], Access::Read) {
        Ok(fd) => {
            system.close(fd);
            true
        }
        Err(_) => false,
    }
}

pub fn mark_cone_cached(system: &mut System, cache_dir: &[u8], hex: &[u8; 64]) -> bool {
    if cache_dir.is_empty() {
        return false;
    }
    let mut path = [0u8; 512];
    let plen = cache_verdict_path(cache_dir, hex, &mut path);
    match system.open(&path[..plen], Access::Write) {
        Ok(fd) => {
            let ok = system.write(fd, b"ok\n").is_ok();
            system.close(fd);
            ok
        }
        Err(_) => false,
    }
}

/// Emit every test and proof target transitively reaching `target_sym`, marking
/// warm-cache skips explicitly when `--cache-dir` is enabled and `--no-cache` is false.
pub fn emit_affected(
    system: &mut System,
    index: &ConeIndex,
    target_sym: &[u8],
    cache_dir: &[u8],
    no_cache: bool,
    out: &mut Output,
) -> usize {
    let mut count = 0usize;
    let mut i = 0;
    while i < index.count {
        let node = &index.nodes[i];
        if (node.kind == NodeKind::Test || node.kind == NodeKind::Proof)
            && index.reaches(i, target_sym)
        {
            let mut hex = [0u8; 64];
            index.cone_digest(i, &mut hex);
            let cached = !no_cache && is_cone_cached(system, cache_dir, &hex);
            let _ = out.write(system, b"(affected {:name ");
            let _ = out.write(system, node.name.slice());
            let _ = out.write(system, b", :kind :");
            let _ = out.write(system, node.kind.as_bytes());
            let _ = out.write(system, b", :cone-sha256 \"");
            let _ = out.write(system, &hex);
            if cached {
                let _ = out.write(system, b"\", :status :cached-skip})\n");
            } else {
                let _ = out.write(system, b"\", :status :run})\n");
            }
            count += 1;
        }
        i += 1;
    }
    count
}
