// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::Name;
use crate::text::Text;

use super::FootprintRole;
use super::MAX_STUB_PARAMS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CandidateStub {
    pub function: Name,
    pub params: [Name; MAX_STUB_PARAMS],
    pub roles: [FootprintRole; MAX_STUB_PARAMS],
    pub param_count: usize,
    /// Always false: bi-abductive candidate stubs are NEVER auto-trusted as `:proven`.
    pub auto_trusted: bool,
}

impl CandidateStub {
    /// Emit a reviewable CAP LISP candidate contract stub tagged `:assurance :bug-finding`.
    pub fn emit_stub(&self, out: &mut Text) {
        out.put(b"(declare ");
        out.put(self.function.get());
        out.put(b" {:assurance :bug-finding");
        let mut any_frees = false;
        let mut any_reads = false;
        let mut any_writes = false;
        let mut any_retains = false;
        let mut i = 0;
        while i < self.param_count {
            match self.roles[i] {
                FootprintRole::Consumer => any_frees = true,
                FootprintRole::BorrowerRead => any_reads = true,
                FootprintRole::BorrowerWrite => any_writes = true,
                FootprintRole::Retainer => any_retains = true,
                _ => {}
            }
            i += 1;
        }
        if any_frees {
            out.put(b", :frees [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::Consumer {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_reads {
            out.put(b", :reads [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::BorrowerRead {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_writes {
            out.put(b", :writes [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::BorrowerWrite {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_retains {
            out.put(b", :retains :some");
        } else {
            out.put(b", :retains :none");
        }
        out.put(b"} [");
        let mut k = 0;
        while k < self.param_count {
            if k > 0 {
                out.put(b", ");
            }
            out.put(self.params[k].get());
            out.put(b" (ptr u8)");
            k += 1;
        }
        out.put(b"] unit)");
    }

    pub fn empty() -> CandidateStub {
        CandidateStub {
            function: Name::new(),
            params: [Name::new(); MAX_STUB_PARAMS],
            roles: [FootprintRole::Unused; MAX_STUB_PARAMS],
            param_count: 0,
            auto_trusted: false,
        }
    }
}
