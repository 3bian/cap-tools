// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::color::{GREEN, RED, RESET, YELLOW};
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::hash_index::HashIndex;
use cap_common::window::input::Input;
use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::Exprs;
use cap_prove::solver::{ProofBuf, prove};

use crate::error::{problem, report};
use crate::options::Options;

const PAGES: u32 = 4;
const CODE_COUNT: usize = 12;
const MAX_RULE_FILES: usize = 8;
const MAX_FILES: usize = 64;
const MAX_FUNCS: usize = 256;
const MAX_EXTERNS: usize = 128;
const MAX_CALLS: usize = 1024;
const MAX_THEOREMS: usize = 512;
const MAX_REFINES: usize = 256;
const MAX_VERDICTS: usize = 512;
const MAX_UNSAFE_REGIONS: usize = 256;
const MAX_COMP_SOURCES: usize = 128;
const MAX_RULES: usize = 64;
const MAX_FINDINGS: usize = 512;
const MAX_NAME: usize = 64;
const MAX_PATH: usize = 256;
const MAX_MSG: usize = 224;
const MAX_LINE: usize = 512;
const MAX_EXPR_BUF: usize = 4096;

const REQ_PRE: u16 = 1 << 0;
const REQ_POST: u16 = 1 << 1;
const REQ_TOTAL: u16 = 1 << 2;
const REQ_PROOF: u16 = 1 << 3;
const REQ_RV64: u16 = 1 << 4;
const REQ_NO_VACUOUS_POST: u16 = 1 << 5;
const REQ_SATISFIABLE_PRE: u16 = 1 << 6;

const FORBID_UNSAFE: u16 = 1 << 0;
const FORBID_IGNORE_SPATIAL: u16 = 1 << 1;
const FORBID_IGNORE_TEMPORAL: u16 = 1 << 2;
const FORBID_AXIOM: u16 = 1 << 3;
const FORBID_EXTERN: u16 = 1 << 4;
const FORBID_ASM: u16 = 1 << 5;
const FORBID_RAW_PTR: u16 = 1 << 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Off,
    Info,
    Warning,
    Error,
}

impl Level {
    fn parse(text: &[u8]) -> Option<Level> {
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

    fn severity(self) -> Severity {
        match self {
            Level::Error => Severity::Error,
            Level::Warning => Severity::Warning,
            Level::Info | Level::Off => Severity::Note,
        }
    }

    fn name(self) -> &'static [u8] {
        match self {
            Level::Error => b"error",
            Level::Warning => b"warning",
            Level::Info => b"info",
            Level::Off => b"off",
        }
    }
}

static CODES: [&[u8]; CODE_COUNT] = [
    b"P001", b"P002", b"P003", b"P004", b"P005", b"P006", b"P007", b"P008", b"P009", b"P010",
    b"P011", b"P012",
];

