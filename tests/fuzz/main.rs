// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use std::fs;
use std::path::PathBuf;

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::reader::Reader as ElfReader;

fn corpus_files(subdir: &str) -> Vec<PathBuf> {
    let dir = helpers::workspace_root()
        .join("tests/fuzz/corpus")
        .join(subdir);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("missing fuzz corpus {}: {e}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    assert!(
        !files.is_empty(),
        "fuzz corpus {} must be non-empty",
        dir.display()
    );
    files
}

#[test]
fn fuzz_replay_lisp_corpus_and_seeded_mutations_never_panic() {
    let dir = helpers::TempDir::new("fuzz-lisp");
    let mut rng = helpers::SeededRng::new(0xf022_0001);

    for seed_file in corpus_files("lisp") {
        let raw = fs::read(&seed_file).unwrap();
        let mut variants = vec![raw.clone()];
        for _ in 0..8 {
            variants.push(rng.mutate_bytes(&raw));
        }
        for (idx, bytes) in variants.iter().enumerate() {
            let p = dir.path.join(format!("m_{idx}.lisp"));
            fs::write(&p, bytes).unwrap();
            let mut system = System::new();
            let f = system
                .open(p.to_str().unwrap().as_bytes(), Access::Read)
                .ok()
                .unwrap();
            let input = Input::new(&mut system, f, None, 16).ok().unwrap();
            let mut nodes = Nodes::new(&mut system, dir.path.to_str().unwrap().as_bytes(), 16)
                .ok()
                .unwrap();
            let mut reader = Reader::new(input, 0, Limits::new());
            for _ in 0..64 {
                match reader.run(&mut system, &mut nodes) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(_) => {
                        if reader.recover(&mut system).is_err() {
                            break;
                        }
                    }
                }
            }
            system.close(f);
            nodes.finish(&mut system);
        }
    }
}

#[test]
fn fuzz_replay_elf_corpus_and_seeded_mutations_never_panic() {
    let dir = helpers::TempDir::new("fuzz-elf");
    let mut rng = helpers::SeededRng::new(0xf022_0002);

    for seed_file in corpus_files("elf") {
        let raw = fs::read(&seed_file).unwrap();
        let mut variants = vec![raw.clone()];
        for _ in 0..8 {
            variants.push(rng.mutate_bytes(&raw));
        }
        for (idx, bytes) in variants.iter().enumerate() {
            let p = dir.path.join(format!("m_{idx}.elf"));
            fs::write(&p, bytes).unwrap();
            let mut system = System::new();
            let f = system
                .open(p.to_str().unwrap().as_bytes(), Access::Read)
                .ok()
                .unwrap();
            let mut input = Input::new(&mut system, f, None, 4).ok().unwrap();
            let _ = ElfReader::new(&mut system, &mut input, 0);
            input.finish();
            system.close(f);
        }
    }
}

#[test]
fn fuzz_replay_c_and_proof_corpora_offline_clean_exit() {
    for seed_file in corpus_files("c") {
        let (code, _, _) = helpers::run_bin(
            "cap-lang-cc",
            &[
                "import",
                "--target",
                "rv64imac",
                seed_file.to_str().unwrap(),
            ],
        )
        .expect("cap-lang-cc must be built");
        assert!(
            code == 0 || code == 1 || code == 2,
            "unexpected exit code {code} on {}",
            seed_file.display()
        );
    }
    for seed_file in corpus_files("proof") {
        let (code, _, _) = helpers::run_bin("cap-kernel", &[seed_file.to_str().unwrap()])
            .expect("cap-kernel must be built");
        assert_ne!(
            code,
            0,
            "malformed/axiom proof {} must be rejected by cap-kernel",
            seed_file.display()
        );
    }
}

