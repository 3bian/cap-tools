// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Content-hashed dependency pin verification, per-package `:caps` authority
//! budgets, and deterministic CAP LISP SBOM emission (`MAKE-011`, `POL-007`).

use crate::plan::{Plan, Stage};
use crate::problem::Problems;
use crate::resolve::{Resolved, relative};
use crate::value::{NONE, PATH, Shape, Store};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::{basename, concat, dirname, join};

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    fn compress(&mut self) {
        let mut w = [0u32; 64];
        let mut i = 0;
        while i < 16 {
            let b = i * 4;
            w[i] = ((self.block[b] as u32) << 24)
                | ((self.block[b + 1] as u32) << 16)
                | ((self.block[b + 2] as u32) << 8)
                | (self.block[b + 3] as u32);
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
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];
        let mut r = 0;
        while r < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[r])
                .wrapping_add(w[r]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
            r += 1;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        let mut idx = 0;
        while idx < data.len() {
            let space = 64 - self.block_len;
            let take = if data.len() - idx < space {
                data.len() - idx
            } else {
                space
            };
            self.block[self.block_len..self.block_len + take]
                .copy_from_slice(&data[idx..idx + take]);
            self.block_len += take;
            idx += take;
            if self.block_len == 64 {
                self.compress();
                self.block_len = 0;
            }
        }
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            while self.block_len < 64 {
                self.block[self.block_len] = 0;
                self.block_len += 1;
            }
            self.compress();
            self.block_len = 0;
        }
        while self.block_len < 56 {
            self.block[self.block_len] = 0;
            self.block_len += 1;
        }
        let be = bits.to_be_bytes();
        self.block[56..64].copy_from_slice(&be);
        self.compress();
        let mut out = [0u8; 32];
        let mut i = 0;
        while i < 8 {
            let b = self.state[i].to_be_bytes();
            out[i * 4..i * 4 + 4].copy_from_slice(&b);
            i += 1;
        }
        out
    }
}

pub fn sha256_file_hex(system: &mut System, path: &[u8], hex: &mut [u8; 64]) -> bool {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut h = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        match system.read(file, &mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => {
                system.close(file);
                return false;
            }
        }
    }
    system.close(file);
    let digest = h.finish();
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 32 {
        hex[i * 2] = digits[(digest[i] >> 4) as usize];
        hex[i * 2 + 1] = digits[(digest[i] & 0x0f) as usize];
        i += 1;
    }
    true
}

