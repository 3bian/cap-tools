// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod dts;
mod isr;
mod kconfig;
mod parser;
mod syscall;

use cap_common::system::system::System;
use crate::plan::Operation;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{Stop, Store};

pub fn find_sdk(store: &Store, resolved: &Resolved) -> u32 {
    kconfig::find_sdk(store, resolved)
}

pub fn generate_dts(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
) -> Result<bool, Stop> {
    dts::generate_dts(system, store, problems, resolved, op)
}

pub fn generate_isr_tables(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
    target: &[u8],
) -> Result<bool, Stop> {
    isr::generate_isr_tables(system, store, problems, resolved, op, target)
}

pub fn generate_kconfig(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
) -> Result<bool, Stop> {
    kconfig::generate_kconfig(system, store, problems, resolved, op)
}

pub fn generate_offsets(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    op: &Operation,
) -> Result<bool, Stop> {
    kconfig::generate_offsets(system, store, problems, op)
}

pub fn generate_strerror(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    op: &Operation,
) -> Result<bool, Stop> {
    syscall::generate_strerror(system, store, problems, op)
}

pub fn generate_syscalls(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
) -> Result<bool, Stop> {
    syscall::generate_syscalls(system, store, problems, resolved, op)
}

pub fn generate_version(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
) -> Result<bool, Stop> {
    kconfig::generate_version(system, store, problems, resolved, op)
}

pub fn lookup_layered(store: &Store, resolved: &Resolved, key: &[u8]) -> u32 {
    kconfig::lookup_layered(store, resolved, key)
}

pub fn merged_map(
    store: &mut Store,
    resolved: &Resolved,
    key: &[u8],
    with_board: bool,
) -> Result<u32, Stop> {
    kconfig::merged_map(store, resolved, key, with_board)
}
