// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::process::Command;

use cap_common::system::system::System;
use cap_kernel::check::Reject;
use cap_kernel::inspect::sha256_hex;
use cap_kernel::program::check_script;
use cap_kernel::rv64::{CodeBytes, read_symbol_code};

fn kernel_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cap-kernel")
}

#[test]
fn sha256_matches_fips_180_4_vectors() {
    let mut hex = [0u8; 64];
    sha256_hex(b"", &mut hex);
    assert_eq!(
        std::str::from_utf8(&hex).unwrap(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    sha256_hex(b"abc", &mut hex);
    assert_eq!(
        std::str::from_utf8(&hex).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn show_and_hashes_report_statement_transitive_deps_and_axioms() {
    let dir = std::env::temp_dir().join("cap-kernel-wave4-show");
    let _ = std::fs::create_dir_all(&dir);

    // 1. Axiom-free theorem with transitive dependency.
    let clean_path = dir.join("clean.proof.lisp");
    let clean_script = r#"
(theorem base-lemma
  :hyps [(>= x 0)]
  :goal (>= (+ x 1) 1)
  :proof (farkas [(0 1)] 1))
(theorem top-thm
  :deps [base-lemma]
  :hyps [(>= x 0) (= r (+ x 1))]
  :goal (>= r 1)
  :proof (farkas [(0 1) (1 :ge 1)] 1))
"#;
    std::fs::write(&clean_path, clean_script).unwrap();

    let out = Command::new(kernel_bin())
        .args(["--show", "top-thm", "--hashes", clean_path.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains(":symbol top-thm"), "{stdout}");
    assert!(stdout.contains(":statement \"(>= r 1)\""), "{stdout}");
    assert!(stdout.contains("base-lemma"), "{stdout}");
    assert!(stdout.contains(":sha256 \""), "{stdout}");
    assert!(stdout.contains(":axioms []"), "{stdout}");
    assert!(stdout.contains(":axiom-count 0"), "{stdout}");

    // Deterministic hashes across repeated runs.
    let out2 = Command::new(kernel_bin())
        .args(["--show", "top-thm", "--hashes", clean_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.stdout, out2.stdout, "hashes and output must be deterministic");

    // 2. Transitive axiom dependency must explicitly enumerate the axiom!
    let ax_path = dir.join("with_axiom.proof.lisp");
    let ax_script = r#"
(theorem ffi-step
  :hyps []
  :goal (= 1 1)
  :proof (axiom external-c-strlen))
(theorem caller-thm
  :deps [ffi-step]
  :hyps [(>= x 0)]
  :goal (>= x 0)
  :proof (assume 0))
"#;
    std::fs::write(&ax_path, ax_script).unwrap();
    let ax_out = Command::new(kernel_bin())
        .args(["--show", "caller-thm", "--hashes", ax_path.to_str().unwrap()])
        .output()
        .unwrap();
    let ax_stdout = String::from_utf8_lossy(&ax_out.stdout);
    let ax_stderr = String::from_utf8_lossy(&ax_out.stderr);
    assert!(ax_out.status.success(), "{ax_stdout}\n{ax_stderr}");
    assert!(
        ax_stdout.contains("external-c-strlen"),
        "transitive axiom must be explicitly enumerated:\n{ax_stdout}"
    );
    assert!(
        ax_stdout.contains(":axiom-count 1"),
        "expected :axiom-count 1:\n{ax_stdout}"
    );
    // Regular check without --allow-axioms MUST reject it!
    let rej = Command::new(kernel_bin())
        .args([ax_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!rej.status.success(), "regular check must reject axioms");
}

#[test]
fn asm_refines_verifies_valid_rv64i_and_rejects_wrong_spec() {
    // Machine words:
    //   add a0, a0, a1  => 0x00b50533
    //   jalr zero, ra, 0 (ret) => 0x00008067
    let mut sys = System::new();
    let ok_script = br#"
(asm-refines :isa rv64imc :symbol asm_add
  :code [0x00b50533 0x00008067]
  :params [x y]
  :pre [(>= x 0) (<= x 1000) (>= y 0) (<= y 1000)]
  :spec (+ x y)
  :proofs [(refl)])
"#;
    let stats = match check_script(&mut sys, ok_script, false) {
        Ok(s) => s,
        Err(e) => panic!("valid asm-refines must pass: {}", String::from_utf8_lossy(e.message())),
    };
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.rv64_validated, 1);
    assert_eq!(stats.axioms, 0);

    // Wrong spec `(+ x (+ y 1))` must be rejected!
    let bad_script = br#"
(asm-refines :isa rv64imc :symbol asm_add_bad
  :code [0x00b50533 0x00008067]
  :params [x y]
  :pre [(>= x 0) (<= x 1000) (>= y 0) (<= y 1000)]
  :spec (+ x (+ y 1))
  :proofs [(refl)])
"#;
    let res = check_script(&mut sys, bad_script, false);
    assert!(res.is_err(), "unsound asm-refines must fail");
}

#[test]
fn fuzz_malformed_truncated_and_deeply_nested_proofs_and_elfs() {
    let mut sys = System::new();
    // 1. Deeply nested parens (512 deep) must return Err(Syntax/DepthExceeded) without stack overflow!
    let mut deep_expr = String::from("(theorem deep :hyps [] :goal ");
    for _ in 0..512 {
        deep_expr.push_str("(not ");
    }
    deep_expr.push_str("true");
    for _ in 0..512 {
        deep_expr.push(')');
    }
    deep_expr.push_str(" :proof (const-eval))");
    assert!(check_script(&mut sys, deep_expr.as_bytes(), false).is_err());

    let mut deep_proof = String::from("(theorem deep2 :hyps [] :goal (= 1 1) :proof ");
    for _ in 0..200 {
        deep_proof.push_str("(case-split true ");
    }
    deep_proof.push_str("(refl)");
    for _ in 0..200 {
        deep_proof.push_str(" (refl))");
    }
    deep_proof.push(')');
    assert!(check_script(&mut sys, deep_proof.as_bytes(), false).is_err());

    // 2. Deterministic seeded mutation & random fuzz corpus (256 hostile scripts).
    let seeds: [&[u8]; 6] = [
        b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (assume 0))",
        b"(theorem t :hyps [(= x 9999999999999999999999999999999999999999)] :goal (= x 0) :proof (farkas [(0 1)] 1))",
        b"(theorem t :hyps [] :goal true :proof (axiom bogus))",
        b"(rv64-refines :isa rv64imc :object \"/nonexistent.o\" :symbol f :params [x] :pre [] :spec x :proofs [(refl)])",
        b"(asm-refines :isa rv64imc :symbol f :code [0xffffffff 0x00000000] :params [x] :pre [] :spec x :proofs [(refl)])",
        b"(((((((((((((((((([[[{{{;;;\0\xff\xfe",
    ];
    let mut rng: u64 = 0x5eed_cafe_beef_1234;
    let next_u64 = |s: &mut u64| -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    };

    for iter in 0..256usize {
        let base = seeds[iter % seeds.len()];
        let mut mutated = base.to_vec();
        let mode = next_u64(&mut rng) % 4;
        match mode {
            0 => {
                // Truncate at random point.
                let cut = (next_u64(&mut rng) as usize) % (mutated.len() + 1);
                mutated.truncate(cut);
            }
            1 => {
                // Corrupt 1..8 random bytes.
                let flips = 1 + ((next_u64(&mut rng) as usize) % 8);
                for _ in 0..flips {
                    if !mutated.is_empty() {
                        let idx = (next_u64(&mut rng) as usize) % mutated.len();
                        mutated[idx] = (next_u64(&mut rng) & 0xff) as u8;
                    }
                }
            }
            2 => {
                // Duplicate random slice.
                if mutated.len() >= 4 {
                    let s = (next_u64(&mut rng) as usize) % (mutated.len() - 2);
                    let e = s + 1 + ((next_u64(&mut rng) as usize) % (mutated.len() - s));
                    let chunk = mutated[s..e].to_vec();
                    mutated.extend_from_slice(&chunk);
                }
            }
            _ => {
                // Pure random bytes.
                mutated.clear();
                let len = 1 + ((next_u64(&mut rng) as usize) % 128);
                for _ in 0..len {
                    mutated.push((next_u64(&mut rng) & 0xff) as u8);
                }
            }
        }
        // Must NEVER panic or hang - always cleanly Ok (if empty/valid) or Err(Reject).
        let _res: Result<_, Reject> = check_script(&mut sys, &mutated, false);
    }

    // 3. Malformed / truncated ELF inputs fed to `read_symbol_code` must cleanly fail without panics.
    let dir = std::env::temp_dir().join("cap-kernel-wave4-elf-fuzz");
    let _ = std::fs::create_dir_all(&dir);
    for iter in 0..64usize {
        let len = (next_u64(&mut rng) as usize) % 512;
        let mut elf = vec![0u8; len];
        for b in &mut elf {
            *b = (next_u64(&mut rng) & 0xff) as u8;
        }
        if iter % 2 == 0 && elf.len() >= 4 {
            elf[0] = 0x7f;
            elf[1] = b'E';
            elf[2] = b'L';
            elf[3] = b'F';
        }
        let p = dir.join(format!("corrupt_{iter}.o"));
        std::fs::write(&p, &elf).unwrap();
        let mut code = CodeBytes::new();
        let r = read_symbol_code(&mut sys, p.to_str().unwrap().as_bytes(), b"f", &mut code);
        assert!(r.is_err(), "corrupt ELF {iter} must be rejected cleanly");
    }
}

#[test]
fn tail_jump_abi_verifies_valid_sibling_jump_and_rejects_forged_stack_or_saved_regs() {
    // Valid tail-call wrapper:
    //   0: addi a0, a0, 1  (0x00150513)
    //   4: jal  zero, 0    (0x0000006f) -- sibling tail-jump at pc=4 with sp==0, ra & s0..s11 intact
    let mut sys = System::new();
    let valid_tail = br#"
(asm-refines :isa rv64imc :symbol tail_ok
  :code [0x00150513 0x0000006f]
  :params [x]
  :pre [(>= x 0) (<= x 100)]
  :callees [(4 :tail true :pre [(>= arg0 1)] :post [(= rv (+ arg0 10))] :ret rv)]
  :spec (+ x 11)
  :proofs [(farkas [(0 1)] 1)
           (eq-split (farkas [(2 :le 1)] 1) (farkas [(2 :ge 1)] 1))])
"#;
    let stats = check_script(&mut sys, valid_tail, false).unwrap_or_else(|e| {
        panic!(
            "valid tail-jump certificate rejected: {}",
            String::from_utf8_lossy(e.message())
        )
    });
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.axioms, 0);

    // Forged #1: leaves stack pointer non-zero (`addi sp, sp, -16` = 0xff010113) before tail jump!
    let forged_sp = br#"
(asm-refines :isa rv64imc :symbol tail_bad_sp
  :code [0xff010113 0x00150513 0x0000006f]
  :params [x]
  :pre [(>= x 0) (<= x 100)]
  :callees [(8 :tail true :pre [(>= arg0 1)] :post [(= rv (+ arg0 10))] :ret rv)]
  :spec (+ x 11)
  :proofs [(farkas [(0 1)] 1)
           (eq-split (farkas [(2 :le 1)] 1) (farkas [(2 :ge 1)] 1))])
"#;
    assert!(
        check_script(&mut sys, forged_sp, false).is_err(),
        "forged tail-jump with nonzero sp MUST be rejected"
    );

    // Forged #2: clobbers callee-saved register `s0` (`addi s0, s0, 1` = 0x00140413) before tail jump!
    let forged_s0 = br#"
(asm-refines :isa rv64imc :symbol tail_bad_s0
  :code [0x00140413 0x00150513 0x0000006f]
  :params [x]
  :pre [(>= x 0) (<= x 100)]
  :callees [(8 :tail true :pre [(>= arg0 1)] :post [(= rv (+ arg0 10))] :ret rv)]
  :spec (+ x 11)
  :proofs [(farkas [(0 1)] 1)
           (eq-split (farkas [(2 :le 1)] 1) (farkas [(2 :ge 1)] 1))])
"#;
    assert!(
        check_script(&mut sys, forged_s0, false).is_err(),
        "forged tail-jump with clobbered s0 MUST be rejected"
    );

    // Forged #3: clobbers `ra` (`addi ra, ra, 1` = 0x00108093) before tail jump!
    let forged_ra = br#"
(asm-refines :isa rv64imc :symbol tail_bad_ra
  :code [0x00108093 0x00150513 0x0000006f]
  :params [x]
  :pre [(>= x 0) (<= x 100)]
  :callees [(8 :tail true :pre [(>= arg0 1)] :post [(= rv (+ arg0 10))] :ret rv)]
  :spec (+ x 11)
  :proofs [(farkas [(0 1)] 1)
           (eq-split (farkas [(2 :le 1)] 1) (farkas [(2 :ge 1)] 1))])
"#;
    assert!(
        check_script(&mut sys, forged_ra, false).is_err(),
        "forged tail-jump with clobbered ra MUST be rejected"
    );
}
