// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Assemble,
    Compartment,
    Convert,
    Firmware,
    Generate,
    Lower,
    OffsetsAssemble,
    OffsetsConvert,
    OffsetsExtract,
    OffsetsLower,
    Optimize,
    PostAssemble,
    SourceOptimize,
}

impl Stage {
    pub const ALL: [Stage; 13] = [
        Stage::Generate,
        Stage::OffsetsConvert,
        Stage::OffsetsLower,
        Stage::OffsetsAssemble,
        Stage::OffsetsExtract,
        Stage::Convert,
        Stage::SourceOptimize,
        Stage::Lower,
        Stage::Optimize,
        Stage::Assemble,
        Stage::Compartment,
        Stage::PostAssemble,
        Stage::Firmware,
    ];

    pub(super) fn from_u8(v: u8) -> Stage {
        match v {
            0 => Stage::Generate,
            1 => Stage::OffsetsConvert,
            2 => Stage::OffsetsLower,
            3 => Stage::OffsetsAssemble,
            4 => Stage::OffsetsExtract,
            5 => Stage::Convert,
            6 => Stage::SourceOptimize,
            7 => Stage::Lower,
            8 => Stage::Optimize,
            9 => Stage::Assemble,
            10 => Stage::Compartment,
            11 => Stage::PostAssemble,
            _ => Stage::Firmware,
        }
    }

    pub(super) fn to_u8(self) -> u8 {
        match self {
            Stage::Generate => 0,
            Stage::OffsetsConvert => 1,
            Stage::OffsetsLower => 2,
            Stage::OffsetsAssemble => 3,
            Stage::OffsetsExtract => 4,
            Stage::Convert => 5,
            Stage::SourceOptimize => 6,
            Stage::Lower => 7,
            Stage::Optimize => 8,
            Stage::Assemble => 9,
            Stage::Compartment => 10,
            Stage::PostAssemble => 11,
            Stage::Firmware => 12,
        }
    }
}
