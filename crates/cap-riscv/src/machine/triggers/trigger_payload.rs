// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TriggerPayload {
    Address {
        address: u64,
        load: bool,
        store: bool,
        width: u64,
    },
    AmoData {
        address: u64,
        loaded: u64,
        stored: u64,
        width: u64,
    },
    FetchAddress {
        address: u64,
    },
    FetchInstruction {
        address: u64,
        bits: u64,
        width: u64,
    },
    LoadData {
        address: u64,
        data: u64,
        width: u64,
    },
    Store {
        address: u64,
        data: u64,
        width: u64,
    },
}
