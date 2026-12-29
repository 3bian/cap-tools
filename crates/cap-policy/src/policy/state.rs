// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::report::severity::Severity;
use cap_common::text::number::decimal;

use crate::options::Options;

pub(super) static CODES: [&[u8]; CODE_COUNT] = [
    b"P001", b"P002", b"P003", b"P004", b"P005", b"P006", b"P007", b"P008", b"P009", b"P010",
    b"P011", b"P012",
];

pub(super) const CODE_COUNT: usize = 12;

pub(super) static DEFAULT_LEVELS: [Level; CODE_COUNT] = [
    Level::Error,
    Level::Error,
    Level::Error,
    Level::Warning,
    Level::Warning,
    Level::Warning,
    Level::Error,
    Level::Warning,
    Level::Warning,
    Level::Warning,
    Level::Error,
    Level::Error,
];

pub(super) const FORBID_ASM: u16 = 1 << 5;

pub(super) const FORBID_AXIOM: u16 = 1 << 3;

pub(super) const FORBID_EXTERN: u16 = 1 << 4;

pub(super) const FORBID_IGNORE_SPATIAL: u16 = 1 << 1;

pub(super) const FORBID_IGNORE_TEMPORAL: u16 = 1 << 2;

pub(super) const FORBID_RAW_PTR: u16 = 1 << 6;

pub(super) const FORBID_UNSAFE: u16 = 1 << 0;

pub(super) const MAX_CALLS: usize = 1024;

pub(super) const MAX_COMP_SOURCES: usize = 128;

pub(super) const MAX_EXPR_BUF: usize = 4096;

pub(super) const MAX_EXTERNS: usize = 128;

pub(super) const MAX_FILES: usize = 64;

pub(super) const MAX_FINDINGS: usize = 512;

pub(super) const MAX_FUNCS: usize = 256;

pub(super) const MAX_LINE: usize = 512;

pub(super) const MAX_MSG: usize = 224;

pub(super) const MAX_NAME: usize = 64;

pub(super) const MAX_PATH: usize = 256;

pub(super) const MAX_REFINES: usize = 256;

pub(super) const MAX_RULES: usize = 64;

pub(super) const MAX_RULE_FILES: usize = 8;

pub(super) const MAX_THEOREMS: usize = 512;

pub(super) const MAX_UNSAFE_REGIONS: usize = 256;

pub(super) const MAX_VERDICTS: usize = 512;

pub(super) const PAGES: u32 = 4;

pub(super) const REQ_NO_VACUOUS_POST: u16 = 1 << 5;

pub(super) const REQ_POST: u16 = 1 << 1;

pub(super) const REQ_PRE: u16 = 1 << 0;

pub(super) const REQ_PROOF: u16 = 1 << 3;

pub(super) const REQ_RV64: u16 = 1 << 4;

pub(super) const REQ_SATISFIABLE_PRE: u16 = 1 << 6;

pub(super) const REQ_TOTAL: u16 = 1 << 2;

pub(super) struct AuditState {
    pub(super) files: [PathBuf; MAX_FILES],
    pub(super) file_count: usize,
    pub(super) funcs: [FuncInfo; MAX_FUNCS],
    pub(super) func_count: usize,
    pub(super) externs: [ExternInfo; MAX_EXTERNS],
    pub(super) extern_count: usize,
    pub(super) calls: [CallSite; MAX_CALLS],
    pub(super) call_count: usize,
    pub(super) theorems: [TheoremInfo; MAX_THEOREMS],
    pub(super) theorem_count: usize,
    pub(super) refines: [Name; MAX_REFINES],
    pub(super) refines_count: usize,
    pub(super) verdicts: [VerdictInfo; MAX_VERDICTS],
    pub(super) verdict_count: usize,
    pub(super) unsafe_regions: [Name; MAX_UNSAFE_REGIONS],
    pub(super) unsafe_region_count: usize,
    pub(super) comp_sources: [CompSource; MAX_COMP_SOURCES],
    pub(super) comp_source_count: usize,
    pub(super) rules: [CustomRule; MAX_RULES],
    pub(super) rule_count: usize,
    pub(super) findings: [Finding; MAX_FINDINGS],
    pub(super) finding_count: usize,
    pub(super) has_proof_input: bool,
    pub(super) has_facts_input: bool,
    pub(super) project_has_allow_axioms: bool,
    pub(super) has_unsafe_budget: bool,
    pub(super) unsafe_budget: u64,
    pub(super) budget_loc: Loc,
}

