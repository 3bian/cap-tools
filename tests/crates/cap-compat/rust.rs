// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{compat, scratch};
use std::path::Path;
use std::process::Command;
use std::sync::Once;

static CAP: Once = Once::new();

fn cap_built() {
    CAP.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap", "-p", "cap-lang-rustc"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building cap and cap-lang-rustc failed");
    });
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_two_crate_path_workspace_builds() {
    cap_built();
    let dir = scratch("cargo-workspace");
    write(
        &dir,
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"util\"]\n",
    );
    write(
        &dir,
        "util/Cargo.toml",
        "[package]\nname = \"util\"\nedition = \"2024\"\n",
    );
    write(
        &dir,
        "util/src/lib.rs",
        "pub mod math;\npub fn double(x: u32) -> u32 {\n    math::twice(x)\n}\n",
    );
    write(
        &dir,
        "util/src/math.rs",
        "pub fn twice(x: u32) -> u32 {\n    x + x\n}\n",
    );
    write(
        &dir,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nedition = \"2024\"\n\n[dependencies]\nutil = { path = \"../util\" }\n",
    );
    write(
        &dir,
        "app/src/main.rs",
        "use util::double;\n\nfn main() {\n    let _ = double(21);\n}\n",
    );
    let r = compat(&dir, "cargo", &["build"]);
    assert_eq!(r.status, 0, "{}\n{}", r.stdout, r.stderr);
    let program = std::fs::read(dir.join("target/debug/app")).unwrap();
    assert_eq!(&program[..4], b"\x7fELF");
    assert!(dir.join("target/debug/deps/libutil.rlib").is_file());
    let modules =
        std::fs::read_to_string(dir.join("target/debug/deps/libutil.rlib.cap/modules")).unwrap();
    assert_eq!(modules, "util.cpi\nutil.math.cpi\n");
}

#[test]
fn a_registry_dependency_fails_and_is_named() {
    cap_built();
    let dir = scratch("cargo-registry");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"x\"\nedition = \"2024\"\n\n[dependencies]\nserde = \"1.0\"\n",
    );
    write(&dir, "src/main.rs", "fn main() {}\n");
    let r = compat(&dir, "cargo", &["build"]);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("`serde`"), "{}", r.stderr);
    assert!(r.stderr.contains("not a path dependency"), "{}", r.stderr);
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"x\"\nedition = \"2024\"\n\n[dependencies.rand]\nversion = \"0.8\"\n",
    );
    let r = compat(&dir, "cargo", &["build"]);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("`rand`"), "{}", r.stderr);
}

