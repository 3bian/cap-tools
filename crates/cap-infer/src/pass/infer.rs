// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::writer::Writer;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::concurrency::ConcurrencyAnalysis;
use crate::concurrency::ConcurrencyIssueKind;
use crate::crown::CrownAnalysis;
use crate::crown::CrownVerdict;
use crate::crown::DEFAULT_CROWN_STEPS;
use crate::error::Error;
use crate::error::lisp;
use crate::error::window;
use crate::finding::Finding;
use crate::function::FINDINGS;
use crate::function::Function;
use crate::gate::Gate;
use crate::gate::Region;
use crate::leasing::Leasing;
use crate::module::Module;
use crate::octagon::DEFAULT_OCTAGON_STEPS;
use crate::octagon::OctVerdict;
use crate::octagon::OctagonSpatial;
use crate::options::Options;
use crate::purecap_port::PurecapPort;
use crate::raii::Raii;
use crate::reason::Reason;
use crate::reason::Wrong;
use crate::report::Report;
use crate::retrofit::NllIssueKind;
use crate::retrofit::NllLeasePass;
use crate::retrofit::WildnessPass;
use crate::safety::Safety;
use crate::settle::Settle;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::integer;
use crate::source::is_map;
use crate::source::next;
use crate::text::Text;
use crate::verdict::Verdict;

use super::CONTRACT_KEYS;
use super::INITIAL_FIXES;
use super::INITIAL_LOCS;
use super::LOC_FILE;
use super::Outcome;
use super::PAGES;
use super::Wrap;
use super::close;
use super::copy;
use super::copy_in;
use super::put;
use super::statement;
use super::write_concurrency_fact;
use super::write_facts;
use super::write_wildness_facts;

pub struct Infer {
    pub module: Module,
    pub function: Function,
    pub gate: Gate,
    pub raii: Raii,
    pub(super) codes: Codes,
    pub(super) fixes: Option<Arena>,
    pub(super) loc_file: [u8; LOC_FILE],
    pub(super) loc_file_length: usize,
    pub(super) loc_line: u32,
    pub(super) loc_column: u32,
    pub(super) locs: Option<Arena>,
    pub leasing: Leasing,
    pub(super) scanning: bool,
    pub writer: Option<Writer>,
    pub report: Report,
    pub settle: Settle,
    pub concurrency: ConcurrencyAnalysis,
}

