// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::CALLEES;
use super::Callee;
use super::IMPORTS;
use super::STACKED;
use super::SYMBOL;
use super::super::asm::COMPARTMENT_NAME;

pub struct Compartments {
    pub(super) callees: [Callee; CALLEES],
    pub(super) callee_count: usize,
    pub(super) imports: [[u8; SYMBOL]; IMPORTS],
    pub(super) import_lengths: [usize; IMPORTS],
    pub(super) import_count: usize,
    pub(super) unit: [u8; COMPARTMENT_NAME],
    pub(super) unit_length: usize,
    pub(super) stacked: [[u8; SYMBOL]; STACKED],
    pub(super) stacked_lengths: [usize; STACKED],
    pub(super) stacked_kinds: [u8; STACKED],
    pub(super) stacked_count: usize,
    pub(super) overflow: bool,
}

impl Compartments {
    pub fn new() -> Compartments {
        Compartments {
            callees: [Callee::new(); CALLEES],
            callee_count: 0,
            imports: [[0; SYMBOL]; IMPORTS],
            import_lengths: [0; IMPORTS],
            import_count: 0,
            unit: [0; COMPARTMENT_NAME],
            unit_length: 0,
            stacked: [[0; SYMBOL]; STACKED],
            stacked_lengths: [0; STACKED],
            stacked_kinds: [0; STACKED],
            stacked_count: 0,
            overflow: false,
        }
    }
}
