// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(clippy::manual_swap)]
#![allow(clippy::manual_unwrap_or, clippy::manual_unwrap_or_default)]
#![allow(clippy::new_without_default)]

pub mod cfg;
pub mod declared;
pub mod edition;
pub mod export;
pub mod expressions;
pub mod generic;
pub mod instance;
pub mod items;
pub mod keyword;
pub mod kind;
pub mod lexer;
pub mod lifetimes;
pub mod matches;
pub mod parser;
pub mod patterns;
pub mod printer;
pub mod problem;
pub mod program;
pub mod rust2024;
pub mod scope;
pub mod statements;
pub mod subset;
pub mod token;
pub mod ty;
pub mod types;
pub mod typing;
