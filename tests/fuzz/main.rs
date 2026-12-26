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
