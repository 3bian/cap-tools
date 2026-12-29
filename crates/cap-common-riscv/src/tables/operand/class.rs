// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::starts;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Integer,
    Float,
    Vector,
    Capability,
    Special,
    Csr,
    Immediate,
}

impl Class {
    pub fn of(name: &[u8]) -> Class {
        if name == b"scr" {
            return Class::Special;
        }
        if name == b"csr" {
            return Class::Csr;
        }
        let bare = if name.len() > 2 && name[0] == b'c' && name[1] == b'_' {
            &name[2..]
        } else {
            name
        };
        let bare = if bare.len() > 2 && bare[0] == b'p' && bare[1] == b'_' {
            &bare[2..]
        } else {
            bare
        };
        if starts(bare, b"cd") || starts(bare, b"cs1") || starts(bare, b"cs2") {
            return Class::Capability;
        }
        if starts(bare, b"rd")
            || starts(bare, b"rs1")
            || starts(bare, b"rs2")
            || starts(bare, b"rs3")
            || bare == b"rt"
            || bare == b"sreg1"
            || bare == b"sreg2"
        {
            return Class::Integer;
        }
        if starts(bare, b"fd")
            || starts(bare, b"fs1")
            || starts(bare, b"fs2")
            || starts(bare, b"fs3")
        {
            return Class::Float;
        }
        if bare == b"vd" || starts(bare, b"vs1") || starts(bare, b"vs2") || starts(bare, b"vs3") {
            return Class::Vector;
        }
        Class::Immediate
    }

    pub fn register(self) -> bool {
        self != Class::Immediate && self != Class::Csr
    }
}