#[derive(Clone, Copy)]
pub(super) struct CallSite {
    pub(super) func_idx: u16,
    pub(super) callee: Name,
}

#[derive(Clone, Copy)]
pub(super) struct CompSource {
    pub(super) compartment: Name,
    pub(super) path: PathBuf,
}

pub(super) struct Config {
    pub(super) levels: [Level; CODE_COUNT],
    pub(super) p012_allowed: bool,
    pub(super) p012_denied: bool,
    pub(super) strict: bool,
    pub(super) semantic: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CustomRule {
    pub(super) name: Name,
    pub(super) match_name: Name,
    pub(super) match_prefix: Name,
    pub(super) match_suffix: Name,
    pub(super) match_compartment: Name,
    pub(super) match_glob: Name,
    pub(super) has_entry_filter: bool,
    pub(super) entry_filter: bool,
    pub(super) has_public_filter: bool,
    pub(super) public_filter: bool,
    pub(super) require_bits: u16,
    pub(super) forbid_bits: u16,
    pub(super) has_max_unsafe: bool,
    pub(super) max_unsafe: u32,
    pub(super) level: Level,
}

#[derive(Clone, Copy)]
pub(super) struct ExternInfo {
    pub(super) name: Name,
    pub(super) compartment: Name,
    pub(super) loc: Loc,
}

#[derive(Clone, Copy)]
pub(super) struct Finding {
    pub(super) code_idx: u8,
    pub(super) level: Level,
    pub(super) loc: Loc,
    pub(super) function: Name,
    pub(super) message: MsgBuf,
}

#[derive(Clone, Copy)]
pub(super) struct FuncInfo {
    pub(super) name: Name,
    pub(super) compartment: Name,
    pub(super) loc: Loc,
    pub(super) is_entry: bool,
    pub(super) is_private: bool,
    pub(super) is_public: bool,
    pub(super) has_pre: bool,
    pub(super) has_post: bool,
    pub(super) has_total: bool,
    pub(super) vacuous_post: bool,
    pub(super) contradictory_pre: bool,
    pub(super) unsafe_count: u32,
    pub(super) facts_unsafe_count: u32,
    pub(super) ignore_spatial: bool,
    pub(super) ignore_temporal: bool,
    pub(super) has_asm: bool,
    pub(super) has_raw_ptr: bool,
    pub(super) calls_extern: bool,
    pub(super) has_theorem: bool,
    pub(super) has_rv64_refines: bool,
    pub(super) has_axiom: bool,
    pub(super) has_passing_verdict: bool,
    pub(super) has_failing_verdict: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    Off,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy)]
