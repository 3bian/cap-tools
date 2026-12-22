// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::write_bytes;

use crate::lisp::{DefnSpan, FuncAnalysis, MAX_FUNCS, TrapOp, analyze_defn, scan_defns};
use crate::solver::{ProofBuf, prove};

const MAX_EDITS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Slice,
    Proven,
    WrapOp(TrapOp),
}

#[derive(Clone, Copy)]
struct Edit {
    start: usize,
    end: usize,
    rep_start: usize,
    rep_end: usize,
    kind: EditKind,
}

#[derive(Clone, Copy)]
pub struct UpgradeStats {
    pub functions_upgraded: u32,
    pub wrappers_stripped: u32,
    pub traps_erased: u32,
    pub vcs_proved: u32,
    pub vcs_unproved: u32,
}

impl UpgradeStats {
    pub fn new() -> UpgradeStats {
        UpgradeStats {
            functions_upgraded: 0,
            wrappers_stripped: 0,
            traps_erased: 0,
            vcs_proved: 0,
            vcs_unproved: 0,
        }
    }
}

pub fn upgrade_bytes(
    src: &[u8],
    only_prefix: &[u8],
    out: &mut [u8],
    out_len: &mut usize,
) -> UpgradeStats {
    upgrade_bytes_ex(src, only_prefix, false, out, out_len)
}

pub fn upgrade_bytes_ex(
    src: &[u8],
    only_prefix: &[u8],
    erase_traps: bool,
    out: &mut [u8],
    out_len: &mut usize,
) -> UpgradeStats {
    let mut stats = UpgradeStats::new();
    let mut defns = [DefnSpan::empty(); MAX_FUNCS];
    let count = scan_defns(src, &mut defns);
    let mut edits = [Edit {
        start: 0,
        end: 0,
        rep_start: 0,
        rep_end: 0,
        kind: EditKind::Slice,
    }; MAX_EDITS];
    let mut edit_count = 0usize;

    let mut analysis = FuncAnalysis::new();
    let mut proof = ProofBuf::new();

    let mut d = 0;
    while d < count {
        let span = defns[d];
        if !only_prefix.is_empty() && !span.name_slice().starts_with(only_prefix) {
            d += 1;
            continue;
        }
        if analyze_defn(src, &span, &mut analysis) {
            let mut fn_all_ok = true;
            let mut v = 0;
            while v < analysis.vc_count {
                let vc = analysis.vcs[v];
                let ok = prove(
                    &mut analysis.exprs,
                    &vc.hyps[..vc.hyp_count],
                    vc.goal,
                    &mut proof,
                );
                if ok {
                    stats.vcs_proved += 1;
                    if vc.unsafe_site >= 0 {
                        analysis.unsafe_spans[vc.unsafe_site as usize].proved_count += 1;
                    }
                    if vc.trap_site >= 0 {
                        analysis.trap_spans[vc.trap_site as usize].proved_count += 1;
                    }
                } else {
                    stats.vcs_unproved += 1;
                    fn_all_ok = false;
                }
                v += 1;
            }

            let mut stripped_any = false;
            let mut u = 0;
            while u < analysis.unsafe_count {
                let sp = analysis.unsafe_spans[u];
                if sp.vc_count > 0 && sp.proved_count == sp.vc_count && edit_count < MAX_EDITS {
                    edits[edit_count] = Edit {
                        start: sp.outer_start,
                        end: sp.outer_end,
                        rep_start: sp.inner_start,
                        rep_end: sp.inner_end,
                        kind: EditKind::Slice,
                    };
                    edit_count += 1;
                    stats.wrappers_stripped += 1;
                    stripped_any = true;
                }
                u += 1;
            }

            if erase_traps {
                let mut t = 0;
                while t < analysis.trap_count {
                    let ts = analysis.trap_spans[t];
                    if ts.vc_count > 0 && ts.proved_count == ts.vc_count && edit_count < MAX_EDITS {
                        let mut overlaps = false;
                        let mut ek = 0;
                        while ek < edit_count {
                            if ts.head_start < edits[ek].end && ts.head_end > edits[ek].start {
                                overlaps = true;
                                break;
                            }
                            ek += 1;
                        }
                        if !overlaps {
                            edits[edit_count] = Edit {
                                start: ts.head_start,
                                end: ts.head_end,
                                rep_start: 0,
                                rep_end: 0,
                                kind: EditKind::WrapOp(ts.op),
                            };
                            edit_count += 1;
                            stats.traps_erased += 1;
                        }
                    }
                    t += 1;
                }
            }

            if span.has_unproven_verdict
                && fn_all_ok
                && (analysis.vc_count > 0 || stripped_any)
                && edit_count < MAX_EDITS
            {
                edits[edit_count] = Edit {
                    start: span.verdict_start,
                    end: span.verdict_end,
                    rep_start: 0,
                    rep_end: 0,
                    kind: EditKind::Proven,
                };
                edit_count += 1;
                stats.functions_upgraded += 1;
            }
        }
        d += 1;
    }

    let mut i = 1;
    while i < edit_count {
        let key = edits[i];
        let mut j = i;
        while j > 0 && edits[j - 1].start > key.start {
            edits[j] = edits[j - 1];
            j -= 1;
        }
        edits[j] = key;
        i += 1;
    }

    let mut cursor = 0usize;
    let mut pos = 0usize;
    let mut e = 0;
    while e < edit_count {
        let ed = edits[e];
        if ed.start >= cursor && ed.end <= src.len() {
            let _ = write_bytes(&src[cursor..ed.start], out, &mut pos);
            match ed.kind {
                EditKind::Proven => {
                    let _ = write_bytes(b":proven", out, &mut pos);
                }
                EditKind::WrapOp(op) => {
                    let _ = write_bytes(op.wrap_name(), out, &mut pos);
                }
                EditKind::Slice => {
                    let _ = write_bytes(&src[ed.rep_start..ed.rep_end], out, &mut pos);
                }
            }
            cursor = ed.end;
        }
        e += 1;
    }
    if cursor <= src.len() {
        let _ = write_bytes(&src[cursor..], out, &mut pos);
    }
    *out_len = pos;
    stats
}