static DEFAULT_LEVELS: [Level; CODE_COUNT] = [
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

fn code_index(name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < CODE_COUNT {
        if CODES[i] == name {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Name {
    bytes: [u8; MAX_NAME],
    len: usize,
}

impl Name {
    fn empty() -> Name {
        Name {
            bytes: [0; MAX_NAME],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> Name {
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

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PathBuf {
    bytes: [u8; MAX_PATH],
    len: usize,
}

impl PathBuf {
    fn empty() -> PathBuf {
        PathBuf {
            bytes: [0; MAX_PATH],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> PathBuf {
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

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MsgBuf {
    bytes: [u8; MAX_MSG],
    len: usize,
}

impl MsgBuf {
    fn empty() -> MsgBuf {
        MsgBuf {
            bytes: [0; MAX_MSG],
            len: 0,
        }
    }

    fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.len < MAX_MSG {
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

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
struct Loc {
    file_idx: usize,
    pos: Position,
    length: u64,
}

impl Loc {
    fn empty() -> Loc {
        Loc {
            file_idx: 0,
            pos: Position::new(),
            length: 1,
        }
    }
}

#[derive(Clone, Copy)]
struct FuncInfo {
    name: Name,
    compartment: Name,
    loc: Loc,
    is_entry: bool,
    is_private: bool,
    is_public: bool,
    has_pre: bool,
    has_post: bool,
    has_total: bool,
    vacuous_post: bool,
    contradictory_pre: bool,
    unsafe_count: u32,
    facts_unsafe_count: u32,
    ignore_spatial: bool,
    ignore_temporal: bool,
    has_asm: bool,
    has_raw_ptr: bool,
    calls_extern: bool,
    has_theorem: bool,
    has_rv64_refines: bool,
    has_axiom: bool,
    has_passing_verdict: bool,
    has_failing_verdict: bool,
}

impl FuncInfo {
    fn empty() -> FuncInfo {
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

    fn has_proof(&self) -> bool {
        (self.has_theorem || self.has_passing_verdict) && !self.has_failing_verdict
    }
}

#[derive(Clone, Copy)]
struct ExternInfo {
    name: Name,
    compartment: Name,
    loc: Loc,
}

impl ExternInfo {
    fn empty() -> ExternInfo {
        ExternInfo {
            name: Name::empty(),
            compartment: Name::empty(),
            loc: Loc::empty(),
        }
    }
}

#[derive(Clone, Copy)]
struct CallSite {
    func_idx: u16,
    callee: Name,
}

impl CallSite {
    fn empty() -> CallSite {
        CallSite {
            func_idx: 0,
            callee: Name::empty(),
        }
    }
}

#[derive(Clone, Copy)]
struct TheoremInfo {
    name: Name,
    has_axiom: bool,
    has_proof: bool,
}

impl TheoremInfo {
    fn empty() -> TheoremInfo {
        TheoremInfo {
            name: Name::empty(),
            has_axiom: false,
            has_proof: false,
        }
    }
}

#[derive(Clone, Copy)]
struct VerdictInfo {
    func: Name,
    passing: bool,
    failing: bool,
}

impl VerdictInfo {
    fn empty() -> VerdictInfo {
        VerdictInfo {
            func: Name::empty(),
            passing: false,
            failing: false,
        }
    }
}

#[derive(Clone, Copy)]
struct CompSource {
    compartment: Name,
    path: PathBuf,
}

impl CompSource {
    fn empty() -> CompSource {
        CompSource {
            compartment: Name::empty(),
            path: PathBuf::empty(),
        }
    }
}

#[derive(Clone, Copy)]
struct CustomRule {
    name: Name,
    match_name: Name,
    match_prefix: Name,
    match_suffix: Name,
    match_compartment: Name,
    match_glob: Name,
    has_entry_filter: bool,
    entry_filter: bool,
    has_public_filter: bool,
    public_filter: bool,
    require_bits: u16,
    forbid_bits: u16,
    has_max_unsafe: bool,
    max_unsafe: u32,
    level: Level,
}

impl CustomRule {
    fn empty() -> CustomRule {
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

#[derive(Clone, Copy)]
struct Finding {
    code_idx: u8,
    level: Level,
    loc: Loc,
    function: Name,
    message: MsgBuf,
}

impl Finding {
    fn empty() -> Finding {
        Finding {
            code_idx: 0,
            level: Level::Error,
            loc: Loc::empty(),
            function: Name::empty(),
            message: MsgBuf::empty(),
        }
    }
}

struct Config {
    levels: [Level; CODE_COUNT],
    p012_allowed: bool,
    p012_denied: bool,
    strict: bool,
    semantic: bool,
}

impl Config {
    fn from_options(o: &Options) -> Result<Config, usize> {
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

    fn rule_level(&self, base: Level) -> Level {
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

fn apply_code_list(arg: &[u8], cfg: &mut Config, deny: bool) -> bool {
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

struct AuditState {
    files: [PathBuf; MAX_FILES],
    file_count: usize,
    funcs: [FuncInfo; MAX_FUNCS],
    func_count: usize,
    externs: [ExternInfo; MAX_EXTERNS],
    extern_count: usize,
    calls: [CallSite; MAX_CALLS],
    call_count: usize,
    theorems: [TheoremInfo; MAX_THEOREMS],
    theorem_count: usize,
    refines: [Name; MAX_REFINES],
    refines_count: usize,
    verdicts: [VerdictInfo; MAX_VERDICTS],
    verdict_count: usize,
    unsafe_regions: [Name; MAX_UNSAFE_REGIONS],
    unsafe_region_count: usize,
    comp_sources: [CompSource; MAX_COMP_SOURCES],
    comp_source_count: usize,
    rules: [CustomRule; MAX_RULES],
    rule_count: usize,
    findings: [Finding; MAX_FINDINGS],
    finding_count: usize,
    has_proof_input: bool,
    has_facts_input: bool,
    project_has_allow_axioms: bool,
    has_unsafe_budget: bool,
    unsafe_budget: u64,
    budget_loc: Loc,
}

impl AuditState {
    fn new() -> AuditState {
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

    fn emit(&mut self, cfg: &Config, code_idx: usize, loc: Loc, func: &[u8], msg: MsgBuf) {
        let level = cfg.levels[code_idx];
        if level == Level::Off {
            return;
        }
        self.emit_with_level(code_idx, level, loc, func, msg);
    }

    fn emit_with_level(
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
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let limit = hay.len() - needle.len();
    let mut i = 0;
    while i <= limit {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn basename(path: &[u8]) -> &[u8] {
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'/' || path[i] == b'\\' {
            return &path[i + 1..];
        }
    }
    path
}

fn starts_with(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && &s[..prefix.len()] == prefix
}

fn ends_with(s: &[u8], suffix: &[u8]) -> bool {
    s.len() >= suffix.len() && &s[s.len() - suffix.len()..] == suffix
}

fn glob_match(pattern: &[u8], text: &[u8]) -> bool {
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == b'?' || pattern[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

fn file_glob_match(pattern: &[u8], path: &[u8]) -> bool {
    if glob_match(pattern, path) {
        return true;
    }
    if !contains_bytes(pattern, b"/") {
        return glob_match(pattern, basename(path));
    }
    false
}

fn node_loc(system: &mut System, nodes: &mut Nodes, idx: u32, file_idx: usize) -> Loc {
    match nodes.get(system, idx) {
        Ok(n) => Loc {
            file_idx,
            pos: n.start,
            length: if n.length == 0 { 1 } else { n.length },
        },
        Err(_) => Loc {
            file_idx,
            pos: Position::new(),
            length: 1,
        },
    }
}

fn node_text(system: &mut System, nodes: &mut Nodes, idx: u32, out: &mut [u8]) -> Option<usize> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind != Kind::Symbol && node.kind != Kind::Text {
        return None;
    }
    let n = nodes.text(system, &node, out).ok()?;
    let take = if n > out.len() { out.len() } else { n };
    Some(take)
}

fn node_sym(system: &mut System, nodes: &mut Nodes, idx: u32, out: &mut [u8]) -> Option<usize> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind != Kind::Symbol {
        return None;
    }
    let n = nodes.text(system, &node, out).ok()?;
    let take = if n > out.len() { out.len() } else { n };
    Some(take)
}

fn node_is_sym(system: &mut System, nodes: &mut Nodes, idx: u32, word: &[u8]) -> bool {
    if idx == NO_NODE {
        return false;
    }
    let node = match nodes.get(system, idx) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if node.kind != Kind::Symbol {
        return false;
    }
    nodes.is(system, &node, word).unwrap_or_default()
}

fn node_bool(system: &mut System, nodes: &mut Nodes, idx: u32) -> Option<bool> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind == Kind::Boolean {
        return Some(node.value != 0);
    }
    if node.kind == Kind::Symbol {
        if nodes.is(system, &node, b"true").unwrap_or(false) {
            return Some(true);
        }
        if nodes.is(system, &node, b"false").unwrap_or(false) {
            return Some(false);
        }
    }
    None
}

fn node_int(system: &mut System, nodes: &mut Nodes, idx: u32) -> Option<i128> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind == Kind::Integer {
        if node.negative {
            if node.value > (i128::MAX as u128) + 1 {
                return None;
            }
            if node.value == (i128::MAX as u128) + 1 {
                return Some(i128::MIN);
            }
            return Some(-(node.value as i128));
        }
        if node.value > i128::MAX as u128 {
            return None;
        }
        return Some(node.value as i128);
    }
    if node.kind == Kind::List && node.bracket == Bracket::Round {
        let head = nodes.child(system, idx, 0).ok()??;
        if node_is_sym(system, nodes, head, b"the") && node.children == 3 {
            let val = nodes.child(system, idx, 2).ok()??;
            return node_int(system, nodes, val);
        }
        if (node_is_sym(system, nodes, head, b"-") || node_is_sym(system, nodes, head, b"neg"))
            && node.children == 2
        {
            let val = nodes.child(system, idx, 1).ok()??;
            return node_int(system, nodes, val)?.checked_neg();
        }
    }
    None
}

fn map_lookup(system: &mut System, nodes: &mut Nodes, map_idx: u32, key: &[u8]) -> Option<u32> {
    if map_idx == NO_NODE {
        return None;
    }
    let m = nodes.get(system, map_idx).ok()?;
    if m.kind != Kind::List || m.bracket != Bracket::Curly {
        return None;
    }
    let mut cur = m.first;
    while cur != NO_NODE {
        let kn = nodes.get(system, cur).ok()?;
        let val = kn.next;
        if val == NO_NODE {
            break;
        }
        if kn.kind == Kind::Symbol && nodes.is(system, &kn, key).unwrap_or(false) {
            return Some(val);
        }
        let vn = nodes.get(system, val).ok()?;
        cur = vn.next;
    }
    None
}

fn map_lookup_key_node(
    system: &mut System,
    nodes: &mut Nodes,
    map_idx: u32,
    key: &[u8],
) -> Option<(u32, u32)> {
    if map_idx == NO_NODE {
        return None;
    }
    let m = nodes.get(system, map_idx).ok()?;
    if m.kind != Kind::List || m.bracket != Bracket::Curly {
        return None;
    }
    let mut cur = m.first;
    while cur != NO_NODE {
        let kn = nodes.get(system, cur).ok()?;
        let val = kn.next;
        if val == NO_NODE {
            break;
        }
        if kn.kind == Kind::Symbol && nodes.is(system, &kn, key).unwrap_or(false) {
            return Some((cur, val));
        }
        let vn = nodes.get(system, val).ok()?;
        cur = vn.next;
    }
    None
}

fn list_kw_lookup(
    system: &mut System,
    nodes: &mut Nodes,
    list_idx: u32,
    key: &[u8],
) -> Option<u32> {
    if list_idx == NO_NODE {
        return None;
    }
    let l = nodes.get(system, list_idx).ok()?;
    if l.kind != Kind::List {
        return None;
    }
    let mut cur = l.first;
    while cur != NO_NODE {
        let n = nodes.get(system, cur).ok()?;
        if n.kind == Kind::Symbol && nodes.is(system, &n, key).unwrap_or(false) {
            if n.next != NO_NODE {
                return Some(n.next);
            }
            return None;
        }
        cur = n.next;
    }
    None
}

fn nodes_equal(system: &mut System, nodes: &mut Nodes, a: u32, b: u32, depth: u32) -> bool {
    if depth > 32 || a == NO_NODE || b == NO_NODE {
        return false;
    }
    let na = match nodes.get(system, a) {
        Ok(n) => n,
        Err(_) => return false,
    };
    let nb = match nodes.get(system, b) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if na.kind != nb.kind {
        return false;
    }
    match na.kind {
        Kind::Boolean => na.value == nb.value,
        Kind::Integer => na.negative == nb.negative && na.value == nb.value,
        Kind::Symbol | Kind::Text | Kind::Decimal => {
            if na.text_length != nb.text_length {
                return false;
            }
            let mut ba = [0u8; 256];
            let mut bb = [0u8; 256];
            if na.text_length as usize > ba.len() {
                return false;
            }
            let la = match nodes.text(system, &na, &mut ba) {
                Ok(v) => v,
                Err(_) => return false,
            };
            let lb = match nodes.text(system, &nb, &mut bb) {
                Ok(v) => v,
                Err(_) => return false,
            };
            la == lb && ba[..la] == bb[..lb]
        }
        Kind::List => {
            if na.bracket != nb.bracket || na.children != nb.children {
                return false;
            }
            let mut ca = na.first;
            let mut cb = nb.first;
            while ca != NO_NODE && cb != NO_NODE {
                if !nodes_equal(system, nodes, ca, cb, depth + 1) {
                    return false;
                }
                ca = match nodes.get(system, ca) {
                    Ok(n) => n.next,
                    Err(_) => return false,
                };
                cb = match nodes.get(system, cb) {
                    Ok(n) => n.next,
                    Err(_) => return false,
                };
            }
            ca == NO_NODE && cb == NO_NODE
        }
        _ => false,
    }
}

fn node_mentions_sym(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    target: &[u8],
    depth: u32,
) -> bool {
    if depth > 48 || idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind == Kind::Symbol {
        return nodes.is(system, &n, target).unwrap_or(false);
    }
    if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            if node_mentions_sym(system, nodes, c, target, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => break,
            };
        }
    }
    false
}

fn is_vacuous_post(system: &mut System, nodes: &mut Nodes, idx: u32, depth: u32) -> bool {
    if depth > 32 || idx == NO_NODE {
        return false;
    }
    if let Some(b) = node_bool(system, nodes, idx) {
        return b;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    let mut op = [0u8; 32];
    let opl = match node_sym(system, nodes, head, &mut op) {
        Some(l) => l,
        None => return false,
    };
    let op_s = &op[..opl];
    if op_s == b"or" {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if is_vacuous_post(system, nodes, c, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return false;
    }
    if op_s == b"and" && n.children >= 2 {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if !is_vacuous_post(system, nodes, c, depth + 1) {
                return false;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return true;
    }
    if op_s == b"not" && n.children == 2 {
        let arg = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_syntactic_contra(system, nodes, arg, depth + 1);
    }
    if (op_s == b"=>" || op_s == b"implies") && n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_vacuous_post(system, nodes, b, depth + 1) || nodes_equal(system, nodes, a, b, 0);
    }
    if n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        if (op_s == b"="
            || op_s == b"=="
            || op_s == b"eq"
            || op_s == b"<="
            || op_s == b"le"
            || op_s == b"le.u"
            || op_s == b">="
            || op_s == b"ge"
            || op_s == b"ge.u")
            && nodes_equal(system, nodes, a, b, 0)
        {
            return true;
        }
        if let (Some(va), Some(vb)) = (node_int(system, nodes, a), node_int(system, nodes, b)) {
            if op_s == b"=" || op_s == b"==" || op_s == b"eq" {
                return va == vb;
            }
            if op_s == b"!=" || op_s == b"ne" {
                return va != vb;
            }
            if op_s == b"<" || op_s == b"lt" || op_s == b"lt.u" {
                return va < vb;
            }
            if op_s == b"<=" || op_s == b"le" || op_s == b"le.u" {
                return va <= vb;
            }
            if op_s == b">" || op_s == b"gt" || op_s == b"gt.u" {
                return va > vb;
            }
            if op_s == b">=" || op_s == b"ge" || op_s == b"ge.u" {
                return va >= vb;
            }
        }
    }
    false
}

fn is_syntactic_contra(system: &mut System, nodes: &mut Nodes, idx: u32, depth: u32) -> bool {
    if depth > 32 || idx == NO_NODE {
        return false;
    }
    if let Some(b) = node_bool(system, nodes, idx) {
        return !b;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    let mut op = [0u8; 32];
    let opl = match node_sym(system, nodes, head, &mut op) {
        Some(l) => l,
        None => return false,
    };
    let op_s = &op[..opl];
    if op_s == b"and" {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if is_syntactic_contra(system, nodes, c, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return false;
    }
    if op_s == b"or" && n.children >= 2 {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if !is_syntactic_contra(system, nodes, c, depth + 1) {
                return false;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return true;
    }
    if op_s == b"not" && n.children == 2 {
        let arg = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_vacuous_post(system, nodes, arg, depth + 1);
    }
    if n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        if (op_s == b"!="
            || op_s == b"ne"
            || op_s == b"<"
            || op_s == b"lt"
            || op_s == b"lt.u"
            || op_s == b">"
            || op_s == b"gt"
            || op_s == b"gt.u")
            && nodes_equal(system, nodes, a, b, 0)
        {
            return true;
        }
        if let (Some(va), Some(vb)) = (node_int(system, nodes, a), node_int(system, nodes, b)) {
            if op_s == b"=" || op_s == b"==" || op_s == b"eq" {
                return va != vb;
            }
            if op_s == b"!=" || op_s == b"ne" {
                return va == vb;
            }
            if op_s == b"<" || op_s == b"lt" || op_s == b"lt.u" {
                return va >= vb;
            }
            if op_s == b"<=" || op_s == b"le" || op_s == b"le.u" {
                return va > vb;
            }
            if op_s == b">" || op_s == b"gt" || op_s == b"gt.u" {
                return va <= vb;
            }
            if op_s == b">=" || op_s == b"ge" || op_s == b"ge.u" {
                return va < vb;
            }
        }
    }
    false
}

fn push_bytes(out: &mut [u8], pos: &mut usize, s: &[u8]) -> bool {
    if *pos + s.len() > out.len() {
        return false;
    }
    out[*pos..*pos + s.len()].copy_from_slice(s);
    *pos += s.len();
    true
}

fn push_i128(out: &mut [u8], pos: &mut usize, n: i128) -> bool {
    if n < 0 {
        if !push_bytes(out, pos, b"-") {
            return false;
        }
        let mag = if n == i128::MIN {
            (i128::MAX as u128) + 1
        } else {
            (-n) as u128
        };
        return push_u128(out, pos, mag);
    }
    push_u128(out, pos, n as u128)
}

fn push_u128(out: &mut [u8], pos: &mut usize, mut n: u128) -> bool {
    if n == 0 {
        return push_bytes(out, pos, b"0");
    }
    let mut tmp = [0u8; 40];
    let mut k = 0usize;
    while n > 0 {
        tmp[k] = b'0' + (n % 10) as u8;
        n /= 10;
        k += 1;
    }
    while k > 0 {
        k -= 1;
        if *pos >= out.len() {
            return false;
        }
        out[*pos] = tmp[k];
        *pos += 1;
    }
    true
}

fn normalize_op(op: &[u8]) -> &[u8] {
    if op == b"eq" || op == b"==" {
        b"="
    } else if op == b"ne" {
        b"!="
    } else if op == b"lt" || op == b"lt.u" {
        b"<"
    } else if op == b"le" || op == b"le.u" {
        b"<="
    } else if op == b"gt" || op == b"gt.u" {
        b">"
    } else if op == b"ge" || op == b"ge.u" {
        b">="
    } else if op == b"add" || op == b"add.trap" || op == b"add.wrap" {
        b"+"
    } else if op == b"sub" || op == b"sub.trap" || op == b"sub.wrap" {
        b"-"
    } else if op == b"mul" || op == b"mul.trap" || op == b"mul.wrap" {
        b"*"
    } else if op == b"implies" {
        b"=>"
    } else {
        op
    }
}

fn serialize_expr(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    out: &mut [u8],
    pos: &mut usize,
    depth: u32,
) -> bool {
    if depth > 48 || idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    match n.kind {
        Kind::Boolean => {
            if n.value != 0 {
                push_bytes(out, pos, b"true")
            } else {
                push_bytes(out, pos, b"false")
            }
        }
        Kind::Integer => match node_int(system, nodes, idx) {
            Some(v) => push_i128(out, pos, v),
            None => false,
        },
        Kind::Symbol => {
            let mut buf = [0u8; 128];
            let len = match nodes.text(system, &n, &mut buf) {
                Ok(l) if l <= buf.len() => l,
                _ => return false,
            };
            push_bytes(out, pos, &buf[..len])
        }
        Kind::List if n.bracket == Bracket::Round && n.children > 0 => {
            let head = match nodes.child(system, idx, 0) {
                Ok(Some(h)) => h,
                _ => return false,
            };
            let mut op = [0u8; 64];
            let opl = match node_sym(system, nodes, head, &mut op) {
                Some(l) => l,
                None => return false,
            };
            let op_s = &op[..opl];
            if op_s == b"the" && n.children == 3 {
                let val = match nodes.child(system, idx, 2) {
                    Ok(Some(v)) => v,
                    _ => return false,
                };
                return serialize_expr(system, nodes, val, out, pos, depth + 1);
            }
            if !push_bytes(out, pos, b"(") {
                return false;
            }
            if !push_bytes(out, pos, normalize_op(op_s)) {
                return false;
            }
            let mut c = match nodes.get(system, head) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
            while c != NO_NODE {
                if !push_bytes(out, pos, b" ") {
                    return false;
                }
                if !serialize_expr(system, nodes, c, out, pos, depth + 1) {
                    return false;
                }
                c = match nodes.get(system, c) {
                    Ok(v) => v.next,
                    Err(_) => NO_NODE,
                };
            }
            push_bytes(out, pos, b")")
        }
        _ => false,
    }
}

fn collect_pre_hyps(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    exprs: &mut Exprs,
    hyps: &mut [u16; MAX_HYPS],
    hcount: &mut usize,
    depth: u32,
) {
    if depth > 24 || idx == NO_NODE || *hcount >= MAX_HYPS {
        return;
    }
    if let Ok(n) = nodes.get(system, idx)
        && n.kind == Kind::List
        && n.bracket == Bracket::Round
        && n.children >= 2
        && let Ok(Some(head)) = nodes.child(system, idx, 0)
        && node_is_sym(system, nodes, head, b"and")
    {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE && *hcount < MAX_HYPS {
            collect_pre_hyps(system, nodes, c, exprs, hyps, hcount, depth + 1);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return;
    }
    let mut buf = [0u8; MAX_EXPR_BUF];
    let mut pos = 0usize;
    if !serialize_expr(system, nodes, idx, &mut buf, &mut pos, 0) {
        return;
    }
    let mut p = 0usize;
    if let Some(eid) = exprs.parse(&buf[..pos], &mut p)
        && *hcount < MAX_HYPS
    {
        hyps[*hcount] = eid;
        *hcount += 1;
    }
}

fn is_semantic_contra(
    system: &mut System,
    nodes: &mut Nodes,
    pre_nodes: &[u32],
    pre_count: usize,
) -> bool {
    if pre_count == 0 {
        return false;
    }
    let mut exprs = Exprs::new();
    let mut hyps = [0u16; MAX_HYPS];
    let mut hcount = 0usize;
    let mut i = 0;
    while i < pre_count {
        collect_pre_hyps(
            system,
            nodes,
            pre_nodes[i],
            &mut exprs,
            &mut hyps,
            &mut hcount,
            0,
        );
        i += 1;
    }
    if hcount == 0 {
        return false;
    }
    let false_id = match exprs.bool_lit(false) {
        Some(f) => f,
        None => return false,
    };
    let mut proof = ProofBuf::new();
    prove(&mut exprs, &hyps[..hcount], false_id, &mut proof)
}

fn scan_ignore_flags(
    system: &mut System,
    nodes: &mut Nodes,
    val_idx: u32,
    ignore_spatial: &mut bool,
    ignore_temporal: &mut bool,
) {
    let n = match nodes.get(system, val_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind == Kind::Symbol {
        let mut buf = [0u8; 32];
        if let Some(l) = node_sym(system, nodes, val_idx, &mut buf) {
            let s = &buf[..l];
            if s == b":spatial" || s == b"spatial" || s == b":all" {
                *ignore_spatial = true;
            }
            if s == b":temporal" || s == b"temporal" || s == b":all" {
                *ignore_temporal = true;
            }
        }
    } else if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            scan_ignore_flags(system, nodes, c, ignore_spatial, ignore_temporal);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_body(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    func_idx: usize,
    func_name: &[u8],
    cfg: &Config,
    state: &mut AuditState,
    depth: u32,
) {
    if depth > 96 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    if n.bracket == Bracket::Round && n.children > 0 {
        let head = match nodes.child(system, idx, 0) {
            Ok(Some(h)) => h,
            _ => NO_NODE,
        };
        let mut hbuf = [0u8; 64];
        if let Some(hl) = node_sym(system, nodes, head, &mut hbuf) {
            let hs = &hbuf[..hl];
            if hs == b"unsafe" {
                state.funcs[func_idx].unsafe_count += 1;
                if let Ok(Some(arg1)) = nodes.child(system, idx, 1)
                    && let Some(ig_val) = map_lookup(system, nodes, arg1, b":ignore")
                {
                    let mut ig_sp = false;
                    let mut ig_tp = false;
                    scan_ignore_flags(system, nodes, ig_val, &mut ig_sp, &mut ig_tp);
                    if ig_sp {
                        state.funcs[func_idx].ignore_spatial = true;
                    }
                    if ig_tp {
                        state.funcs[func_idx].ignore_temporal = true;
                    }
                    let loc = node_loc(system, nodes, idx, file_idx);
                    let mut msg = MsgBuf::empty();
                    msg.put(b"`(unsafe {:ignore ...})` in `");
                    msg.put(func_name);
                    msg.put(b"`");
                    state.emit(cfg, 3, loc, func_name, msg);
                }
            } else if hs == b"asm" || hs == b"asm-global" || hs == b"asm-text" {
                state.funcs[func_idx].has_asm = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"inline assembly `(");
                msg.put(hs);
                msg.put(b" ...)` in `");
                msg.put(func_name);
                msg.put(b"`");
                state.emit(cfg, 4, loc, func_name, msg);
            } else if hs == b"extern" {
                state.funcs[func_idx].calls_extern = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`(extern ...)` inside `");
                msg.put(func_name);
                msg.put(b"`");
                state.emit(cfg, 4, loc, func_name, msg);
            } else if state.call_count < MAX_CALLS {
                state.calls[state.call_count] = CallSite {
                    func_idx: func_idx as u16,
                    callee: Name::from_slice(hs),
                };
                state.call_count += 1;
            }
        }
    }
    let mut c = n.first;
    while c != NO_NODE {
        walk_body(
            system,
            nodes,
            c,
            file_idx,
            func_idx,
            func_name,
            cfg,
            state,
            depth + 1,
        );
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

fn is_raw_ptr_type(system: &mut System, nodes: &mut Nodes, ty_idx: u32) -> bool {
    if ty_idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, ty_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, ty_idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    node_is_sym(system, nodes, head, b"ptr")
}

fn handle_defn(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    file_compartment: &Name,
    cfg: &Config,
    state: &mut AuditState,
) {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut nbuf = [0u8; MAX_NAME];
    let nlen = match node_sym(system, nodes, name_node, &mut nbuf) {
        Some(l) => l,
        None => return,
    };
    let fname = &nbuf[..nlen];
    if state.func_count >= MAX_FUNCS {
        return;
    }
    let func_idx = state.func_count;
    let mut info = FuncInfo::empty();
    info.name = Name::from_slice(fname);
    info.compartment = *file_compartment;
    info.loc = node_loc(system, nodes, root, file_idx);

    let mut cur = match nodes.get(system, name_node) {
        Ok(v) => v.next,
        Err(_) => NO_NODE,
    };
    let mut attr_map = NO_NODE;
    if cur != NO_NODE
        && let Ok(cn) = nodes.get(system, cur)
        && cn.kind == Kind::List
        && cn.bracket == Bracket::Curly
    {
        attr_map = cur;
        cur = cn.next;
    }

    let mut pre_nodes = [NO_NODE; 16];
    let mut pre_count = 0usize;
    let mut pre_loc = info.loc;
    let mut post_nodes = [NO_NODE; 16];
    let mut post_count = 0usize;
    let mut post_loc = info.loc;

    if attr_map != NO_NODE {
        if let Some(ev) = map_lookup(system, nodes, attr_map, b":entry")
            && node_bool(system, nodes, ev) == Some(true)
        {
            info.is_entry = true;
        }
        if let Some(pv) = map_lookup(system, nodes, attr_map, b":private")
            && node_bool(system, nodes, pv) == Some(true)
        {
            info.is_private = true;
            info.is_public = false;
        }
        if let Some(vv) = map_lookup(system, nodes, attr_map, b":visibility")
            && node_is_sym(system, nodes, vv, b":private")
        {
            info.is_private = true;
            info.is_public = false;
        }
        if let Some(tv) = map_lookup(system, nodes, attr_map, b":total")
            && node_bool(system, nodes, tv) == Some(true)
        {
            info.has_total = true;
        }
        if let Some(cv) = map_lookup(system, nodes, attr_map, b":compartment") {
            let mut cbuf = [0u8; MAX_NAME];
            if let Some(cl) = node_text(system, nodes, cv, &mut cbuf) {
                info.compartment = Name::from_slice(&cbuf[..cl]);
            }
        }
        if let Some((knode, pre_val)) = map_lookup_key_node(system, nodes, attr_map, b":pre") {
            info.has_pre = true;
            pre_loc = node_loc(system, nodes, knode, file_idx);
            if let Ok(pn) = nodes.get(system, pre_val) {
                if pn.kind == Kind::List && pn.bracket == Bracket::Square {
                    let mut c = pn.first;
                    while c != NO_NODE && pre_count < pre_nodes.len() {
                        pre_nodes[pre_count] = c;
                        pre_count += 1;
                        c = match nodes.get(system, c) {
                            Ok(v) => v.next,
                            Err(_) => NO_NODE,
                        };
                    }
                } else {
                    pre_nodes[0] = pre_val;
                    pre_count = 1;
                }
            }
        }
        if let Some((knode, post_val)) = map_lookup_key_node(system, nodes, attr_map, b":post") {
            info.has_post = true;
            post_loc = node_loc(system, nodes, knode, file_idx);
            if let Ok(pn) = nodes.get(system, post_val) {
                if pn.kind == Kind::List && pn.bracket == Bracket::Square {
                    let mut c = pn.first;
                    while c != NO_NODE && post_count < post_nodes.len() {
                        post_nodes[post_count] = c;
                        post_count += 1;
                        c = match nodes.get(system, c) {
                            Ok(v) => v.next,
                            Err(_) => NO_NODE,
                        };
                    }
                } else {
                    post_nodes[0] = post_val;
                    post_count = 1;
                }
            }
        }
    }

    let mut pi = 0;
    while pi < post_count {
        if is_vacuous_post(system, nodes, post_nodes[pi], 0) {
            info.vacuous_post = true;
            let loc = node_loc(system, nodes, post_nodes[pi], file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"vacuous `:post` contract on `");
            msg.put(fname);
            msg.put(b"`");
            state.emit(cfg, 0, loc, fname, msg);
            let _ = post_loc;
            break;
        }
        pi += 1;
    }

    let mut syn_contra = false;
    pi = 0;
    while pi < pre_count {
        if is_syntactic_contra(system, nodes, pre_nodes[pi], 0) {
            syn_contra = true;
            info.contradictory_pre = true;
            let loc = node_loc(system, nodes, pre_nodes[pi], file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"syntactically contradictory `:pre` contract on `");
            msg.put(fname);
            msg.put(b"`");
            state.emit(cfg, 1, loc, fname, msg);
            break;
        }
        pi += 1;
    }
    if !syn_contra
        && cfg.semantic
        && pre_count > 0
        && is_semantic_contra(system, nodes, &pre_nodes, pre_count)
    {
        info.contradictory_pre = true;
        let mut msg = MsgBuf::empty();
        msg.put(b"semantically unsatisfiable `:pre` contract on `");
        msg.put(fname);
        msg.put(b"`");
        state.emit(cfg, 1, pre_loc, fname, msg);
    }

    if info.is_entry && !info.has_pre && !info.has_post {
        let mut msg = MsgBuf::empty();
        msg.put(b"entry point `");
        msg.put(fname);
        msg.put(b"` lacks `:pre` or `:post` contract");
        state.emit(cfg, 5, info.loc, fname, msg);
    }

    let mut params_node = NO_NODE;
    if cur != NO_NODE
        && let Ok(cn) = nodes.get(system, cur)
        && cn.kind == Kind::List
        && cn.bracket == Bracket::Square
    {
        params_node = cur;
        cur = cn.next;
    }

    if params_node != NO_NODE
        && let Ok(pn) = nodes.get(system, params_node)
    {
        let mut pc = pn.first;
        while pc != NO_NODE {
            let pnode = match nodes.get(system, pc) {
                Ok(v) => v,
                Err(_) => break,
            };
            if pnode.kind == Kind::List && pnode.bracket == Bracket::Curly {
                pc = pnode.next;
                continue;
            }
            if pnode.kind != Kind::Symbol {
                pc = pnode.next;
                continue;
            }
            let mut pnbuf = [0u8; MAX_NAME];
            let pnlen = node_sym(system, nodes, pc, &mut pnbuf).unwrap_or(0);
            let pname = &pnbuf[..pnlen];
            let ty_idx = pnode.next;
            if ty_idx == NO_NODE {
                break;
            }
            let ty_node = match nodes.get(system, ty_idx) {
                Ok(v) => v,
                Err(_) => break,
            };
            let mut next_pc = ty_node.next;
            let mut has_counted_by = false;
            if next_pc != NO_NODE
                && let Ok(mn) = nodes.get(system, next_pc)
                && mn.kind == Kind::List
                && mn.bracket == Bracket::Curly
            {
                if map_lookup(system, nodes, next_pc, b":counted-by").is_some()
                    || map_lookup(system, nodes, next_pc, b":bounds").is_some()
                {
                    has_counted_by = true;
                }
                next_pc = mn.next;
            }
            if is_raw_ptr_type(system, nodes, ty_idx) {
                info.has_raw_ptr = true;
                if info.is_entry && !has_counted_by {
                    let mut mentioned = false;
                    let mut k = 0;
                    while k < pre_count {
                        if node_mentions_sym(system, nodes, pre_nodes[k], pname, 0) {
                            mentioned = true;
                            break;
                        }
                        k += 1;
                    }
                    if !mentioned {
                        let ploc = node_loc(system, nodes, pc, file_idx);
                        let mut msg = MsgBuf::empty();
                        msg.put(b"entry point `");
                        msg.put(fname);
                        msg.put(b"` has unbounded raw pointer parameter `");
                        msg.put(pname);
                        msg.put(b"`");
                        state.emit(cfg, 8, ploc, fname, msg);
                    }
                }
            }
            pc = next_pc;
        }
    }

    state.funcs[func_idx] = info;
    state.func_count += 1;

    if cur != NO_NODE
        && let Ok(ret_node) = nodes.get(system, cur)
    {
        cur = ret_node.next;
    }
    while cur != NO_NODE {
        walk_body(system, nodes, cur, file_idx, func_idx, fname, cfg, state, 0);
        cur = match nodes.get(system, cur) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_proof_for_axioms(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    thm_name: &[u8],
    cfg: &Config,
    state: &mut AuditState,
    found_axiom: &mut bool,
    depth: u32,
) {
    if depth > 96 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    if n.bracket == Bracket::Round
        && n.children > 0
        && let Ok(Some(head)) = nodes.child(system, idx, 0)
        && node_is_sym(system, nodes, head, b"axiom")
    {
        *found_axiom = true;
        let loc = node_loc(system, nodes, idx, file_idx);
        let mut msg = MsgBuf::empty();
        msg.put(b"unchecked `(axiom ...)` proof step in `");
        msg.put(thm_name);
        msg.put(b"`");
        state.emit(cfg, 2, loc, thm_name, msg);
        return;
    }
    let mut c = n.first;
    while c != NO_NODE {
        scan_proof_for_axioms(
            system,
            nodes,
            c,
            file_idx,
            thm_name,
            cfg,
            state,
            found_axiom,
            depth + 1,
        );
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

fn scan_flags_in_subtree(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
    depth: u32,
) {
    if depth > 64 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind == Kind::Text || n.kind == Kind::Symbol {
        let mut buf = [0u8; 512];
        if let Ok(len) = nodes.text(system, &n, &mut buf) {
            let take = if len > buf.len() { buf.len() } else { len };
            let s = &buf[..take];
            if contains_bytes(s, b"--allow-axioms") {
                state.project_has_allow_axioms = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--allow-axioms` flag enables unchecked proof axioms");
                state.emit(cfg, 2, loc, b"", msg);
            }
            if contains_bytes(s, b"--ignore-temporal") {
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--ignore-temporal` suppresses temporal safety checks");
                state.emit(cfg, 3, loc, b"", msg);
            }
            if contains_bytes(s, b"--ignore-spatial") {
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--ignore-spatial` suppresses spatial safety checks");
                state.emit(cfg, 3, loc, b"", msg);
            }
        }
        return;
    }
    if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            scan_flags_in_subtree(system, nodes, c, file_idx, cfg, state, depth + 1);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

fn is_core_compartment(name: &[u8]) -> bool {
    name == b"allocator"
        || name == b"scheduler"
        || name == b"switcher"
        || name == b"loader"
        || name == b"compartment_helpers"
        || name == b"core"
        || name == b"kernel"
}

fn list_has_define(system: &mut System, nodes: &mut Nodes, list_idx: u32, needle: &[u8]) -> bool {
    let n = match nodes.get(system, list_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List {
        return false;
    }
    let mut c = n.first;
    while c != NO_NODE {
        let mut buf = [0u8; 256];
        if let Some(l) = node_text(system, nodes, c, &mut buf)
            && contains_bytes(&buf[..l], needle)
        {
            return true;
        }
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
    false
}

fn check_sources_for_asm(
    system: &mut System,
    nodes: &mut Nodes,
    sources_idx: u32,
    comp_name: &[u8],
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    let n = match nodes.get(system, sources_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    let mut c = n.first;
    while c != NO_NODE {
        let cn = match nodes.get(system, c) {
            Ok(v) => v,
            Err(_) => break,
        };
        let path_node = if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
            map_lookup(system, nodes, c, b":path").unwrap_or(NO_NODE)
        } else {
            c
        };
        if path_node != NO_NODE {
            let mut pbuf = [0u8; MAX_PATH];
            if let Some(pl) = node_text(system, nodes, path_node, &mut pbuf) {
                let ps = &pbuf[..pl];
                if !comp_name.is_empty() && state.comp_source_count < MAX_COMP_SOURCES {
                    state.comp_sources[state.comp_source_count] = CompSource {
                        compartment: Name::from_slice(comp_name),
                        path: PathBuf::from_slice(ps),
                    };
                    state.comp_source_count += 1;
                }
                if ends_with(ps, b".S") || ends_with(ps, b".s") {
                    let loc = node_loc(system, nodes, path_node, file_idx);
                    let mut msg = MsgBuf::empty();
                    msg.put(b"assembly source `");
                    msg.put(ps);
                    msg.put(b"` in manifest");
                    state.emit(cfg, 4, loc, comp_name, msg);
                }
            }
        }
        c = cn.next;
    }
}

fn is_readonly_shared_obj(system: &mut System, nodes: &mut Nodes, obj_idx: u32) -> bool {
    let n = match nodes.get(system, obj_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Curly {
        return false;
    }
    if let Some(ro) = map_lookup(system, nodes, obj_idx, b":read-only")
        && node_bool(system, nodes, ro) == Some(true)
    {
        return true;
    }
    if let Some(ro) = map_lookup(system, nodes, obj_idx, b":readonly")
        && node_bool(system, nodes, ro) == Some(true)
    {
        return true;
    }
    if let Some(wr) = map_lookup(system, nodes, obj_idx, b":writable")
        && node_bool(system, nodes, wr) == Some(false)
    {
        return true;
    }
    if let Some(perm) = map_lookup(system, nodes, obj_idx, b":permissions") {
        if node_is_sym(system, nodes, perm, b":ro") || node_is_sym(system, nodes, perm, b":r") {
            return true;
        }
        if let Ok(pn) = nodes.get(system, perm)
            && pn.kind == Kind::List
            && pn.children == 1
            && let Ok(Some(p0)) = nodes.child(system, perm, 0)
            && (node_is_sym(system, nodes, p0, b":r") || node_is_sym(system, nodes, p0, b":ro"))
        {
            return true;
        }
    }
    false
}

fn handle_compartment(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut cbuf = [0u8; MAX_NAME];
    let clen = match node_text(system, nodes, name_node, &mut cbuf) {
        Some(l) => l,
        None => return,
    };
    let cname = &cbuf[..clen];
    let body = match nodes.child(system, root, 2) {
        Ok(Some(v)) => v,
        _ => return,
    };
    scan_flags_in_subtree(system, nodes, body, file_idx, cfg, state, 0);

    if let Some(srcs) = map_lookup(system, nodes, body, b":sources") {
        check_sources_for_asm(system, nodes, srcs, cname, file_idx, cfg, state);
    }

    if let Some((knode, budget_val)) = map_lookup_key_node(system, nodes, body, b":unsafe-regions")
        && let Some(b) = node_int(system, nodes, budget_val)
        && b >= 0
    {
        state.has_unsafe_budget = true;
        state.unsafe_budget = b as u64;
        state.budget_loc = node_loc(system, nodes, knode, file_idx);
    }

    let mut has_no_ambient = false;
    if let Some(defs) = map_lookup(system, nodes, body, b":defines")
        && list_has_define(system, nodes, defs, b"CHERIOT_NO_AMBIENT_MALLOC")
    {
        has_no_ambient = true;
    }
    if let Some(flags) = map_lookup(system, nodes, body, b":flags")
        && list_has_define(system, nodes, flags, b"CHERIOT_NO_AMBIENT_MALLOC")
    {
        has_no_ambient = true;
    }
    if let Some(v) = map_lookup(system, nodes, body, b":no-ambient-malloc")
        && node_bool(system, nodes, v) == Some(true)
    {
        has_no_ambient = true;
    }
    if let Some(v) = map_lookup(system, nodes, body, b":ambient-malloc")
        && node_bool(system, nodes, v) == Some(false)
    {
        has_no_ambient = true;
    }
    if !is_core_compartment(cname) && !has_no_ambient {
        let loc = node_loc(system, nodes, root, file_idx);
        let mut msg = MsgBuf::empty();
        msg.put(b"compartment `");
        msg.put(cname);
        msg.put(b"` lacks `-DCHERIOT_NO_AMBIENT_MALLOC`");
        state.emit(cfg, 9, loc, cname, msg);
    }

    if let Some((knode, mmio_val)) = map_lookup_key_node(system, nodes, body, b":mmio") {
        let empty_or_false = node_bool(system, nodes, mmio_val) == Some(false)
            || match nodes.get(system, mmio_val) {
                Ok(v) => v.kind == Kind::List && v.children == 0,
                Err(_) => false,
            };
        if !empty_or_false {
            let loc = node_loc(system, nodes, knode, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"compartment `");
            msg.put(cname);
            msg.put(b"` requests raw `:mmio` access");
            state.emit(cfg, 9, loc, cname, msg);
        }
    }
    if let Some((knode, dev_val)) = map_lookup_key_node(system, nodes, body, b":devices") {
        let empty_or_false = node_bool(system, nodes, dev_val) == Some(false)
            || match nodes.get(system, dev_val) {
                Ok(v) => v.kind == Kind::List && v.children == 0,
                Err(_) => false,
            };
        if !empty_or_false {
            let loc = node_loc(system, nodes, knode, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"compartment `");
            msg.put(cname);
            msg.put(b"` requests raw `:devices` access");
            state.emit(cfg, 9, loc, cname, msg);
        }
    }
    if let Some(shared) = map_lookup(system, nodes, body, b":shared-objects")
        && let Ok(sn) = nodes.get(system, shared)
        && sn.kind == Kind::List
    {
        let mut c = sn.first;
        while c != NO_NODE {
            if !is_readonly_shared_obj(system, nodes, c) {
                let loc = node_loc(system, nodes, c, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"compartment `");
                msg.put(cname);
                msg.put(b"` requests writable shared object");
                if let Some(on) = map_lookup(system, nodes, c, b":name") {
                    let mut obuf = [0u8; MAX_NAME];
                    if let Some(ol) = node_text(system, nodes, on, &mut obuf) {
                        msg.put(b" `");
                        msg.put(&obuf[..ol]);
                        msg.put(b"`");
                    }
                }
                state.emit(cfg, 9, loc, cname, msg);
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

fn handle_project_container(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    scan_flags_in_subtree(system, nodes, root, file_idx, cfg, state, 0);
    let mut c = match nodes.get(system, root) {
        Ok(v) => v.first,
        Err(_) => NO_NODE,
    };
    while c != NO_NODE {
        if let Ok(cn) = nodes.get(system, c)
            && cn.kind == Kind::List
            && cn.bracket == Bracket::Curly
        {
            if let Some(srcs) = map_lookup(system, nodes, c, b":sources") {
                check_sources_for_asm(system, nodes, srcs, b"", file_idx, cfg, state);
            }
            if let Some((knode, budget_val)) =
                map_lookup_key_node(system, nodes, c, b":unsafe-regions")
                && let Some(b) = node_int(system, nodes, budget_val)
                && b >= 0
            {
                state.has_unsafe_budget = true;
                state.unsafe_budget = b as u64;
                state.budget_loc = node_loc(system, nodes, knode, file_idx);
            }
        }
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

fn record_verdict_row(
    system: &mut System,
    nodes: &mut Nodes,
    row_idx: u32,
    state: &mut AuditState,
) {
    let n = match nodes.get(system, row_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    let mut fname = [0u8; MAX_NAME];
    let mut flen = 0usize;
    let mut passing = false;
    let mut failing = false;

    if n.bracket == Bracket::Curly {
        let mut fn_node = map_lookup(system, nodes, row_idx, b":function");
        if fn_node.is_none() {
            fn_node = map_lookup(system, nodes, row_idx, b":name");
        }
        if let Some(fn_node) = fn_node
            && let Some(l) = node_text(system, nodes, fn_node, &mut fname)
        {
            flen = l;
        }
        let mut sv = map_lookup(system, nodes, row_idx, b":verdict");
        if sv.is_none() {
            sv = map_lookup(system, nodes, row_idx, b":status");
        }
        if sv.is_none() {
            sv = map_lookup(system, nodes, row_idx, b":result");
        }
        if let Some(sv) = sv {
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, sv, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        }
        if let Some(pv) = map_lookup(system, nodes, row_idx, b":pass")
            && let Some(b) = node_bool(system, nodes, pv)
        {
            if b {
                passing = true;
            } else {
                failing = true;
            }
        }
        if let Some(uv) = map_lookup(system, nodes, row_idx, b":unproved")
            && let Some(u) = node_int(system, nodes, uv)
            && u > 0
        {
            failing = true;
        }
        if !failing
            && let Some(pv) = map_lookup(system, nodes, row_idx, b":proved")
            && let Some(p) = node_int(system, nodes, pv)
            && p > 0
        {
            passing = true;
        }
    } else if n.bracket == Bracket::Square {
        if let Ok(Some(c2)) = nodes.child(system, row_idx, 2)
            && let Some(l) = node_text(system, nodes, c2, &mut fname)
        {
            flen = l;
        }
        if let Ok(Some(c4)) = nodes.child(system, row_idx, 4) {
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, c4, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        } else if let Ok(Some(c1)) = nodes.child(system, row_idx, 1) {
            if let Ok(Some(c0)) = nodes.child(system, row_idx, 0)
                && flen == 0
                && let Some(l) = node_text(system, nodes, c0, &mut fname)
            {
                flen = l;
            }
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, c1, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        }
    }

    if flen > 0 && state.verdict_count < MAX_VERDICTS {
        state.verdicts[state.verdict_count] = VerdictInfo {
            func: Name::from_slice(&fname[..flen]),
            passing,
            failing,
        };
        state.verdict_count += 1;
    }
}

fn classify_verdict_word(raw: &[u8], passing: &mut bool, failing: &mut bool) {
    let w = if !raw.is_empty() && raw[0] == b':' {
        &raw[1..]
    } else {
        raw
    };
    if w == b"proven" || w == b"pass" || w == b"passed" || w == b"ok" || w == b"valid" {
        *passing = true;
    } else if w == b"unproven"
        || w == b"violation"
        || w == b"fail"
        || w == b"failed"
        || w == b"rejected"
        || w == b"error"
    {
        *failing = true;
    }
}

fn record_unsafe_region_row(
    system: &mut System,
    nodes: &mut Nodes,
    row_idx: u32,
    state: &mut AuditState,
) {
    let mut fname = Name::empty();
    if let Ok(n) = nodes.get(system, row_idx)
        && n.kind == Kind::List
    {
        if n.bracket == Bracket::Curly {
            let mut fn_node = map_lookup(system, nodes, row_idx, b":function");
            if fn_node.is_none() {
                fn_node = map_lookup(system, nodes, row_idx, b":name");
            }
            if let Some(fn_node) = fn_node {
                let mut fbuf = [0u8; MAX_NAME];
                if let Some(l) = node_text(system, nodes, fn_node, &mut fbuf) {
                    fname = Name::from_slice(&fbuf[..l]);
                }
            }
        } else if n.bracket == Bracket::Square
            && let Ok(Some(c2)) = nodes.child(system, row_idx, 2)
        {
            let mut fbuf = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, c2, &mut fbuf) {
                fname = Name::from_slice(&fbuf[..l]);
            }
        }
    }
    if state.unsafe_region_count < MAX_UNSAFE_REGIONS {
        state.unsafe_regions[state.unsafe_region_count] = fname;
        state.unsafe_region_count += 1;
    }
}

fn handle_facts_form(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_facts_input = true;
    let rel_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut rbuf = [0u8; 64];
    let rlen = match node_sym(system, nodes, rel_node, &mut rbuf) {
        Some(l) => l,
        None => return,
    };
    let rel = &rbuf[..rlen];
    let mut cur = match nodes.get(system, rel_node) {
        Ok(v) => v.next,
        Err(_) => NO_NODE,
    };
    while cur != NO_NODE {
        if rel == b"verdict" {
            record_verdict_row(system, nodes, cur, state);
        } else if rel == b"unsafe_region" {
            record_unsafe_region_row(system, nodes, cur, state);
        } else if rel == b"compilation" {
            scan_flags_in_subtree(system, nodes, cur, file_idx, cfg, state, 0);
        }
        cur = match nodes.get(system, cur) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

fn handle_theorem(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_proof_input = true;
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut tbuf = [0u8; MAX_NAME];
    let tlen = match node_text(system, nodes, name_node, &mut tbuf) {
        Some(l) => l,
        None => return,
    };
    let tname = &tbuf[..tlen];
    let proof_node = list_kw_lookup(system, nodes, root, b":proof");
    let mut found_axiom = false;
    scan_proof_for_axioms(
        system,
        nodes,
        root,
        file_idx,
        tname,
        cfg,
        state,
        &mut found_axiom,
        0,
    );
    if state.theorem_count < MAX_THEOREMS {
        state.theorems[state.theorem_count] = TheoremInfo {
            name: Name::from_slice(tname),
            has_axiom: found_axiom,
            has_proof: proof_node.is_some(),
        };
        state.theorem_count += 1;
    }
}

fn handle_rv64_refines(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_proof_input = true;
    let mut sym_name = Name::empty();
    if let Some(sn) = list_kw_lookup(system, nodes, root, b":symbol") {
        let mut sbuf = [0u8; MAX_NAME];
        if let Some(sl) = node_text(system, nodes, sn, &mut sbuf) {
            sym_name = Name::from_slice(&sbuf[..sl]);
        }
    } else if let Ok(Some(c1)) = nodes.child(system, root, 1) {
        let mut sbuf = [0u8; MAX_NAME];
        if let Some(sl) = node_text(system, nodes, c1, &mut sbuf)
            && sl > 0
            && sbuf[0] != b':'
        {
            sym_name = Name::from_slice(&sbuf[..sl]);
        }
    }
    let mut found_axiom = false;
    scan_proof_for_axioms(
        system,
        nodes,
        root,
        file_idx,
        sym_name.slice(),
        cfg,
        state,
        &mut found_axiom,
        0,
    );
    if sym_name.len > 0 && state.refines_count < MAX_REFINES {
        state.refines[state.refines_count] = sym_name;
        state.refines_count += 1;
    }
}

fn process_input_file(
    system: &mut System,
    o: &Options,
    path: &[u8],
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) -> bool {
    if ends_with(path, b".proof.lisp") {
        state.has_proof_input = true;
    } else if ends_with(path, b".facts") {
        state.has_facts_input = true;
    }
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return false;
        }
    };
    let mut input = match Input::new(system, fd, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            report(system, &o.common, b"C006", path);
            return false;
        }
    };
    let temp = o.common.temp_dir(b".");
    let mut nodes = match Nodes::new(system, temp, PAGES) {
        Ok(n) => n,
        Err(_) => {
            input.finish();
            system.close(fd);
            return false;
        }
    };
    let mut reader = Reader::new(input, file_idx as u32, Limits::new());
    let mut file_compartment = Name::empty();

    loop {
        let more = match reader.run(system, &mut nodes) {
            Ok(v) => v,
            Err(_) => {
                nodes.finish(system);
                reader.input.finish();
                system.close(fd);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"syntax error while reading `", path, b"`"],
                );
                return false;
            }
        };
        if !more {
            break;
        }
        let root = match nodes.get(system, 0) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if root.kind != Kind::List || root.bracket != Bracket::Round || root.children == 0 {
            continue;
        }
        let head = match nodes.child(system, 0, 0) {
            Ok(Some(h)) => h,
            _ => continue,
        };
        let mut hbuf = [0u8; 64];
        let hlen = match node_sym(system, &mut nodes, head, &mut hbuf) {
            Some(l) => l,
            None => continue,
        };
        let hs = &hbuf[..hlen];
        if hs == b"ns" {
            let mut c = match nodes.get(system, head) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
            while c != NO_NODE {
                if let Some(cv) = map_lookup(system, &mut nodes, c, b":compartment") {
                    let mut cbuf = [0u8; MAX_NAME];
                    if let Some(cl) = node_text(system, &mut nodes, cv, &mut cbuf) {
                        file_compartment = Name::from_slice(&cbuf[..cl]);
                    }
                }
                c = match nodes.get(system, c) {
                    Ok(v) => v.next,
                    Err(_) => NO_NODE,
                };
            }
        } else if hs == b"defn" {
            handle_defn(
                system,
                &mut nodes,
                0,
                file_idx,
                &file_compartment,
                cfg,
                state,
            );
        } else if hs == b"extern" {
            let mut ebuf = [0u8; MAX_NAME];
            let elen = match nodes.child(system, 0, 1) {
                Ok(Some(en)) => node_sym(system, &mut nodes, en, &mut ebuf).unwrap_or(0),
                _ => 0,
            };
            let ename = &ebuf[..elen];
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            if elen > 0 && state.extern_count < MAX_EXTERNS {
                state.externs[state.extern_count] = ExternInfo {
                    name: Name::from_slice(ename),
                    compartment: file_compartment,
                    loc,
                };
                state.extern_count += 1;
            }
            let mut msg = MsgBuf::empty();
            msg.put(b"unverified FFI declaration `(extern ");
            msg.put(ename);
            msg.put(b" ...)`");
            state.emit(cfg, 4, loc, ename, msg);
        } else if hs == b"asm" || hs == b"asm-global" || hs == b"asm-text" {
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"unverified assembly form `(");
            msg.put(hs);
            msg.put(b" ...)`");
            state.emit(cfg, 4, loc, b"", msg);
        } else if hs == b"theorem" {
            handle_theorem(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"rv64-refines" || hs == b"rv64-equiv" || hs == b"asm-refines" {
            handle_rv64_refines(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"asm-fn" {
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            let sym_node = nodes.child(system, 0, 1).ok().flatten().unwrap_or(NO_NODE);
            let mut sbuf = [0u8; MAX_NAME];
            let slen = if sym_node != NO_NODE {
                node_text(system, &mut nodes, sym_node, &mut sbuf).unwrap_or(0)
            } else {
                0
            };
            let sname = &sbuf[..slen];
            if state.func_count < MAX_FUNCS {
                let mut f = FuncInfo::empty();
                f.name = Name::from_slice(sname);
                f.loc = loc;
                f.has_asm = true;
                state.funcs[state.func_count] = f;
                state.func_count += 1;
            }
            let mut msg = MsgBuf::empty();
            msg.put(b"inline assembly `(asm-fn ");
            msg.put(sname);
            msg.put(b" ...)` lacks verified `(asm-refines ...)` certificate");
            state.emit(cfg, 4, loc, sname, msg);
        } else if hs == b"facts" {
            handle_facts_form(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"verdict" {
            state.has_facts_input = true;
            if let Ok(Some(c1)) = nodes.child(system, 0, 1) {
                record_verdict_row(system, &mut nodes, c1, state);
            }
        } else if hs == b"unsafe_region" {
            state.has_facts_input = true;
            let row = nodes.child(system, 0, 1).ok().flatten().unwrap_or(NO_NODE);
            record_unsafe_region_row(system, &mut nodes, row, state);
        } else if hs == b"compilation" || hs == b"file" || hs == b"origin" || hs == b"relation" {
            state.has_facts_input = true;
            if hs == b"compilation" {
                scan_flags_in_subtree(system, &mut nodes, 0, file_idx, cfg, state, 0);
            }
        } else if hs == b"compartment" {
            handle_compartment(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"project"
            || hs == b"workspace"
            || hs == b"firmware"
            || hs == b"library"
            || hs == b"board"
            || hs == b"sdk"
        {
            handle_project_container(system, &mut nodes, 0, file_idx, cfg, state);
        }
    }

    nodes.finish(system);
    reader.input.finish();
    system.close(fd);
    true
}

fn parse_policy_rule(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    state: &mut AuditState,
) -> bool {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return false,
    };
    let mut nbuf = [0u8; MAX_NAME];
    let nlen = match node_text(system, nodes, name_node, &mut nbuf) {
        Some(l) => l,
        None => return false,
    };
    let body = match nodes.child(system, root, 2) {
        Ok(Some(v)) => v,
        _ => return false,
    };
    let bn = match nodes.get(system, body) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if bn.kind != Kind::List || bn.bracket != Bracket::Curly {
        return false;
    }

    let mut rule = CustomRule::empty();
    rule.name = Name::from_slice(&nbuf[..nlen]);

    if let Some(m) = map_lookup(system, nodes, body, b":match") {
        if let Some(v) = map_lookup(system, nodes, m, b":name") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_name = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":name-prefix") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_prefix = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":name-suffix") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_suffix = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":compartment") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_compartment = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":file-glob") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_glob = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":entry")
            && let Some(b) = node_bool(system, nodes, v)
        {
            rule.has_entry_filter = true;
            rule.entry_filter = b;
        }
        if let Some(v) = map_lookup(system, nodes, m, b":public")
            && let Some(b) = node_bool(system, nodes, v)
        {
            rule.has_public_filter = true;
            rule.public_filter = b;
        }
    }

    if let Some(req) = map_lookup(system, nodes, body, b":require") {
        if let Some(v) = map_lookup(system, nodes, req, b":pre")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_PRE;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":post")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_POST;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":total")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_TOTAL;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":proof")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_PROOF;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":rv64-refines")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_RV64;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":no-vacuous-post")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_NO_VACUOUS_POST;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":satisfiable-pre")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_SATISFIABLE_PRE;
        }
    }

    if let Some(forb) = map_lookup(system, nodes, body, b":forbid")
        && let Ok(fn_) = nodes.get(system, forb)
        && fn_.kind == Kind::List
    {
        let mut c = fn_.first;
        while c != NO_NODE {
            let mut kbuf = [0u8; 32];
            if let Some(kl) = node_sym(system, nodes, c, &mut kbuf) {
                let ks = &kbuf[..kl];
                if ks == b":unsafe" {
                    rule.forbid_bits |= FORBID_UNSAFE;
                } else if ks == b":ignore-spatial" {
                    rule.forbid_bits |= FORBID_IGNORE_SPATIAL;
                } else if ks == b":ignore-temporal" {
                    rule.forbid_bits |= FORBID_IGNORE_TEMPORAL;
                } else if ks == b":axiom" {
                    rule.forbid_bits |= FORBID_AXIOM;
                } else if ks == b":extern" {
                    rule.forbid_bits |= FORBID_EXTERN;
                } else if ks == b":asm" {
                    rule.forbid_bits |= FORBID_ASM;
                } else if ks == b":raw-ptr" {
                    rule.forbid_bits |= FORBID_RAW_PTR;
                }
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }

    if let Some(mv) = map_lookup(system, nodes, body, b":max-unsafe")
        && let Some(n) = node_int(system, nodes, mv)
        && n >= 0
    {
        rule.has_max_unsafe = true;
        rule.max_unsafe = n as u32;
    }

    if let Some(lv) = map_lookup(system, nodes, body, b":level") {
        let mut lbuf = [0u8; 32];
        if let Some(ll) = node_sym(system, nodes, lv, &mut lbuf) {
            match Level::parse(&lbuf[..ll]) {
                Some(l) => rule.level = l,
                None => return false,
            }
        } else {
            return false;
        }
    }

    if state.rule_count < MAX_RULES {
        state.rules[state.rule_count] = rule;
        state.rule_count += 1;
    }
    true
}

fn load_rules_file(system: &mut System, o: &Options, path: &[u8], state: &mut AuditState) -> i32 {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut input = match Input::new(system, fd, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let temp = o.common.temp_dir(b".");
    let mut nodes = match Nodes::new(system, temp, PAGES) {
        Ok(n) => n,
        Err(_) => {
            input.finish();
            system.close(fd);
            return 1;
        }
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    loop {
        let more = match reader.run(system, &mut nodes) {
            Ok(v) => v,
            Err(_) => {
                nodes.finish(system);
                reader.input.finish();
                system.close(fd);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"malformed policy rules file `", path, b"`"],
                );
                return 2;
            }
        };
        if !more {
            break;
        }
        let head = match nodes.child(system, 0, 0) {
            Ok(Some(h)) => h,
            _ => continue,
        };
        if node_is_sym(system, &mut nodes, head, b"policy")
            && !parse_policy_rule(system, &mut nodes, 0, state)
        {
            nodes.finish(system);
            reader.input.finish();
            system.close(fd);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"invalid `(policy ...)` rule in `", path, b"`"],
            );
            return 2;
        }
    }
    nodes.finish(system);
    reader.input.finish();
    system.close(fd);
    0
}

fn theorem_matches_func(thm: &[u8], func: &[u8]) -> bool {
    if thm == func {
        return true;
    }
    if thm.len() > func.len() && &thm[..func.len()] == func {
        let sep = thm[func.len()];
        if sep == b'.' || sep == b'-' {
            return true;
        }
    }
    false
}

fn cross_link_and_audit(cfg: &Config, state: &mut AuditState) {
    let mut fi = 0;
    while fi < state.func_count {
        if state.funcs[fi].compartment.len == 0 {
            let fpath = state.files[state.funcs[fi].loc.file_idx].slice();
            let fbase = basename(fpath);
            let mut ci = 0;
            while ci < state.comp_source_count {
                let cpath = state.comp_sources[ci].path.slice();
                if cpath == fpath || basename(cpath) == fbase {
                    state.funcs[fi].compartment = state.comp_sources[ci].compartment;
                    break;
                }
                ci += 1;
            }
        }
        fi += 1;
    }

    let mut ci = 0;
    while ci < state.call_count {
        let call = state.calls[ci];
        let mut ei = 0;
        while ei < state.extern_count {
            if state.externs[ei].name.slice() == call.callee.slice() {
                state.funcs[call.func_idx as usize].calls_extern = true;
                break;
            }
            ei += 1;
        }
        ci += 1;
    }

    fi = 0;
    while fi < state.func_count {
        let fname = state.funcs[fi].name;
        let fslice = fname.slice();

        let mut ti = 0;
        while ti < state.theorem_count {
            let thm = state.theorems[ti];
            if theorem_matches_func(thm.name.slice(), fslice) {
                if thm.has_proof {
                    state.funcs[fi].has_theorem = true;
                }
                if thm.has_axiom {
                    state.funcs[fi].has_axiom = true;
                }
            }
            ti += 1;
        }

        let mut ri = 0;
        while ri < state.refines_count {
            if state.refines[ri].slice() == fslice {
                state.funcs[fi].has_rv64_refines = true;
                break;
            }
            ri += 1;
        }

        let mut vi = 0;
        while vi < state.verdict_count {
            let v = state.verdicts[vi];
            if v.func.slice() == fslice {
                if v.passing {
                    state.funcs[fi].has_passing_verdict = true;
                }
                if v.failing {
                    state.funcs[fi].has_failing_verdict = true;
                }
            }
            vi += 1;
        }

        let mut ui = 0;
        while ui < state.unsafe_region_count {
            if state.unsafe_regions[ui].slice() == fslice {
                state.funcs[fi].facts_unsafe_count += 1;
            }
            ui += 1;
        }
        fi += 1;
    }

    fi = 0;
    while fi < state.func_count {
        let f = state.funcs[fi];
        let contracted = f.has_pre || f.has_post;
        if (state.has_proof_input || state.has_facts_input) && contracted && !f.has_proof() {
            let mut msg = MsgBuf::empty();
            msg.put(b"contracted function `");
            msg.put(f.name.slice());
            if f.has_failing_verdict {
                msg.put(b"` has a failing verification verdict");
            } else {
                msg.put(b"` has no passing theorem or verdict");
            }
            state.emit(cfg, 6, f.loc, f.name.slice(), msg);
        }
        if state.has_proof_input && contracted && f.has_theorem && !f.has_rv64_refines {
            let mut msg = MsgBuf::empty();
            msg.put(b"proved function `");
            msg.put(f.name.slice());
            msg.put(b"` lacks matching `rv64-refines` theorem");
            state.emit(cfg, 7, f.loc, f.name.slice(), msg);
        }
        fi += 1;
    }

    if state.has_unsafe_budget && (state.unsafe_region_count as u64) > state.unsafe_budget {
        let mut msg = MsgBuf::empty();
        msg.put(b"found ");
        msg.put_u64(state.unsafe_region_count as u64);
        msg.put(b" unsafe_region facts, exceeding `:unsafe-regions` budget of ");
        msg.put_u64(state.unsafe_budget);
        state.emit(cfg, 10, state.budget_loc, b"", msg);
    }

    // PRV-008: Suppress P005 inline-assembly warnings for routines covered by a verified
    // `(asm-refines :symbol NAME ...)` certificate while keeping unrefined `(asm ...)` flagged!
    let mut keep_n = 0usize;
    let mut fk = 0usize;
    while fk < state.finding_count {
        let f = state.findings[fk];
        let mut verified_asm = false;
        if f.code_idx == 4 && f.function.len > 0 {
            let mut ri = 0;
            while ri < state.refines_count {
                if state.refines[ri].slice() == f.function.slice() {
                    verified_asm = true;
                    break;
                }
                ri += 1;
            }
        }
        if !verified_asm {
            state.findings[keep_n] = f;
            keep_n += 1;
        }
        fk += 1;
    }
    state.finding_count = keep_n;

    evaluate_custom_rules(cfg, state);
}

fn rule_matches_func(rule: &CustomRule, f: &FuncInfo, path: &[u8]) -> bool {
    let fname = f.name.slice();
    if rule.match_name.len > 0 && fname != rule.match_name.slice() {
        return false;
    }
    if rule.match_prefix.len > 0 && !starts_with(fname, rule.match_prefix.slice()) {
        return false;
    }
    if rule.match_suffix.len > 0 && !ends_with(fname, rule.match_suffix.slice()) {
        return false;
    }
    if rule.match_compartment.len > 0 && f.compartment.slice() != rule.match_compartment.slice() {
        return false;
    }
    if rule.has_entry_filter && f.is_entry != rule.entry_filter {
        return false;
    }
    if rule.has_public_filter && f.is_public != rule.public_filter {
        return false;
    }
    if rule.match_glob.len > 0 && !file_glob_match(rule.match_glob.slice(), path) {
        return false;
    }
    true
}

fn rule_matches_extern(rule: &CustomRule, e: &ExternInfo, path: &[u8]) -> bool {
    if rule.has_entry_filter && rule.entry_filter {
        return false;
    }
    let ename = e.name.slice();
    if rule.match_name.len > 0 && ename != rule.match_name.slice() {
        return false;
    }
    if rule.match_prefix.len > 0 && !starts_with(ename, rule.match_prefix.slice()) {
        return false;
    }
    if rule.match_suffix.len > 0 && !ends_with(ename, rule.match_suffix.slice()) {
        return false;
    }
    if rule.match_compartment.len > 0 && e.compartment.slice() != rule.match_compartment.slice() {
        return false;
    }
    if rule.match_glob.len > 0 && !file_glob_match(rule.match_glob.slice(), path) {
        return false;
    }
    true
}

fn emit_policy_violation(
    state: &mut AuditState,
    level: Level,
    loc: Loc,
    rule_name: &[u8],
    func_name: &[u8],
    reason: &[u8],
) {
    let mut msg = MsgBuf::empty();
    msg.put(b"policy `");
    msg.put(rule_name);
    msg.put(b"`: `");
    msg.put(func_name);
    msg.put(b"` ");
    msg.put(reason);
    state.emit_with_level(11, level, loc, func_name, msg);
}

fn evaluate_custom_rules(cfg: &Config, state: &mut AuditState) {
    let mut ri = 0;
    while ri < state.rule_count {
        let rule = state.rules[ri];
        let level = cfg.rule_level(rule.level);
        if level == Level::Off {
            ri += 1;
            continue;
        }
        let rname = rule.name;
        let mut fi = 0;
        while fi < state.func_count {
            let f = state.funcs[fi];
            let fpath = state.files[f.loc.file_idx];
            if !rule_matches_func(&rule, &f, fpath.slice()) {
                fi += 1;
                continue;
            }
            let fn_s = f.name.slice();
            if (rule.require_bits & REQ_PRE) != 0 && !f.has_pre {
                emit_policy_violation(state, level, f.loc, rname.slice(), fn_s, b"missing `:pre`");
            }
            if (rule.require_bits & REQ_POST) != 0 && !f.has_post {
                emit_policy_violation(state, level, f.loc, rname.slice(), fn_s, b"missing `:post`");
            }
            if (rule.require_bits & REQ_TOTAL) != 0 && !f.has_total {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing `:total true`",
                );
            }
            if (rule.require_bits & REQ_PROOF) != 0 && !f.has_proof() {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing passing proof",
                );
            }
            if (rule.require_bits & REQ_RV64) != 0 && !f.has_rv64_refines {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing `rv64-refines` theorem",
                );
            }
            if (rule.require_bits & REQ_NO_VACUOUS_POST) != 0 && f.vacuous_post {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"has vacuous `:post`",
                );
            }
            if (rule.require_bits & REQ_SATISFIABLE_PRE) != 0 && f.contradictory_pre {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"has unsatisfiable `:pre`",
                );
            }
            let total_unsafe = if f.unsafe_count > f.facts_unsafe_count {
                f.unsafe_count
            } else {
                f.facts_unsafe_count
            };
            if (rule.forbid_bits & FORBID_UNSAFE) != 0 && total_unsafe > 0 {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:unsafe`",
                );
            }
            if (rule.forbid_bits & FORBID_IGNORE_SPATIAL) != 0 && f.ignore_spatial {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:ignore-spatial`",
                );
            }
            if (rule.forbid_bits & FORBID_IGNORE_TEMPORAL) != 0 && f.ignore_temporal {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:ignore-temporal`",
                );
            }
            if (rule.forbid_bits & FORBID_AXIOM) != 0
                && (f.has_axiom || state.project_has_allow_axioms)
            {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:axiom`",
                );
            }
            if (rule.forbid_bits & FORBID_EXTERN) != 0 && f.calls_extern {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:extern`",
                );
            }
            if (rule.forbid_bits & FORBID_ASM) != 0 && f.has_asm {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:asm`",
                );
            }
            if (rule.forbid_bits & FORBID_RAW_PTR) != 0 && f.has_raw_ptr {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:raw-ptr`",
                );
            }
            if rule.has_max_unsafe && total_unsafe > rule.max_unsafe {
                let mut msg = MsgBuf::empty();
                msg.put(b"policy `");
                msg.put(rname.slice());
                msg.put(b"`: `");
                msg.put(fn_s);
                msg.put(b"` has ");
                msg.put_u64(total_unsafe as u64);
                msg.put(b" unsafe regions (max ");
                msg.put_u64(rule.max_unsafe as u64);
                msg.put(b")");
                state.emit_with_level(11, level, f.loc, fn_s, msg);
            }
            fi += 1;
        }

        if (rule.forbid_bits & FORBID_EXTERN) != 0 {
            let mut ei = 0;
            while ei < state.extern_count {
                let e = state.externs[ei];
                let epath = state.files[e.loc.file_idx];
                if rule_matches_extern(&rule, &e, epath.slice()) {
                    emit_policy_violation(
                        state,
                        level,
                        e.loc,
                        rname.slice(),
                        e.name.slice(),
                        b"declares forbidden `:extern`",
                    );
                }
                ei += 1;
            }
        }
        ri += 1;
    }
}

fn read_source_line(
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

fn write_escaped_string(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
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

fn write_fact_line(system: &mut System, fd: File, state: &AuditState, f: &Finding) -> bool {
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

fn write_summary(system: &mut System, colored: bool, funcs: usize, errors: u64, warnings: u64) {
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

fn manifest_facts_path(manifest: &[u8], out: &mut [u8; MAX_PATH]) -> usize {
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

fn manifest_key_hash(unit: u64, node: u64) -> u64 {
    cap_common::window::hash_index::mix64(unit.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ node)
}

fn manifest_node_text(system: &mut System, nodes: &mut Nodes, id: u32, out: &mut [u8]) -> usize {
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

fn manifest_node_u64(system: &mut System, nodes: &mut Nodes, id: u32) -> u64 {
    match nodes.get(system, id) {
        Ok(n) if n.kind == Kind::Integer && !n.negative => n.value as u64,
        _ => 0,
    }
}

fn audit_manifest(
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
                        } else if rel == b"enforced_by" {
                            if let (Ok(Some(u_id)), Ok(Some(n_id)), Ok(Some(e_id))) = (
                                nodes.child(system, row_id, 0),
                                nodes.child(system, row_id, 1),
                                nodes.child(system, row_id, 4),
                            ) {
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
                    } else if rel == b"unsafe_region" {
                        if let (
                            Ok(Some(u_id)),
                            Ok(Some(n_id)),
                            Ok(Some(fn_id)),
                            Ok(Some(ign_id)),
                        ) = (
                            nodes.child(system, row_id, 0),
                            nodes.child(system, row_id, 1),
                            nodes.child(system, row_id, 2),
                            nodes.child(system, row_id, 3),
                        ) {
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

pub fn run(system: &mut System, o: &Options) -> i32 {
    if o.inputs.count() == 0 && o.manifest_length == 0 {
        report(system, &o.common, b"C002", b"no input files");
        return 2;
    }
    if o.inputs.count() > MAX_FILES {
        report(system, &o.common, b"C002", b"too many input files");
        return 2;
    }
    if o.policy_rules.count() > MAX_RULE_FILES {
        report(
            system,
            &o.common,
            b"C002",
            b"too many --rules files (maximum 8)",
        );
        return 2;
    }
    let cfg = match Config::from_options(o) {
        Ok(c) => c,
        Err(idx) => {
            if idx >= 1000 {
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[
                        b"--deny ",
                        o.policy_deny.get(idx - 1000),
                        b": expected policy code P001..P012",
                    ],
                );
            } else {
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[
                        b"--allow ",
                        o.policy_allow.get(idx),
                        b": expected policy code P001..P012",
                    ],
                );
            }
            return 2;
        }
    };

    let mut state = AuditState::new();

    let mut r = 0;
    while r < o.policy_rules.count() {
        let rc = load_rules_file(system, o, o.policy_rules.get(r), &mut state);
        if rc != 0 {
            return rc;
        }
        r += 1;
    }

    let mut i = 0;
    while i < o.inputs.count() {
        let path = o.inputs.get(i);
        state.files[state.file_count] = PathBuf::from_slice(path);
        let file_idx = state.file_count;
        state.file_count += 1;
        if !process_input_file(system, o, path, file_idx, &cfg, &mut state) {
            return 1;
        }
        i += 1;
    }

    if o.manifest_length > 0 && !audit_manifest(system, o, &cfg, &mut state) {
        return 1;
    }

    cross_link_and_audit(&cfg, &mut state);

    let mut breport = crate::boundaries::BoundaryReport::new();
    crate::boundaries::audit_boundaries(system, o, &mut breport);
    let mut bi = 0;
    while bi < breport.count {
        let bf = breport.findings[bi];
        let loc = Loc {
            file_idx: bf.file_idx,
            pos: bf.pos,
            length: 1,
        };
        let mut msg = MsgBuf::empty();
        msg.put(bf.msg_slice());
        state.emit(&cfg, bf.code_idx as usize, loc, bf.subject_slice(), msg);
        bi += 1;
    }

    let temp = o.common.temp_dir(b".");
    let codes = match Codes::new(system, temp) {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let mut reporter = Reporter::new(system, File::ERROR, o.common.format, o.common.color);

    let facts_fd = if o.facts_length > 0 {
        match system.open(o.facts(), Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                report(system, &o.common, b"C006", o.facts());
                return 1;
            }
        }
    } else {
        None
    };

    let mut line_buf = [0u8; MAX_LINE];
    let mut fi = 0;
    while fi < state.finding_count {
        let f = state.findings[fi];
        let fpath = state.files[f.loc.file_idx].slice();
        let code = CODES[f.code_idx as usize];
        let span = Span::new(f.loc.file_idx as u32, f.loc.pos, f.loc.length);
        if let Some(mut d) = Diagnostic::new(&codes, f.level.severity(), code, fpath, span) {
            d.detail(f.message.slice());
            let ln = read_source_line(system, fpath, f.loc.pos.offset, &mut line_buf);
            reporter.report(system, &d, &line_buf[..ln]);
        }
        if let Some(fd) = facts_fd
            && !write_fact_line(system, fd, &state, &f)
        {
            system.close(fd);
            report(system, &o.common, b"C006", o.facts());
            return 1;
        }
        fi += 1;
    }

    if let Some(fd) = facts_fd {
        system.close(fd);
    }

    if o.common.format == Format::Human
        && !(o.common.quiet && reporter.errors == 0 && reporter.warnings == 0)
    {
        write_summary(
            system,
            reporter.colored,
            state.func_count,
            reporter.errors,
            reporter.warnings,
        );
    }

    if reporter.errors > 0 { 1 } else { 0 }
}
