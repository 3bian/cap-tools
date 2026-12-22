// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Register {
    Zero,
    Ra,
    Sp,
    T0,
    T1,
    T2,
    S0,
    A0,
    A1,
    A2,
    A3,
    A4,
    A5,
    A6,
    A7,
}

impl Register {
    pub fn name(self) -> &'static [u8] {
        match self {
            Register::Zero => b"zero",
            Register::Ra => b"ra",
            Register::Sp => b"sp",
            Register::T0 => b"t0",
            Register::T1 => b"t1",
            Register::T2 => b"t2",
            Register::S0 => b"s0",
            Register::A0 => b"a0",
            Register::A1 => b"a1",
            Register::A2 => b"a2",
            Register::A3 => b"a3",
            Register::A4 => b"a4",
            Register::A5 => b"a5",
            Register::A6 => b"a6",
            Register::A7 => b"a7",
        }
    }

    pub fn argument(k: usize) -> Register {
        match k {
            0 => Register::A0,
            1 => Register::A1,
            2 => Register::A2,
            3 => Register::A3,
            4 => Register::A4,
            5 => Register::A5,
            6 => Register::A6,
            _ => Register::A7,
        }
    }

    pub fn source(k: usize) -> Option<Register> {
        match k {
            0 => Some(Register::T1),
            1 => Some(Register::T2),
            2 => Some(Register::A4),
            _ => None,
        }
    }

    pub const RESULT: Register = Register::A5;
    pub const FAR: Register = Register::A3;
    pub const SPARE: Register = Register::T1;
}
