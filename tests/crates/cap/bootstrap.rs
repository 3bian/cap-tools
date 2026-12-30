// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

mod harness;

use harness::{bin, cap, elf, scratch, text};

struct SharedRv64Core {
    lib_common: PathBuf,
    lib_elf: PathBuf,
    lib_riscv: PathBuf,
    lib_kernel: PathBuf,
    bin_kernel: PathBuf,
}

static SHARED_RV64_CORE: OnceLock<SharedRv64Core> = OnceLock::new();

fn shared_rv64_core(root: &Path) -> &'static SharedRv64Core {
    SHARED_RV64_CORE.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rv64-bootstrap-shared");
        let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rv64-bootstrap-cache");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let cache_s = cache.to_string_lossy().into_owned();

        let lib_common = dir.join("libcap_common.a");
        let lib_elf = dir.join("libcap_common_elf.a");
        let lib_riscv = dir.join("libcap_common_riscv.a");
        let lib_kernel = dir.join("libcap_kernel.a");
        let bin_kernel = dir.join("cap-kernel");

        let s_common = lib_common.to_string_lossy().into_owned();
        let s_elf = lib_elf.to_string_lossy().into_owned();
        let s_riscv = lib_riscv.to_string_lossy().into_owned();
        let s_kernel_a = lib_kernel.to_string_lossy().into_owned();
        let s_kernel = bin_kernel.to_string_lossy().into_owned();

        let ext_common = format!("cap_common={s_common}");
        let ext_elf = format!("cap_common_elf={s_elf}");
        let ext_riscv = format!("cap_common_riscv={s_riscv}");
        let ext_kernel = format!("cap_kernel={s_kernel_a}");

        let r = cap(
            root,
            &[
                "build",
                "--target",
                "rv64imac",
                "--cache-dir",
                &cache_s,
                "--crate-type",
                "lib",
                "--crate-name",
                "cap_common",
                "-o",
                &s_common,
                "crates/cap-common/src/lib.rs",
            ],
        );
        assert_eq!(r.status.code(), Some(0), "cap-common: {}", text(&r.stderr));

        let r = cap(
            root,
            &[
                "build",
                "--target",
                "rv64imac",
                "--cache-dir",
                &cache_s,
                "--crate-type",
                "lib",
                "--crate-name",
                "cap_common_elf",
                "--extern",
                &ext_common,
                "-o",
                &s_elf,
                "crates/cap-common-elf/src/lib.rs",
            ],
        );
        assert_eq!(
            r.status.code(),
            Some(0),
            "cap-common-elf: {}",
            text(&r.stderr)
        );

        let r = cap(
            root,
            &[
                "build",
                "--target",
                "rv64imac",
                "--cache-dir",
                &cache_s,
                "--crate-type",
                "lib",
                "--crate-name",
                "cap_common_riscv",
                "--extern",
                &ext_common,
                "-o",
                &s_riscv,
                "crates/cap-common-riscv/src/lib.rs",
            ],
        );
        assert_eq!(
            r.status.code(),
            Some(0),
            "cap-common-riscv: {}",
            text(&r.stderr)
        );

        let r = cap(
            root,
            &[
                "build",
                "--target",
                "rv64imac",
                "--cache-dir",
                &cache_s,
                "--crate-type",
                "lib",
                "--crate-name",
                "cap_kernel",
                "--extern",
                &ext_common,
                "--extern",
                &ext_elf,
                "--extern",
                &ext_riscv,
                "-o",
                &s_kernel_a,
                "crates/cap-kernel/src/lib.rs",
            ],
        );
        assert_eq!(
            r.status.code(),
            Some(0),
            "cap-kernel lib: {}",
            text(&r.stderr)
        );

        let r = cap(
            root,
            &[
                "build",
                "--target",
                "rv64imac",
                "--cache-dir",
                &cache_s,
                "--crate-type",
                "bin",
                "--crate-name",
                "cap_kernel_bin",
                "--extern",
                &ext_common,
                "--extern",
                &ext_elf,
                "--extern",
                &ext_riscv,
                "--extern",
                &ext_kernel,
                "-o",
                &s_kernel,
                "crates/cap-kernel/src/main.rs",
            ],
        );
        assert_eq!(
            r.status.code(),
            Some(0),
            "cap-kernel bin: {}",
            text(&r.stderr)
        );
        assert_eq!(
            elf(&std::fs::read(&bin_kernel).unwrap()),
            (true, true, true, false),
            "cap-kernel is a static RV64 ELF executable"
        );

        SharedRv64Core {
            lib_common,
            lib_elf,
            lib_riscv,
            lib_kernel,
            bin_kernel,
        }
    })
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn has_qemu_riscv64() -> bool {
    Command::new("qemu-riscv64")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn stage2_self_compiles_cap_tools_to_rv64() {
    let root = workspace_root();
    let dir = scratch("bootstrap-rv64");
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rv64-bootstrap-cache");
    std::fs::create_dir_all(&cache).unwrap();

    let cache_s = cache.to_string_lossy().into_owned();
    let core = shared_rv64_core(&root);
    let bin_kernel = core.bin_kernel.clone();
    let lib_query = dir.join("libcap_query.a");
    let bin_query = dir.join("cap-query");

    let s_common = core.lib_common.to_string_lossy().into_owned();
    let s_elf = core.lib_elf.to_string_lossy().into_owned();
    let s_riscv = core.lib_riscv.to_string_lossy().into_owned();
    let s_kernel_a = core.lib_kernel.to_string_lossy().into_owned();
    let s_query_a = lib_query.to_string_lossy().into_owned();
    let s_query = bin_query.to_string_lossy().into_owned();

    let ext_common = format!("cap_common={s_common}");
    let ext_elf = format!("cap_common_elf={s_elf}");
    let ext_riscv = format!("cap_common_riscv={s_riscv}");
    let ext_kernel = format!("cap_kernel={s_kernel_a}");
    let ext_query = format!("cap_query={s_query_a}");

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_query",
            "--extern",
            &ext_common,
            "-o",
            &s_query_a,
            "crates/cap-query/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-query lib: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "bin",
            "--crate-name",
            "cap_query_bin",
            "--extern",
            &ext_common,
            "--extern",
            &ext_query,
            "-o",
            &s_query,
            "crates/cap-query/src/main.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-query bin: {}",
        text(&r.stderr)
    );
    assert_eq!(
        elf(&std::fs::read(&bin_query).unwrap()),
        (true, true, true, false),
        "cap-query is a static RV64 ELF executable"
    );

    let lib_prove = dir.join("libcap_prove.a");
    let bin_prove = dir.join("cap-prove");
    let s_prove_a = lib_prove.to_string_lossy().into_owned();
    let s_prove = bin_prove.to_string_lossy().into_owned();
    let ext_prove = format!("cap_prove={s_prove_a}");

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_prove",
            "--extern",
            &ext_kernel,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "--extern",
            &ext_common,
            "-o",
            &s_prove_a,
            "crates/cap-prove/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-prove lib: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "bin",
            "--crate-name",
            "cap_prove_bin",
            "--extern",
            &ext_prove,
            "--extern",
            &ext_kernel,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "--extern",
            &ext_common,
            "-o",
            &s_prove,
            "crates/cap-prove/src/main.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-prove bin: {}",
        text(&r.stderr)
    );
    assert_eq!(
        elf(&std::fs::read(&bin_prove).unwrap()),
        (true, true, true, false),
        "cap-prove is a static RV64 ELF executable"
    );

    if !has_qemu_riscv64() {
        return;
    }

    let valid_proof = dir.join("valid.proof.lisp");
    std::fs::write(
        &valid_proof,
        br#"(theorem inc-post
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(2 :ge 1)] 1))
(theorem clamp-bounds
  :hyps [(<= lo hi)]
  :goal (and (>= (ite (< x lo) lo (ite (> x hi) hi x)) lo)
             (<= (ite (< x lo) lo (ite (> x hi) hi x)) hi))
  :proof (and-intro
           (ite-branch (< x lo)
             (farkas [] 1)
             (ite-branch (> x hi)
               (farkas [(0 1)] 1)
               (farkas [(1 1)] 1)))
           (ite-branch (< x lo)
             (farkas [(0 1)] 1)
             (ite-branch (> x hi)
               (farkas [] 1)
               (farkas [(2 1)] 1)))))
