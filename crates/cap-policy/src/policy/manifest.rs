// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::report::color::{GREEN, RED, RESET, YELLOW};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::hash_index::HashIndex;
use cap_common::window::input::Input;

use crate::error::report;
use crate::options::Options;

use super::lisp::{push_bytes, push_u128};
use super::state::{
    AuditState, CODES, Config, Finding, Level, Loc, MAX_FILES, MAX_LINE, MAX_NAME, MAX_PATH,
    MsgBuf, PAGES, PathBuf,
};

pub(super) fn audit_manifest(
    system: &mut System,
    o: &Options,
    cfg: &Config,
    state: &mut AuditState,
) -> bool {
    let mut fpath = [0u8; MAX_PATH];
    let flen = manifest_facts_path(o.manifest(), &mut fpath);
    if flen == 0 {
        report(system, &o.common, b"C006", o.manifest());
        return false;
    }
    let file_idx = state.file_count;
    if file_idx >= MAX_FILES {
        report(system, &o.common, b"C002", b"too many input files");
        return false;
    }
    state.files[file_idx] = PathBuf::from_slice(&fpath[..flen]);
    state.file_count += 1;

    let temp = o.common.temp_dir(b".");
    let mut tiers = match HashIndex::new(system, temp, PAGES) {
        Ok(h) => h,
        Err(_) => {
            report(system, &o.common, b"C006", &fpath[..flen]);
            return false;
        }
    };
    let mut cheri_backed = match HashIndex::new(system, temp, PAGES) {
        Ok(h) => h,
        Err(_) => {
            tiers.finish(system);
            report(system, &o.common, b"C006", &fpath[..flen]);
            return false;
        }
    };

    // Pass 1: collect reachability_tier and enforced_by from <stem>.facts
    let mut pass = 0u8;
    while pass < 2 {
        let fd = match system.open(&fpath[..flen], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                tiers.finish(system);
                cheri_backed.finish(system);
                report(system, &o.common, b"C006", &fpath[..flen]);
                return false;
            }
        };
        let input = match Input::new(system, fd, None, PAGES) {
            Ok(i) => i,
            Err(_) => {
                system.close(fd);
                tiers.finish(system);
                cheri_backed.finish(system);
                report(system, &o.common, b"C006", &fpath[..flen]);
                return false;
            }
        };
        let mut reader = Reader::new(input, file_idx as u32, Limits::new());
        let mut nodes = match Nodes::new(system, temp, PAGES) {
            Ok(n) => n,
            Err(_) => {
                reader.input.finish();
                system.close(fd);
                tiers.finish(system);
                cheri_backed.finish(system);
                report(system, &o.common, b"C006", &fpath[..flen]);
                return false;
            }
        };
        let mut hbuf = [0u8; 32];
        let mut rbuf = [0u8; 64];
        let mut fbuf = [0u8; MAX_NAME];
        let mut kbuf = [0u8; 64];
        let mut vbuf = [0u8; 64];
        let mut rebuf = [0u8; 64];
        loop {
            match reader.run(system, &mut nodes) {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => break,
            }
            let head_id = match nodes.child(system, 0, 0) {
                Ok(Some(id)) => id,
                _ => continue,
            };
            let hn = manifest_node_text(system, &mut nodes, head_id, &mut hbuf);
            if &hbuf[..hn] != b"facts" {
                continue;
            }
            let rel_id = match nodes.child(system, 0, 1) {
                Ok(Some(id)) => id,
                _ => continue,
            };
            let rn = manifest_node_text(system, &mut nodes, rel_id, &mut rbuf);
            let rel = &rbuf[..rn];

            let mut row_id = match nodes.get(system, rel_id) {
                Ok(n) => n.next,
                Err(_) => NO_NODE,
            };
            while row_id != NO_NODE {
                let row_node = match nodes.get(system, row_id) {
                    Ok(n) => n,
                    Err(_) => break,
                };
                if row_node.kind == Kind::List && row_node.bracket == Bracket::Square {
                    if pass == 0 {
                        if rel == b"reachability_tier" {
                            if let (Ok(Some(u_id)), Ok(Some(n_id)), Ok(Some(t_id))) = (
                                nodes.child(system, row_id, 0),
                                nodes.child(system, row_id, 1),
                                nodes.child(system, row_id, 3),
                            ) {
                                let u = manifest_node_u64(system, &mut nodes, u_id);
                                let nd = manifest_node_u64(system, &mut nodes, n_id);
                                let tn = manifest_node_text(system, &mut nodes, t_id, &mut vbuf);
                                let tier_code: u64 = if &vbuf[..tn] == b"attack-surface"
                                    || &vbuf[..tn] == b":attack-surface"
                                {
                                    2
                                } else if &vbuf[..tn] == b"init-only"
                                    || &vbuf[..tn] == b":init-only"
                                {
                                    1
                                } else {
                                    0
                                };
                                let kh = manifest_key_hash(u, nd);
                                let _ = tiers.insert(system, kh, (u << 32) ^ nd, tier_code);
                            }
                        } else if rel == b"enforced_by"
                            && let (Ok(Some(u_id)), Ok(Some(n_id)), Ok(Some(e_id))) = (
                                nodes.child(system, row_id, 0),
                                nodes.child(system, row_id, 1),
                                nodes.child(system, row_id, 4),
                            )
                        {
                            let u = manifest_node_u64(system, &mut nodes, u_id);
                            let nd = manifest_node_u64(system, &mut nodes, n_id);
                            let en = manifest_node_text(system, &mut nodes, e_id, &mut vbuf);
                            if &vbuf[..en] == b"hardware-cheri"
                                || &vbuf[..en] == b":hardware-cheri"
                            {
                                let kh = manifest_key_hash(u, nd);
                                let _ = cheri_backed.insert(system, kh, (u << 32) ^ nd, 1);
                            }
                        }
                    } else if rel == b"verdict" {
                        if let (
                            Ok(Some(fn_id)),
                            Ok(Some(kind_id)),
                            Ok(Some(ver_id)),
                            Ok(Some(reason_id)),
                        ) = (
                            nodes.child(system, row_id, 2),
                            nodes.child(system, row_id, 3),
                            nodes.child(system, row_id, 4),
                            nodes.child(system, row_id, 5),
                        ) {
                            let vn = manifest_node_text(system, &mut nodes, ver_id, &mut vbuf);
                            if &vbuf[..vn] == b"violation" {
                                let fn_len =
                                    manifest_node_text(system, &mut nodes, fn_id, &mut fbuf);
                                let kn =
                                    manifest_node_text(system, &mut nodes, kind_id, &mut kbuf);
                                let ren =
                                    manifest_node_text(system, &mut nodes, reason_id, &mut rebuf);
                                let mut msg = MsgBuf::empty();
                                msg.put(b"cross-TU safety violation (");
                                msg.put(&kbuf[..kn]);
                                msg.put(b" / ");
                                msg.put(&rebuf[..ren]);
                                msg.put(b") in `");
                                msg.put(&fbuf[..fn_len]);
                                msg.put(b"`");
                                let loc = Loc {
                                    file_idx,
                                    pos: row_node.start,
                                    length: row_node.length,
                                };
                                // Cross-TU X001/X002 violations are always Error-level findings.
                                state.emit_with_level(3, Level::Error, loc, &fbuf[..fn_len], msg);
                            }
                        }
                    } else if rel == b"unsafe_region"
                        && let (
                            Ok(Some(u_id)),
                            Ok(Some(n_id)),
                            Ok(Some(fn_id)),
                            Ok(Some(ign_id)),
                        ) = (
                            nodes.child(system, row_id, 0),
                            nodes.child(system, row_id, 1),
                            nodes.child(system, row_id, 2),
                            nodes.child(system, row_id, 3),
                        )
                    {
                        let u = manifest_node_u64(system, &mut nodes, u_id);
                        let nd = manifest_node_u64(system, &mut nodes, n_id);
                        let kh = manifest_key_hash(u, nd);
                        let tag = (u << 32) ^ nd;
                        let tier = match tiers.get(system, kh, tag) {
                            Ok(Some(t)) => t,
                            _ => 0,
                        };
                        let hw = match cheri_backed.get(system, kh, tag) {
                            Ok(Some(v)) => v != 0,
                            _ => false,
                        };
                        if tier == 2 && !hw {
                            let fn_len =
                                manifest_node_text(system, &mut nodes, fn_id, &mut fbuf);
                            let ign_len =
                                manifest_node_text(system, &mut nodes, ign_id, &mut kbuf);
                            let mut msg = MsgBuf::empty();
                            msg.put(b"unwaived attack-surface unsafe_region (");
                            msg.put(&kbuf[..ign_len]);
                            msg.put(b") in `");
                            msg.put(&fbuf[..fn_len]);
                            msg.put(b"`");
                            let loc = Loc {
                                file_idx,
                                pos: row_node.start,
                                length: row_node.length,
                            };
                            // Emits P004 (Warning by default, Error under --strict, waived via --allow P004).
                            state.emit(cfg, 3, loc, &fbuf[..fn_len], msg);
                        }
                    }
                }
                row_id = row_node.next;
            }
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(fd);
        pass += 1;
    }

    tiers.finish(system);
    cheri_backed.finish(system);
    true
}