fn eq_hex(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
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

fn cap_in_vec(store: &Store, vec: u32, want: &[u8]) -> bool {
    if vec == NONE || store.shape(vec) != Shape::Vector {
        return false;
    }
    let mut e = store.first(vec);
    while e != NONE {
        if store.text(e) == want {
            return true;
        }
        e = store.next(e);
    }
    false
}

fn check_caps_against_budget(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    owner: &[u8],
    caps_vec: u32,
    project_budget: u32,
    firmware_budget: u32,
) -> bool {
    if caps_vec == NONE || store.shape(caps_vec) != Shape::Vector {
        return true;
    }
    let has_budget = project_budget != NONE || firmware_budget != NONE;
    let mut good = true;
    let mut e = store.first(caps_vec);
    while e != NONE {
        let cap = store.text(e);
        if is_overbroad_cap(cap) {
            problems.parts(
                system,
                store,
                e,
                b"B005",
                &[owner, b": over-broad capability ", cap, b" is forbidden"],
            );
            good = false;
        } else if has_budget {
            let allowed = cap_in_vec(store, project_budget, cap)
                || cap_in_vec(store, firmware_budget, cap);
            if !allowed {
                problems.parts(
                    system,
                    store,
                    e,
                    b"B005",
                    &[
                        owner,
                        b": capability ",
                        cap,
                        b" exceeds declared project/firmware :caps budget",
                    ],
                );
                good = false;
            }
        }
        e = store.next(e);
    }
    good
}

fn verify_deps_vec(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    deps_vec: u32,
    project_budget: u32,
    firmware_budget: u32,
) -> bool {
    if deps_vec == NONE || store.shape(deps_vec) != Shape::Vector {
        return true;
    }
    let mut good = true;
    let mut e = store.first(deps_vec);
    while e != NONE {
        let name_node = store.lookup(e, b":name");
        let path_node = store.lookup(e, b":path");
        let sha_node = store.lookup(e, b":sha256");
        let caps_node = store.lookup(e, b":caps");
        let dep_name = if name_node != NONE {
            store.text(name_node)
        } else {
            b"dependency"
        };
        if path_node != NONE && sha_node != NONE {
            let expected = store.text(sha_node);
            if expected.len() != 64 {
                problems.parts(
                    system,
                    store,
                    sha_node,
                    b"B005",
                    &[dep_name, b": :sha256 pin must be 64 hexadecimal characters"],
                );
                good = false;
            } else {
                let mut resolved_path = [0u8; PATH];
                let pn = relative(store, path_node, store.text(path_node), &mut resolved_path);
                let mut got = [0u8; 64];
                if !sha256_file_hex(system, &resolved_path[..pn], &mut got) {
                    problems.parts(
                        system,
                        store,
                        path_node,
                        b"B001",
                        &[dep_name, b": pinned dependency file cannot be read"],
                    );
                    good = false;
                } else if !eq_hex(&got, expected) {
                    problems.parts(
                        system,
                        store,
                        sha_node,
                        b"B005",
                        &[
                            dep_name,
                            b": dependency SHA-256 mismatch (expected ",
                            expected,
                            b", got ",
                            &got,
                            b")",
                        ],
                    );
                    good = false;
                }
            }
        }
        if !check_caps_against_budget(
            system,
            store,
            problems,
            dep_name,
            caps_node,
            project_budget,
            firmware_budget,
        ) {
            good = false;
        }
        e = store.next(e);
    }
    good
}

/// Verify all pinned `:dependencies` SHA-256 hashes and per-package / per-compartment
/// `:caps` authority budgets before planning or building.
pub fn verify_dependencies_and_caps(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
) -> bool {
    let mut good = true;
    let proj_body = if resolved.project != NONE {
        Resolved::body(store, resolved.project)
    } else {
        NONE
    };
    let fw_body = if resolved.firmware != NONE {
        Resolved::body(store, resolved.firmware)
    } else {
        NONE
    };
    let project_budget = if proj_body != NONE {
        store.lookup(proj_body, b":caps")
    } else {
        NONE
    };
    let firmware_budget = if fw_body != NONE {
        store.lookup(fw_body, b":caps")
    } else {
        NONE
    };
    // Reject forbidden ambient capabilities even at top level.
    if project_budget != NONE {
        let mut e = store.first(project_budget);
        while e != NONE {
            let cap = store.text(e);
            if is_overbroad_cap(cap) {
                problems.parts(
                    system,
                    store,
                    e,
                    b"B005",
                    &[b"project: over-broad capability ", cap, b" is forbidden"],
                );
                good = false;
            }
            e = store.next(e);
        }
    }
    if firmware_budget != NONE {
        let mut e = store.first(firmware_budget);
        while e != NONE {
            let cap = store.text(e);
            if is_overbroad_cap(cap) {
                problems.parts(
                    system,
                    store,
                    e,
                    b"B005",
                    &[b"firmware: over-broad capability ", cap, b" is forbidden"],
                );
                good = false;
            }
            e = store.next(e);
        }
    }
    if proj_body != NONE {
        let deps = store.lookup(proj_body, b":dependencies");
        if !verify_deps_vec(system, store, problems, deps, project_budget, firmware_budget) {
            good = false;
        }
    }
    if fw_body != NONE {
        let deps = store.lookup(fw_body, b":dependencies");
        if !verify_deps_vec(system, store, problems, deps, project_budget, firmware_budget) {
            good = false;
        }
    }
    // Check compartment and library `:caps` against top-level budget.
    let mut f = store.first(resolved.forms);
    while f != NONE {
        let head = store.head(f);
        if head == b"compartment" || head == b"library" {
            let name = Resolved::name(store, f);
            let body = Resolved::body(store, f);
            let caps = store.lookup(body, b":caps");
            if !check_caps_against_budget(
                system,
                store,
                problems,
                name,
                caps,
                project_budget,
                firmware_budget,
            ) {
                good = false;
            }
        }
        f = store.next(f);
    }
    good
}

fn write_lisp_str(system: &mut System, f: File, s: &[u8]) {
    let _ = system.write(f, b"\"");
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'"' {
            let _ = system.write(f, b"\\\"");
        } else if b == b'\\' {
            let _ = system.write(f, b"\\\\");
        } else if b == b'\n' {
            let _ = system.write(f, b"\\n");
        } else if b == b'\r' {
            let _ = system.write(f, b"\\r");
        } else if b == b'\t' {
            let _ = system.write(f, b"\\t");
        } else {
            let _ = system.write(f, &s[i..i + 1]);
        }
        i += 1;
    }
    let _ = system.write(f, b"\"");
}

