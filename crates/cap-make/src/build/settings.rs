// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use super::emit_lisp_stage::EmitLispStage;

pub struct Settings<'a> {
    pub build: &'a [u8],
    pub temp: &'a [u8],
    pub jobs: usize,
    pub verbose: bool,
    pub quiet: bool,
    pub dry_run: bool,
    pub emit_lisp: bool,
    pub emit_lisp_stage: EmitLispStage,
    pub emit_lisp_dir: &'a [u8],
    pub cache_dir: &'a [u8],
    pub no_cache: bool,
    pub color: Color,
}