pub(super) fn manifest_facts_path(manifest: &[u8], out: &mut [u8; MAX_PATH]) -> usize {
    let suffix = b".build.lisp";
    let stem = if manifest.len() >= suffix.len()
        && &manifest[manifest.len() - suffix.len()..] == suffix
    {
        &manifest[..manifest.len() - suffix.len()]
    } else {
        manifest
    };
    let ext = b".facts";
    if stem.len() + ext.len() > MAX_PATH {
        return 0;
    }
    out[..stem.len()].copy_from_slice(stem);
    out[stem.len()..stem.len() + ext.len()].copy_from_slice(ext);
    stem.len() + ext.len()
}

pub(super) fn manifest_key_hash(unit: u64, node: u64) -> u64 {
    cap_common::window::hash_index::mix64(unit.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ node)
}

pub(super) fn manifest_node_text(system: &mut System, nodes: &mut Nodes, id: u32, out: &mut [u8]) -> usize {
    match nodes.get(system, id) {
        Ok(n) => match nodes.text(system, &n, out) {
            Ok(k) => {
                if k > out.len() {
                    out.len()
                } else {
                    k
                }
            }
            Err(_) => 0,
        },
        Err(_) => 0,
    }
}

pub(super) fn manifest_node_u64(system: &mut System, nodes: &mut Nodes, id: u32) -> u64 {
    match nodes.get(system, id) {
        Ok(n) if n.kind == Kind::Integer && !n.negative => n.value as u64,
        _ => 0,
    }
}