fn write_caps_list(system: &mut System, f: File, store: &Store, caps_vec: u32) {
    let _ = system.write(f, b"[");
    if caps_vec != NONE && store.shape(caps_vec) == Shape::Vector {
        let mut e = store.first(caps_vec);
        let mut first = true;
        while e != NONE {
            if !first {
                let _ = system.write(f, b" ");
            }
            first = false;
            let t = store.text(e);
            if !t.is_empty() && t[0] == b':' {
                let _ = system.write(f, t);
            } else {
                let _ = system.write(f, b":");
                let _ = system.write(f, t);
            }
            e = store.next(e);
        }
    }
    let _ = system.write(f, b"]");
}

fn write_dep_entries(system: &mut System, f: File, store: &Store, deps_vec: u32, wrote: &mut usize) {
    if deps_vec == NONE || store.shape(deps_vec) != Shape::Vector {
        return;
    }
    let mut e = store.first(deps_vec);
    while e != NONE {
        let name_node = store.lookup(e, b":name");
        let path_node = store.lookup(e, b":path");
        let sha_node = store.lookup(e, b":sha256");
        let caps_node = store.lookup(e, b":caps");
        if *wrote > 0 {
            let _ = system.write(f, b"\n    ");
        }
        *wrote += 1;
        let _ = system.write(f, b"{:name ");
        write_lisp_str(
            system,
            f,
            if name_node != NONE {
                store.text(name_node)
            } else {
                b""
            },
        );
        if path_node != NONE {
            let mut rp = [0u8; PATH];
            let rpn = relative(store, path_node, store.text(path_node), &mut rp);
            let _ = system.write(f, b", :path ");
            write_lisp_str(system, f, &rp[..rpn]);
        }
        if sha_node != NONE {
            let _ = system.write(f, b", :sha256 ");
            write_lisp_str(system, f, store.text(sha_node));
        }
        let _ = system.write(f, b", :caps ");
        write_caps_list(system, f, store, caps_node);
        let _ = system.write(f, b"}");
        e = store.next(e);
    }
}