impl Infer {
    pub fn analyse(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        self.function.run(system, nodes, &mut self.module)?;
        self.raii
            .analyse_function(system, nodes, &mut self.module, &mut self.function)?;
        // Two-tier Octagon DBM fallback (`INF-013`): when Polyhedra hit DIMS=10 and left
        // spatial MissingBound findings, consult the 64-dim Octagon DBM tier.
        if self.function.dim_count >= crate::relations::DIMS {
            let mut has_missing = false;
            let mut fi = 0;
            while fi < self.function.finding_count {
                let f = self.function.findings[fi];
                if f.safety == Safety::Spatial
                    && f.verdict == Verdict::Unproven
                    && f.reason == Some(Reason::MissingBound)
                {
                    has_missing = true;
                    break;
                }
                fi += 1;
            }
            if has_missing {
                let oct = OctagonSpatial::analyse_function(system, nodes, DEFAULT_OCTAGON_STEPS)?;
                let mut write_idx = 0usize;
                let mut read_idx = 0usize;
                while read_idx < self.function.finding_count {
                    let mut f = self.function.findings[read_idx];
                    read_idx += 1;
                    if f.safety == Safety::Spatial
                        && f.verdict == Verdict::Unproven
                        && f.reason == Some(Reason::MissingBound)
                        && let Some(ov) = oct.lookup_verdict(f.span)
                    {
                        if ov == OctVerdict::Proven {
                            continue;
                        }
                        if ov == OctVerdict::OutOfBounds {
                            f = Finding::violation(
                                Safety::Spatial,
                                Wrong::OutOfBounds,
                                f.span,
                                f.subject,
                            );
                            f.detail(b"index is outside bounds (proven by Octagon DBM)");
                        }
                    }
                    self.function.findings[write_idx] = f;
                    write_idx += 1;
                }
                self.function.finding_count = write_idx;
            }
        }
        // NLL last-use lease shortening & origin-inferred view diagnostics (`INF-009`).
        let nll = NllLeasePass::analyse_function(system, nodes)?;
        let mut ni = 0;
        while ni < nll.issue_count {
            let iss = nll.issues[ni];
            ni += 1;
            let mut f = match iss.kind {
                NllIssueKind::LocalViewEscape => Finding::violation(
                    Safety::Temporal,
                    Wrong::UsedAfterFree,
                    iss.span,
                    iss.origin_local,
                ),
                NllIssueKind::MutationWhileLeased | NllIssueKind::OriginCeilingMismatch => {
                    Finding::unproven(
                        Safety::Temporal,
                        Reason::EscapingAlias,
                        iss.span,
                        iss.origin_local,
                    )
                }
            };
            let mut msg = Text::new();
            match iss.kind {
                NllIssueKind::LocalViewEscape => {
                    msg.put(b"returned view escapes originating local binding `");
                    msg.put(iss.origin_local.get());
                    msg.put(b"`");
                }
                NllIssueKind::MutationWhileLeased => {
                    msg.put(b"mutation while lease `");
                    msg.put(iss.holder.get());
                    msg.put(b"` is still live on `");
                    msg.put(iss.origin_local.get());
                    msg.put(b"`");
                }
                NllIssueKind::OriginCeilingMismatch => {
                    msg.put(b"returned view origin `");
                    msg.put(iss.origin_local.get());
                    msg.put(b"` exceeds declared :from origin ceiling");
                }
            }
            f.detail(msg.get());
            if self.function.finding_count < FINDINGS {
                self.function.findings[self.function.finding_count] = f;
                self.function.finding_count += 1;
            }
        }
        // CROWN cyclic ownership guard (`INF-010`): reject cyclic ownership cleanly.
        let crown = CrownAnalysis::analyse_function(system, nodes, DEFAULT_CROWN_STEPS)?;
        if crown.verdict == CrownVerdict::Cyclic && self.function.finding_count < FINDINGS {
            let mut f = Finding::unproven(
                Safety::Raii,
                Reason::EscapingOwner,
                self.function.start,
                crown.cycle_var,
            );
            let mut msg = Text::new();
            msg.put(b"cyclic pointer ownership involving `");
            msg.put(crown.cycle_var.get());
            msg.put(b"`: use shared or weak handle");
            f.detail(msg.get());
            self.function.findings[self.function.finding_count] = f;
            self.function.finding_count += 1;
        }
        let name = self.function.name;
        if let Some((index, mut c)) = self.module.contracts.find(system, &name)?
            && c.defined
            && !c.explicit
        {
            self.function.signature(&mut c);
            self.module.contracts.set(system, index, &c)?;
        }
        let mut proven = true;
        let mut k = 0;
        while k < self.function.finding_count {
            if self.function.findings[k].verdict != Verdict::Proven {
                proven = false;
            }
            k += 1;
        }
        Ok(proven)
    }

