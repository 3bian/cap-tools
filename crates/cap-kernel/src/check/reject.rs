// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Syntax,
    UnknownRule,
    BadIndex,
    BadGoal,
    BadWeight,
    Overflow,
    NotContradiction,
    NotLinear,
    ConstEvalFailed,
    DepthExceeded,
    CapacityExceeded,
    AxiomDisallowed,
    Rv64Failed,
}

impl Reject {
    pub fn message(self) -> &'static [u8] {
        match self {
            Reject::Syntax => b"malformed proof certificate",
            Reject::UnknownRule => b"unknown proof rule",
            Reject::BadIndex => b"hypothesis index out of range",
            Reject::BadGoal => b"proof rule does not match goal",
            Reject::BadWeight => b"negative or invalid Farkas weight",
            Reject::Overflow => b"integer overflow while checking proof",
            Reject::NotContradiction => b"Farkas combination is not a contradiction",
            Reject::NotLinear => b"non-linear term in Farkas certificate",
            Reject::ConstEvalFailed => b"constant evaluation did not reduce to true",
            Reject::DepthExceeded => b"proof nesting exceeds kernel limit",
            Reject::CapacityExceeded => b"expression or hypothesis table full",
            Reject::AxiomDisallowed => b"axiom step rejected (axioms not enabled)",
            Reject::Rv64Failed => b"RV64I machine code does not refine specification",
        }
    }
}
