// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const TABLE: &[u8] = include_bytes!("../../../tables/infer/reasons.lisp");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    UnknownFunction,
    UnknownAllocator,
    IntegerCast,
    MissingBound,
    HandBuiltContainer,
    EscapingAlias,
    Assembly,
    ConditionalLeak,
    EscapingOwner,
    AllocatorMismatch,
    LongjmpBypass,
    UnknownDestructor,
}

pub const REASONS: [Reason; 12] = [
    Reason::UnknownFunction,
    Reason::UnknownAllocator,
    Reason::IntegerCast,
    Reason::MissingBound,
    Reason::HandBuiltContainer,
    Reason::EscapingAlias,
    Reason::Assembly,
    Reason::ConditionalLeak,
    Reason::EscapingOwner,
    Reason::AllocatorMismatch,
    Reason::LongjmpBypass,
    Reason::UnknownDestructor,
];

impl Reason {
    pub fn name(self) -> &'static [u8] {
        match self {
            Reason::UnknownFunction => b"unknown-function",
            Reason::UnknownAllocator => b"unknown-allocator",
            Reason::IntegerCast => b"integer-cast",
            Reason::MissingBound => b"missing-bound",
            Reason::HandBuiltContainer => b"hand-built-container",
            Reason::EscapingAlias => b"escaping-alias",
            Reason::Assembly => b"assembly",
            Reason::ConditionalLeak => b"conditional-leak",
            Reason::EscapingOwner => b"escaping-owner",
            Reason::AllocatorMismatch => b"allocator-mismatch",
            Reason::LongjmpBypass => b"longjmp-bypass",
            Reason::UnknownDestructor => b"unknown-destructor",
        }
    }

    pub fn find(name: &[u8]) -> Option<Reason> {
        let mut i = 0;
        while i < REASONS.len() {
            if REASONS[i].name() == name {
                return Some(REASONS[i]);
            }
            i += 1;
        }
        None
    }

    pub fn code(self) -> u8 {
        match self {
            Reason::UnknownFunction => 1,
            Reason::UnknownAllocator => 2,
            Reason::IntegerCast => 3,
            Reason::MissingBound => 4,
            Reason::HandBuiltContainer => 5,
            Reason::EscapingAlias => 6,
            Reason::Assembly => 7,
            Reason::ConditionalLeak => 8,
            Reason::EscapingOwner => 9,
            Reason::AllocatorMismatch => 10,
            Reason::LongjmpBypass => 11,
            Reason::UnknownDestructor => 12,
        }
    }

    pub fn from_code(code: u8) -> Option<Reason> {
        if code == 0 || code as usize > REASONS.len() {
            return None;
        }
        Some(REASONS[code as usize - 1])
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    UsedAfterFree,
    FreedTwice,
    FreedLocal,
    OutOfBounds,
    PastEnd,
}

impl Wrong {
    pub fn name(self) -> &'static [u8] {
        match self {
            Wrong::UsedAfterFree => b"used-after-free",
            Wrong::FreedTwice => b"freed-twice",
            Wrong::FreedLocal => b"freed-local",
            Wrong::OutOfBounds => b"out-of-bounds",
            Wrong::PastEnd => b"past-end",
        }
    }
}
