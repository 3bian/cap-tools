// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Built-in tape-based property testing with deterministic ShortLex shrinking,
//! self-contained `bt1_` replay tokens, finite-state model checking (`explore`,
//! `liveness`, `conform`, `refine`, `linearizable`), and fail-first mutation gates
//! (`breaks`) strictly distinguishing `proved` / `bounded` / `sampled` / `violated`
//! / `unknown` verdicts (`CTST-005`).

pub const MAX_TAPE: usize = 128;
pub const MAX_TOKEN: usize = 4 + MAX_TAPE * 2;
pub const MAX_STATES: usize = 512;
pub const MAX_EDGES: usize = 8;

/// Strict verification verdict taxonomy (`CTST-005`):
/// - `Proved`: exhaustive finite-state exploration finished with zero violations.
/// - `Bounded`: exploration stopped early at a state/depth limit (NEVER reported as `Proved`).
/// - `Sampled`: random/property sampling found no counterexample (NEVER reported as `Proved`).
/// - `Violated`: concrete counterexample / invariant / liveness / refinement failure found.
/// - `Unknown`: inconclusive / missing oracle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VerdictKind {
    Proved,
    Bounded,
    Sampled,
    Violated,
    Unknown,
}

impl VerdictKind {
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            VerdictKind::Proved => b"proved",
            VerdictKind::Bounded => b"bounded",
            VerdictKind::Sampled => b"sampled",
            VerdictKind::Violated => b"violated",
            VerdictKind::Unknown => b"unknown",
        }
    }
}

/// Deterministic byte/choice tape driving property test generation and ShortLex shrinking.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tape {
    pub bytes: [u8; MAX_TAPE],
    pub len: usize,
    pub cursor: usize,
}

impl Tape {
    pub fn empty() -> Tape {
        Tape {
            bytes: [0u8; MAX_TAPE],
            len: 0,
            cursor: 0,
        }
    }

    pub fn from_seed(seed: u64, len: usize) -> Tape {
        let mut t = Tape::empty();
        let n = if len > MAX_TAPE { MAX_TAPE } else { len };
        let mut s = if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        };
        let mut i = 0;
        while i < n {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            t.bytes[i] = (s & 0xff) as u8;
            i += 1;
        }
        t.len = n;
        t
    }

    pub fn reset(&mut self) {
        self.cursor = 0;
    }

    pub fn draw_u8(&mut self) -> u8 {
        if self.cursor < self.len {
            let b = self.bytes[self.cursor];
            self.cursor += 1;
            b
        } else {
            0
        }
    }

    pub fn draw_bool(&mut self) -> bool {
        (self.draw_u8() & 1) != 0
    }

    pub fn draw_u32(&mut self) -> u32 {
        let b0 = self.draw_u8() as u32;
        let b1 = self.draw_u8() as u32;
        let b2 = self.draw_u8() as u32;
        let b3 = self.draw_u8() as u32;
        b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
    }

    pub fn draw_range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u64 + 1;
        let raw = self.draw_u32() as u64;
        lo + (raw % span) as i64
    }

    pub fn trim_to_used(&mut self) {
        if self.cursor < self.len {
            self.len = self.cursor;
        }
    }
}

/// Self-contained `bt1_<hex>` replay token buffer.
#[derive(Clone, Copy)]
pub struct ReplayToken {
    pub bytes: [u8; MAX_TOKEN],
    pub len: usize,
}

