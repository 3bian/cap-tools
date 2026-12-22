// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;
use crate::system::system::System;
use crate::window::error::Error;
use crate::window::output::Output;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Native,
    StateMachineLoop,
    TaggedStructUnion,
    EmbeddedBaseVtable,
    EnvFnPair,
}

pub fn strategy_for(head: &[u8], target: Language) -> Strategy {
    match (head, target) {
        (b"tagbody" | b"go" | b"go-indirect", Language::Rust) => Strategy::StateMachineLoop,
        (b"variant" | b"match", Language::C) => Strategy::TaggedStructUnion,
        (b"vtable" | b"base-cast" | b"vcall", Language::C) => Strategy::EmbeddedBaseVtable,
        (b"lambda", Language::C) => Strategy::EnvFnPair,
        _ => Strategy::Native,
    }
}

pub fn emit_rust_tagbody_open(
    system: &mut System,
    out: &mut Output,
    indent: &[u8],
) -> Result<(), Error> {
    out.write(system, indent)?;
    out.write(system, b"let mut __cap_state: u32 = 0;\n")?;
    out.write(system, indent)?;
    out.write(system, b"loop {\n")?;
    out.write(system, indent)?;
    out.write(system, b"    match __cap_state {\n")
}

pub fn emit_rust_go_transition(
    system: &mut System,
    out: &mut Output,
    indent: &[u8],
    label_index: u32,
) -> Result<(), Error> {
    let mut num = [0u8; 20];
    let n = crate::text::number::decimal(label_index as u64, &mut num);
    out.write(system, indent)?;
    out.write(system, b"__cap_state = ")?;
    out.write(system, &num[..n])?;
    out.write(system, b"; continue;\n")
}

pub fn emit_rust_tagbody_close(
    system: &mut System,
    out: &mut Output,
    indent: &[u8],
) -> Result<(), Error> {
    out.write(system, indent)?;
    out.write(system, b"        _ => break,\n")?;
    out.write(system, indent)?;
    out.write(system, b"    }\n")?;
    out.write(system, indent)?;
    out.write(system, b"}\n")
}

pub fn emit_c_tagged_variant_header(
    system: &mut System,
    out: &mut Output,
    variant_name: &[u8],
    case_names: &[&[u8]],
) -> Result<(), Error> {
    out.write(system, b"typedef enum {\n")?;
    let mut i = 0usize;
    while i < case_names.len() {
        out.write(system, b"    ")?;
        out.write(system, variant_name)?;
        out.write(system, b"_")?;
        out.write(system, case_names[i])?;
        out.write(system, b",\n")?;
        i += 1;
    }
    out.write(system, b"} ")?;
    out.write(system, variant_name)?;
    out.write(system, b"_tag;\n")
}

pub fn emit_c_lambda_struct(
    system: &mut System,
    out: &mut Output,
    closure_name: &[u8],
    ret_type: &[u8],
    param_list: &[u8],
) -> Result<(), Error> {
    out.write(system, b"typedef struct {\n    void *env;\n    ")?;
    out.write(system, ret_type)?;
    out.write(system, b" (*invoke)(void *env")?;
    if !param_list.is_empty() {
        out.write(system, b", ")?;
        out.write(system, param_list)?;
    }
    out.write(system, b");\n} ")?;
    out.write(system, closure_name)?;
    out.write(system, b";\n")
}
