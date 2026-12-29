// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmitLispStage {
    All,
    AsmOpt,
    Lowered,
    Opt,
    Source,
}

impl EmitLispStage {
    pub fn parse(v: &[u8]) -> Option<EmitLispStage> {
        match v {
            b"source" => Some(EmitLispStage::Source),
            b"opt" => Some(EmitLispStage::Opt),
            b"lowered" => Some(EmitLispStage::Lowered),
            b"asm-opt" => Some(EmitLispStage::AsmOpt),
            b"all" => Some(EmitLispStage::All),
            _ => None,
        }
    }
}