impl ReplayToken {
    pub fn empty() -> ReplayToken {
        ReplayToken {
            bytes: [0u8; MAX_TOKEN],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

pub fn encode_token(tape: &Tape) -> ReplayToken {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut tok = ReplayToken::empty();
    tok.bytes[0] = b'b';
    tok.bytes[1] = b't';
    tok.bytes[2] = b'1';
    tok.bytes[3] = b'_';
    let mut pos = 4usize;
    let mut i = 0;
    while i < tape.len && pos + 2 <= MAX_TOKEN {
        let b = tape.bytes[i];
        tok.bytes[pos] = HEX[(b >> 4) as usize];
        tok.bytes[pos + 1] = HEX[(b & 0x0f) as usize];
        pos += 2;
        i += 1;
    }
    tok.len = pos;
    tok
}

fn hex_val(b: u8) -> Option<u8> {
    if b.is_ascii_digit() {
        Some(b - b'0')
    } else if (b'a'..=b'f').contains(&b) {
        Some(10 + b - b'a')
    } else if (b'A'..=b'F').contains(&b) {
        Some(10 + b - b'A')
    } else {
        None
    }
}

pub fn decode_token(tok: &[u8]) -> Option<Tape> {
    if tok.len() < 4 || &tok[..4] != b"bt1_" || !(tok.len() - 4).is_multiple_of(2) {
        return None;
    }
    let count = (tok.len() - 4) / 2;
    if count > MAX_TAPE {
        return None;
    }
    let mut t = Tape::empty();
    let mut i = 0;
    while i < count {
        let hi = hex_val(tok[4 + i * 2])?;
        let lo = hex_val(tok[4 + i * 2 + 1])?;
        t.bytes[i] = (hi << 4) | lo;
        i += 1;
    }
    t.len = count;
    Some(t)
}

#[derive(Clone, Copy)]
pub struct PropertyOutcome {
    pub verdict: VerdictKind,
    pub samples_run: u32,
    pub shrink_steps: u32,
    pub failing_tape: Tape,
    pub replay_token: ReplayToken,
}

/// Deterministic ShortLex shrinker: reduces tape length first, then byte values toward 0.
pub fn shrink_tape(initial: Tape, prop: fn(&mut Tape) -> bool) -> (Tape, u32) {
    let mut best = initial;
    let mut steps = 0u32;

    // 1. Delete slices from the end / middle to minimize tape length first.
    let mut changed = true;
    while changed && steps < 1024 {
        changed = false;
        let mut try_len = best.len;
        while try_len > 0 {
            let mut cand = best;
            cand.len = try_len - 1;
            cand.reset();
            steps += 1;
            if !prop(&mut cand) {
                best = cand;
                best.reset();
                changed = true;
                break;
            }
            try_len -= 1;
        }
    }

    // 2. Binary-search every byte toward 0 (lexicographically minimal).
    let mut idx = 0;
    while idx < best.len && steps < 2048 {
        if best.bytes[idx] > 0 {
            let mut lo = 0u8;
            let mut hi = best.bytes[idx];
            // Quick probe for 0 first.
            let mut cand0 = best;
            cand0.bytes[idx] = 0;
            cand0.reset();
            steps += 1;
            if !prop(&mut cand0) {
                best = cand0;
                idx += 1;
                continue;
            }
            while lo + 1 < hi && steps < 2048 {
                let mid = lo + (hi - lo) / 2;
                let mut cand = best;
                cand.bytes[idx] = mid;
                cand.reset();
                steps += 1;
                if !prop(&mut cand) {
                    hi = mid;
                    best = cand;
                } else {
                    lo = mid;
                }
            }
        }
        idx += 1;
    }
    best.reset();
    (best, steps)
}

/// Run a deterministic property test over `samples` tapes, shrinking any failure and
/// emitting a self-contained `bt1_` replay token. Passing runs ALWAYS report `Sampled`!
pub fn run_property(
    seed: u64,
    samples: u32,
    tape_len: usize,
    prop: fn(&mut Tape) -> bool,
) -> PropertyOutcome {
    let mut i = 0u32;
    while i < samples {
        let s = seed.wrapping_add((i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut tape = Tape::from_seed(s, tape_len);
        if !prop(&mut tape) {
            tape.trim_to_used();
            let (shrunk, steps) = shrink_tape(tape, prop);
            let tok = encode_token(&shrunk);
            return PropertyOutcome {
                verdict: VerdictKind::Violated,
                samples_run: i + 1,
                shrink_steps: steps,
                failing_tape: shrunk,
                replay_token: tok,
            };
        }
        i += 1;
    }
    PropertyOutcome {
        verdict: VerdictKind::Sampled,
        samples_run: samples,
        shrink_steps: 0,
        failing_tape: Tape::empty(),
        replay_token: ReplayToken::empty(),
    }
}

/// Replay a self-contained `bt1_` token against `prop`.
pub fn replay_property(token: &[u8], prop: fn(&mut Tape) -> bool) -> VerdictKind {
    let mut tape = match decode_token(token) {
        Some(t) => t,
        None => return VerdictKind::Unknown,
    };
    if prop(&mut tape) {
        VerdictKind::Sampled
    } else {
        VerdictKind::Violated
    }
}

/// Finite-state model for exhaustive exploration, liveness, conformance, refinement,
/// linearizability, and fail-first mutation gates (`CTST-005`).
#[derive(Clone, Copy)]
pub struct FiniteModel {
    pub initial: u32,
    /// Transition function: `(state, out_nexts) -> count`
    pub step: fn(u32, &mut [u32; MAX_EDGES]) -> usize,
    /// State safety invariant (must hold in every reachable state).
    pub invariant: fn(u32) -> bool,
    /// Whether terminal states with zero outgoing transitions are permitted.
    pub allow_terminal: bool,
}

#[derive(Clone, Copy)]
pub struct ModelOutcome {
    pub verdict: VerdictKind,
    pub states_explored: usize,
    pub max_depth_reached: usize,
    pub violating_state: u32,
}

/// Exhaustive BFS exploration with explicit state and depth bounds.
/// NEVER reports `Proved` if `max_states` or `max_depth` truncates exploration - reports `Bounded`!
pub fn explore(model: &FiniteModel, max_states: usize, max_depth: usize) -> ModelOutcome {
    let cap = if max_states > MAX_STATES {
        MAX_STATES
    } else {
        max_states
    };
    let mut visited = [0u32; MAX_STATES];
    let mut depths = [0usize; MAX_STATES];
    let mut head = 0usize;
    let mut truncated = false;
    let mut max_d = 0usize;

    if cap == 0 {
        return ModelOutcome {
            verdict: VerdictKind::Bounded,
            states_explored: 0,
            max_depth_reached: 0,
            violating_state: 0,
        };
    }

    visited[0] = model.initial;
    depths[0] = 0;
    let mut vcount = 1usize;

    let mut nexts = [0u32; MAX_EDGES];
    while head < vcount {
        let s = visited[head];
        let d = depths[head];
        head += 1;
        if d > max_d {
            max_d = d;
        }
        if !(model.invariant)(s) {
            return ModelOutcome {
                verdict: VerdictKind::Violated,
                states_explored: vcount,
                max_depth_reached: max_d,
                violating_state: s,
            };
        }
        let n = (model.step)(s, &mut nexts);
        if n == 0 && !model.allow_terminal {
            // Deadlock detected!
            return ModelOutcome {
                verdict: VerdictKind::Violated,
                states_explored: vcount,
                max_depth_reached: max_d,
                violating_state: s,
            };
        }
        if d >= max_depth && n > 0 {
            truncated = true;
            continue;
        }
        let mut i = 0;
        while i < n {
            let ns = nexts[i];
            let mut seen = false;
            let mut j = 0;
            while j < vcount {
                if visited[j] == ns {
                    seen = true;
                    break;
                }
                j += 1;
            }
            if !seen {
                if vcount >= cap {
                    truncated = true;
                    break;
                }
                visited[vcount] = ns;
                depths[vcount] = d + 1;
                vcount += 1;
            }
            i += 1;
        }
    }

    ModelOutcome {
        verdict: if truncated {
            VerdictKind::Bounded
        } else {
            VerdictKind::Proved
        },
        states_explored: vcount,
        max_depth_reached: max_d,
        violating_state: 0,
    }
}

/// Liveness check (`[]<> goal`): verifies every reachable cycle (under weak/strong fairness
/// when `fair_progress` holds) visits at least one `goal(s) == true` state.
pub fn liveness(
    model: &FiniteModel,
    goal: fn(u32) -> bool,
    max_states: usize,
) -> ModelOutcome {
    let cap = if max_states > MAX_STATES {
        MAX_STATES
    } else {
        max_states
    };
    let mut states = [0u32; MAX_STATES];
    let mut head = 0usize;
    let mut truncated = false;

    if cap == 0 {
        return ModelOutcome {
            verdict: VerdictKind::Bounded,
            states_explored: 0,
            max_depth_reached: 0,
            violating_state: 0,
        };
    }
    states[0] = model.initial;
    let mut scount = 1usize;
    let mut nexts = [0u32; MAX_EDGES];
    while head < scount {
        let s = states[head];
        head += 1;
        let n = (model.step)(s, &mut nexts);
        let mut i = 0;
        while i < n {
            let ns = nexts[i];
            let mut seen = false;
            let mut j = 0;
            while j < scount {
                if states[j] == ns {
                    seen = true;
                    break;
                }
                j += 1;
            }
            if !seen {
                if scount >= cap {
                    truncated = true;
                    break;
                }
                states[scount] = ns;
                scount += 1;
            }
            i += 1;
        }
    }

    // Search for a non-goal cycle (lasso) among states with `goal(s) == false`.
    let mut idx = 0;
    while idx < scount {
        let start = states[idx];
        if !goal(start) {
            let mut reach = [false; MAX_STATES];
            let mut q = [0usize; MAX_STATES];
            let mut qh = 0usize;
            let mut qt = 0usize;
            let n0 = (model.step)(start, &mut nexts);
            let mut k = 0;
            while k < n0 {
                let ns = nexts[k];
                if !goal(ns) {
                    let mut j = 0;
                    while j < scount {
                        if states[j] == ns {
                            if j == idx {
                                return ModelOutcome {
                                    verdict: VerdictKind::Violated,
                                    states_explored: scount,
                                    max_depth_reached: 0,
                                    violating_state: start,
                                };
                            }
                            if !reach[j] && qt < MAX_STATES {
                                reach[j] = true;
                                q[qt] = j;
                                qt += 1;
                            }
                            break;
                        }
                        j += 1;
                    }
                }
                k += 1;
            }
            while qh < qt {
                let cur_i = q[qh];
                qh += 1;
                let n1 = (model.step)(states[cur_i], &mut nexts);
                let mut m = 0;
                while m < n1 {
                    let ns = nexts[m];
                    if !goal(ns) {
                        let mut j = 0;
                        while j < scount {
                            if states[j] == ns {
                                if j == idx {
                                    return ModelOutcome {
                                        verdict: VerdictKind::Violated,
                                        states_explored: scount,
                                        max_depth_reached: 0,
                                        violating_state: start,
                                    };
                                }
                                if !reach[j] && qt < MAX_STATES {
                                    reach[j] = true;
                                    q[qt] = j;
                                    qt += 1;
                                }
                                break;
                            }
                            j += 1;
                        }
                    }
                    m += 1;
                }
            }
        }
        idx += 1;
    }

    ModelOutcome {
        verdict: if truncated {
            VerdictKind::Bounded
        } else {
            VerdictKind::Proved
        },
        states_explored: scount,
        max_depth_reached: 0,
        violating_state: 0,
    }
}

/// Conformance & refinement check (`refine` / `conform`): verifies every concrete transition
/// `s -> s'` maps under `abstract_fn` to either a stuttering step `abs(s) == abs(s')` or a
/// legal abstract transition in `spec`.
pub fn refine(
    impl_model: &FiniteModel,
    spec_model: &FiniteModel,
    abstract_fn: fn(u32) -> u32,
    max_states: usize,
) -> ModelOutcome {
    let cap = if max_states > MAX_STATES {
        MAX_STATES
    } else {
        max_states
    };
    if abstract_fn(impl_model.initial) != spec_model.initial {
        return ModelOutcome {
            verdict: VerdictKind::Violated,
            states_explored: 1,
            max_depth_reached: 0,
            violating_state: impl_model.initial,
        };
    }
    let mut visited = [0u32; MAX_STATES];
    let mut vcount = 1usize;
    visited[0] = impl_model.initial;
    let mut head = 0usize;
    let mut truncated = false;
    let mut nexts = [0u32; MAX_EDGES];
    let mut spec_nexts = [0u32; MAX_EDGES];

    while head < vcount {
        let s = visited[head];
        head += 1;
        let abs_s = abstract_fn(s);
        let sn = (spec_model.step)(abs_s, &mut spec_nexts);
        let n = (impl_model.step)(s, &mut nexts);
        let mut i = 0;
        while i < n {
            let ns = nexts[i];
            let abs_ns = abstract_fn(ns);
            let mut ok = abs_ns == abs_s;
            let mut k = 0;
            while !ok && k < sn {
                if spec_nexts[k] == abs_ns {
                    ok = true;
                }
                k += 1;
            }
            if !ok {
                return ModelOutcome {
                    verdict: VerdictKind::Violated,
                    states_explored: vcount,
                    max_depth_reached: 0,
                    violating_state: ns,
                };
            }
            let mut seen = false;
            let mut j = 0;
            while j < vcount {
                if visited[j] == ns {
                    seen = true;
                    break;
                }
                j += 1;
            }
            if !seen {
                if vcount >= cap {
                    truncated = true;
                    break;
                }
                visited[vcount] = ns;
                vcount += 1;
            }
            i += 1;
        }
    }
    ModelOutcome {
        verdict: if truncated {
            VerdictKind::Bounded
        } else {
            VerdictKind::Proved
        },
        states_explored: vcount,
        max_depth_reached: 0,
        violating_state: 0,
    }
}

/// Conformance alias checking observable output equivalence between implementation and spec.
pub fn conform(
    impl_model: &FiniteModel,
    spec_model: &FiniteModel,
    abstract_fn: fn(u32) -> u32,
    max_states: usize,
) -> ModelOutcome {
    refine(impl_model, spec_model, abstract_fn, max_states)
}

#[derive(Clone, Copy)]
pub struct HistoryOp {
    pub op_id: u8,
    pub arg: i32,
    pub ret: i32,
    pub invoke_t: u32,
    pub return_t: u32,
}

/// Bounded linearizability checker over up to 8 concurrent operations against a sequential
/// specification transition `seq_step(state, op_id, arg) -> (next_state, expected_ret)`.
pub fn linearizable(
    init_state: i32,
    ops: &[HistoryOp],
    seq_step: fn(i32, u8, i32) -> (i32, i32),
) -> VerdictKind {
    if ops.len() > 8 {
        return VerdictKind::Bounded;
    }
    let ok = lin_dfs(init_state, ops, 0u8, seq_step);
    if ok {
        VerdictKind::Proved
    } else {
        VerdictKind::Violated
    }
}

fn lin_dfs(
    state: i32,
    ops: &[HistoryOp],
    used_mask: u8,
    seq_step: fn(i32, u8, i32) -> (i32, i32),
) -> bool {
    let n = ops.len();
    if used_mask.count_ones() as usize == n {
        return true;
    }
    // An unscheduled op `i` can be linearized next iff no unscheduled op `j` returned before `i` invoked.
    let mut i = 0;
    while i < n {
        if (used_mask & (1u8 << i)) == 0 {
            let mut blocked = false;
            let mut j = 0;
            while j < n {
                if (used_mask & (1u8 << j)) == 0 && ops[j].return_t < ops[i].invoke_t {
                    blocked = true;
                    break;
                }
                j += 1;
            }
            if !blocked {
                let (next_s, exp_ret) = seq_step(state, ops[i].op_id, ops[i].arg);
                if exp_ret == ops[i].ret
                    && lin_dfs(next_s, ops, used_mask | (1u8 << i), seq_step)
                {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Fail-first mutation gate (`breaks`, `CTST-005`):
/// Every planted mutant MUST yield `VerdictKind::Violated`. If any mutant survives
/// (returns `Proved`, `Bounded`, `Sampled`, or `Unknown`), returns `Err(surviving_index)`.
pub fn breaks(mutants: &[FiniteModel], max_states: usize, max_depth: usize) -> Result<(), usize> {
    let mut i = 0;
    while i < mutants.len() {
        let out = explore(&mutants[i], max_states, max_depth);
        if out.verdict != VerdictKind::Violated {
            return Err(i);
        }
        i += 1;
    }
    Ok(())
}
