// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::severity::Severity;

use crate::finding::Finding;
use crate::ignore::Ignore;
use crate::reason::Reason;
use crate::safety::{Checks, EnforcedBy, Enforcement, Safety};
use crate::text::{Name, Text};
use crate::verdict::Verdict;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub name: Name,
    pub node: u64,
    pub temporal: Verdict,
    pub spatial: Verdict,
    pub raii: Verdict,
    pub temporal_reason: Option<Reason>,
    pub spatial_reason: Option<Reason>,
    pub raii_reason: Option<Reason>,
    pub wrap_temporal: bool,
    pub wrap_spatial: bool,
    pub wrap_raii: bool,
}

impl Region {
    fn take(&mut self, f: &Finding, v: Verdict) {
        let (verdict, reason) = match f.safety {
            Safety::Temporal => (&mut self.temporal, &mut self.temporal_reason),
            Safety::Spatial => (&mut self.spatial, &mut self.spatial_reason),
            Safety::Raii => (&mut self.raii, &mut self.raii_reason),
        };
        *verdict = verdict.worst(v);
        if reason.is_none() && v == Verdict::Unproven {
            *reason = f.reason;
        }
    }

    pub fn verdict(&self, safety: Safety) -> Verdict {
        match safety {
            Safety::Temporal => self.temporal,
            Safety::Spatial => self.spatial,
            Safety::Raii => self.raii,
        }
    }

    pub fn reason(&self, safety: Safety) -> Option<Reason> {
        match safety {
            Safety::Temporal => self.temporal_reason,
            Safety::Spatial => self.spatial_reason,
            Safety::Raii => self.raii_reason,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub functions: u64,
    pub proven: u64,
    pub capability: u64,
    pub soft_capability: u64,
    pub temporal_unproven: u64,
    pub spatial_unproven: u64,
    pub raii_unproven: u64,
    pub violations: u64,
}

pub struct Gate {
    pub ignore: Ignore,
    pub strict_safety: bool,
    pub counts: Counts,
    pub checks: Checks,
    pub enforcement: Enforcement,
}

pub fn raii_warning_code(reason: Option<Reason>) -> &'static [u8] {
    match reason {
        Some(Reason::ConditionalLeak) => b"W030",
        Some(Reason::EscapingOwner) => b"W031",
        Some(Reason::AllocatorMismatch) => b"W032",
        Some(Reason::LongjmpBypass) => b"W033",
        Some(Reason::UnknownDestructor) => b"W034",
        _ => b"W030",
    }
}

impl Gate {
    pub fn new(ignore: Ignore) -> Gate {
        Gate {
            ignore,
            strict_safety: false,
            counts: Counts {
                functions: 0,
                proven: 0,
                capability: 0,
                soft_capability: 0,
                temporal_unproven: 0,
                spatial_unproven: 0,
                raii_unproven: 0,
                violations: 0,
            },
            checks: Checks::none(),
            enforcement: Enforcement::none(),
        }
    }

    pub fn strict(ignore: Ignore) -> Gate {
        let mut g = Gate::new(ignore);
        g.strict_safety = true;
        g
    }

    pub fn code(&self, f: &Finding) -> (&'static [u8], Severity) {
        let ignored = self.ignore.ignores(f.safety);
        match (f.safety, f.verdict) {
            (Safety::Temporal, Verdict::Violation) => (b"X001", Severity::Error),
            (Safety::Spatial, Verdict::Violation) => (b"X002", Severity::Error),
            (Safety::Raii, Verdict::Violation) => (b"X001", Severity::Error),
            (Safety::Temporal, _) => {
                if self.strict_safety {
                    (
                        b"X003",
                        if ignored {
                            Severity::Warning
                        } else {
                            Severity::Error
                        },
                    )
                } else {
                    (b"W035", Severity::Warning)
                }
            }
            (Safety::Spatial, _) => {
                if self.strict_safety {
                    (
                        b"X004",
                        if ignored {
                            Severity::Warning
                        } else {
                            Severity::Error
                        },
                    )
                } else {
                    (b"W036", Severity::Warning)
                }
            }
            (Safety::Raii, _) => {
                if self.strict_safety && !ignored {
                    (b"X003", Severity::Error)
                } else {
                    (raii_warning_code(f.reason), Severity::Warning)
                }
            }
        }
    }

    pub fn enforced_by(&self, f: &Finding) -> EnforcedBy {
        if f.enforced_by != EnforcedBy::None {
            f.enforced_by
        } else {
            self.enforcement.of(f.safety)
        }
    }

    pub fn run(
        &self,
        codes: &Codes,
        f: &Finding,
        file: &[u8],
        with_fix: bool,
    ) -> Option<Diagnostic> {
        let (code, severity) = self.code(f);
        self.diagnostic(codes, f, file, with_fix, code, severity)
    }

