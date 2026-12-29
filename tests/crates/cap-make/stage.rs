// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::command::words::Words;
use cap_common::report::color::Color;
use cap_common::system::system::System;
use cap_make::stage::emit_stage::{
    EmitStage, isa_has_compressed, lisp_sibling_path, replace_suffix, strip_known_suffix,
};
use cap_make::stage::lisp_outputs::LispOutputs;
use cap_make::stage::unit_plan::UnitPlan;

fn command_line(c: &Commands, index: usize) -> String {
    let (start, end) = c.range(index);
    let mut parts = Vec::new();
    let mut i = start;
    while i < end {
        parts.push(String::from_utf8_lossy(c.words.get(i)).into_owned());
        i += 1;
    }
    parts.join(" ")
}

#[test]
fn emit_stage_and_path_helpers_handle_all_stages() {
    assert!(EmitStage::parse(b"source") == Some(EmitStage::Source));
    assert!(EmitStage::parse(b"opt") == Some(EmitStage::Opt));
    assert!(EmitStage::parse(b"lowered") == Some(EmitStage::Lowered));
    assert!(EmitStage::parse(b"asm-opt") == Some(EmitStage::AsmOpt));
    assert!(EmitStage::parse(b"all") == Some(EmitStage::All));
    assert!(EmitStage::parse(b"bogus").is_none());

    assert_eq!(strip_known_suffix(b"dir/foo.s.opt.lisp"), b"dir/foo");
    assert_eq!(strip_known_suffix(b"dir/foo.c"), b"dir/foo");
    assert_eq!(strip_known_suffix(b"dir/foo.o"), b"dir/foo");

    let mut buf = [0u8; 4096];
    let n = lisp_sibling_path(b"out/main.o", b".s.lisp", &mut buf);
    assert_eq!(&buf[..n], b"out/main.s.lisp");

    let rn = replace_suffix(b"src/hello.c", b".cap.o", &mut buf);
    assert_eq!(&buf[..rn], b"hello.cap.o");

    assert!(isa_has_compressed(b"rv64gc"));
    assert!(isa_has_compressed(b"rv32emc_xcheriot"));
    assert!(isa_has_compressed(b"rv64imafd_zba_zcy"));
    assert!(!isa_has_compressed(b"rv64ima"));
}