pub(super) struct Loc {
    pub(super) file_idx: usize,
    pub(super) pos: Position,
    pub(super) length: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MsgBuf {
    pub(super) bytes: [u8; MAX_MSG],
    pub(super) len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Name {
    pub(super) bytes: [u8; MAX_NAME],
    pub(super) len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PathBuf {
    pub(super) bytes: [u8; MAX_PATH],
    pub(super) len: usize,
}

#[derive(Clone, Copy)]
pub(super) struct TheoremInfo {
    pub(super) name: Name,
    pub(super) has_axiom: bool,
    pub(super) has_proof: bool,
}

#[derive(Clone, Copy)]
pub(super) struct VerdictInfo {
    pub(super) func: Name,
    pub(super) passing: bool,
    pub(super) failing: bool,
}

impl AuditState {
    pub(super) fn emit(&mut self, cfg: &Config, code_idx: usize, loc: Loc, func: &[u8], msg: MsgBuf) {
        let level = cfg.levels[code_idx];
        if level == Level::Off {
            return;
        }
        self.emit_with_level(code_idx, level, loc, func, msg);
    }

    pub(super) fn emit_with_level(
        &mut self,
        code_idx: usize,
        level: Level,
        loc: Loc,
        func: &[u8],
        msg: MsgBuf,
    ) {
        if level == Level::Off || self.finding_count >= MAX_FINDINGS {
            return;
        }
        self.findings[self.finding_count] = Finding {
            code_idx: code_idx as u8,
            level,
            loc,
            function: Name::from_slice(func),
            message: msg,
        };
        self.finding_count += 1;
    }

    pub(super) fn new() -> AuditState {
        AuditState {
            files: [PathBuf::empty(); MAX_FILES],
            file_count: 0,
            funcs: [FuncInfo::empty(); MAX_FUNCS],
            func_count: 0,
            externs: [ExternInfo::empty(); MAX_EXTERNS],
            extern_count: 0,
            calls: [CallSite::empty(); MAX_CALLS],
            call_count: 0,
            theorems: [TheoremInfo::empty(); MAX_THEOREMS],
            theorem_count: 0,
            refines: [Name::empty(); MAX_REFINES],
            refines_count: 0,
            verdicts: [VerdictInfo::empty(); MAX_VERDICTS],
            verdict_count: 0,
            unsafe_regions: [Name::empty(); MAX_UNSAFE_REGIONS],
            unsafe_region_count: 0,
            comp_sources: [CompSource::empty(); MAX_COMP_SOURCES],
            comp_source_count: 0,
            rules: [CustomRule::empty(); MAX_RULES],
            rule_count: 0,
            findings: [Finding::empty(); MAX_FINDINGS],
            finding_count: 0,
            has_proof_input: false,
            has_facts_input: false,
            project_has_allow_axioms: false,
            has_unsafe_budget: false,
            unsafe_budget: 0,
            budget_loc: Loc::empty(),
        }
    }
}

impl CallSite {
    pub(super) fn empty() -> CallSite {
        CallSite {
            func_idx: 0,
            callee: Name::empty(),
        }
    }
}

impl CompSource {
    pub(super) fn empty() -> CompSource {
        CompSource {
            compartment: Name::empty(),
            path: PathBuf::empty(),
        }
    }
}

impl Config {
    pub(super) fn from_options(o: &Options) -> Result<Config, usize> {
        let mut cfg = Config {
            levels: DEFAULT_LEVELS,
            p012_allowed: false,
            p012_denied: false,
            strict: o.strict,
            semantic: !o.no_semantic,
        };
        if o.strict {
            let mut i = 0;
            while i < CODE_COUNT {
                if cfg.levels[i] == Level::Warning {
                    cfg.levels[i] = Level::Error;
                }
                i += 1;
            }
        }
        let mut k = 0;
        while k < o.policy_allow.count() {
            if !apply_code_list(o.policy_allow.get(k), &mut cfg, false) {
                return Err(k);
            }
            k += 1;
        }
        k = 0;
        while k < o.policy_deny.count() {
            if !apply_code_list(o.policy_deny.get(k), &mut cfg, true) {
                return Err(1000 + k);
            }
            k += 1;
        }
        Ok(cfg)
    }

    pub(super) fn rule_level(&self, base: Level) -> Level {
        if self.p012_allowed || base == Level::Off {
            return Level::Off;
        }
        if self.p012_denied {
            return Level::Error;
        }
        if self.strict && base == Level::Warning {
            return Level::Error;
        }
        base
    }
}

impl CustomRule {
    pub(super) fn empty() -> CustomRule {
        CustomRule {
            name: Name::empty(),
            match_name: Name::empty(),
            match_prefix: Name::empty(),
            match_suffix: Name::empty(),
            match_compartment: Name::empty(),
            match_glob: Name::empty(),
            has_entry_filter: false,
            entry_filter: false,
            has_public_filter: false,
            public_filter: false,
            require_bits: 0,
            forbid_bits: 0,
            has_max_unsafe: false,
            max_unsafe: 0,
            level: Level::Error,
        }
    }
}

impl ExternInfo {
    pub(super) fn empty() -> ExternInfo {
        ExternInfo {
            name: Name::empty(),
            compartment: Name::empty(),
            loc: Loc::empty(),
        }
    }
}

impl Finding {
    pub(super) fn empty() -> Finding {
        Finding {
            code_idx: 0,
            level: Level::Error,
            loc: Loc::empty(),
            function: Name::empty(),
            message: MsgBuf::empty(),
        }
    }
}

impl FuncInfo {
    pub(super) fn empty() -> FuncInfo {
        FuncInfo {
            name: Name::empty(),
            compartment: Name::empty(),
            loc: Loc::empty(),
            is_entry: false,
            is_private: false,
            is_public: true,
            has_pre: false,
            has_post: false,
            has_total: false,
            vacuous_post: false,
            contradictory_pre: false,
            unsafe_count: 0,
            facts_unsafe_count: 0,
            ignore_spatial: false,
            ignore_temporal: false,
            has_asm: false,
            has_raw_ptr: false,
            calls_extern: false,
            has_theorem: false,
            has_rv64_refines: false,
            has_axiom: false,
            has_passing_verdict: false,
            has_failing_verdict: false,
        }
    }

    pub(super) fn has_proof(&self) -> bool {
        (self.has_theorem || self.has_passing_verdict) && !self.has_failing_verdict
    }
}

impl Level {
    pub(super) fn name(self) -> &'static [u8] {
        match self {
            Level::Error => b"error",
            Level::Warning => b"warning",
            Level::Info => b"info",
            Level::Off => b"off",
        }
    }

    pub(super) fn parse(text: &[u8]) -> Option<Level> {
        if text == b":off" || text == b"off" {
            Some(Level::Off)
        } else if text == b":info" || text == b"info" {
            Some(Level::Info)
        } else if text == b":warning" || text == b"warning" {
            Some(Level::Warning)
        } else if text == b":error" || text == b"error" {
            Some(Level::Error)
        } else {
            None
        }
    }

    pub(super) fn severity(self) -> Severity {
        match self {
            Level::Error => Severity::Error,
            Level::Warning => Severity::Warning,
            Level::Info | Level::Off => Severity::Note,
        }
    }
}

impl Loc {
    pub(super) fn empty() -> Loc {
        Loc {
            file_idx: 0,
            pos: Position::new(),
            length: 1,
        }
    }
}

impl MsgBuf {
    pub(super) fn empty() -> MsgBuf {
        MsgBuf {
            bytes: [0; MAX_MSG],
            len: 0,
        }
    }

    pub(super) fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.len < MAX_MSG {
            self.bytes[self.len] = s[i];
            self.len += 1;
            i += 1;
        }
    }

    pub(super) fn put_u64(&mut self, n: u64) {
        let mut d = [0u8; 20];
        let k = decimal(n, &mut d);
        self.put(&d[..k]);
    }

    pub(super) fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Name {
    pub(super) fn empty() -> Name {
        Name {
            bytes: [0; MAX_NAME],
            len: 0,
        }
    }

    pub(super) fn from_slice(s: &[u8]) -> Name {
        let mut out = Name::empty();
        let n = if s.len() > MAX_NAME {
            MAX_NAME
        } else {
            s.len()
        };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    pub(super) fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl PathBuf {
    pub(super) fn empty() -> PathBuf {
        PathBuf {
            bytes: [0; MAX_PATH],
            len: 0,
        }
    }

    pub(super) fn from_slice(s: &[u8]) -> PathBuf {
        let mut out = PathBuf::empty();
        let n = if s.len() > MAX_PATH {
            MAX_PATH
        } else {
            s.len()
        };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    pub(super) fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl TheoremInfo {
    pub(super) fn empty() -> TheoremInfo {
        TheoremInfo {
            name: Name::empty(),
            has_axiom: false,
            has_proof: false,
        }
    }
}

impl VerdictInfo {
    pub(super) fn empty() -> VerdictInfo {
        VerdictInfo {
            func: Name::empty(),
            passing: false,
            failing: false,
        }
    }
}

pub(super) fn apply_code_list(arg: &[u8], cfg: &mut Config, deny: bool) -> bool {
    if arg.is_empty() {
        return false;
    }
    let mut start = 0;
    while start <= arg.len() {
        let mut end = start;
        while end < arg.len() && arg[end] != b',' {
            end += 1;
        }
        let item = &arg[start..end];
        let idx = match code_index(item) {
            Some(i) => i,
            None => return false,
        };
        if deny {
            cfg.levels[idx] = Level::Error;
            if idx == 11 {
                cfg.p012_denied = true;
                cfg.p012_allowed = false;
            }
        } else {
            cfg.levels[idx] = Level::Off;
            if idx == 11 {
                cfg.p012_allowed = true;
                cfg.p012_denied = false;
            }
        }
        if end == arg.len() {
            break;
        }
        start = end + 1;
    }
    true
}

pub(super) fn code_index(name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < CODE_COUNT {
        if CODES[i] == name {
            return Some(i);
        }
        i += 1;
    }
    None
}