    pub fn diagnostic(
        &self,
        codes: &Codes,
        f: &Finding,
        file: &[u8],
        with_fix: bool,
        code: &[u8],
        severity: Severity,
    ) -> Option<Diagnostic> {
        let mut d = Diagnostic::new(codes, severity, code, file, f.span)?;
        d.detail(f.detail_text());
        let mut data = Text::new();
        data.put(b":kind :");
        data.put(f.safety.name());
        if let Some(r) = f.reason {
            data.put(b", :reason [:");
            data.put(r.name());
            data.put(b" ");
            data.string(f.subject.get());
            data.put(b"]");
        }
        if let Some(w) = f.wrong {
            data.put(b", :reason [:");
            data.put(w.name());
            data.put(b" ");
            data.string(f.subject.get());
            data.put(b"]");
        }
        if f.verdict != Verdict::Violation {
            data.put(b", :enforced-by :");
            data.put(self.enforced_by(f).name());
        }
        if f.action_length > 0 {
            data.put(b", :action ");
            data.put(f.action_text());
        }
        d.data(data.get());
        if with_fix && f.fix.count > 0 {
            d.fix(f.fix);
        }
        Some(d)
    }

    pub fn region(
        &mut self,
        name: Name,
        node: u64,
        findings: &[Finding],
        checked: &[Finding],
    ) -> Region {
        let mut r = Region {
            name,
            node,
            temporal: Verdict::Proven,
            spatial: Verdict::Proven,
            raii: Verdict::Proven,
            temporal_reason: None,
            spatial_reason: None,
            raii_reason: None,
            wrap_temporal: false,
            wrap_spatial: false,
            wrap_raii: false,
        };
        let mut i = 0;
        while i < findings.len() {
            r.take(&findings[i], findings[i].verdict);
            i += 1;
        }
        i = 0;
        while i < checked.len() {
            r.take(
                &checked[i],
                Verdict::checked(self.checks.of(checked[i].safety)),
            );
            i += 1;
        }
        if r.temporal != Verdict::Unproven {
            r.temporal_reason = None;
        }
        if r.spatial != Verdict::Unproven {
            r.spatial_reason = None;
        }
        if r.raii != Verdict::Unproven {
            r.raii_reason = None;
        }
        let violation = r.temporal == Verdict::Violation
            || r.spatial == Verdict::Violation
            || r.raii == Verdict::Violation;
        let strict_temporal_err =
            self.strict_safety && !self.ignore.temporal && r.temporal == Verdict::Unproven;
        let strict_spatial_err =
            self.strict_safety && !self.ignore.spatial && r.spatial == Verdict::Unproven;
        let strict_raii_err =
            self.strict_safety && !self.ignore.raii && r.raii == Verdict::Unproven;
        let any_error = violation || strict_temporal_err || strict_spatial_err || strict_raii_err;
        r.wrap_temporal = !any_error
            && r.temporal == Verdict::Unproven
            && (!self.strict_safety || self.ignore.temporal);
        r.wrap_spatial = !any_error
            && r.spatial == Verdict::Unproven
            && (!self.strict_safety || self.ignore.spatial);
        r.wrap_raii =
            !any_error && r.raii == Verdict::Unproven && (!self.strict_safety || self.ignore.raii);
        self.counts.functions += 1;
        let worst = r.temporal.worst(r.spatial).worst(r.raii);
        if worst == Verdict::Proven {
            self.counts.proven += 1;
        }
        if worst == Verdict::Capability {
            self.counts.capability += 1;
        }
        if worst == Verdict::SoftCapability {
            self.counts.soft_capability += 1;
        }
        if r.temporal == Verdict::Unproven {
            self.counts.temporal_unproven += 1;
        }
        if r.spatial == Verdict::Unproven {
            self.counts.spatial_unproven += 1;
        }
        if r.raii == Verdict::Unproven {
            self.counts.raii_unproven += 1;
        }
        if worst == Verdict::Violation {
            self.counts.violations += 1;
        }
        r
    }

    pub fn summary(&self, out: &mut Text) {
        let c = self.counts;
        out.put(b"(summary {:functions ");
        out.number(c.functions as i64);
        out.put(b", :proven ");
        out.number(c.proven as i64);
        if c.capability > 0 {
            out.put(b", :capability ");
            out.number(c.capability as i64);
        }
        if c.soft_capability > 0 {
            out.put(b", :soft-capability ");
            out.number(c.soft_capability as i64);
        }
        out.put(b", :temporal-unproven ");
        out.number(c.temporal_unproven as i64);
        out.put(b", :spatial-unproven ");
        out.number(c.spatial_unproven as i64);
        if c.raii_unproven > 0 {
            out.put(b", :raii-unproven ");
            out.number(c.raii_unproven as i64);
        }
        out.put(b", :violations ");
        out.number(c.violations as i64);
        out.put(b"})\n");
    }
}

pub fn fix_key(fix: &cap_common::report::fix::Fix) -> u64 {
    use cap_common::report::edit::Edit;
    use cap_common::report::place::Place;
    let mut h = cap_common::text::hash::Hash::new();
    let mut i = 0;
    while i < fix.count {
        let (tag, place, start, length) = match fix.edits[i] {
            Edit::Delete(p) => (0u8, p, 0u32, 0u32),
            Edit::Insert(p, s, l) => (1u8, p, s, l),
            Edit::Replace(p, s, l) => (2u8, p, s, l),
        };
        h.add(&[tag]);
        match place {
            Place::Node(n) => h.add(&n.to_le_bytes()),
            Place::Span(s) => {
                h.add(&s.start.offset.to_le_bytes());
                h.add(&s.length.to_le_bytes());
            }
        }
        h.add(&fix.text[start as usize..(start + length) as usize]);
        h.add(b"\n");
        i += 1;
    }
    h.finish()
}