"#,
    )
    .unwrap();
    let forged_proof = dir.join("forged.proof.lisp");
    std::fs::write(
        &forged_proof,
        br#"(theorem forged-coeff
  :hyps [(>= x 0)]
  :goal (>= x 10)
  :proof (farkas [(0 1)] 1))
"#,
    )
    .unwrap();

    let host_kernel = bin().join("cap-kernel");
    for (proof, want_code) in [(&valid_proof, 0), (&forged_proof, 1)] {
        let host = Command::new(&host_kernel).arg(proof).output().unwrap();
        let rv64 = Command::new("qemu-riscv64")
            .arg(&bin_kernel)
            .arg(proof)
            .output()
            .unwrap();
        assert_eq!(host.status.code(), Some(want_code));
        assert_eq!(rv64.status.code(), Some(want_code));
        assert_eq!(rv64.stdout, host.stdout, "cap-kernel stdout mismatch");
        assert_eq!(rv64.stderr, host.stderr, "cap-kernel stderr mismatch");
    }
    for extra_args in [
        vec!["--show", "inc-post", valid_proof.to_str().unwrap()],
        vec!["--hashes", valid_proof.to_str().unwrap()],
    ] {
        let host = Command::new(&host_kernel)
            .args(&extra_args)
            .output()
            .unwrap();
        let rv64 = Command::new("qemu-riscv64")
            .arg(&bin_kernel)
            .args(&extra_args)
            .output()
            .unwrap();
        assert_eq!(host.status.code(), Some(0), "{}", text(&host.stderr));
        assert_eq!(rv64.status.code(), Some(0), "{}", text(&rv64.stderr));
        assert_eq!(
            rv64.stdout, host.stdout,
            "cap-kernel {extra_args:?} stdout mismatch"
        );
        assert_eq!(
            rv64.stderr, host.stderr,
            "cap-kernel {extra_args:?} stderr mismatch"
        );
    }

    let track2_src = dir.join("track2.lisp");
    std::fs::write(
        &track2_src,
        br#"(ns track2 {:stage :checked})
(defn double_sum
  {:total true, :pre [(>= n 0) (<= n 1000)], :post [(= result (* 2 n))]}
  [n i32] i32
  (let [i 0 acc 0]
    (while {:invariant (and (>= i 0) (and (<= i n) (= acc (* 2 i))))
            :decreases (- n i)}
      (< i n)
      (set! acc (+ acc 2))
      (set! i (+ i 1)))
    acc))
(defn align_and_copy
  {:pre [(>= ptr 0) (= (band ptr 7) 0) (>= idx 0) (>= n 0) (<= (+ src n) dst)],
   :post [(>= result 0)]}
  [ptr i64 idx i64 src i64 dst i64 n i64] i64
  (begin
    (unsafe {:ignore :alignment :align 8} (deref (+ ptr (* idx 8))))
    (unsafe {:ignore :aliasing} (copy-bytes dst src n))
    0))
"#,
    )
    .unwrap();
    let host_cert = dir.join("track2.host.proof.lisp");
    let rv64_cert = dir.join("track2.rv64.proof.lisp");
    let host_prove = bin().join("cap-prove");
    let host_p = Command::new(&host_prove)
        .args([
            "--emit-proofs",
            host_cert.to_str().unwrap(),
            track2_src.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let rv64_p = Command::new("qemu-riscv64")
        .arg(&bin_prove)
        .args([
            "--emit-proofs",
            rv64_cert.to_str().unwrap(),
            track2_src.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(host_p.status.code(), Some(0), "{}", text(&host_p.stderr));
    assert_eq!(rv64_p.status.code(), Some(0), "{}", text(&rv64_p.stderr));
    assert_eq!(rv64_p.stdout, host_p.stdout, "cap-prove stdout mismatch");
    assert_eq!(rv64_p.stderr, host_p.stderr, "cap-prove stderr mismatch");
    assert_eq!(
        std::fs::read(&rv64_cert).unwrap(),
        std::fs::read(&host_cert).unwrap(),
        "cap-prove proof certificate mismatch between host and RV64"
    );
    let rv64_k = Command::new("qemu-riscv64")
        .arg(&bin_kernel)
        .arg(&rv64_cert)
        .output()
        .unwrap();
    assert_eq!(rv64_k.status.code(), Some(0), "{}", text(&rv64_k.stderr));

    let demo = dir.join("demo.lisp");
    std::fs::write(
        &demo,
        b"(ns demo)\n(defn add [a i32, b i32] i32 (add.trap a b))\n(defn main [] i32 (add 20 22))\n",
    )
    .unwrap();
    let stmt = r#"(select [id kind] {:from node, :where (eq kind "symbol"), :order-by id})"#;
    let host_query = bin().join("cap-query");
    let host = Command::new(&host_query)
        .args(["--source", demo.to_str().unwrap(), stmt])
        .output()
        .unwrap();
    let rv64 = Command::new("qemu-riscv64")
        .arg(&bin_query)
        .args(["--source", demo.to_str().unwrap(), stmt])
        .output()
        .unwrap();
    assert_eq!(host.status.code(), Some(0), "{}", text(&host.stderr));
    assert_eq!(rv64.status.code(), Some(0), "{}", text(&rv64.stderr));
    assert_eq!(rv64.stdout, host.stdout, "cap-query stdout mismatch");
    assert_eq!(rv64.stderr, host.stderr, "cap-query stderr mismatch");
}

fn build_core_kernel_once(root: &Path, out_dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let build_dir = out_dir.join("build");
    std::fs::create_dir_all(&build_dir).unwrap();
    let build_s = build_dir.to_string_lossy().into_owned();

    let lib_common = out_dir.join("libcap_common.a");
    let lib_elf = out_dir.join("libcap_common_elf.a");
    let lib_riscv = out_dir.join("libcap_common_riscv.a");
    let lib_kernel = out_dir.join("libcap_kernel.a");
    let bin_kernel = out_dir.join("cap-kernel");

    let s_common = lib_common.to_string_lossy().into_owned();
    let s_elf = lib_elf.to_string_lossy().into_owned();
    let s_riscv = lib_riscv.to_string_lossy().into_owned();
    let s_kernel_a = lib_kernel.to_string_lossy().into_owned();
    let s_kernel = bin_kernel.to_string_lossy().into_owned();

    let ext_common = format!("cap_common={s_common}");
    let ext_elf = format!("cap_common_elf={s_elf}");
    let ext_riscv = format!("cap_common_riscv={s_riscv}");
    let ext_kernel = format!("cap_kernel={s_kernel_a}");

    let r = cap(
        root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--no-cache",
            "--build-dir",
            &build_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common",
            "-o",
            &s_common,
            "crates/cap-common/src/lib.rs",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "cap-common: {}", text(&r.stderr));

    let r = cap(
        root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--no-cache",
            "--build-dir",
            &build_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common_elf",
            "--extern",
            &ext_common,
            "-o",
            &s_elf,
            "crates/cap-common-elf/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-common-elf: {}",
        text(&r.stderr)
    );

    let r = cap(
        root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--no-cache",
            "--build-dir",
            &build_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common_riscv",
            "--extern",
            &ext_common,
            "-o",
            &s_riscv,
            "crates/cap-common-riscv/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-common-riscv: {}",
        text(&r.stderr)
    );

    let r = cap(
        root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--no-cache",
            "--build-dir",
            &build_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_kernel",
            "--extern",
            &ext_common,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "-o",
            &s_kernel_a,
            "crates/cap-kernel/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-kernel lib: {}",
        text(&r.stderr)
    );

    let r = cap(
        root,
        &[
            "build",
            "--target",
            "rv64imac",
            "--no-cache",
            "--build-dir",
            &build_s,
            "--crate-type",
            "bin",
            "--crate-name",
            "cap_kernel_bin",
            "--extern",
            &ext_common,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "--extern",
            &ext_kernel,
            "-o",
            &s_kernel,
            "crates/cap-kernel/src/main.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-kernel bin: {}",
        text(&r.stderr)
    );
    assert_eq!(
        elf(&std::fs::read(&bin_kernel).unwrap()),
        (true, true, true, false),
        "cap-kernel must be a static RV64 ELF executable"
    );

    (lib_common, lib_kernel, bin_kernel)
}

#[test]
fn stage1_vs_stage2_deterministic_bootstrap_cap_common_and_cap_kernel() {
    let root = workspace_root();
    let dir = scratch("bootstrap-determinism");
    let run_a = dir.join("stage2-a");
    let run_b = dir.join("stage2-b");
    std::fs::create_dir_all(&run_a).unwrap();
    std::fs::create_dir_all(&run_b).unwrap();

    // Two independent fresh `--no-cache` self-hosted builds of cap-common and cap-kernel.
    let (common_a, kernel_lib_a, kernel_bin_a) = build_core_kernel_once(&root, &run_a);
    let (common_b, kernel_lib_b, kernel_bin_b) = build_core_kernel_once(&root, &run_b);

    assert_eq!(
        std::fs::read(&common_a).unwrap(),
        std::fs::read(&common_b).unwrap(),
        "libcap_common.a must be byte-for-byte deterministic across fresh --no-cache builds"
    );
    assert_eq!(
        std::fs::read(&kernel_lib_a).unwrap(),
        std::fs::read(&kernel_lib_b).unwrap(),
        "libcap_kernel.a must be byte-for-byte deterministic across fresh --no-cache builds"
    );
    assert_eq!(
        std::fs::read(&kernel_bin_a).unwrap(),
        std::fs::read(&kernel_bin_b).unwrap(),
        "self-hosted RV64 cap-kernel ELF must be byte-for-byte deterministic across fresh --no-cache builds"
    );

    if !has_qemu_riscv64() {
        return;
    }

    let valid_proof = dir.join("valid.proof.lisp");
    std::fs::write(
        &valid_proof,
        br#"(theorem inc-post
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(2 :ge 1)] 1))
"#,
    )
    .unwrap();
    let forged_proof = dir.join("forged.proof.lisp");
    std::fs::write(
        &forged_proof,
        br#"(theorem forged-coeff
  :hyps [(>= x 0)]
  :goal (>= x 10)
  :proof (farkas [(0 1)] 1))
"#,
    )
    .unwrap();

    let host_kernel = bin().join("cap-kernel");

    // 1. Valid proof: exit 0, `:axioms 0`, byte-for-byte stdout/stderr parity.
    let h_valid = Command::new(&host_kernel).arg(&valid_proof).output().unwrap();
    let q_valid = Command::new("qemu-riscv64")
        .arg(&kernel_bin_a)
        .arg(&valid_proof)
        .output()
        .unwrap();
    assert_eq!(h_valid.status.code(), Some(0), "{}", text(&h_valid.stderr));
    assert_eq!(q_valid.status.code(), Some(0), "{}", text(&q_valid.stderr));
    assert!(
        text(&q_valid.stdout).contains(":axioms 0")
            || text(&q_valid.stderr).contains(":axioms 0"),
        "expected :axioms 0 from Stage-2 cap-kernel:\nstdout: {}\nstderr: {}",
        text(&q_valid.stdout),
        text(&q_valid.stderr)
    );
    assert_eq!(q_valid.stdout, h_valid.stdout, "valid proof stdout mismatch");
    assert_eq!(q_valid.stderr, h_valid.stderr, "valid proof stderr mismatch");

    // 2. Forged proof: exit 1, byte-for-byte stdout/stderr parity.
    let h_forged = Command::new(&host_kernel).arg(&forged_proof).output().unwrap();
    let q_forged = Command::new("qemu-riscv64")
        .arg(&kernel_bin_a)
        .arg(&forged_proof)
        .output()
        .unwrap();
    assert_eq!(h_forged.status.code(), Some(1));
    assert_eq!(q_forged.status.code(), Some(1));
    assert_eq!(q_forged.stdout, h_forged.stdout, "forged proof stdout mismatch");
    assert_eq!(q_forged.stderr, h_forged.stderr, "forged proof stderr mismatch");

    // 3. `--show inc-post` and `--hashes`: exit 0, byte-for-byte stdout/stderr parity.
    for args in [
        vec!["--show", "inc-post", valid_proof.to_str().unwrap()],
        vec!["--hashes", valid_proof.to_str().unwrap()],
    ] {
        let h = Command::new(&host_kernel).args(&args).output().unwrap();
        let q = Command::new("qemu-riscv64")
            .arg(&kernel_bin_a)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(h.status.code(), Some(0), "host {args:?}: {}", text(&h.stderr));
        assert_eq!(q.status.code(), Some(0), "rv64 {args:?}: {}", text(&q.stderr));
        assert_eq!(q.stdout, h.stdout, "{args:?} stdout mismatch");
        assert_eq!(q.stderr, h.stderr, "{args:?} stderr mismatch");
    }
}