    pub(super) fn annotation(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<(u64, Text)>, Error> {
        let declare = match head(system, nodes, 0)? {
            Some(h) if h.is(b"defn") => false,
            Some(h) if h.is(b"declare") => true,
            _ => return Ok(None),
        };
        let name_node = child(system, nodes, 0, 1)?;
        let name = match crate::source::symbol(system, nodes, name_node)? {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut c = match self.module.contracts.find(system, &name)? {
            Some((_, c)) => c,
            None => return Ok(None),
        };
        if !c.defined || c.explicit || c.fills == 0 || !c.emittable() {
            return Ok(None);
        }
        let mut at = next(system, nodes, name_node)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, at)? {
            map = at;
            at = next(system, nodes, at)?;
            let mut k = 0;
            while k < CONTRACT_KEYS.len() {
                if crate::source::lookup(system, nodes, map, CONTRACT_KEYS[k])? != NO_NODE {
                    return Ok(None);
                }
                k += 1;
            }
        }
        if declare {
            let mut p = get(system, nodes, at)?.first;
            let mut i = 0;
            while p != NO_NODE && i < c.count {
                if let Some(n) = crate::source::symbol(system, nodes, p)? {
                    c.params[i] = n;
                }
                i += 1;
                p = next(system, nodes, p)?;
                if p != NO_NODE {
                    p = next(system, nodes, p)?;
                }
                if p != NO_NODE && is_map(system, nodes, p)? {
                    p = next(system, nodes, p)?;
                }
            }
            if i < c.count {
                return Ok(None);
            }
        }
        let mut keys = Text::new();
        c.write_keys(&mut keys);
        let keys = &keys.get()[2..];
        let origin = nodes.origin;
        let mut t = Text::new();
        if map != NO_NODE {
            let m = get(system, nodes, map)?;
            if m.first != NO_NODE {
                t.put(b", ");
            }
            t.put(keys);
            return Ok(Some((m.start.offset + m.length - 1 - origin, t)));
        }
        let n = get(system, nodes, name_node)?;
        t.put(b" {");
        t.put(keys);
        t.put(b"}");
        Ok(Some((n.start.offset + n.length - origin, t)))
    }

    pub(super) fn find_locs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if depth > 256 || head(system, nodes, index)?.is_none() {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, index)?
            && h.is(b"loc")
        {
            self.push_loc(index);
            return Ok(());
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            self.find_locs(system, nodes, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.module.finish(system);
        self.leasing.finish();
        self.settle.finish();
        self.raii.finish();
        if let Some(a) = &mut self.fixes {
            a.free();
        }
        self.fixes = None;
        if let Some(a) = &mut self.locs {
            a.free();
        }
        self.locs = None;
    }

    pub(super) fn first_fix(&mut self, fix: &cap_common::report::fix::Fix) -> Result<bool, Error> {
        if fix.count == 0 {
            return Ok(false);
        }
        let key = crate::gate::fix_key(fix);
        let a = match &mut self.fixes {
            Some(a) => a,
            None => return Ok(true),
        };
        let n = a.length();
        let mut b = [0u8; 8];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && Field::get64(&b, 0) == key {
                return Ok(false);
            }
            i += 1;
        }
        Field::put64(&mut b, 0, key);
        let _ = a.push(&b);
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn form(
        &mut self,
        system: &mut System,
        options: &Options,
        input: &[u8],
        nodes: &mut Nodes,
        out: &mut Option<Output>,
        facts: &mut Option<Writer>,
        reporter: &mut Reporter,
        report: bool,
    ) -> Result<(), Error> {
        if !report {
            self.module.declare(system, nodes)?;
            self.settle.note(system, nodes)?;
            self.raii.note_top_form(system, nodes)?;
            self.concurrency.note_top_form(system, nodes)?;
        }
        let is_defun = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if options.map_locations
            && let Some(h) = head(system, nodes, 0)?
            && h.is(b"loc")
        {
            self.top_loc(system, nodes, 0)?;
        }
        if !is_defun {
            if !report {
                self.leasing.note_record(system, nodes)?;
            }
            let length = nodes.source.length();
            if let Some(o) = out {
                let insert = if report {
                    self.annotation(system, nodes)?
                } else {
                    None
                };
                self.leasing.edits_for(system, nodes)?;
                if report {
                    self.module
                        .capability_edits(system, nodes, &mut self.leasing.edits)?;
                    self.raii
                        .record_edits(system, nodes, &mut self.leasing.edits)?;
                    self.leasing.edits.sort();
                }
                copy_in(system, nodes, o, 0, length, &insert, &self.leasing.edits)?;
            }
            return Ok(());
        }
        let proven = self.analyse(system, nodes)?;
        let name = self.function.name;
        if !report {
            let initializes = self.function.initializes;
            let unread = self.function.unread;
            self.leasing
                .note_function(system, nodes, proven, initializes, unread)?;
            return Ok(());
        }
        let count = self.function.finding_count;
        if options.map_locations {
            if let Some(a) = &mut self.locs {
                a.clear();
            }
            self.find_locs(system, nodes, 0, 0)?;
        }
        let defer_warnings = options.defer_cross_tu_warnings && !options.strict_safety;
        let mut i = 0;
        while i < count {
            let mut f = self.function.findings[i];
            f.enforced_by = self.gate.enforcement.of(f.safety);
            let deferred = defer_warnings
                && f.verdict == Verdict::Unproven
                && f.reason != Some(Reason::AllocatorMismatch);
            if !deferred {
                let with_fix = self.first_fix(&f.fix)?;
                let mut file = [0u8; LOC_FILE];
                let mut file_length = if input.len() > LOC_FILE {
                    LOC_FILE
                } else {
                    input.len()
                };
                file[..file_length].copy_from_slice(&input[..file_length]);
                if options.map_locations {
                    file_length = self.place(system, nodes, &mut f.span, &mut file)?;
                }
                self.report
                    .push_finding(&file[..file_length], name.get(), &f);
                if let Some(d) = self
                    .gate
                    .run(&self.codes, &f, &file[..file_length], with_fix)
                {
                    reporter.report(system, &d, b"");
                }
            }
            i += 1;
        }
        if !defer_warnings {
            let mut b = 0;
            while b < self.function.checked_count {
                let mut f = self.function.checked[b];
                f.enforced_by = self.gate.enforcement.of(f.safety);
                b += 1;
                if options.checks.of(f.safety).is_checked() {
                    continue;
                }
                let with_fix = self.first_fix(&f.fix)?;
                let mut file = [0u8; LOC_FILE];
                let mut file_length = input.len().min(LOC_FILE);
                file[..file_length].copy_from_slice(&input[..file_length]);
                if options.map_locations {
                    file_length = self.place(system, nodes, &mut f.span, &mut file)?;
                }
                if let Some(d) = self.gate.diagnostic(
                    &self.codes,
                    &f,
                    &file[..file_length],
                    with_fix,
                    match f.safety {
                        Safety::Spatial => b"W020",
                        Safety::Temporal => b"W022",
                        Safety::Raii => b"W030",
                    },
                    Severity::Warning,
                ) {
                    reporter.report(system, &d, b"");
                }
            }
        }
        if !defer_warnings && self.settle.cycled(system, nodes)? {
            let mut span = crate::source::span(system, nodes, 0)?;
            let mut file = [0u8; LOC_FILE];
            let mut file_length = input.len().min(LOC_FILE);
            file[..file_length].copy_from_slice(&input[..file_length]);
            if options.map_locations
                && let Some(first_loc) = self.loc_at(0)
            {
                span.start = get(system, nodes, first_loc)?.start;
                file_length = self.place(system, nodes, &mut span, &mut file)?;
            }
            if let Some(mut d) = Diagnostic::new(
                &self.codes,
                Severity::Warning,
                b"W019",
                &file[..file_length],
                span,
            ) {
                d.detail(b"a cycle of calls: its signature was worked out without its callee's");
                reporter.report(system, &d, b"");
            }
        }
        let id = get(system, nodes, 0)?.id;
        let checked = self.function.checked_count;
        let region = self.gate.region(
            name,
            id,
            &self.function.findings[..count],
            &self.function.checked[..checked],
        );
        if let Some(w) = facts {
            write_facts(
                system,
                w,
                options.unit,
                options.node_base,
                &region,
                &self.gate.enforcement,
            )?;
            let wild = WildnessPass::analyse_function(system, nodes)?;
            if let Some((root_name, impact, _)) = wild.top_unlock_root_named() {
                write_wildness_facts(
                    system,
                    w,
                    options.unit,
                    options.node_base + id,
                    &name,
                    &wild,
                    &root_name,
                    impact as u64,
                )?;
            }
            let fn_short = name.short_hashed();
            let mut ci = 0;
            while ci < self.concurrency.issue_count {
                let iss = self.concurrency.issues[ci];
                if iss.function == fn_short {
                    write_concurrency_fact(
                        system,
                        w,
                        options.unit,
                        options.node_base + id,
                        &name,
                        &iss,
                    )?;
                }
                ci += 1;
            }
        }
        // Emit CLI diagnostics for any concurrency/ISR/unwind-bypass issues targeting this function.
        if !defer_warnings {
            let fn_short = name.short_hashed();
            let mut ci = 0;
            while ci < self.concurrency.issue_count {
                let iss = self.concurrency.issues[ci];
                if iss.function == fn_short {
                    let mut f = match iss.kind {
                        ConcurrencyIssueKind::UnwindBypass => Finding::unproven(
                            Safety::Raii,
                            Reason::LongjmpBypass,
                            iss.span,
                            iss.subject.name(),
                        ),
                        _ => Finding::unproven(
                            Safety::Temporal,
                            Reason::EscapingAlias,
                            iss.span,
                            iss.subject.name(),
                        ),
                    };
                    let mut msg = Text::new();
                    msg.put(iss.kind.name());
                    msg.put(b": `");
                    msg.put(iss.subject.get());
                    msg.put(b"` conflicts with `");
                    msg.put(iss.other.get());
                    msg.put(b"`");
                    f.detail(msg.get());
                    let mut file = [0u8; LOC_FILE];
                    let file_length = input.len().min(LOC_FILE);
                    file[..file_length].copy_from_slice(&input[..file_length]);
                    if let Some(d) = self.gate.run(&self.codes, &f, &file[..file_length], false) {
                        reporter.report(system, &d, b"");
                    }
                }
                ci += 1;
            }
        }
        if let Some(o) = out {
            let insert = self.annotation(system, nodes)?;
            self.leasing.edits_for(system, nodes)?;
            let has_violations = region.temporal == Verdict::Violation
                || region.spatial == Verdict::Violation
                || region.raii == Verdict::Violation;
            if !options.ignore.raii && !options.map_locations {
                self.raii
                    .function_edits(system, nodes, &mut self.leasing.edits, has_violations)?;
            }
            self.write(system, nodes, o, &region, &insert)?;
        }
        Ok(())
    }

    pub(super) fn loc_at(&self, index: usize) -> Option<u32> {
        let a = &self.locs?;
        let mut b = [0u8; 4];
        if a.get(index, &mut b) {
            Some(Field::get32(&b, 0))
        } else {
            None
        }
    }

    pub(super) fn loc_count(&self) -> usize {
        match &self.locs {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn new(system: &mut System, options: &Options) -> Result<Infer, Error> {
        let directory = options.directory.get();
        let mut module = Module::new(system, directory, options.pointer_bytes)?;
        module.types.address_bytes = options.address_bytes;
        let codes = match Codes::new(system, directory) {
            Ok(c) => c,
            Err(e) => return Err(lisp(e)),
        };
        let mut function = Function::new(options.pointer_bytes);
        function.address_bytes = options.address_bytes;
        function.checks = options.checks;
        function.lenient_step = options.ignore.spatial && options.map_locations;
        let mut gate = Gate::new(options.ignore);
        gate.strict_safety = options.strict_safety;
        gate.checks = options.checks;
        gate.enforcement = options.effective_enforcement();
        Ok(Infer {
            module,
            function,
            gate,
            raii: Raii::new(),
            codes,
            fixes: Arena::new(8, INITIAL_FIXES),
            loc_file: [0; LOC_FILE],
            loc_file_length: 0,
            loc_line: 0,
            loc_column: 0,
            locs: Arena::new(4, INITIAL_LOCS),
            leasing: Leasing::new(),
            scanning: false,
            writer: None,
            report: Report::new(),
            settle: Settle::new(),
            concurrency: ConcurrencyAnalysis::new(),
        })
    }

    pub(super) fn passes(
        &mut self,
        system: &mut System,
        options: &Options,
        input: &[u8],
        output: File,
        reporter: &mut Reporter,
    ) -> Result<u64, Error> {
        if let Some(a) = &mut self.fixes {
            a.clear();
        }
        self.settle.clear();
        self.raii.clear_module();
        self.concurrency.clear();
        let directory = options.directory;
        let mut i = 0;
        while i < options.contract_count {
            self.module.contracts.read(
                system,
                options.contracts[i].get(),
                &mut self.module.types,
                directory.get(),
            )?;
            i += 1;
        }
        self.read(system, options, input, output, reporter, false)?;
        self.leasing.settle_passed();
        self.scanning = true;
        let scanned = self.read(system, options, input, output, reporter, false);
        self.scanning = false;
        scanned?;
        self.leasing.settle_passed();
        self.read(system, options, input, output, reporter, true)?;
        let mut count = 0;
        if !options.emit_signatures.is_empty() {
            self.leasing
                .signatures(system, &mut self.module.contracts)?;
            let file = match system.open(options.emit_signatures.get(), Access::Write) {
                Ok(f) => f,
                Err(_) => return Err(Error::Open),
            };
            let r = self.module.contracts.write(system, file);
            system.close(file);
            count = r?;
        }
        Ok(count)
    }

    pub(super) fn place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        span: &mut Span,
        file: &mut [u8; LOC_FILE],
    ) -> Result<usize, Error> {
        let at = span.start.offset;
        let mut best = NO_NODE;
        let count = self.loc_count();
        let mut i = 0;
        while i < count {
            if let Some(loc_idx) = self.loc_at(i) {
                let n = get(system, nodes, loc_idx)?;
                if n.start.offset <= at {
                    best = loc_idx;
                }
            }
            i += 1;
        }
        let saved = (
            self.loc_file,
            self.loc_file_length,
            self.loc_line,
            self.loc_column,
        );
        if best != NO_NODE {
            self.top_loc(system, nodes, best)?;
        }
        let k = self.loc_file_length;
        let mut length = 0;
        if k > 0 {
            file[..k].copy_from_slice(&self.loc_file[..k]);
            length = k;
            let mut p = cap_common::lisp::position::Position::new();
            p.line = self.loc_line;
            p.column = self.loc_column;
            p.offset = 0;
            *span = Span::new(0, p, 0);
        }
        self.loc_file = saved.0;
        self.loc_file_length = saved.1;
        self.loc_line = saved.2;
        self.loc_column = saved.3;
        Ok(length)
    }

    pub(super) fn push_loc(&mut self, index: u32) {
        if let Some(a) = &mut self.locs {
            let mut b = [0u8; 4];
            Field::put32(&mut b, 0, index);
            let _ = a.push(&b);
        }
    }

    pub(super) fn read(
        &mut self,
        system: &mut System,
        options: &Options,
        input: &[u8],
        output: File,
        reporter: &mut Reporter,
        report: bool,
    ) -> Result<(), Error> {
        let file = match options.source {
            Some(f) => {
                if system.seek(f, 0).is_err() {
                    return Err(Error::Open);
                }
                f
            }
            None => match system.open(input, Access::Read) {
                Ok(f) => f,
                Err(_) => return Err(Error::Open),
            },
        };
        let directory = options.directory;
        let window_input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => {
                close(system, options, file);
                return Err(window(e));
            }
        };
        let mut reader = Reader::new(window_input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, directory.get(), PAGES) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                close(system, options, file);
                return Err(lisp(e));
            }
        };
        let mut out = if report && !options.report_only {
            match Output::new(system, output, PAGES) {
                Ok(o) => Some(o),
                Err(e) => {
                    nodes.finish(system);
                    reader.input.finish();
                    close(system, options, file);
                    return Err(window(e));
                }
            }
        } else {
            None
        };
        let given = report && self.writer.is_some();
        let mut facts = if report { self.writer.take() } else { None };
        let mut facts_file = None;
        if report && !given && !options.facts.is_empty() {
            match system.open(options.facts.get(), Access::Write) {
                Ok(f) => {
                    facts_file = Some(f);
                    match Output::new(system, f, 2) {
                        Ok(o) => match Writer::new(system, directory.get(), o) {
                            Ok(w) => facts = Some(w),
                            Err(e) => {
                                system.close(f);
                                return Err(Error::Facts(e));
                            }
                        },
                        Err(e) => return Err(window(e)),
                    }
                }
                Err(_) => return Err(Error::Open),
            }
        }
        let mut result = Ok(());
        loop {
            match reader.run(system, &mut nodes) {
                Ok(true) => {}
                Ok(false) => {
                    let length = nodes.source.length();
                    if let Some(o) = &mut out
                        && let Err(e) = copy(system, &mut nodes, o, 0, length)
                    {
                        result = Err(e);
                    }
                    break;
                }
                Err(e) => {
                    result = Err(lisp(e));
                    break;
                }
            }
            result = if self.scanning {
                self.leasing.scan_form(system, &mut nodes)
            } else {
                if report && (options.report.is_active() || !options.facts.is_empty()) {
                    PurecapPort::new(options.pointer_bytes).scan_form(
                        system,
                        &mut nodes,
                        input,
                        0,
                        &mut self.report,
                    );
                }
                self.form(
                    system, options, input, &mut nodes, &mut out, &mut facts, reporter, report,
                )
            };
            if result.is_err() {
                break;
            }
        }
        if !report && !self.scanning && result.is_ok() {
            self.concurrency.finalize();
            result = self.settle_all(system, &mut reader, &mut nodes);
        }
        if let Some(o) = &mut out
            && let Err(e) = o.finish(system)
            && result.is_ok()
        {
            result = Err(window(e));
        }
        if report
            && result.is_ok()
            && let Some(w) = &mut facts
        {
            self.report.write_facts(system, w, options.unit);
        }
        if given {
            self.writer = facts;
        } else if let Some(w) = &mut facts
            && let Err(e) = w.finish(system)
            && result.is_ok()
        {
            result = Err(Error::Facts(e));
        }
        if let Some(f) = facts_file {
            system.close(f);
        }
        nodes.finish(system);
        reader.input.finish();
        close(system, options, file);
        result
    }

