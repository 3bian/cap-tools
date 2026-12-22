// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::fix::Fix;
use cap_common::report::place::Place;

use crate::place::Insert;
use crate::reason::{Reason, Wrong};
use crate::safety::{EnforcedBy, Safety};
use crate::text::{Name, Text};
use crate::verdict::Verdict;
use cap_common::text::words;

pub const LINE: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub safety: Safety,
    pub verdict: Verdict,
    pub reason: Option<Reason>,
    pub wrong: Option<Wrong>,
    pub enforced_by: EnforcedBy,
    pub span: Span,
    pub subject: Name,
    pub detail: [u8; LINE],
    pub detail_length: usize,
    pub action: [u8; LINE],
    pub action_length: usize,
    pub fix: Fix,
}

impl Finding {
    pub fn unproven(safety: Safety, reason: Reason, span: Span, subject: Name) -> Finding {
        Finding::new(safety, Verdict::Unproven, Some(reason), span, subject)
    }

    pub fn violation(safety: Safety, wrong: Wrong, span: Span, subject: Name) -> Finding {
        let mut f = Finding::new(safety, Verdict::Violation, None, span, subject);
        f.wrong = Some(wrong);
        f
    }

    fn new(
        safety: Safety,
        verdict: Verdict,
        reason: Option<Reason>,
        span: Span,
        subject: Name,
    ) -> Finding {
        Finding {
            safety,
            verdict,
            reason,
            wrong: None,
            enforced_by: EnforcedBy::None,
            span,
            subject,
            detail: [0; LINE],
            detail_length: 0,
            action: [0; LINE],
            action_length: 0,
            fix: Fix::new(),
        }
    }

    pub fn with_enforced_by(mut self, enforced_by: EnforcedBy) -> Finding {
        self.enforced_by = enforced_by;
        self
    }

    pub fn detail(&mut self, text: &[u8]) {
        self.detail_length = words::copy(&mut self.detail, text);
    }

    pub fn detail_text(&self) -> &[u8] {
        &self.detail[..self.detail_length]
    }

    pub fn action_text(&self) -> &[u8] {
        &self.action[..self.action_length]
    }

    pub fn fix(&mut self, action: &[u8], fix: Fix) {
        self.action_length = words::copy(&mut self.action, action);
        self.fix = fix;
    }

    pub fn same(&self, other: &Finding) -> bool {
        self.safety == other.safety
            && self.verdict == other.verdict
            && self.reason == other.reason
            && self.wrong == other.wrong
            && self.subject == other.subject
            && (self.verdict != Verdict::Violation || self.span == other.span)
    }
}

fn at(position: Position, length: u64) -> Place {
    Place::Span(Span::new(0, position, length))
}

pub fn add_entry(insert: &Insert, entry: &[u8]) -> Fix {
    let mut text = Text::new();
    insert.text(entry, &mut text);
    let mut fix = Fix::new();
    fix.add_attribute(at(insert.position, 0), text.get());
    fix
}

pub fn replace(span: Span, text: &[u8]) -> Fix {
    let mut fix = Fix::new();
    fix.replace(Place::Span(span), text);
    fix
}

pub fn wrap(span: Span, end: Position, before: &[u8], after: &[u8]) -> Fix {
    let mut fix = Fix::new();
    fix.insert(at(span.start, 0), before);
    fix.insert(at(end, 0), after);
    fix
}

pub fn add_form(position: Position, form: &[u8]) -> Fix {
    let mut fix = Fix::new();
    fix.add_contract(at(position, 0), form);
    fix
}