/// Automatically emit deterministic Clojure-compatible CAP LISP SBOM
/// `<build_dir>/<output>.sbom.lisp` on `cap-make build`.
pub fn emit_sbom(
    system: &mut System,
    store: &Store,
    resolved: &Resolved,
    plan: &Plan,
    build_dir: &[u8],
    emit_lisp: bool,
) {
    let mut spath = [0u8; PATH];
    let sn = if emit_lisp || plan.image().is_empty() {
        match join(build_dir, b"build.sbom.lisp", &mut spath) {
            Some(n) => n,
            None => return,
        }
    } else {
        let base = basename(plan.image());
        let mut name = [0u8; PATH];
        let nn = match concat(&[base, b".sbom.lisp"], &mut name) {
            Some(n) => n,
            None => return,
        };
        match join(build_dir, &name[..nn], &mut spath) {
            Some(n) => n,
            None => return,
        }
    };
    let sbom_path = &spath[..sn];
    let parent = dirname(sbom_path);
    if !parent.is_empty() && parent != b"." {
        let _ = system.make_directory(parent);
    }
    let f = match system.open(sbom_path, Access::Write) {
        Ok(file) => file,
        Err(_) => return,
    };
    let _ = system.write(f, b"(sbom\n  {:version 1\n");
    if resolved.project != NONE {
        let _ = system.write(f, b"   :project ");
        write_lisp_str(system, f, Resolved::name(store, resolved.project));
        let _ = system.write(f, b"\n");
    }
    if !plan.image().is_empty() {
        let _ = system.write(f, b"   :output ");
        write_lisp_str(system, f, plan.image());
        let _ = system.write(f, b"\n");
    }
    let mut sha = [0u8; 64];
    if !emit_lisp && !plan.image().is_empty() && sha256_file_hex(system, plan.image(), &mut sha) {
        let _ = system.write(f, b"   :sha256 ");
        write_lisp_str(system, f, &sha);
        let _ = system.write(f, b"\n");
    }
    if !plan.target().is_empty() {
        let _ = system.write(f, b"   :target ");
        write_lisp_str(system, f, plan.target());
        let _ = system.write(f, b"\n");
    }
    let _ = system.write(
        f,
        if resolved.release {
            b"   :mode :release\n"
        } else {
            b"   :mode :debug\n"
        },
    );
    let proj_body = if resolved.project != NONE {
        Resolved::body(store, resolved.project)
    } else {
        NONE
    };
    let fw_body = if resolved.firmware != NONE {
        Resolved::body(store, resolved.firmware)
    } else {
        NONE
    };
    let top_caps = if proj_body != NONE && store.lookup(proj_body, b":caps") != NONE {
        store.lookup(proj_body, b":caps")
    } else if fw_body != NONE {
        store.lookup(fw_body, b":caps")
    } else {
        NONE
    };
    if top_caps != NONE {
        let _ = system.write(f, b"   :caps ");
        write_caps_list(system, f, store, top_caps);
        let _ = system.write(f, b"\n");
    }
    let _ = system.write(f, b"   :packages\n   [");
    let mut pkg_wrote = 0usize;
    if proj_body != NONE {
        write_dep_entries(
            system,
            f,
            store,
            store.lookup(proj_body, b":dependencies"),
            &mut pkg_wrote,
        );
    }
    if fw_body != NONE {
        write_dep_entries(
            system,
            f,
            store,
            store.lookup(fw_body, b":dependencies"),
            &mut pkg_wrote,
        );
    }
    let _ = system.write(f, b"]\n   :compartments\n   [");
    let mut comp_wrote = 0usize;
    let mut form = store.first(resolved.forms);
    while form != NONE {
        let head = store.head(form);
        if head == b"compartment" || head == b"library" {
            let name = Resolved::name(store, form);
            let body = Resolved::body(store, form);
            let caps = store.lookup(body, b":caps");
            if comp_wrote > 0 {
                let _ = system.write(f, b"\n    ");
            }
            comp_wrote += 1;
            let _ = system.write(f, b"{:name ");
            write_lisp_str(system, f, name);
            let _ = system.write(
                f,
                if head == b"library" {
                    b", :kind :library, :caps "
                } else {
                    b", :kind :compartment, :caps "
                },
            );
            write_caps_list(system, f, store, caps);
            let _ = system.write(f, b"}");
        }
        form = store.next(form);
    }
    let _ = system.write(f, b"]\n   :units\n   [");
    let mut unit_wrote = 0usize;
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        i += 1;
        if op.stage != Stage::Lower {
            continue;
        }
        let mut k = 0;
        while k < op.outputs.count() {
            let p = op.outputs.get(k);
            k += 1;
            let stem: &[u8] = if p.ends_with(b".s.lisp") {
                &p[..p.len() - 7]
            } else {
                continue;
            };
            let mut obj_buf = [0u8; PATH];
            let mut src_buf = [0u8; PATH];
            let obj_n = concat(&[stem, b".o"], &mut obj_buf).unwrap_or(0);
            let src_n = concat(&[stem, b".lisp"], &mut src_buf).unwrap_or(0);
            let has_obj = obj_n > 0 && system.size(&obj_buf[..obj_n]).is_ok();
            let has_src = src_n > 0 && system.size(&src_buf[..src_n]).is_ok();
            if !has_obj && !has_src && system.size(p).is_err() {
                continue;
            }
            if unit_wrote > 0 {
                let _ = system.write(f, b"\n    ");
            }
            unit_wrote += 1;
            let _ = system.write(f, b"{");
            let mut first = true;
            if has_obj {
                let _ = system.write(f, b":object ");
                write_lisp_str(system, f, &obj_buf[..obj_n]);
                first = false;
                if sha256_file_hex(system, &obj_buf[..obj_n], &mut sha) {
                    let _ = system.write(f, b", :sha256 ");
                    write_lisp_str(system, f, &sha);
                }
            }
            if has_src {
                let _ = system.write(f, if first { b":source-lisp " } else { b", :source-lisp " });
                write_lisp_str(system, f, &src_buf[..src_n]);
                first = false;
            }
            if !has_obj && !has_src {
                let _ = system.write(f, b":lowered-lisp ");
                write_lisp_str(system, f, p);
            } else if !first && system.size(p).is_ok() {
                let _ = system.write(f, b", :lowered-lisp ");
                write_lisp_str(system, f, p);
            }
            let _ = system.write(f, b"}");
        }
    }
    let _ = system.write(f, b"]})\n");
    system.close(f);
}