pub(super) fn read_source_line(
    system: &mut System,
    path: &[u8],
    offset: u64,
    out: &mut [u8; MAX_LINE],
) -> usize {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut input = match Input::new(system, fd, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return 0;
        }
    };
    let mut start = offset;
    while start > 0 {
        match input.byte(system, start - 1) {
            Ok(Some(b'\n')) => break,
            Ok(Some(_)) => start -= 1,
            _ => break,
        }
    }
    let mut n = 0usize;
    let mut at = start;
    while n < MAX_LINE {
        match input.byte(system, at) {
            Ok(Some(b'\n')) | Ok(None) | Err(_) => break,
            Ok(Some(b'\r')) => {
                at += 1;
            }
            Ok(Some(b)) => {
                out[n] = b;
                n += 1;
                at += 1;
            }
        }
    }
    input.finish();
    system.close(fd);
    n
}

pub(super) fn write_escaped_string(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
    let _ = push_bytes(buf, pos, b"\"");
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'"' {
            let _ = push_bytes(buf, pos, b"\\\"");
        } else if b == b'\\' {
            let _ = push_bytes(buf, pos, b"\\\\");
        } else if b == b'\n' {
            let _ = push_bytes(buf, pos, b"\\n");
        } else if b == b'\r' {
            let _ = push_bytes(buf, pos, b"\\r");
        } else if b == b'\t' {
            let _ = push_bytes(buf, pos, b"\\t");
        } else {
            let _ = push_bytes(buf, pos, &s[i..i + 1]);
        }
        i += 1;
    }
    let _ = push_bytes(buf, pos, b"\"");
}

pub(super) fn write_fact_line(system: &mut System, fd: File, state: &AuditState, f: &Finding) -> bool {
    let mut buf = [0u8; 1024];
    let mut pos = 0usize;
    let file_path = state.files[f.loc.file_idx].slice();
    let _ = push_bytes(&mut buf, &mut pos, b"(policy_finding {:file ");
    write_escaped_string(&mut buf, &mut pos, file_path);
    let _ = push_bytes(&mut buf, &mut pos, b", :line ");
    let _ = push_u128(&mut buf, &mut pos, f.loc.pos.line as u128);
    let _ = push_bytes(&mut buf, &mut pos, b", :function ");
    write_escaped_string(&mut buf, &mut pos, f.function.slice());
    let _ = push_bytes(&mut buf, &mut pos, b", :code ");
    write_escaped_string(&mut buf, &mut pos, CODES[f.code_idx as usize]);
    let _ = push_bytes(&mut buf, &mut pos, b", :severity ");
    write_escaped_string(&mut buf, &mut pos, f.level.name());
    let _ = push_bytes(&mut buf, &mut pos, b", :message ");
    write_escaped_string(&mut buf, &mut pos, f.message.slice());
    let _ = push_bytes(&mut buf, &mut pos, b"})\n");
    system.write(fd, &buf[..pos]).is_ok()
}

pub(super) fn write_summary(system: &mut System, colored: bool, funcs: usize, errors: u64, warnings: u64) {
    let mut buf = [0u8; 256];
    let mut pos = 0usize;
    if colored {
        let c = if errors > 0 {
            RED
        } else if warnings > 0 {
            YELLOW
        } else {
            GREEN
        };
        let _ = push_bytes(&mut buf, &mut pos, c);
    }
    let _ = push_bytes(&mut buf, &mut pos, b"Checked ");
    let _ = push_u128(&mut buf, &mut pos, funcs as u128);
    let _ = push_bytes(&mut buf, &mut pos, b" functions: ");
    let _ = push_u128(&mut buf, &mut pos, errors as u128);
    let _ = push_bytes(&mut buf, &mut pos, b" errors, ");
    let _ = push_u128(&mut buf, &mut pos, warnings as u128);
    let _ = push_bytes(&mut buf, &mut pos, b" warnings");
    if colored {
        let _ = push_bytes(&mut buf, &mut pos, RESET);
    }
    let _ = push_bytes(&mut buf, &mut pos, b"\n");
    let _ = system.write(File::ERROR, &buf[..pos]);
}