    pub fn run(
        &mut self,
        system: &mut System,
        options: &Options,
        input: &[u8],
        output: File,
        report: File,
    ) -> Outcome {
        let mut reporter = Reporter::new(system, report, options.format, options.color);
        let mut outcome = Outcome {
            status: 0,
            counts: self.gate.counts,
            signatures: 0,
        };
        let r = self.passes(system, options, input, output, &mut reporter);
        match r {
            Ok(n) => {
                outcome.signatures = n;
                if options.report.is_active() {
                    let sink = if options.report_only {
                        output
                    } else {
                        File::OUTPUT
                    };
                    self.report
                        .render(system, sink, options.report, options.format, options.color);
                }
            }
            Err(e) => {
                let span = Span::new(0, cap_common::lisp::position::Position::new(), 0);
                if let Some(mut d) =
                    Diagnostic::new(&self.codes, Severity::Error, e.code(), input, span)
                {
                    d.detail(e.detail());
                    reporter.report(system, &d, b"");
                }
            }
        }
        outcome.status = reporter.status();
        outcome.counts = self.gate.counts;
        outcome
    }

    pub(super) fn top_loc(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Error> {
        let f = child(system, nodes, index, 1)?;
        let n = get(system, nodes, f)?;
        if n.text_length as usize <= LOC_FILE {
            let mut b = [0u8; LOC_FILE];
            match nodes.text(system, &n, &mut b) {
                Ok(k) => {
                    self.loc_file[..k].copy_from_slice(&b[..k]);
                    self.loc_file_length = k;
                }
                Err(e) => return Err(lisp(e)),
            }
        }
        let l = child(system, nodes, index, 2)?;
        self.loc_line = integer(system, nodes, l)?.unwrap_or(0) as u32;
        let c = child(system, nodes, index, 3)?;
        self.loc_column = integer(system, nodes, c)?.unwrap_or(0) as u32;
        Ok(())
    }

    pub(super) fn wrap_finding(&self, i: usize) -> (Finding, Verdict) {
        if i < self.function.finding_count {
            let f = self.function.findings[i];
            (f, f.verdict)
        } else {
            let f = self.function.checked[i - self.function.finding_count];
            (f, Verdict::checked(self.gate.checks.of(f.safety)))
        }
    }

    pub(super) fn write(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        region: &Region,
        insert: &Option<(u64, Text)>,
    ) -> Result<(), Error> {
        let total = nodes.source.length();
        if !region.wrap_temporal && !region.wrap_spatial {
            return copy_in(system, nodes, out, 0, total, insert, &self.leasing.edits);
        }
        let name = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let result = next(system, nodes, at)?;
        let first = next(system, nodes, result)?;
        if first == NO_NODE {
            return copy_in(system, nodes, out, 0, total, insert, &self.leasing.edits);
        }
        let mut wraps = [Wrap {
            node: NO_NODE,
            start: 0,
            stop: 0,
            temporal: false,
            spatial: false,
            finding: 0,
        }; FINDINGS];
        let mut count = 0;
        let origin = nodes.origin;
        let mut i = 0;
        while i < self.function.finding_count + self.function.checked_count {
            let (f, verdict) = self.wrap_finding(i);
            let wrapped = match f.safety {
                Safety::Temporal => region.wrap_temporal,
                Safety::Spatial => region.wrap_spatial,
                Safety::Raii => false,
            };
            if wrapped && verdict == Verdict::Unproven {
                let node = statement(system, nodes, first, &f.span)?;
                let n = get(system, nodes, node)?;
                let start = n.start.offset - origin;
                let stop = n.start.offset + n.length - origin;
                let mut k = 0;
                let mut merged = false;
                while k < count {
                    let w = &mut wraps[k];
                    if start >= w.start && stop <= w.stop {
                        merged = true;
                    } else if start <= w.start && stop >= w.stop {
                        w.node = node;
                        w.start = start;
                        w.stop = stop;
                        merged = true;
                    }
                    if merged {
                        if f.safety == Safety::Temporal {
                            w.temporal = true;
                        } else if f.safety == Safety::Spatial {
                            w.spatial = true;
                        }
                        break;
                    }
                    k += 1;
                }
                if !merged && count < FINDINGS {
                    wraps[count] = Wrap {
                        node,
                        start,
                        stop,
                        temporal: f.safety == Safety::Temporal,
                        spatial: f.safety == Safety::Spatial,
                        finding: i,
                    };
                    count += 1;
                }
            }
            i += 1;
        }
        let mut a = 0;
        while a < count {
            let mut b = 0;
            while b < count {
                if a != b
                    && wraps[b].node != NO_NODE
                    && wraps[a].node != NO_NODE
                    && wraps[a].start >= wraps[b].start
                    && wraps[a].stop <= wraps[b].stop
                {
                    wraps[b].temporal |= wraps[a].temporal;
                    wraps[b].spatial |= wraps[a].spatial;
                    wraps[a].node = NO_NODE;
                }
                b += 1;
            }
            a += 1;
        }
        let mut a = 1;
        while a < count {
            let mut b = a;
            while b > 0 && wraps[b - 1].start > wraps[b].start {
                wraps.swap(b - 1, b);
                b -= 1;
            }
            a += 1;
        }
        let mut from = 0;
        let mut k = 0;
        while k < count {
            let w = wraps[k];
            k += 1;
            if w.node == NO_NODE {
                continue;
            }
            copy_in(
                system,
                nodes,
                out,
                from,
                w.start,
                insert,
                &self.leasing.edits,
            )?;
            let mut t = Text::new();
            t.put(b"(unsafe {:ignore ");
            if w.temporal && w.spatial {
                t.put(b"[:spatial :temporal]");
            } else if w.temporal {
                t.put(b":temporal");
            } else {
                t.put(b":spatial");
            }
            t.put(b", :safety ");
            let mut why = Text::new();
            let explicit_ignore = (w.temporal && self.gate.ignore.temporal)
                || (w.spatial && self.gate.ignore.spatial);
            if explicit_ignore {
                why.put(b"imported with ");
                if w.temporal {
                    why.put(b"--ignore-temporal");
                    if w.spatial {
                        why.put(b" and ");
                    }
                }
                if w.spatial {
                    why.put(b"--ignore-spatial");
                }
            } else {
                why.put(b"unproven safety");
            }
            why.put(b": ");
            why.put(self.wrap_finding(w.finding).0.detail_text());
            t.string(why.get());
            t.put(b"} ");
            put(system, out, t.get())?;
            copy_in(
                system,
                nodes,
                out,
                w.start,
                w.stop,
                insert,
                &self.leasing.edits,
            )?;
            put(system, out, b")")?;
            from = w.stop;
        }
        copy_in(system, nodes, out, from, total, insert, &self.leasing.edits)
    }
}