#[test]
fn rustc_s_flags_become_one_cap_build() {
    let dir = scratch("rustc-flags");
    write(&dir, "lib.rs", "pub fn f() {}\n");
    let r = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--edition=2021",
            "--crate-type",
            "lib",
            "--crate-name",
            "demo",
            "--target",
            "riscv32imac-unknown-none-elf",
            "--cfg",
            "feature=\"x\"",
            "-C",
            "opt-level=2",
            "-C",
            "panic=abort",
            "--extern",
            "dep=libdep.rlib",
            "--out-dir",
            "out",
            "lib.rs",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let line = r.stdout.trim();
    for part in [
        "cap build --crate-type lib --crate-name demo --edition 2021 --release",
        "--target rv32imac",
        "--environment freestanding",
        "--extern dep=libdep.rlib",
        "-o out/libdemo.rlib",
        "feature=",
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
    assert!(line.ends_with("lib.rs"), "{line}");
    let r = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--edition",
            "2024",
            "--emit=metadata",
            "--crate-type=lib",
            "lib.rs",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("cap check --crate-type lib"),
        "{}",
        r.stdout
    );
    let r = compat(
        &dir,
        "rustc",
        &["--print", "--edition", "2024", "--test", "lib.rs"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("--crate-type bin"), "{}", r.stdout);
    assert!(r.stdout.contains("--test"), "{}", r.stdout);
}

#[test]
fn what_rustc_cap_does_not_honour_exits_1_naming_it() {
    let dir = scratch("rustc-refusals");
    write(&dir, "main.rs", "fn main() {}\n");
    let cases: [(&[&str], &str); 6] = [
        (&["--print", "main.rs"], "2015"),
        (&["--print", "--edition", "2018", "main.rs"], "2018"),
        (
            &[
                "--print",
                "--edition",
                "2024",
                "-C",
                "panic=unwind",
                "main.rs",
            ],
            "panic=unwind",
        ),
        (
            &["--print", "--edition", "2024", "--emit", "asm", "main.rs"],
            "asm",
        ),
        (
            &[
                "--print",
                "--edition",
                "2024",
                "--target",
                "x86_64-unknown-linux-gnu",
                "main.rs",
            ],
            "x86_64-unknown-linux-gnu",
        ),
        (
            &[
                "--print",
                "--edition",
                "2024",
                "--crate-type",
                "proc-macro",
                "main.rs",
            ],
            "proc-macro",
        ),
    ];
    for (args, named) in cases {
        let r = compat(&dir, "rustc", args);
        assert_eq!(r.status, 1, "{args:?}: {}", r.stderr);
        assert!(r.stderr.contains(named), "{args:?}: {}", r.stderr);
    }
}

#[test]
fn check_and_test_are_translated() {
    let dir = scratch("cargo-commands");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"pkg\"\nedition = \"2024\"\n\n[features]\ndefault = [\"fast\"]\nfast = []\n",
    );
    write(&dir, "src/lib.rs", "pub fn f() {}\n");
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "tests/it.rs", "#[test]\nfn works() {}\n");
    let r = compat(&dir, "cargo", &["--print", "check"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("cap check --crate-type lib --crate-name pkg"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("feature="), "{}", r.stdout);
    assert!(
        r.stdout.contains("target/debug/deps/libpkg.rlib"),
        "{}",
        r.stdout
    );
    let r = compat(&dir, "cargo", &["--print", "test", "--release"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("--test"), "{}", r.stdout);
    assert!(
        r.stdout.contains("target/release/deps/pkg-lib-test"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("target/release/deps/it-test"),
        "{}",
        r.stdout
    );
    let r = compat(&dir, "cargo", &["--print", "run"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("cap build --crate-type bin --crate-name pkg"),
        "{}",
        r.stdout
    );
    let r = compat(&dir, "cargo", &["publish"]);
    assert_eq!(r.status, 1, "{}", r.stderr);
}

#[test]
fn rustc_help_version_and_print_kinds() {
    let dir = scratch("rustc-print-kinds");
    write(&dir, "demo.rs", "pub fn f() {}\n");

    for flag in ["-h", "--help"] {
        let r = compat(&dir, "rustc", &[flag]);
        assert_eq!(r.status, 0, "{flag}: {}", r.stderr);
        assert!(r.stdout.contains("Usage: cap-compat-rustc"), "{}", r.stdout);
    }
    let vv = compat(&dir, "rustc", &["-vV"]);
    assert_eq!(vv.status, 0, "{}", vv.stderr);
    assert!(vv.stdout.contains("rustc 1.85.0"), "{}", vv.stdout);
    assert!(
        vv.stdout.contains("binary: cap-compat-rustc"),
        "{}",
        vv.stdout
    );
    assert!(!vv.stdout.contains("LLVM version:"), "{}", vv.stdout);
    assert!(
        vv.stdout.contains("host: riscv64gc-unknown-linux-gnu"),
        "{}",
        vv.stdout
    );
    assert!(vv.stdout.contains("release: 1.85.0"), "{}", vv.stdout);

    let cfg = compat(&dir, "rustc", &["--print", "cfg"]);
    assert_eq!(cfg.status, 0, "{}", cfg.stderr);
    assert!(
        cfg.stdout.contains("target_arch=\"riscv64\""),
        "{}",
        cfg.stdout
    );
    assert!(
        cfg.stdout.contains("target_pointer_width=\"64\""),
        "{}",
        cfg.stdout
    );

    let cfg32 = compat(
        &dir,
        "rustc",
        &["--print=cfg", "--target", "riscv32imac-unknown-none-elf"],
    );
    assert_eq!(cfg32.status, 0, "{}", cfg32.stderr);
    assert!(
        cfg32.stdout.contains("target_arch=\"riscv32\""),
        "{}",
        cfg32.stdout
    );
    assert!(
        cfg32.stdout.contains("target_os=\"none\""),
        "{}",
        cfg32.stdout
    );

    let tl = compat(&dir, "rustc", &["--print", "target-list"]);
    assert_eq!(tl.status, 0, "{}", tl.stderr);
    assert!(
        tl.stdout.contains("riscv64gc-unknown-linux-gnu\n"),
        "{}",
        tl.stdout
    );
    assert!(
        tl.stdout.contains("riscv32cheriot-unknown-cheriotrtos\n"),
        "{}",
        tl.stdout
    );

    let sr = compat(&dir, "rustc", &["--print=sysroot"]);
    assert_eq!(sr.status, 0, "{}", sr.stderr);
    assert!(!sr.stdout.trim().is_empty());

    let ld = compat(&dir, "rustc", &["--print=target-libdir"]);
    assert_eq!(ld.status, 0, "{}", ld.stderr);
    assert!(ld.stdout.trim().ends_with("/lib"), "{}", ld.stdout);

    let fn_lib = compat(
        &dir,
        "rustc",
        &["--print", "file-names", "--crate-type=lib", "demo.rs"],
    );
    assert_eq!(
        (fn_lib.status, fn_lib.stdout.as_str()),
        (0, "libdemo.rlib\n")
    );

    let cn = compat(&dir, "rustc", &["--print=crate-name", "demo.rs"]);
    assert_eq!((cn.status, cn.stdout.as_str()), (0, "demo\n"));

    let ht = compat(&dir, "rustc", &["--print", "host-tuple"]);
    assert_eq!(
        (ht.status, ht.stdout.as_str()),
        (0, "riscv64gc-unknown-linux-gnu\n")
    );

    let cc = compat(&dir, "rustc", &["--print=calling-conventions"]);
    assert_eq!(cc.status, 0);
    assert!(cc.stdout.contains("\"C\""), "{}", cc.stdout);

    let nsl = compat(&dir, "rustc", &["--print=native-static-libs"]);
    assert_eq!(nsl.status, 0);
    assert!(nsl.stderr.contains("native-static-libs:"), "{}", nsl.stderr);

    let cg = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--edition=2024",
            "-C",
            "linker=cap-ld",
            "-C",
            "link-arg=-static",
            "-C",
            "relocation-model=static",
            "-C",
            "code-model=medany",
            "-C",
            "lto",
            "demo.rs",
        ],
    );
    assert_eq!(cg.status, 0, "{}", cg.stderr);
    assert!(cg.stdout.starts_with("cap build "), "{}", cg.stdout);
}

#[test]
fn cargo_help_version_and_additional_subcommands() {
    let dir = scratch("cargo-extra");
    write(
        &dir,
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"util\"]\n",
    );
    write(
        &dir,
        "util/Cargo.toml",
        "[package]\nname = \"util\"\nedition = \"2024\"\n",
    );
    write(&dir, "util/src/lib.rs", "pub fn f() {}\n");
    write(
        &dir,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nedition = \"2024\"\n\n[dependencies]\nutil = { path = \"../util\" }\n",
    );
    write(&dir, "app/src/main.rs", "fn main() {}\n");

    for args in [
        &["--help"][..],
        &["-h"][..],
        &["help"][..],
        &["help", "build"][..],
        &["build", "--help"][..],
        &["check", "-h"][..],
    ] {
        let r = compat(&dir, "cargo", args);
        assert_eq!(r.status, 0, "{args:?}: {}", r.stderr);
        assert!(
            r.stdout.contains("Usage: cap-compat-cargo"),
            "{args:?}: {}",
            r.stdout
        );
    }
    for args in [&["-V"][..], &["--version"][..], &["version"][..]] {
        let r = compat(&dir, "cargo", args);
        assert_eq!(r.status, 0, "{args:?}: {}", r.stderr);
        assert!(
            r.stdout.starts_with("cargo 1.85.0 "),
            "{args:?}: {}",
            r.stdout
        );
    }

    let loc = compat(&dir, "cargo", &["locate-project"]);
    assert_eq!(loc.status, 0, "{}", loc.stderr);
    assert!(loc.stdout.contains("\"root\":\""), "{}", loc.stdout);
    assert!(loc.stdout.contains("Cargo.toml\"}"), "{}", loc.stdout);

    let ver = compat(&dir, "cargo", &["verify-project"]);
    assert_eq!(
        (ver.status, ver.stdout.as_str()),
        (0, "{\"success\":\"true\"}\n")
    );

    let meta = compat(&dir, "cargo", &["metadata"]);
    assert_eq!(meta.status, 0, "{}", meta.stderr);
    assert!(meta.stdout.contains("\"packages\":["), "{}", meta.stdout);
    assert!(meta.stdout.contains("\"name\":\"app\""), "{}", meta.stdout);
    assert!(meta.stdout.contains("\"name\":\"util\""), "{}", meta.stdout);
    assert!(meta.stdout.contains("\"version\":1"), "{}", meta.stdout);

    let pid = compat(&dir, "cargo", &["pkgid", "-p", "app"]);
    assert_eq!(pid.status, 0, "{}", pid.stderr);
    assert!(pid.stdout.contains("#app@0.1.0\n"), "{}", pid.stdout);

    let tree = compat(&dir, "cargo", &["tree"]);
    assert_eq!(tree.status, 0, "{}", tree.stderr);
    assert!(tree.stdout.contains("app v0.1.0"), "{}", tree.stdout);
    assert!(tree.stdout.contains("util v0.1.0"), "{}", tree.stdout);

    let clippy = compat(&dir, "cargo", &["--print", "clippy"]);
    assert_eq!(clippy.status, 0, "{}", clippy.stderr);
    assert!(clippy.stdout.contains("cap check "), "{}", clippy.stdout);

    let fmt = compat(&dir, "cargo", &["--print", "fmt"]);
    assert_eq!(fmt.status, 0, "{}", fmt.stderr);
    assert!(fmt.stdout.contains("rustfmt "), "{}", fmt.stdout);

    let rustc_cmd = compat(&dir, "cargo", &["--print", "rustc", "-p", "app"]);
    assert_eq!(rustc_cmd.status, 0, "{}", rustc_cmd.stderr);
    assert!(
        rustc_cmd.stdout.contains("cap build "),
        "{}",
        rustc_cmd.stdout
    );

    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    let clean = compat(&dir, "cargo", &["clean"]);
    assert_eq!(clean.status, 0, "{}", clean.stderr);
    assert!(!dir.join("target").exists());
}

#[test]
fn rustc_emit_lisp_multi_emit_and_flag_forwarding() {
    let dir = scratch("rustc-emit-lisp-parity");
    write(
        &dir,
        "demo.rs",
        "#[cfg(feature = \"extra\")]\npub fn f(x: u32) -> u32 { x + 1 }\n\
         #[cfg(not(feature = \"extra\"))]\npub fn f(x: u32) -> u32 { x }\n\
         fn main() { let _ = f(1); }\n",
    );

    // --print --emit-lisp forwards --target, --cfg, and -O (cap-opt).
    let pr = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--emit-lisp=all",
            "--edition",
            "2024",
            "--target",
            "riscv32imac-unknown-none-elf",
            "--cfg",
            "feature=\"extra\"",
            "-O",
            "--out-dir",
            "out",
            "demo.rs",
        ],
    );
    assert_eq!(pr.status, 0, "{}", pr.stderr);
    assert!(pr.stdout.contains("--target rv32imac"), "{}", pr.stdout);
    assert!(pr.stdout.contains("--cfg 'feature="), "{}", pr.stdout);
    assert!(pr.stdout.contains("cap-opt "), "{}", pr.stdout);
    assert!(pr.stdout.contains("cap-lisp "), "{}", pr.stdout);
    assert!(pr.stdout.contains("out/demo.lisp"), "{}", pr.stdout);
    assert!(pr.stdout.contains("out/demo.opt.lisp"), "{}", pr.stdout);
    assert!(pr.stdout.contains("out/demo.s.lisp"), "{}", pr.stdout);
    assert!(pr.stdout.contains("out/demo.s.opt.lisp"), "{}", pr.stdout);

    // --emit=obj,lisp emits BOTH .o and .lisp in one invocation.
    let obj_lisp = compat(
        &dir,
        "rustc",
        &[
            "--edition",
            "2024",
            "--emit=obj,lisp",
            "--out-dir",
            "out",
            "demo.rs",
        ],
    );
    assert_eq!(obj_lisp.status, 0, "{}", obj_lisp.stderr);
    assert!(dir.join("out/demo.lisp").is_file());
    let obj_bytes = std::fs::read(dir.join("out/demo.o")).unwrap();
    assert_eq!(&obj_bytes[..4], b"\x7fELF");

    // --emit=asm-lisp writes .s.lisp directly.
    let asm_lisp = compat(
        &dir,
        "rustc",
        &[
            "--edition",
            "2024",
            "--emit=asm-lisp",
            "-o",
            "out/custom.s.lisp",
            "demo.rs",
        ],
    );
    assert_eq!(asm_lisp.status, 0, "{}", asm_lisp.stderr);
    assert!(dir.join("out/custom.s.lisp").is_file());

    // --emit=link,lisp prints both LISP import and cap build (no early return).
    let link_lisp = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--edition",
            "2024",
            "--emit=link,lisp",
            "demo.rs",
        ],
    );
    assert_eq!(link_lisp.status, 0, "{}", link_lisp.stderr);
    assert!(
        link_lisp.stdout.contains("cap-lang-rustc import "),
        "{}",
        link_lisp.stdout
    );
    assert!(
        link_lisp.stdout.contains("cap build "),
        "{}",
        link_lisp.stdout
    );

    // --emit-lisp-dir mirrors .lisp alongside cap build.
    let mirrored = compat(
        &dir,
        "rustc",
        &[
            "--print",
            "--edition",
            "2024",
            "--emit-lisp-dir",
            "mirror",
            "demo.rs",
        ],
    );
    assert_eq!(mirrored.status, 0, "{}", mirrored.stderr);
    assert!(mirrored.stdout.contains("mirror/demo.lisp"), "{}", mirrored.stdout);
    assert!(mirrored.stdout.contains("cap build "), "{}", mirrored.stdout);
}
