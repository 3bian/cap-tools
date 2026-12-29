// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::command::tool::PATH;
use cap_common::command::words::Words;
use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::concat;
use super::emit_stage::EmitStage;
use super::lisp_outputs::LispOutputs;

#[derive(Clone, Copy)]
pub struct UnitPlan<'a> {
    pub check_only: bool,
    pub color: Color,
    pub compress_asm: bool,
    pub defer_cross_tu_warnings: bool,
    pub emit_assembly: bool,
    pub emit_stage: EmitStage,
    pub lto: bool,
    pub optimise: bool,
    pub standalone_lisp: bool,
    pub temp_dir: &'a [u8],
}

impl<'a> UnitPlan<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn append_asm_stages(
        &self,
        system: &System,
        c: &mut Commands,
        asm_src: &[u8],
        piped_source: bool,
        out: &[u8],
        target_flags: &Words,
        lisp: &LispOutputs,
    ) -> bool {
        if let Some(low_out) = lisp.lowered
            && !self.standalone_lisp
        {
            c.add(b"cap-lang-asm");
            c.arg(b"import");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            c.arg(b"-o");
            c.arg(low_out);
            if asm_src != b"-" {
                c.arg(asm_src);
            }
            c.add(b"cap-as");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            c.arg(b"-o");
            c.arg(out);
            c.arg(low_out);
            return true;
        }
        if self.standalone_lisp {
            c.add(b"cap-lang-asm");
            c.arg(b"import");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            if !out.is_empty() {
                c.arg(b"-o");
                c.arg(out);
            }
            if piped_source {
                c.arg(b"-");
            } else if asm_src != b"-" {
                c.arg(asm_src);
            }
            return false;
        }
        c.add(b"cap-lang-asm");
        c.arg(b"import");
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--temp-dir");
        c.arg(self.temp_dir);
        push_words(c, target_flags);
        c.arg(b"-o");
        c.arg(b"-");
        if piped_source {
            c.arg(b"-");
        } else if asm_src != b"-" {
            c.arg(asm_src);
        }
        c.add(b"cap-as");
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--temp-dir");
        c.arg(self.temp_dir);
        c.arg(b"--spill");
        c.arg(b"-");
        push_words(c, target_flags);
        c.arg(b"-o");
        c.arg(out);
        c.arg(b"-");
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_c_lower_and_assemble(
        &self,
        system: &System,
        c: &mut Commands,
        out: &[u8],
        stem: &[u8],
        target_flags: &Words,
        lisp_flags: &Words,
        lisp: &LispOutputs,
    ) -> bool {
        if self.standalone_lisp && self.emit_stage != EmitStage::All {
            let run_src_opt = self.optimise && self.emit_stage != EmitStage::Source;
            let run_lower =
                self.emit_stage == EmitStage::Lowered || self.emit_stage == EmitStage::AsmOpt;
            let run_asm_opt = self.optimise && self.emit_stage == EmitStage::AsmOpt;
            if run_src_opt {
                c.add(b"cap-opt");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                c.arg(b"--spill");
                c.arg(b"-");
                push_words(c, target_flags);
                c.arg(b"-o");
                if run_lower {
                    c.arg(b"-");
                } else if !out.is_empty() {
                    c.arg(out);
                } else {
                    c.arg(b"-");
                }
                c.arg(b"-");
            }
            if run_lower {
                c.add(b"cap-lisp");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                push_words(c, target_flags);
                push_words(c, lisp_flags);
                if self.defer_cross_tu_warnings {
                    c.arg(b"--defer-cross-tu-warnings");
                }
                c.arg(b"-o");
                if run_asm_opt {
                    c.arg(b"-");
                } else if !out.is_empty() {
                    c.arg(out);
                } else {
                    c.arg(b"-");
                }
                c.arg(b"-");
            }
            if run_asm_opt {
                c.add(b"cap-opt");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                c.arg(b"--spill");
                c.arg(b"-");
                push_words(c, target_flags);
                if self.compress_asm {
                    c.arg(b"--compress");
                }
                c.arg(b"-o");
                if !out.is_empty() {
                    c.arg(out);
                } else {
                    c.arg(b"-");
                }
                c.arg(b"-");
            }
            return false;
        }
        if self.uses_file_stages(lisp) {
            let mut tmp_raw = [0u8; PATH];
            let mut tmp_opt = [0u8; PATH];
            let mut tmp_s_raw = [0u8; PATH];
            let mut tmp_s_opt = [0u8; PATH];
            let raw_n = concat(&[stem, b".cap.raw.lisp"], &mut tmp_raw).unwrap_or(0);
            let opt_n = concat(&[stem, b".cap.opt.lisp"], &mut tmp_opt).unwrap_or(0);
            let s_raw_n = concat(&[stem, b".cap.s.raw.lisp"], &mut tmp_s_raw).unwrap_or(0);
            let s_opt_n = concat(&[stem, b".cap.s.opt.lisp"], &mut tmp_s_opt).unwrap_or(0);
            let import_out: &[u8] = if self.optimise {
                match lisp.source {
                    Some(p) => p,
                    None => &tmp_raw[..raw_n],
                }
            } else {
                match lisp.source.or(lisp.opt) {
                    Some(p) => p,
                    None => &tmp_raw[..raw_n],
                }
            };
            let cap_lisp_in: &[u8] = if self.optimise {
                let opt_out: &[u8] = match lisp.opt {
                    Some(p) => p,
                    None => &tmp_opt[..opt_n],
                };
                c.add(b"cap-opt");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                push_words(c, target_flags);
                c.arg(b"-o");
                c.arg(opt_out);
                c.arg(import_out);
                opt_out
            } else {
                import_out
            };
            if self.standalone_lisp && lisp.lowered.is_none() && lisp.asm_opt.is_none() {
                return true;
            }
            let low_out: &[u8] = if self.optimise {
                match lisp.lowered {
                    Some(p) => p,
                    None => &tmp_s_raw[..s_raw_n],
                }
            } else {
                match lisp.lowered.or(lisp.asm_opt) {
                    Some(p) => p,
                    None => &tmp_s_raw[..s_raw_n],
                }
            };
            c.add(b"cap-lisp");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            push_words(c, lisp_flags);
            if self.defer_cross_tu_warnings {
                c.arg(b"--defer-cross-tu-warnings");
            }
            c.arg(b"-o");
            c.arg(low_out);
            c.arg(cap_lisp_in);
            let asm_in: &[u8] = if self.optimise {
                let ao_out: &[u8] = match lisp.asm_opt {
                    Some(p) => p,
                    None => &tmp_s_opt[..s_opt_n],
                };
                c.add(b"cap-opt");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                push_words(c, target_flags);
                if self.compress_asm {
                    c.arg(b"--compress");
                }
                c.arg(b"-o");
                c.arg(ao_out);
                c.arg(low_out);
                ao_out
            } else {
                low_out
            };
            if self.standalone_lisp {
                return true;
            }
            if self.emit_assembly {
                c.add(b"cap-lang-asm");
                c.arg(b"export");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                c.arg(b"-o");
                c.arg(out);
                c.arg(asm_in);
                return true;
            }
            c.add(b"cap-as");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            if self.lto {
                c.arg(b"--embed-lisp");
                c.arg(cap_lisp_in);
            }
            c.arg(b"-o");
            c.arg(out);
            c.arg(asm_in);
            return true;
        }
        if self.optimise {
            c.add(b"cap-opt");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            c.arg(b"--spill");
            c.arg(b"-");
            push_words(c, target_flags);
            c.arg(b"-o");
            c.arg(b"-");
            c.arg(b"-");
        }
        c.add(b"cap-lisp");
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--temp-dir");
        c.arg(self.temp_dir);
        push_words(c, target_flags);
        push_words(c, lisp_flags);
        if self.defer_cross_tu_warnings {
            c.arg(b"--defer-cross-tu-warnings");
        }
        c.arg(b"-o");
        c.arg(b"-");
        c.arg(b"-");
        if self.optimise {
            c.add(b"cap-opt");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            c.arg(b"--spill");
            c.arg(b"-");
            push_words(c, target_flags);
            if self.compress_asm {
                c.arg(b"--compress");
            }
            c.arg(b"-o");
            c.arg(b"-");
            c.arg(b"-");
        }
        if self.emit_assembly {
            c.add(b"cap-lang-asm");
            c.arg(b"export");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            c.arg(b"-o");
            c.arg(out);
            c.arg(b"-");
            return false;
        }
        c.add(b"cap-as");
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--temp-dir");
        c.arg(self.temp_dir);
        c.arg(b"--spill");
        c.arg(b"-");
        push_words(c, target_flags);
        c.arg(b"-o");
        c.arg(out);
        c.arg(b"-");
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_driver_lower_and_assemble(
        &self,
        c: &mut Commands,
        source: &[u8],
        optimised: &[u8],
        lowered: &[u8],
        lowered_optimised: &[u8],
        object: &[u8],
        is_assembly: bool,
        is_gnu: bool,
        target_flags: &Words,
        common_flags: &Words,
        inline_from: &Words,
        only: &[u8],
        facts: Option<(&[u8], &[u8])>,
    ) {
        let mut cur_source = source;
        let mut assembly = source;
        if !is_assembly {
            if self.optimise {
                push_driver_step(c, b"cap-opt", self.temp_dir, target_flags, common_flags);
                let mut e = 0;
                while e < inline_from.count() && e < 16 {
                    c.arg(b"--inline-from");
                    c.arg(inline_from.get(e));
                    e += 1;
                }
                c.arg(b"-o");
                c.arg(optimised);
                c.arg(cur_source);
                cur_source = optimised;
            }
            push_driver_step(c, b"cap-lisp", self.temp_dir, target_flags, common_flags);
            if self.check_only {
                c.arg(b"check");
                if !only.is_empty() {
                    c.arg(b"--only");
                    c.arg(only);
                }
            }
            if self.defer_cross_tu_warnings {
                c.arg(b"--defer-cross-tu-warnings");
            }
            if let Some((unit_facts, unit)) = facts {
                c.arg(b"--facts");
                c.arg(unit_facts);
                c.arg(b"--unit");
                c.arg(unit);
            }
            c.arg(b"-o");
            c.arg(lowered);
            c.arg(cur_source);
            assembly = lowered;
        }
        if !self.check_only {
            if is_gnu {
                push_driver_step(
                    c,
                    b"cap-lang-asm",
                    self.temp_dir,
                    target_flags,
                    common_flags,
                );
                c.arg(b"import");
                c.arg(b"-o");
                c.arg(lowered);
                c.arg(assembly);
                assembly = lowered;
            }
            if self.optimise && !is_gnu {
                push_driver_step(c, b"cap-opt", self.temp_dir, target_flags, common_flags);
                c.arg(b"-o");
                c.arg(lowered_optimised);
                c.arg(assembly);
                assembly = lowered_optimised;
            }
            push_driver_step(c, b"cap-as", self.temp_dir, target_flags, common_flags);
            c.arg(b"-o");
            c.arg(object);
            c.arg(assembly);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_rust_crate_command(
        &self,
        system: &System,
        c: &mut Commands,
        library: bool,
        crate_name: &[u8],
        edition: &[u8],
        test: bool,
        cfgs: &Words,
        externs: &Words,
        target_flags: &Words,
        explicit_temp_dir: Option<&[u8]>,
        output: &[u8],
        dep_info: bool,
        input: &[u8],
    ) {
        c.add(b"cap");
        c.arg(if self.check_only { b"check" } else { b"build" });
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--crate-type");
        c.arg(if library && !test { b"lib" } else { b"bin" });
        c.arg(b"--crate-name");
        c.arg(crate_name);
        c.arg(b"--edition");
        c.arg(edition);
        if self.optimise {
            c.arg(b"--release");
        }
        if test {
            c.arg(b"--test");
        }
        if self.defer_cross_tu_warnings {
            c.arg(b"--defer-cross-tu-warnings");
        }
        let mut k = 0;
        while k < cfgs.count() {
            c.arg(b"--cfg");
            c.arg(cfgs.get(k));
            k += 1;
        }
        k = 0;
        while k < externs.count() {
            c.arg(b"--extern");
            c.arg(externs.get(k));
            k += 1;
        }
        push_words(c, target_flags);
        if let Some(t) = explicit_temp_dir {
            c.arg(b"--temp-dir");
            c.arg(t);
        }
        c.arg(b"-o");
        c.arg(output);
        if dep_info {
            c.arg(b"--dep-info");
            c.arg_joined(&[output, b".d"]);
        }
        c.arg(input);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_rust_unit_stages(
        &self,
        system: &System,
        c: &mut Commands,
        input: &[u8],
        edition: &[u8],
        test: bool,
        cfgs: &Words,
        target_flags: &Words,
        explicit_temp_dir: Option<&[u8]>,
        lisp: &LispOutputs,
        obj_out: Option<&[u8]>,
        tmp_raw: &[u8],
        tmp_opt: &[u8],
        tmp_s_raw: &[u8],
        tmp_s_opt: &[u8],
    ) {
        let import_out: &[u8] = if let Some(p) = lisp.source {
            p
        } else if !self.optimise
            && let Some(p) = lisp.opt
        {
            p
        } else {
            tmp_raw
        };
        c.add(b"cap-lang-rustc");
        c.arg(b"import");
        UnitPlan::push_color(system, self.color, c);
        c.arg(b"--edition");
        c.arg(edition);
        if test {
            c.arg(b"--test");
        }
        let mut k = 0;
        while k < cfgs.count() {
            c.arg(b"--cfg");
            c.arg(cfgs.get(k));
            k += 1;
        }
        push_words(c, target_flags);
        if let Some(t) = explicit_temp_dir {
            c.arg(b"--temp-dir");
            c.arg(t);
        }
        c.arg(b"-o");
        c.arg(import_out);
        c.arg(input);

        let need_src_opt = self.optimise
            && (lisp.opt.is_some()
                || lisp.lowered.is_some()
                || lisp.asm_opt.is_some()
                || obj_out.is_some());
        let cap_lisp_in: &[u8] = if need_src_opt {
            let opt_out: &[u8] = match lisp.opt {
                Some(p) => p,
                None => tmp_opt,
            };
            c.add(b"cap-opt");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            c.arg(b"-o");
            c.arg(opt_out);
            c.arg(import_out);
            opt_out
        } else {
            import_out
        };
        let need_lower = lisp.lowered.is_some() || lisp.asm_opt.is_some() || obj_out.is_some();
        if need_lower {
            let low_out: &[u8] = match lisp.lowered {
                Some(p) => p,
                None => tmp_s_raw,
            };
            c.add(b"cap-lisp");
            UnitPlan::push_color(system, self.color, c);
            c.arg(b"--temp-dir");
            c.arg(self.temp_dir);
            push_words(c, target_flags);
            if self.defer_cross_tu_warnings {
                c.arg(b"--defer-cross-tu-warnings");
            }
            c.arg(b"-o");
            c.arg(low_out);
            c.arg(cap_lisp_in);
            let need_asm_opt = self.optimise && (lisp.asm_opt.is_some() || obj_out.is_some());
            let asm_in: &[u8] = if need_asm_opt {
                let ao_out: &[u8] = match lisp.asm_opt {
                    Some(p) => p,
                    None => tmp_s_opt,
                };
                c.add(b"cap-opt");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                push_words(c, target_flags);
                c.arg(b"-o");
                c.arg(ao_out);
                c.arg(low_out);
                ao_out
            } else {
                low_out
            };
            if let Some(obj) = obj_out {
                c.add(b"cap-as");
                UnitPlan::push_color(system, self.color, c);
                c.arg(b"--temp-dir");
                c.arg(self.temp_dir);
                push_words(c, target_flags);
                c.arg(b"-o");
                c.arg(obj);
                c.arg(asm_in);
            }
        }
    }

    pub fn c_import_output<'b>(
        &self,
        lisp: &LispOutputs<'b>,
        out: &'b [u8],
        tmp_raw: &'b [u8],
    ) -> Option<&'b [u8]> {
        if self.standalone_lisp && self.emit_stage != EmitStage::All {
            let run_src_opt = self.optimise && self.emit_stage != EmitStage::Source;
            let run_lower =
                self.emit_stage == EmitStage::Lowered || self.emit_stage == EmitStage::AsmOpt;
            let run_asm_opt = self.optimise && self.emit_stage == EmitStage::AsmOpt;
            if run_src_opt || run_lower || run_asm_opt {
                return Some(b"-");
            }
            if !out.is_empty() {
                return Some(out);
            }
            return None;
        }
        if self.uses_file_stages(lisp) {
            if self.optimise {
                return Some(match lisp.source {
                    Some(p) => p,
                    None => tmp_raw,
                });
            }
            return Some(match lisp.source.or(lisp.opt) {
                Some(p) => p,
                None => tmp_raw,
            });
        }
        Some(b"-")
    }

    pub fn new(temp_dir: &'a [u8]) -> UnitPlan<'a> {
        UnitPlan {
            check_only: false,
            color: Color::Automatic,
            compress_asm: false,
            defer_cross_tu_warnings: false,
            emit_assembly: false,
            emit_stage: EmitStage::None,
            lto: false,
            optimise: false,
            standalone_lisp: false,
            temp_dir,
        }
    }

    pub fn push_color(system: &System, color: Color, c: &mut Commands) {
        match color {
            Color::Always => {
                c.arg(b"--color");
                c.arg(b"always");
            }
            Color::Never => {
                c.arg(b"--color");
                c.arg(b"never");
            }
            Color::Automatic => {
                if system.is_terminal(File::ERROR) {
                    c.arg(b"--color");
                    c.arg(b"always");
                }
            }
        }
    }

    pub fn uses_file_stages(&self, lisp: &LispOutputs) -> bool {
        lisp.any() || (self.lto && !self.standalone_lisp && !self.emit_assembly)
    }
}

fn push_driver_step(
    c: &mut Commands,
    program: &[u8],
    temp_dir: &[u8],
    target_flags: &Words,
    common_flags: &Words,
) {
    c.add(program);
    c.arg(b"--temp-dir");
    c.arg(temp_dir);
    push_words(c, target_flags);
    push_words(c, common_flags);
}

fn push_words(c: &mut Commands, w: &Words) {
    let mut i = 0;
    while i < w.count() {
        c.arg(w.get(i));
        i += 1;
    }
}
