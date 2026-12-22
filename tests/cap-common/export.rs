// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::{
    Strategy, emit_c_lambda_struct, emit_c_tagged_variant_header, emit_rust_go_transition,
    emit_rust_tagbody_close, emit_rust_tagbody_open, strategy_for,
};
use cap_common::export::walker::{ExportWalker, PREC_ADD, PREC_MUL, precedence};
use cap_common::language::Language;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::output::Output;

#[test]
fn cross_language_strategies_and_precedence() {
    assert!(strategy_for(b"tagbody", Language::Rust) == Strategy::StateMachineLoop);
    assert!(strategy_for(b"variant", Language::C) == Strategy::TaggedStructUnion);
    assert!(strategy_for(b"lambda", Language::C) == Strategy::EnvFnPair);
    assert!(strategy_for(b"vtable", Language::C) == Strategy::EmbeddedBaseVtable);
    assert!(strategy_for(b"tagbody", Language::C) == Strategy::Native);
    assert!(precedence(b"mul.wrap") > precedence(b"add.wrap"));
    assert_eq!(precedence(b"add.wrap"), PREC_ADD);
    assert_eq!(precedence(b"mul.wrap"), PREC_MUL);
}

#[test]
fn adapters_and_walker_emit_expected_code() {
    let mut system = System::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-common-export");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("adapted.txt");
    let f = system
        .open(path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut out = Output::new(&mut system, f, 2).ok().unwrap();
    emit_rust_tagbody_open(&mut system, &mut out, b"    ")
        .ok()
        .unwrap();
    emit_rust_go_transition(&mut system, &mut out, b"            ", 1)
        .ok()
        .unwrap();
    emit_rust_tagbody_close(&mut system, &mut out, b"    ")
        .ok()
        .unwrap();
    emit_c_tagged_variant_header(&mut system, &mut out, b"Res", &[b"Ok", b"Err"])
        .ok()
        .unwrap();
    emit_c_lambda_struct(&mut system, &mut out, b"Clos", b"int", b"int x")
        .ok()
        .unwrap();
    let walker = ExportWalker::new(Language::Rust, true);
    walker
        .write_origin_note(&mut system, &mut out, b"shr.mask")
        .ok()
        .unwrap();
    out.finish(&mut system).ok().unwrap();
    system.close(f);

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("let mut __cap_state: u32 = 0;"), "{text}");
    assert!(text.contains("__cap_state = 1; continue;"), "{text}");
    assert!(text.contains("typedef enum {"), "{text}");
    assert!(text.contains("Res_Ok,"), "{text}");
    assert!(text.contains("int (*invoke)(void *env, int x);"), "{text}");
    assert!(text.contains("/* cap:origin rust shr.mask */"), "{text}");
}