#[test]
fn unit_plan_builds_file_backed_and_piped_c_pipelines() {
    let system = System::new();
    let mut target = Words::new();
    assert!(target.add(b"--target"));
    assert!(target.add(b"rv64gc"));
    let mut lisp_flags = Words::new();
    assert!(lisp_flags.add(b"--function-sections"));

    let mut plan = UnitPlan::new(b"/tmp");
    plan.color = Color::Never;
    plan.compress_asm = true;
    plan.defer_cross_tu_warnings = true;
    plan.lto = true;
    plan.optimise = true;

    let lisp = LispOutputs {
        asm_opt: Some(b"out/a.s.opt.lisp"),
        lowered: Some(b"out/a.s.lisp"),
        opt: Some(b"out/a.opt.lisp"),
        source: Some(b"out/a.lisp"),
    };
    assert_eq!(
        plan.c_import_output(&lisp, b"out/a.o", b"/tmp/a.cap.raw.lisp"),
        Some(b"out/a.lisp" as &[u8])
    );

    let mut c = Commands::new();
    let sequential = plan.append_c_lower_and_assemble(
        &system,
        &mut c,
        b"out/a.o",
        b"/tmp/a",
        &target,
        &lisp_flags,
        &lisp,
    );
    assert!(sequential);
    assert_eq!(c.count(), 4);
    assert!(command_line(&c, 0).contains("cap-opt"));
    assert!(command_line(&c, 0).contains("-o out/a.opt.lisp out/a.lisp"));
    assert!(command_line(&c, 1).contains("cap-lisp"));
    assert!(command_line(&c, 1).contains("--function-sections"));
    assert!(command_line(&c, 1).contains("--defer-cross-tu-warnings"));
    assert!(command_line(&c, 1).contains("-o out/a.s.lisp out/a.opt.lisp"));
    assert!(command_line(&c, 2).contains("cap-opt"));
    assert!(command_line(&c, 2).contains("--compress"));
    assert!(command_line(&c, 2).contains("-o out/a.s.opt.lisp out/a.s.lisp"));
    assert!(command_line(&c, 3).contains("cap-as"));
    assert!(command_line(&c, 3).contains("--embed-lisp out/a.opt.lisp"));
    assert!(command_line(&c, 3).contains("-o out/a.o out/a.s.opt.lisp"));

    // Piped --no-lisp mode
    plan.lto = false;
    let empty_lisp = LispOutputs::none();
    assert_eq!(
        plan.c_import_output(&empty_lisp, b"out/a.o", b"/tmp/a.cap.raw.lisp"),
        Some(b"-" as &[u8])
    );
    let mut piped = Commands::new();
    let is_seq = plan.append_c_lower_and_assemble(
        &system,
        &mut piped,
        b"out/a.o",
        b"/tmp/a",
        &target,
        &lisp_flags,
        &empty_lisp,
    );
    assert!(!is_seq);
    assert_eq!(piped.count(), 4);
    assert!(command_line(&piped, 0).contains("--spill -"));
    assert!(command_line(&piped, 1).contains("--defer-cross-tu-warnings"));
    assert!(command_line(&piped, 3).contains("cap-as"));
    assert!(command_line(&piped, 3).contains("--spill -"));
}

#[test]
fn unit_plan_builds_rust_and_asm_pipelines() {
    let system = System::new();
    let mut target = Words::new();
    assert!(target.add(b"--target"));
    assert!(target.add(b"rv64gc"));
    let mut cfgs = Words::new();
    assert!(cfgs.add(b"feature=\"a\""));

    let mut plan = UnitPlan::new(b"/tmp");
    plan.color = Color::Never;
    plan.defer_cross_tu_warnings = true;
    plan.optimise = true;

    let lisp = LispOutputs {
        asm_opt: Some(b"out/main.s.opt.lisp"),
        lowered: Some(b"out/main.s.lisp"),
        opt: Some(b"out/main.opt.lisp"),
        source: Some(b"out/main.lisp"),
    };
    let mut rc = Commands::new();
    plan.append_rust_unit_stages(
        &system,
        &mut rc,
        b"src/main.rs",
        b"2024",
        false,
        &cfgs,
        &target,
        None,
        &lisp,
        Some(b"out/main.o"),
        b"/tmp/raw.lisp",
        b"/tmp/opt.lisp",
        b"/tmp/s.lisp",
        b"/tmp/s.opt.lisp",
    );
    assert_eq!(rc.count(), 5);
    assert!(command_line(&rc, 0).contains("cap-lang-rustc import"));
    assert!(command_line(&rc, 1).contains("cap-opt"));
    assert!(command_line(&rc, 2).contains("cap-lisp"));
    assert!(command_line(&rc, 2).contains("--defer-cross-tu-warnings"));
    assert!(command_line(&rc, 3).contains("cap-opt"));
    assert!(command_line(&rc, 4).contains("cap-as"));

    let mut ac = Commands::new();
    let asm_lisp = LispOutputs {
        asm_opt: None,
        lowered: Some(b"out/boot.s.lisp"),
        opt: None,
        source: None,
    };
    let seq = plan.append_asm_stages(
        &system,
        &mut ac,
        b"boot.s",
        false,
        b"out/boot.o",
        &target,
        &asm_lisp,
    );
    assert!(seq);
    assert_eq!(ac.count(), 2);
    assert!(command_line(&ac, 0).contains("cap-lang-asm import"));
    assert!(command_line(&ac, 1).contains("cap-as"));
}