#[test]
#[ignore]
fn stage2_self_compiles_full_cap_toolchain_to_rv64() {
    let root = workspace_root();
    let dir = scratch("bootstrap-rv64-full");
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rv64-bootstrap-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let cache_s = cache.to_string_lossy().into_owned();

    let build_lib = |name: &str, src: &str, externs: &[String]| -> String {
        let out = dir.join(format!("lib{name}.a"));
        let out_s = out.to_string_lossy().into_owned();
        let mut args: Vec<&str> = vec![
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            name,
        ];
        for e in externs {
            args.push("--extern");
            args.push(e);
        }
        args.push("-o");
        args.push(&out_s);
        args.push(src);
        let r = cap(&root, &args);
        assert_eq!(r.status.code(), Some(0), "{name}: {}", text(&r.stderr));
        format!("{name}={out_s}")
    };

    let core = shared_rv64_core(&root);
    let e_common = format!("cap_common={}", core.lib_common.to_string_lossy());
    let e_elf = format!("cap_common_elf={}", core.lib_elf.to_string_lossy());
    let e_riscv = format!("cap_common_riscv={}", core.lib_riscv.to_string_lossy());
    let e_query = build_lib(
        "cap_query",
        "crates/cap-query/src/lib.rs",
        std::slice::from_ref(&e_common),
    );
    let e_kernel = format!("cap_kernel={}", core.lib_kernel.to_string_lossy());
    let e_ld = build_lib(
        "cap_ld",
        "crates/cap-ld/src/lib.rs",
        &[e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    let e_as = build_lib(
        "cap_as",
        "crates/cap-as/src/lib.rs",
        &[e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    let e_lisp = build_lib(
        "cap_lisp",
        "crates/cap-lisp/src/lib.rs",
        &[e_riscv.clone(), e_common.clone()],
    );
    let e_opt = build_lib(
        "cap_opt",
        "crates/cap-opt/src/lib.rs",
        &[e_lisp.clone(), e_riscv.clone(), e_common.clone()],
    );
    let e_rustc = build_lib(
        "cap_lang_rustc",
        "crates/cap-lang-rustc/src/lib.rs",
        std::slice::from_ref(&e_common),
    );
    let e_asm = build_lib(
        "cap_lang_asm",
        "crates/cap-lang-asm/src/lib.rs",
        &[
            e_as.clone(),
            e_elf.clone(),
            e_riscv.clone(),
            e_common.clone(),
        ],
    );
    let e_infer = build_lib(
        "cap_infer",
        "crates/cap-infer/src/lib.rs",
        std::slice::from_ref(&e_common),
    );
    let e_compat = build_lib(
        "cap_compat",
        "crates/cap-compat/src/lib.rs",
        &[e_elf.clone(), e_infer.clone(), e_common.clone()],
    );
    let e_cc = build_lib(
        "cap_lang_cc",
        "crates/cap-lang-cc/src/lib.rs",
        &[e_infer.clone(), e_common.clone()],
    );
    let e_prove = build_lib(
        "cap_prove",
        "crates/cap-prove/src/lib.rs",
        &[
            e_kernel.clone(),
            e_elf.clone(),
            e_riscv.clone(),
            e_common.clone(),
        ],
    );
    let build_bin = |out_name: &str, crate_name: &str, src: &str, externs: &[String]| -> PathBuf {
        let out = dir.join(out_name);
        let out_s = out.to_string_lossy().into_owned();
        let mut args: Vec<&str> = vec![
            "build",
            "--target",
            "rv64imac",
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "bin",
            "--crate-name",
            crate_name,
        ];
        for e in externs {
            args.push("--extern");
            args.push(e);
        }
        args.push("-o");
        args.push(&out_s);
        args.push(src);
        let r = cap(&root, &args);
        assert_eq!(
            r.status.code(),
            Some(0),
            "{out_name} bin: {}",
            text(&r.stderr)
        );
        assert_eq!(
            elf(&std::fs::read(&out).unwrap()),
            (true, true, true, false),
            "{out_name} is a static RV64 ELF executable"
        );
        out
    };

    let e_make = build_lib(
        "cap_make",
        "crates/cap-make/src/lib.rs",
        std::slice::from_ref(&e_common),
    );
    let e_inspect = build_lib(
        "cap_inspect",
        "crates/cap-inspect/src/lib.rs",
        &[e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    // `crates/cap` is a pure frontend router depending strictly on `cap-common`
    // and spawning standalone sibling `cap-*` binaries (`ALL-023`).
    let e_cap = build_lib(
        "cap",
        "crates/cap/src/lib.rs",
        std::slice::from_ref(&e_common),
    );

    let bin_cap = build_bin(
        "cap",
        "cap_bin",
        "crates/cap/src/main.rs",
        &[e_cap, e_common.clone()],
    );
    let _ = build_bin(
        "cap-make",
        "cap_make_bin",
        "crates/cap-make/src/main.rs",
        &[e_make, e_common.clone()],
    );
    let _ = build_bin(
        "cap-inspect",
        "cap_inspect_bin",
        "crates/cap-inspect/src/main.rs",
        &[e_inspect, e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    let _ = build_bin(
        "cap-lang-rustc",
        "cap_lang_rustc_bin",
        "crates/cap-lang-rustc/src/main.rs",
        &[e_rustc, e_common.clone()],
    );
    let _ = build_bin(
        "cap-lang-cc",
        "cap_lang_cc_bin",
        "crates/cap-lang-cc/src/main.rs",
        &[e_cc, e_infer.clone(), e_common.clone()],
    );
    let _ = build_bin(
        "cap-lisp",
        "cap_lisp_bin",
        "crates/cap-lisp/src/main.rs",
        &[e_lisp.clone(), e_riscv.clone(), e_common.clone()],
    );
    let _ = build_bin(
        "cap-opt",
        "cap_opt_bin",
        "crates/cap-opt/src/main.rs",
        &[e_opt, e_lisp, e_riscv.clone(), e_common.clone()],
    );
    let _ = build_bin(
        "cap-as",
        "cap_as_bin",
        "crates/cap-as/src/main.rs",
        &[e_as, e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    let _ = build_bin(
        "cap-ld",
        "cap_ld_bin",
        "crates/cap-ld/src/main.rs",
        &[e_ld, e_elf.clone(), e_riscv.clone(), e_common.clone()],
    );
    let _ = (&e_asm, &e_compat, &e_prove, &e_kernel, &e_query);

    if !has_qemu_riscv64() {
        return;
    }

    let sample = dir.join("stage3_sample.rs");
    std::fs::write(
        &sample,
        b"fn sum_to(n: i64) -> i64 { let mut s = 0; let mut i = 0; while i < n { s += i; i += 1; } s }\nfn main() { let _ = sum_to(10); }\n",
    )
    .unwrap();
    let host_out = dir.join("stage3_host");
    let rv64_out = dir.join("stage3_rv64");
    let h = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            sample.to_str().unwrap(),
            "-o",
            host_out.to_str().unwrap(),
        ],
    );
    assert_eq!(h.status.code(), Some(0), "host stage3: {}", text(&h.stderr));
    let q = Command::new("qemu-riscv64")
        .arg(&bin_cap)
        .args([
            "build",
            "--target",
            "rv64imac",
            sample.to_str().unwrap(),
            "-o",
            rv64_out.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(q.status.code(), Some(0), "rv64 stage3: {}", text(&q.stderr));
    assert_eq!(
        std::fs::read(&rv64_out).unwrap(),
        std::fs::read(&host_out).unwrap(),
        "Stage-3 RV64 Rust ELF output must be byte-identical between host cap and RV64 cap"
    );

    let c_sample = dir.join("stage3_sample.c");
    std::fs::write(
        &c_sample,
        b"int tri(int n) { int s = 0; for (int i = 1; i <= n; i++) s += i; return s; }\nint main(void) { return tri(9) == 45 ? 0 : 1; }\n",
    )
    .unwrap();
    let c_host = dir.join("stage3_c_host");
    let c_rv64 = dir.join("stage3_c_rv64");
    let hc = cap(
        &root,
        &[
            "build",
            "--target",
            "rv64imac",
            c_sample.to_str().unwrap(),
            "-o",
            c_host.to_str().unwrap(),
        ],
    );
    assert_eq!(
        hc.status.code(),
        Some(0),
        "host stage3 C: {}",
        text(&hc.stderr)
    );
    let qc = Command::new("qemu-riscv64")
        .arg(&bin_cap)
        .args([
            "build",
            "--target",
            "rv64imac",
            c_sample.to_str().unwrap(),
            "-o",
            c_rv64.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(
        qc.status.code(),
        Some(0),
        "rv64 stage3 C: {}",
        text(&qc.stderr)
    );
    assert_eq!(
        std::fs::read(&c_rv64).unwrap(),
        std::fs::read(&c_host).unwrap(),
        "Stage-3 RV64 C ELF output must be byte-identical between host cap and RV64 cap"
    );
    let rc = Command::new("qemu-riscv64").arg(&c_rv64).output().unwrap();
    assert_eq!(rc.status.code(), Some(0), "Stage-3 C ELF execution failed");
}

#[test]
fn stage2_self_compiles_cap_kernel_to_purecap_rv64y() {
    let root = workspace_root();
    let dir = scratch("bootstrap-rv64y");
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rv64y-bootstrap-cache");
    std::fs::create_dir_all(&cache).unwrap();

    let cache_s = cache.to_string_lossy().into_owned();
    let lib_common = dir.join("libcap_common.a");
    let lib_elf = dir.join("libcap_common_elf.a");
    let lib_riscv = dir.join("libcap_common_riscv.a");
    let lib_kernel = dir.join("libcap_kernel.a");
    let bin_kernel = dir.join("cap-kernel-rv64y");

    let s_common = lib_common.to_string_lossy().into_owned();
    let s_elf = lib_elf.to_string_lossy().into_owned();
    let s_riscv = lib_riscv.to_string_lossy().into_owned();
    let s_kernel_a = lib_kernel.to_string_lossy().into_owned();
    let s_kernel = bin_kernel.to_string_lossy().into_owned();

    let ext_common = format!("cap_common={s_common}");
    let ext_elf = format!("cap_common_elf={s_elf}");
    let ext_riscv = format!("cap_common_riscv={s_riscv}");
    let ext_kernel = format!("cap_kernel={s_kernel_a}");

    let target = "rv64imafdcy_zicsr_zifencei";
    let draft = "y=0.9.10";

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common",
            "-o",
            &s_common,
            "crates/cap-common/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "rv64y cap-common: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common_elf",
            "--extern",
            &ext_common,
            "-o",
            &s_elf,
            "crates/cap-common-elf/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "rv64y cap-common-elf: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_common_riscv",
            "--extern",
            &ext_common,
            "-o",
            &s_riscv,
            "crates/cap-common-riscv/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "rv64y cap-common-riscv: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "lib",
            "--crate-name",
            "cap_kernel",
            "--extern",
            &ext_common,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "-o",
            &s_kernel_a,
            "crates/cap-kernel/src/lib.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "rv64y cap-kernel lib: {}",
        text(&r.stderr)
    );

    let r = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--crate-type",
            "bin",
            "--crate-name",
            "cap_kernel_bin",
            "--extern",
            &ext_common,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "--extern",
            &ext_kernel,
            "-o",
            &s_kernel,
            "crates/cap-kernel/src/main.rs",
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "rv64y cap-kernel bin: {}",
        text(&r.stderr)
    );

    let bytes = std::fs::read(&bin_kernel).unwrap();
    assert_eq!(
        elf(&bytes),
        (true, true, true, false),
        "purecap RV64Y cap-kernel must be a static 64-bit RISC-V ELF executable"
    );
    let e_flags = u32::from_le_bytes(bytes[48..52].try_into().unwrap());
    const EF_RISCV_CHERIABI: u32 = 0x0001_0000;
    const EF_RISCV_CAP_MODE: u32 = 0x0002_0000;
    assert_eq!(
        e_flags & (EF_RISCV_CHERIABI | EF_RISCV_CAP_MODE),
        EF_RISCV_CHERIABI | EF_RISCV_CAP_MODE,
        "purecap RV64Y cap-kernel must set EF_RISCV_CHERIABI | EF_RISCV_CAP_MODE (got 0x{e_flags:08x})"
    );

    let shoff = u64::from_le_bytes(bytes[40..48].try_into().unwrap()) as usize;
    let shentsize = u16::from_le_bytes(bytes[58..60].try_into().unwrap()) as usize;
    let shnum = u16::from_le_bytes(bytes[60..62].try_into().unwrap()) as usize;
    let shstrndx = u16::from_le_bytes(bytes[62..64].try_into().unwrap()) as usize;
    let str_sh = shoff + shstrndx * shentsize;
    let str_off = u64::from_le_bytes(bytes[str_sh + 24..str_sh + 32].try_into().unwrap()) as usize;
    let str_sz = u64::from_le_bytes(bytes[str_sh + 32..str_sh + 40].try_into().unwrap()) as usize;
    let shstr = &bytes[str_off..str_off + str_sz];
    let mut cap_relocs_size = None;
    for i in 0..shnum {
        let sh = shoff + i * shentsize;
        let name_off = u32::from_le_bytes(bytes[sh..sh + 4].try_into().unwrap()) as usize;
        let end = shstr[name_off..]
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(0);
        if &shstr[name_off..name_off + end] == b"__cap_relocs" {
            let sz = u64::from_le_bytes(bytes[sh + 32..sh + 40].try_into().unwrap());
            cap_relocs_size = Some(sz);
        }
    }
    let reloc_sz = cap_relocs_size.expect("purecap RV64Y cap-kernel must contain __cap_relocs");
    assert!(
        reloc_sz > 0 && reloc_sz % 40 == 0,
        "__cap_relocs size must be a positive multiple of 40 bytes (got {reloc_sz})"
    );

    // Deterministic reproducibility: recompiling cap-kernel into a fresh output path
    // must produce a byte-identical purecap RV64Y static ELF executable.
    let bin_kernel_repro = dir.join("cap-kernel-rv64y-repro");
    let s_kernel_repro = bin_kernel_repro.to_string_lossy().into_owned();
    let repro_build_dir = dir.join("repro-build");
    let s_repro_build = repro_build_dir.to_string_lossy().into_owned();
    let r2 = cap(
        &root,
        &[
            "build",
            "--target",
            target,
            "--allow-draft",
            draft,
            "--cache-dir",
            &cache_s,
            "--build-dir",
            &s_repro_build,
            "--crate-type",
            "bin",
            "--crate-name",
            "cap_kernel_bin",
            "--extern",
            &ext_common,
            "--extern",
            &ext_elf,
            "--extern",
            &ext_riscv,
            "--extern",
            &ext_kernel,
            "-o",
            &s_kernel_repro,
            "crates/cap-kernel/src/main.rs",
        ],
    );
    assert_eq!(
        r2.status.code(),
        Some(0),
        "rv64y cap-kernel bin repro: {}",
        text(&r2.stderr)
    );
    let bytes_repro = std::fs::read(&bin_kernel_repro).unwrap();
    assert_eq!(
        bytes_repro, bytes,
        "purecap RV64Y cap-kernel self-compilation must be byte-for-byte deterministic"
    );
}