#[test]
fn fuzz_malformed_inputs_across_cc_lisp_ld_riscv_and_lsp_never_panic_or_hang() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let dir = helpers::TempDir::new("fuzz-wave5-binaries");
    let mut rng = helpers::SeededRng::new(0xbadc_0ffe_2026);
    let bin_dir = helpers::workspace_root().join("target/debug");

    // 1. Corrupt `.lisp` inputs fed to `cap-lisp check`.
    let bad_lisps: [&[u8]; 4] = [
        b"(ns broken (defn f [x u32] u32 ((((",
        b"(defn f [x (ptr (ptr (ptr] u32 x))",
        b"\x00\xff\xfe(ns x)(defn a []",
        b"(ns x)(defn f [a u32] u32 (add.wrap a 999999999999999999999999999999))",
    ];
    for (i, raw) in bad_lisps.iter().enumerate() {
        let p = dir.path.join(format!("bad_{i}.lisp"));
        fs::write(&p, raw).unwrap();
        if let Some((code, _, _)) = helpers::run_bin(
            "cap-lisp",
            &[
                "check",
                "--temp-dir",
                dir.path.to_str().unwrap(),
                p.to_str().unwrap(),
            ],
        ) {
            assert!(
                code == 0 || code == 1 || code == 2,
                "cap-lisp panicked/crashed with code {code}"
            );
        }
    }

    // 2. Corrupt `.c` inputs fed to `cap-lang-cc import`.
    let bad_cs: [&[u8]; 3] = [
        b"int f(int x { return (((((x + ; }",
        b"struct S { int a[999999999999999999999]; };",
        b"#define A A A A\nint g(void) { return A; }",
    ];
    for (i, raw) in bad_cs.iter().enumerate() {
        let p = dir.path.join(format!("bad_{i}.c"));
        fs::write(&p, raw).unwrap();
        if let Some((code, _, _)) = helpers::run_bin(
            "cap-lang-cc",
            &["import", "--target", "rv64imac", p.to_str().unwrap()],
        ) {
            assert!(
                code == 0 || code == 1 || code == 2,
                "cap-lang-cc panicked/crashed with code {code}"
            );
        }
    }

    // 3. Corrupt/truncated ELF headers & relocation tables fed to `cap-ld` and `cap-riscv`.
    for i in 0..8usize {
        let mut elf = vec![0u8; 64 + (rng.next_range(128) as usize)];
        for b in &mut elf {
            *b = (rng.next_range(256)) as u8;
        }
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // little-endian
        let p = dir.path.join(format!("bad_{i}.o"));
        let out_elf = dir.path.join(format!("bad_{i}.elf"));
        fs::write(&p, &elf).unwrap();
        if let Some((code, _, _)) = helpers::run_bin(
            "cap-ld",
            &[
                "--temp-dir",
                dir.path.to_str().unwrap(),
                "-o",
                out_elf.to_str().unwrap(),
                p.to_str().unwrap(),
            ],
        ) {
            assert!(
                code == 1 || code == 2,
                "cap-ld must cleanly reject corrupt ELF with 1/2, got {code}"
            );
        }
        if let Some((code, _, _)) = helpers::run_bin("cap-riscv", &[p.to_str().unwrap()]) {
            assert!(
                code > 0 && code != 101 && code < 128,
                "cap-riscv must cleanly reject corrupt ELF without panicking/crashing, got {code}"
            );
        }
    }

    // 4. Malformed & truncated JSON-RPC `Content-Length` frames fed to `cap-lsp`.
    let lsp_bin = bin_dir.join("cap-lsp");
    if lsp_bin.is_file() {
        let bad_frames: [&[u8]; 3] = [
            b"Content-Length: 99999999\r\n\r\n{\"jsonrpc\":\"2.0\"",
            b"Content-Length: notanumber\r\n\r\n{}",
            b"Content-Length: 5\r\n\r\n{{{{{\x00",
        ];
        for frame in bad_frames {
            let mut child = Command::new(&lsp_bin)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let _ = child.stdin.take().unwrap().write_all(frame);
            let out = child.wait_with_output().unwrap();
            let code = out.status.code().unwrap_or(-1);
            assert!(
                code == 0 || code == 1 || code == 2,
                "cap-lsp must exit cleanly on malformed JSON-RPC frame, got {code}"
            );
        }
    }
}
