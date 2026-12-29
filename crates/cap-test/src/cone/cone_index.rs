// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;

use super::ConeNode;
use super::MAX_CONE_NODES;
use super::MAX_FILE_BYTES;
use super::NodeKind;
use super::SymName;
use super::is_builtin;
use super::is_delim;
use super::read_tok;
use super::sha256_hex;
use super::skip_sexpr;
use super::skip_ws;

pub struct ConeIndex {
    pub nodes: [ConeNode; MAX_CONE_NODES],
    pub count: usize,
}

impl ConeIndex {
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

    pub fn new() -> ConeIndex {
        ConeIndex {
            nodes: [ConeNode::empty(); MAX_CONE_NODES],
            count: 0,
        }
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
}
