// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Deterministic seed-driven UB-free CAP LISP & C differential compiler fuzzer
//! (`CTST-007`) with automatic expression shrinking and replay seeds.

use cap_common::text::number::decimal;

const MAX_BUF: usize = 8192;

pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng {
            state: if seed == 0 {
                0x5eed_cafe_1234_5678
            } else {
                seed
            },
        }
    }

    pub fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }

    pub fn range(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            0
        } else {
            self.next() % bound
        }
    }
}

pub struct SourceBuf {
    pub bytes: [u8; MAX_BUF],
    pub len: usize,
}

impl SourceBuf {
    pub fn new() -> SourceBuf {
        SourceBuf {
            bytes: [0u8; MAX_BUF],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.len < MAX_BUF {
            self.bytes[self.len] = s[i];
            self.len += 1;
            i += 1;
        }
    }

    fn put_u64(&mut self, n: u64) {
        let mut d = [0u8; 20];
        let k = decimal(n, &mut d);
        self.put(&d[..k]);
    }
}

fn gen_lisp_expr(rng: &mut Rng, depth: u32, out: &mut SourceBuf) {
    if depth == 0 {
        match rng.range(4) {
            0 => out.put(b"x"),
            1 => out.put(b"y"),
            2 => {
                out.put(b"(the u32 ");
                out.put_u64(rng.range(64));
                out.put(b")");
            }
            _ => {
                out.put(b"(the u32 ");
                out.put_u64(1 + rng.range(15));
                out.put(b")");
            }
        }
        return;
    }
    match rng.range(6) {
        0 => {
            out.put(b"(add.wrap ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b")");
        }
        1 => {
            out.put(b"(sub.wrap ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b")");
        }
        2 => {
            out.put(b"(mul.wrap ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" (the u32 ");
            out.put_u64(1 + rng.range(7));
            out.put(b"))");
        }
        3 => {
            out.put(b"(xor ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b")");
        }
        4 => {
            out.put(b"(and ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" (the u32 ");
            out.put_u64(1 + rng.range(255));
            out.put(b"))");
        }
        _ => {
            out.put(b"(if (lt ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" (the u32 ");
            out.put_u64(1 + rng.range(32));
            out.put(b")) ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b" ");
            gen_lisp_expr(rng, depth - 1, out);
            out.put(b")");
        }
    }
}

/// Generate a deterministic UB-free CAP LISP module from `seed` and `depth`.
pub fn generate_lisp_program(seed: u64, depth: u32) -> SourceBuf {
    let mut rng = Rng::new(seed);
    let mut buf = SourceBuf::new();
    let d = if depth > 3 { 3 } else { depth };
    buf.put(b"(ns fuzz_");
    buf.put_u64(seed & 0xffff);
    buf.put(b")\n(defn helper [a u32 b u32] u32 (add.wrap a (xor b (the u32 ");
    buf.put_u64(1 + rng.range(15));
    buf.put(b"))))\n(defn compute [x u32 y u32] u32\n  (let [t ");
    gen_lisp_expr(&mut rng, d, &mut buf);
    buf.put(b"]\n    (helper t ");
    gen_lisp_expr(&mut rng, d, &mut buf);
    buf.put(b")))\n");
    buf
}

fn gen_c_expr(rng: &mut Rng, depth: u32, out: &mut SourceBuf) {
    if depth == 0 {
        match rng.range(4) {
            0 => out.put(b"x"),
            1 => out.put(b"y"),
            _ => {
                out.put_u64(1 + rng.range(63));
                out.put(b"u");
            }
        }
        return;
    }
    match rng.range(5) {
        0 => {
            out.put(b"(");
            gen_c_expr(rng, depth - 1, out);
            out.put(b" + ");
            gen_c_expr(rng, depth - 1, out);
            out.put(b")");
        }
        1 => {
            out.put(b"(");
            gen_c_expr(rng, depth - 1, out);
            out.put(b" - ");
            gen_c_expr(rng, depth - 1, out);
            out.put(b")");
        }
        2 => {
            out.put(b"(");
            gen_c_expr(rng, depth - 1, out);
            out.put(b" ^ ");
            gen_c_expr(rng, depth - 1, out);
            out.put(b")");
        }
        3 => {
            out.put(b"(");
            gen_c_expr(rng, depth - 1, out);
            out.put(b" * ");
            out.put_u64(1 + rng.range(7));
            out.put(b"u)");
        }
        _ => {
            out.put(b"((");
            gen_c_expr(rng, depth - 1, out);
            out.put(b" & 31u) + ");
            gen_c_expr(rng, depth - 1, out);
            out.put(b")");
        }
    }
}

/// Generate a deterministic UB-free unsigned C program from `seed` and `depth`.
pub fn generate_c_program(seed: u64, depth: u32) -> SourceBuf {
    let mut rng = Rng::new(seed);
    let mut buf = SourceBuf::new();
    let d = if depth > 3 { 3 } else { depth };
    let x0 = 1 + rng.range(100);
    let y0 = 1 + rng.range(100);
    buf.put(b"unsigned int compute(unsigned int x, unsigned int y) {\n  unsigned int t = ");
    gen_c_expr(&mut rng, d, &mut buf);
    buf.put(b";\n  unsigned int u = ");
    gen_c_expr(&mut rng, d, &mut buf);
    buf.put(b";\n  return (t + u) & 127u;\n}\nint main(void) {\n  return (int)compute(");
    buf.put_u64(x0);
    buf.put(b"u, ");
    buf.put_u64(y0);
    buf.put(b"u);\n}\n");
    buf
}

/// Shrink a failing `(seed, depth)` down to the minimum expression depth that still
/// triggers `predicate(seed, depth) == false` (divergence detected).
pub fn shrink_depth(seed: u64, start_depth: u32, predicate: fn(u64, u32) -> bool) -> u32 {
    let mut best = start_depth;
    let mut d = 0u32;
    while d < start_depth {
        if !predicate(seed, d) {
            best = d;
            break;
        }
        d += 1;
    }
    best
}
