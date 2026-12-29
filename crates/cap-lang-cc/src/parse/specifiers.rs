// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Specifiers {
    pub start: u64,
    pub type_start: u64,
    pub end: u64,
    pub typedef: bool,
    pub static_: bool,
    pub any: bool,
    pub written: bool,
    pub anonymous: bool,
    pub ms_anonymous: bool,
    pub void: u8,
    pub char: u8,
    pub short: u8,
    pub int: u8,
    pub long: u8,
    pub float: u8,
    pub double: u8,
    pub signed: u8,
    pub unsigned: u8,
    pub bool: u8,
    pub complex: u8,
    pub imaginary: u8,
    pub int128: u8,
    pub intcap: u8,
    pub auto_type: u8,
    pub constant: bool,
    pub volatile: bool,
    pub restrict: bool,
    pub sealed_cap: bool,
    pub atomic: bool,
}

impl Specifiers {
    pub(crate) fn has_type(&self) -> bool {
        self.written
            || self.void
                + self.char
                + self.short
                + self.int
                + self.long
                + self.float
                + self.double
                + self.signed
                + self.unsigned
                + self.bool
                + self.complex
                + self.imaginary
                + self.int128
                + self.intcap
                + self.auto_type
                > 0
    }

    pub(crate) fn name(&self) -> Option<&'static [u8]> {
        let bases = self.void
            + self.char
            + self.int128
            + self.intcap
            + self.float
            + self.double
            + self.bool
            + self.auto_type
            + self.written as u8;
        if bases > 1
            || self.int > 1
            || self.short > 1
            || self.signed + self.unsigned > 1
            || self.long > 2
            || (self.complex > 0 && self.imaginary > 0)
        {
            return None;
        }
        let integer = self.void + self.float + self.double + self.bool + self.auto_type == 0;
        if (self.signed + self.unsigned + self.short > 0 || self.long > 0 && self.double == 0)
            && !integer
        {
            return None;
        }
        if self.short > 0 && (self.long > 0 || self.char > 0 || self.int128 > 0) {
            return None;
        }
        if self.char > 0 && (self.long > 0 || self.int > 0) {
            return None;
        }
        if self.int128 + self.intcap > 0 && (self.long > 0 || self.int > 0 || self.short > 0) {
            return None;
        }
        let u = self.unsigned > 0;
        Some(if self.void > 0 {
            b"void"
        } else if self.bool > 0 {
            b"_Bool"
        } else if self.auto_type > 0 {
            b"__auto_type"
        } else if self.float > 0 {
            b"float"
        } else if self.double > 0 {
            if self.long > 1 {
                return None;
            }
            if self.long == 1 {
                b"long-double"
            } else {
                b"double"
            }
        } else if self.char > 0 {
            if u {
                b"unsigned-char"
            } else if self.signed > 0 {
                b"signed-char"
            } else {
                b"char"
            }
        } else if self.int128 > 0 {
            if u { b"unsigned-__int128" } else { b"__int128" }
        } else if self.intcap > 0 {
            if u { b"unsigned-__intcap" } else { b"__intcap" }
        } else if self.short > 0 {
            if u { b"unsigned-short" } else { b"short" }
        } else if self.long == 2 {
            if u {
                b"unsigned-long-long"
            } else {
                b"long-long"
            }
        } else if self.long == 1 {
            if u { b"unsigned-long" } else { b"long" }
        } else if u {
            b"unsigned"
        } else if self.complex > 0 || self.imaginary > 0 {
            b"double"
        } else {
            b"int"
        })
    }

    pub(crate) fn new(start: u64) -> Specifiers {
        Specifiers {
            start,
            type_start: start,
            end: start,
            typedef: false,
            static_: false,
            any: false,
            written: false,
            anonymous: false,
            ms_anonymous: false,
            void: 0,
            char: 0,
            short: 0,
            int: 0,
            long: 0,
            float: 0,
            double: 0,
            signed: 0,
            unsigned: 0,
            bool: 0,
            complex: 0,
            imaginary: 0,
            int128: 0,
            intcap: 0,
            auto_type: 0,
            constant: false,
            volatile: false,
            restrict: false,
            sealed_cap: false,
            atomic: false,
        }
    }
}
