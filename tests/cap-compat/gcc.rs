// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap, compat, files, scratch};

const HEADER: &str = "#define ANSWER 42\n";
const SOURCE: &str = "#include \"answer.h\"\nint answer(void) { return ANSWER; }\n";

fn project(label: &str) -> std::path::PathBuf {
    let dir = scratch(label);
    std::fs::write(dir.join("answer.h"), HEADER).unwrap();
    std::fs::write(dir.join("x.c"), SOURCE).unwrap();
    dir
}

#[test]
fn the_tool_comes_from_the_run_name_or_the_first_argument() {
    let dir = project("names");
    let a = compat(&dir, "gcc", &["--as-version", "9.4.0", "-dumpversion"]);
    let b = crate::cap(
        &dir,
        "cap-compat",
        &["gcc", "--as-version", "9.4.0", "-dumpversion"],
    );
    assert_eq!(
        (a.status, a.stdout.as_str()),
        (0, "9.4.0\n"),
        "{}",
        a.stderr
    );
    assert_eq!(
        (b.status, b.stdout.as_str()),
        (0, "9.4.0\n"),
        "{}",
        b.stderr
    );
    let c = compat(&dir, "foo", &["--version"]);
    assert_eq!(c.status, 2, "{}", c.stderr);
    assert!(
        c.stderr.contains("unknown tool 'cap-compat-foo'"),
        "{}",
        c.stderr
    );
    let d = crate::cap(&dir, "cap-compat", &["foo", "-c", "x.c"]);
    assert_eq!(d.status, 2, "{}", d.stderr);
    let e = crate::cap(&dir, "cap-compat", &[]);
    assert_eq!(e.status, 2, "{}", e.stderr);
    let f = compat(&dir, "g++", &["--version"]);
    assert!(
        f.stdout.starts_with("g++ (Cap cap-compat-g++) 13.2.0\n"),
        "{}",
        f.stdout
    );
}

#[test]
fn a_claimed_version_answers_every_version_probe() {
    let dir = project("version");
    let r = compat(&dir, "gcc", &["--as-version", "13.2.0", "-dumpversion"]);
    assert_eq!(r.stdout, "13.2.0\n");
    let r = compat(&dir, "gcc", &["--as-version", "8.1.0", "--version"]);
    assert!(
        r.stdout.starts_with("gcc (Cap cap-compat-gcc) 8.1.0\n"),
        "{}",
        r.stdout
    );
    let r = run_with_input(
        &dir,
        &["--as-version", "8.1.0", "-E", "-P", "-x", "c", "-"],
        "__GNUC__ __GNUC_MINOR__ __GNUC_PATCHLEVEL__\n",
    );
    assert_eq!(r.0, 0, "{}", r.2);
    assert_eq!(r.1.trim(), "8 1 0");
    let r = compat(
        &dir,
        "gcc",
        &[
            "--as-version",
            "12.3.0",
            "-dM",
            "-E",
            "-x",
            "c",
            "/dev/null",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("#define __GNUC__ 12\n"), "{}", r.stdout);
    assert!(
        r.stdout.contains("#define __GNUC_MINOR__ 3\n"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("#define __riscv 1\n"), "{}", r.stdout);
    let r = compat(
        &dir,
        "gcc",
        &[
            "-Wa,--version",
            "-c",
            "-x",
            "assembler-with-cpp",
            "/dev/null",
            "-o",
            "/dev/null",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.starts_with("GNU assembler "), "{}", r.stdout);
}

fn run_with_input(dir: &std::path::Path, args: &[&str], input: &str) -> (i32, String, String) {
    use std::io::Write;
    crate::tools();
    let mut child = std::process::Command::new(dir.join("bin/cap-compat-gcc"))
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .or_else(|e| match e.kind() {
            std::io::ErrorKind::BrokenPipe => Ok(()),
            _ => Err(e),
        })
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn an_unknown_flag_exits_1_and_names_the_flag() {
    let dir = project("unknown");
    for flag in [
        "-fsanitize=thread",
        "-funknown-option",
        "-mfoo",
        "-Ofast",
        "-std=c89",
        "--bogus",
    ] {
        let r = compat(&dir, "gcc", &[flag, "-c", "x.c"]);
        assert_eq!(r.status, 1, "{flag}: {}", r.stderr);
        assert!(
            r.stderr.contains(&format!("'{flag}'")),
            "{flag}: {}",
            r.stderr
        );
    }
    assert_eq!(files(&dir), ["answer.h", "x.c"], "nothing written");
    let ok = compat(
        &dir,
        "gcc",
        &[
            "-Werror",
            "-fno-strict-overflow",
            "-c",
            "-x",
            "c",
            "/dev/null",
            "-o",
            "probe.o",
        ],
    );
    assert_eq!(ok.status, 0, "{}", ok.stderr);
    let no = compat(
        &dir,
        "gcc",
        &[
            "-Werror",
            "-fzero-init-padding-bits=all",
            "-c",
            "-x",
            "c",
            "/dev/null",
            "-o",
            "probe2.o",
        ],
    );
    assert_eq!(no.status, 1, "{}", no.stderr);
}

#[test]
fn print_shows_the_cap_command_lines_and_makes_nothing() {
    let dir = project("print");
    let r = compat(
        &dir,
        "gcc",
        &["--print", "-c", "-march=rv64imac", "-mabi=lp64", "x.c"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("--target rv64imac --abi lp64"),
        "{}",
        r.stdout
    );
    let lines: Vec<&str> = r.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{}", r.stdout);
    assert!(lines[0].starts_with("cap-lang-cc import "), "{}", r.stdout);
    assert!(lines[1].starts_with("cap-lisp "), "{}", r.stdout);
    assert!(
        lines[2].starts_with("cap-as ") && lines[2].contains("-o x.o"),
        "{}",
        r.stdout
    );
    assert_eq!(files(&dir), ["answer.h", "x.c"], "no files made");
    let r = compat(
        &dir,
        "gcc",
        &[
            "--print",
            "-c",
            "-Iinc",
            "-DX=1",
            "-UY",
            "-std=gnu11",
            "-funsigned-char",
            "x.c",
        ],
    );
    assert!(
        r.stdout
            .contains(" -I inc -D X=1 -U Y -std gnu11 -funsigned-char"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_compile_writes_the_object_and_removes_what_it_made_on_the_way() {
    let dir = project("compile");
    let r = compat(&dir, "gcc", &["-c", "-O2", "-g", "x.c"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(files(&dir), ["answer.h", "x.c", "x.o"]);
    let object = std::fs::read(dir.join("x.o")).unwrap();
    assert_eq!(&object[..4], b"\x7fELF");
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let r = compat(&dir, "gcc", &["-c", "x.c", "-o", "out/y.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(files(&dir.join("out")), ["y.o"]);
    let r = compat(&dir, "gcc", &["-S", "x.c"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        std::fs::read_to_string(dir.join("x.s"))
            .unwrap()
            .contains("answer")
    );
    let r = compat(&dir, "gcc", &["-E", "x.c"]);
    assert_eq!(r.stdout.trim(), "int answer(void) { return 42; }");
}

#[test]
fn findings_and_summary_are_those_of_the_cap_pipeline() {
    let dir = scratch("findings");
    std::fs::write(
        dir.join("f.c"),
        "int third(int *p) { return p[3]; }\nint ok(int a) { return a + 1; }\n",
    )
    .unwrap();
    let direct = cap(
        &dir,
        "cap-lang-cc",
        &["import", "--temp-dir", ".", "-o", "direct.lisp", "f.c"],
    );
    let through = compat(&dir, "gcc", &["-c", "f.c", "-o", "f.o"]);
    assert!(!direct.stderr.contains("(summary "), "{}", direct.stderr);
    assert_eq!(through.stderr, direct.stderr);
    assert_eq!(through.status != 0, direct.status != 0);
    let direct = cap(
        &dir,
        "cap-lang-cc",
        &[
            "import",
            "--temp-dir",
            ".",
            "--ignore-temporal",
            "--ignore-spatial",
            "-o",
            "direct.lisp",
            "f.c",
        ],
    );
    let through = compat(
        &dir,
        "gcc",
        &[
            "--ignore-temporal",
            "--ignore-spatial",
            "-c",
            "f.c",
            "-o",
            "f.o",
        ],
    );
    assert_eq!(through.stderr, direct.stderr);

    // Clean compile emits no stderr at all
    std::fs::write(dir.join("clean.c"), "int ok(int a) { return a + 1; }\n").unwrap();
    let clean = compat(
        &dir,
        "gcc",
        &["--facts", "clean.facts", "-c", "clean.c", "-o", "clean.o"],
    );
    assert_eq!(clean.status, 0, "{}", clean.stderr);
    assert!(
        clean.stderr.is_empty(),
        "expected clean stderr, got: {}",
        clean.stderr
    );
    let facts = std::fs::read_to_string(dir.join("clean.facts")).unwrap();
    assert!(facts.contains("(facts file "), "{facts}");
    assert!(facts.contains("\"ok\" spatial proven none])"), "{facts}");
    assert!(facts.contains("(facts compilation ["), "{facts}");
    assert!(!facts.contains("(facts verdict [0 "), "{facts}");

    // --facts-dir writes one .facts file per compilation unit with unique unit IDs
    let dir_out = compat(
        &dir,
        "gcc",
        &[
            "--facts-dir",
            "facts_out",
            "--ignore-temporal",
            "--ignore-spatial",
            "-c",
            "f.c",
            "-o",
            "f.o",
        ],
    );
    assert_eq!(dir_out.status, 0, "{}", dir_out.stderr);
    let unit_facts = std::fs::read_to_string(dir.join("facts_out/f.o.facts")).unwrap();
    assert!(
        unit_facts.contains("\"third\" spatial unproven "),
        "{unit_facts}"
    );
    assert!(
        unit_facts.contains("\"ok\" spatial proven none])"),
        "{unit_facts}"
    );
    assert!(unit_facts.contains("(facts compilation ["), "{unit_facts}");
    assert!(!unit_facts.contains("(facts verdict [0 "), "{unit_facts}");
}

#[test]
fn dependency_files_list_every_header_in_make_syntax() {
    let dir = project("deps");
    let r = compat(
        &dir,
        "gcc",
        &["-c", "-MD", "-MF", "x.d", "x.c", "-o", "x.o"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        std::fs::read_to_string(dir.join("x.d")).unwrap(),
        "x.o: x.c \\\n  answer.h\n"
    );
    assert!(dir.join("x.o").exists());
    std::fs::remove_file(dir.join("x.o")).unwrap();
    let r = compat(&dir, "gcc", &["-M", "-MT", "obj/x.o", "-MP", "x.c"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, "obj/x.o: x.c \\\n  answer.h\n\nanswer.h:\n");
    assert!(!dir.join("x.o").exists());
    let r = compat(&dir, "gcc", &["-Wp,-MMD,.x.o.d", "-c", "x.c"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        std::fs::read_to_string(dir.join(".x.o.d")).unwrap(),
        "x.o: x.c \\\n  answer.h\n"
    );
}

#[test]
fn a_response_file_is_read_as_the_command_line() {
    let dir = project("response");
    std::fs::write(
        dir.join("args.txt"),
        "-c 'x.c'\n-o \"from file.o\" @more.txt\n",
    )
    .unwrap();
    std::fs::write(dir.join("more.txt"), "-DUNUSED=1").unwrap();
    let r = compat(&dir, "gcc", &["@args.txt"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(dir.join("from file.o").exists(), "{:?}", files(&dir));
    let r = compat(&dir, "gcc", &["-c", "@missing.txt"]);
    assert_eq!(r.status, 1, "{}", r.stderr);
}

#[test]
fn include_first_reads_a_file_before_the_input() {
    let dir = scratch("include");
    std::fs::write(dir.join("config.h"), "#define LIMIT 7\n").unwrap();
    std::fs::write(dir.join("y.c"), "int limit(void) { return LIMIT; }\n").unwrap();
    let r = compat(&dir, "gcc", &["-include", "config.h", "-E", "y.c"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout.trim(), "int limit(void) { return 7; }");
    let r = compat(&dir, "gcc", &["-include", "missing.h", "-c", "y.c"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("missing.h"), "{}", r.stderr);
}

#[test]
fn a_link_goes_through_cap_compat_ld() {
    let dir = project("link");
    let r = compat(
        &dir,
        "gcc",
        &[
            "-nostdlib",
            "-Wl,-e,answer",
            "-Wl,--gc-sections",
            "x.c",
            "-o",
            "prog",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(files(&dir), ["answer.h", "prog", "x.c"], "objects removed");
    let image = std::fs::read(dir.join("prog")).unwrap();
    assert_eq!(&image[..4], b"\x7fELF");
    assert_eq!(
        u16::from_le_bytes([image[16], image[17]]),
        2,
        "an executable"
    );
    let r = compat(
        &dir,
        "gcc",
        &["-Wl,-z,no-such-keyword", "x.c", "-o", "prog2"],
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("'no-such-keyword'"), "{}", r.stderr);
}

fn run_time_parts(out: &str) -> Vec<String> {
    out.lines()
        .filter(|l| l.starts_with("cap-as "))
        .filter_map(|l| l.split(".rt.").nth(1))
        .map(|rest| rest.split('.').next().unwrap().to_string())
        .collect()
}

#[test]
fn a_link_gets_the_hosted_run_time_as_gcc_links_its_own() {
    let dir = project("runtime");
    std::fs::write(
        dir.join("main.c"),
        "int answer(void);\nint main(void) { return answer(); }\n",
    )
    .unwrap();
    let print = |flags: &[&str]| {
        let mut args = vec!["--print"];
        args.extend_from_slice(flags);
        args.extend_from_slice(&["main.c", "x.c", "-o", "prog"]);
        let r = compat(&dir, "gcc", &args);
        assert_eq!(r.status, 0, "{flags:?}: {}", r.stderr);
        r.stdout
    };
    let out = print(&[]);
    assert_eq!(run_time_parts(&out), ["start", "system", "alloc", "int128"]);
    let link = out.lines().last().unwrap();
    assert!(link.starts_with("cap-compat ld "), "{out}");
    let at = |w: &str| link.find(w).unwrap_or_else(|| panic!("{w} in {link}"));
    assert!(at("prog.rt.start.o") < at("main.cap.o"), "{link}");
    assert!(at("x.cap.o") < at("prog.rt.system.o"), "{link}");
    assert!(at("prog.rt.alloc.o") < at("prog.rt.int128.o"), "{link}");
    let out = print(&["-march=rv32imac", "-mabi=ilp32"]);
    assert_eq!(
        run_time_parts(&out),
        ["start", "system", "alloc", "int64", "int128"]
    );
    assert!(
        out.lines()
            .filter(|l| l.starts_with("cap-as ") && l.contains(".rt."))
            .all(|l| l.contains("--target rv32imac")),
        "{out}"
    );
    assert_eq!(
        run_time_parts(&print(&["-nostartfiles"])),
        ["system", "alloc", "int128"]
    );
    assert_eq!(run_time_parts(&print(&["-nodefaultlibs"])), ["start"]);
    assert!(run_time_parts(&print(&["-nostdlib"])).is_empty());
    let out = print(&["-march=rv64imacy", "-mabi=lp64"]);
    assert!(run_time_parts(&out).is_empty(), "{out}");

    let r = compat(&dir, "gcc", &["-O2", "main.c", "x.c", "-o", "prog"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        files(&dir),
        ["answer.h", "main.c", "prog", "x.c"],
        "intermediates removed"
    );
    let nm = compat(&dir, "nm", &["prog"]);
    assert!(nm.stdout.contains(" T _start\n"), "{}", nm.stdout);
    assert!(nm.stdout.contains(" T main\n"), "{}", nm.stdout);
    let r = compat(
        &dir,
        "gcc",
        &["-nostdlib", "main.c", "x.c", "-o", "nostart"],
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("K006"), "{}", r.stderr);
    assert!(!dir.join("nostart").exists());
    assert_eq!(files(&dir), ["answer.h", "main.c", "prog", "x.c"]);
}

#[test]
fn kbuild_probes_to_dev_null_and_from_standard_input() {
    let dir = project("probes");
    for flag in [
        "-mstrict-align",
        "-fshort-wchar",
        "-fno-PIE",
        "-mno-save-restore",
    ] {
        let r = compat(
            &dir,
            "gcc",
            &[
                "-Werror",
                flag,
                "-c",
                "-x",
                "c",
                "/dev/null",
                "-o",
                "/dev/null",
            ],
        );
        assert_eq!(r.status, 0, "{flag}: {}", r.stderr);
    }
    let r = compat(
        &dir,
        "gcc",
        &["-fshort-wchar", "-dM", "-E", "-x", "c", "/dev/null"],
    );
    assert!(
        r.stdout.contains("#define __SIZEOF_WCHAR_T__ 2\n"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("#define __WCHAR_TYPE__ short unsigned int\n"),
        "{}",
        r.stdout
    );
    let probe = |text: &str, march: &str| {
        run_with_input(
            &dir,
            &[
                march,
                "-Wa,--fatal-warnings",
                "-c",
                "-x",
                "assembler-with-cpp",
                "-o",
                "/dev/null",
                "-",
            ],
            text,
        )
        .0
    };
    assert_eq!(probe("nop\n", "-march=rv64imac"), 0);
    assert_eq!(probe("csrr a0, satp\n", "-march=rv64imac"), 1, "no zicsr");
    assert_eq!(probe("csrr a0, satp\n", "-march=rv64imac_zicsr"), 0);
    assert_eq!(probe("badinsn a0\n", "-march=rv64imac"), 1);
    assert_eq!(files(&dir), ["answer.h", "x.c"], "nothing left behind");
}

#[test]
fn gcc_and_clang_target_spellings_become_one_target() {
    let dir = project("spellings");
    for (flags, wants) in [
        (
            &["-march=rv64imafdc_zcherihybrid", "-mabi=l64pc128"][..],
            " --target rv64imafdcy_zyhybrid --abi lp64 ",
        ),
        (
            &["-march=rv64imafdcxcheri", "-mabi=l64pc128d"][..],
            " --target rv64imafdcy --abi lp64d ",
        ),
        (
            &["-march=rv64imac_zcheripurecap", "-mabi=l64pc128"][..],
            " --target rv64imacy --abi lp64 ",
        ),
        (
            &["-march=rv64imac_zcherihybrid", "-mabi=lp64"][..],
            " --target rv64imacy_zyhybrid-hybrid --abi lp64 ",
        ),
        (&["-mabi=l64pc128"][..], " --target rv64imacy --abi lp64 "),
        (&["-mcpu=cheriot"][..], " --target rv32emc_xcheriot "),
        (&["-mcpu=cheriot-ibex"][..], " --target rv32emc_xcheriot "),
        (
            &["-march=rv32emc", "-mabi=cheriot"][..],
            " --target rv32emc_xcheriot ",
        ),
        (
            &["-march=rv32emcxcheriot", "-mabi=cheriot-baremetal"][..],
            " --target rv32emc_xcheriot ",
        ),
        (
            &["-march=rv64imac_zba", "-mabi=lp64"][..],
            " --target rv64imac_zba --abi lp64 ",
        ),
    ] {
        let mut args = vec!["--print", "-c"];
        args.extend(flags);
        args.push("x.c");
        let r = compat(&dir, "gcc", &args);
        assert_eq!(r.status, 0, "{flags:?}: {}", r.stderr);
        for line in r.stdout.lines() {
            assert!(line.contains(wants), "{flags:?}: {line}");
        }
        assert!(!r.stdout.contains("--abi cheriot"), "{}", r.stdout);
    }
    let r = compat(
        &dir,
        "as",
        &[
            "--print",
            "-march=rv64imafdc_zcherihybrid",
            "-mabi=l64pc128",
            "x.s",
        ],
    );
    assert!(
        r.stdout
            .contains(" --target rv64imafdcy_zyhybrid --abi lp64 "),
        "{} {}",
        r.stdout,
        r.stderr
    );
    std::fs::write(dir.join("y.c"), "int f(int a) { return a + 1; }\n").unwrap();
    let r = compat(
        &dir,
        "gcc",
        &[
            "-c",
            "-march=rv64imafdc_zcherihybrid",
            "-mabi=l64pc128",
            "y.c",
            "-o",
            "y.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let o = String::from_utf8_lossy(&std::fs::read(dir.join("y.o")).unwrap()).into_owned();
    assert!(
        o.contains("(target {:name \"rv64imafdcy_zyhybrid\""),
        "no target note"
    );
    assert!(
        o.contains(":capabilities {:format :y :checked :hardware :hybrid false}"),
        "not purecap Y"
    );
    for flag in ["-mcpu=sifive-u74", "-mabi=eabi"] {
        let r = compat(&dir, "gcc", &["--print", "-c", flag, "x.c"]);
        assert_eq!(r.status, 1, "{flag}: {}", r.stdout);
        assert!(r.stderr.contains(flag), "{flag}: {}", r.stderr);
    }
}

#[test]
fn cap_compat_cli_help_version_and_cross_triple_names() {
    let dir = project("cli-help");
    for flag in ["--help", "-h"] {
        let r = cap(&dir, "cap-compat", &[flag]);
        assert_eq!(r.status, 0, "{flag}: {}", r.stderr);
        assert!(
            r.stdout
                .contains("Usage: cap-compat [OPTIONS] <TOOL> [ARGS...]"),
            "{}",
            r.stdout
        );
        assert!(r.stdout.contains("Tools:"), "{}", r.stdout);
        assert!(r.stdout.contains("Options:"), "{}", r.stdout);
        assert!(r.stdout.contains("--help-lisp"), "{}", r.stdout);
        for line in r.stdout.lines() {
            assert!(line.len() <= 80, "line too long ({}): {line}", line.len());
        }
    }
    for flag in ["-V", "--version"] {
        let r = cap(&dir, "cap-compat", &[flag]);
        assert_eq!((r.status, r.stdout.as_str()), (0, "cap-compat 0.1.0\n"));
    }
    let lisp = cap(&dir, "cap-compat", &["--help-lisp"]);
    assert_eq!(lisp.status, 0, "{}", lisp.stderr);
    assert!(
        lisp.stdout.contains("(program cap-compat "),
        "{}",
        lisp.stdout
    );
    assert!(lisp.stdout.contains("(command gcc "), "{}", lisp.stdout);
    assert!(lisp.stdout.contains("(command ranlib "), "{}", lisp.stdout);
    assert!(lisp.stdout.contains("(flag \"--help\""), "{}", lisp.stdout);

    let r = cap(&dir, "cap-compat", &["cc", "--version"]);
    assert_eq!(r.status, 0);
    assert!(
        r.stdout.starts_with("gcc (Cap cap-compat-gcc) "),
        "{}",
        r.stdout
    );

    let r = cap(&dir, "cap-compat", &["c++", "--version"]);
    assert_eq!(r.status, 0);
    assert!(
        r.stdout.starts_with("g++ (Cap cap-compat-g++) "),
        "{}",
        r.stdout
    );

    let r = cap(
        &dir,
        "cap-compat",
        &["riscv64-unknown-linux-gnu-gcc", "--version"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("gcc (Cap cap-compat-gcc) "),
        "{}",
        r.stdout
    );

    let r = cap(
        &dir,
        "cap-compat",
        &["riscv32-unknown-elf-g++", "--version"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("g++ (Cap cap-compat-g++) "),
        "{}",
        r.stdout
    );

    let r = cap(
        &dir,
        "cap-compat",
        &["cheriot-unknown-elf-clang++", "--version"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("clang version ") && r.stdout.contains("(Cap cap-compat-clang++)"),
        "{}",
        r.stdout
    );

    let r = cap(
        &dir,
        "cap-compat",
        &["riscv64-linux-gnu-llvm-ranlib", "--version"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.starts_with("GNU ranlib "), "{}", r.stdout);

    let r = cap(
        &dir,
        "cap-compat",
        &["riscv64-linux-gnu-ld.lld", "--version"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.starts_with("GNU ld "), "{}", r.stdout);

    let bad = cap(&dir, "cap-compat", &["foo-gcc", "--version"]);
    assert_eq!(bad.status, 2, "{}", bad.stderr);
    let bad2 = cap(
        &dir,
        "cap-compat",
        &["riscv64-unknown-linux-gnu-foo", "--version"],
    );
    assert_eq!(bad2.status, 2, "{}", bad2.stderr);

    let h = compat(&dir, "gcc", &["--help"]);
    assert_eq!(h.status, 0, "{}", h.stderr);
    assert!(h.stdout.contains("Usage: cap-compat-gcc"), "{}", h.stdout);
    let v = compat(&dir, "gcc", &["-v"]);
    assert_eq!(v.status, 0, "{}", v.stderr);
    assert!(
        v.stderr.contains("Target: riscv64-unknown-linux-gnu"),
        "{}",
        v.stderr
    );
    let m64 = compat(&dir, "gcc", &["-dumpmachine"]);
    assert_eq!(
        (m64.status, m64.stdout.as_str()),
        (0, "riscv64-unknown-linux-gnu\n")
    );
    let m32 = compat(
        &dir,
        "gcc",
        &["-march=rv32imac", "-mabi=ilp32", "-dumpmachine"],
    );
    assert_eq!(
        (m32.status, m32.stdout.as_str()),
        (0, "riscv32-unknown-elf\n")
    );
    let lg = compat(&dir, "gcc", &["-print-libgcc-file-name"]);
    assert_eq!((lg.status, lg.stdout.as_str()), (0, "libgcc.a\n"));
    let ma = compat(&dir, "gcc", &["-print-multiarch"]);
    assert_eq!((ma.status, ma.stdout.as_str()), (0, "riscv64-linux-gnu\n"));
    let sd = compat(&dir, "gcc", &["-print-search-dirs"]);
    assert_eq!(sd.status, 0);
    assert!(sd.stdout.contains("install:"), "{}", sd.stdout);
    let pn = compat(&dir, "gcc", &["-print-prog-name=ld"]);
    assert_eq!((pn.status, pn.stdout.as_str()), (0, "ld\n"));
    let link = compat(
        &dir,
        "gcc",
        &[
            "--print",
            "-nostdlib",
            "-T",
            "script.ld",
            "-e",
            "_start",
            "-u",
            "main",
            "-Xlinker",
            "--gc-sections",
            "-pie",
            "-s",
            "-mtune=rocket",
            "-fvisibility=hidden",
            "-fcommon",
            "-fstrict-aliasing",
            "-fexceptions",
            "-frtti",
            "-fno-color-diagnostics",
            "-mrelax",
            "x.c",
        ],
    );
    assert_eq!(link.status, 0, "{}", link.stderr);
    let last = link.stdout.lines().last().unwrap();
    assert!(last.contains("-T script.ld"), "{last}");
    assert!(last.contains("-e _start"), "{last}");
    assert!(last.contains("-u main"), "{last}");
    assert!(last.contains("--gc-sections"), "{last}");
    assert!(last.contains("-pie"), "{last}");
    assert!(last.contains("-s"), "{last}");
}

#[test]
fn cheri_linux_and_cheribsd_flags_and_freebsd_triples() {
    let dir = project("cheri-os");

    let r = compat(
        &dir,
        "gcc",
        &[
            "--print",
            "-c",
            "-march=rv64imafdc_zcherihybrid",
            "-mabi=l64pc128d",
            "-Werror=cheri-capability-misuse",
            "-Werror=cheri-provenance",
            "-Werror=cheri-misaligned",
            "-Werror=cheri-bitwise-operations",
            "-Werror=cheri-implicit-conversion",
            "-Werror=cheri-implicit-conversion-sign",
            "-Werror=cheri-pointer-conversion",
            "-Werror=cheri-prototypes",
            "-Werror=cheri-prototypes-strict",
            "-Werror=cheri-pedantic",
            "-Wno-error=cheri-inefficient",
            "-Wno-capability-to-integer-cast",
            "-Wno-cheri-provenance-pedantic",
            "-Wno-incompatible-library-redeclaration",
            "-Wcheri-provenance",
            "x.c",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("--target rv64imafdcy_zyhybrid --abi lp64d --allow-draft y=0.9.10"),
        "{}",
        r.stdout
    );

    let bad_levels = compat(
        &dir,
        "gcc",
        &[
            "-march=rv64imafdc_zcherilevels",
            "-mabi=l64pc128d",
            "-c",
            "x.c",
        ],
    );
    assert_eq!(bad_levels.status, 1, "{}", bad_levels.stdout);

    let fbsd = compat(
        &dir,
        "clang",
        &[
            "--print",
            "-c",
            "--target=riscv64-unknown-freebsd15.0",
            "-mcmodel=medium",
            "x.c",
        ],
    );
    assert_eq!(fbsd.status, 0, "{}", fbsd.stderr);
    assert!(fbsd.stdout.contains("--target rv64imac"), "{}", fbsd.stdout);
    assert!(
        fbsd.stdout.contains("--code-model medany"),
        "{}",
        fbsd.stdout
    );
    assert!(fbsd.stdout.contains("-D __FreeBSD__=15"), "{}", fbsd.stdout);
    assert!(fbsd.stdout.contains("-U __linux__"), "{}", fbsd.stdout);

    for triple_args in [
        &["--target=riscv64c-unknown-freebsd15.0"][..],
        &["-target", "riscv64c-unknown-freebsd15.0"][..],
        &["--target=riscv64-purecap-freebsd14.2"][..],
        &["--target=riscv64-unknown-freebsd15.0-purecap"][..],
    ] {
        let mut args = vec![
            "--print",
            "-c",
            "-mcheri-cap-table-abi=pcrel",
            "-cheri-bounds=subobject-safe",
            "-Werror=cheri-capability-misuse",
            "-Wcheri-prototypes",
        ];
        args.extend_from_slice(triple_args);
        args.push("x.c");
        let r = compat(&dir, "clang", &args);
        assert_eq!(r.status, 0, "{triple_args:?}: {}", r.stderr);
        assert!(
            r.stdout
                .contains("--target rv64imacy --abi lp64 --allow-draft y=0.9.10"),
            "{triple_args:?}: {}",
            r.stdout
        );
    }

    let macros = compat(
        &dir,
        "clang",
        &[
            "--target=riscv64c-unknown-freebsd15.0",
            "-dM",
            "-E",
            "-x",
            "c",
            "/dev/null",
        ],
    );
    assert_eq!(macros.status, 0, "{}", macros.stderr);
    assert!(
        macros.stdout.contains("#define __FreeBSD__ 15\n"),
        "{}",
        macros.stdout
    );
    assert!(
        macros
            .stdout
            .contains("#define __CHERI_PURE_CAPABILITY__ 2\n"),
        "{}",
        macros.stdout
    );
    assert!(
        !macros.stdout.contains("#define __linux__ "),
        "{}",
        macros.stdout
    );

    let dm = compat(
        &dir,
        "clang",
        &["--target=riscv64c-unknown-freebsd15.0", "-dumpmachine"],
    );
    assert_eq!(
        (dm.status, dm.stdout.as_str()),
        (0, "riscv64c-unknown-freebsd15.0\n")
    );
    let cross = cap(
        &dir,
        "cap-compat",
        &["riscv64c-unknown-freebsd15.0-clang", "--version"],
    );
    assert_eq!(cross.status, 0, "{}", cross.stderr);
    assert!(
        cross.stdout.contains("(Cap cap-compat-clang)"),
        "{}",
        cross.stdout
    );

    let bad_bounds = compat(&dir, "clang", &["-cheri-bounds=bogus-mode", "-c", "x.c"]);
    assert_eq!(bad_bounds.status, 1, "{}", bad_bounds.stdout);

    // OPT-017 / OPT-021: prohibit -march=native, -ffast-math, -Ofast; accept OpenSSF/RISC-V flags.
    let bad_native = compat(&dir, "gcc", &["-march=native", "-c", "x.c"]);
    assert_eq!(bad_native.status, 1, "{}", bad_native.stderr);
    assert!(
        bad_native.stderr.contains("-march=native"),
        "{}",
        bad_native.stderr
    );

    let bad_fast = compat(&dir, "gcc", &["-ffast-math", "-c", "x.c"]);
    assert_eq!(bad_fast.status, 1, "{}", bad_fast.stderr);
    assert!(
        bad_fast.stderr.contains("-ffast-math"),
        "{}",
        bad_fast.stderr
    );

    let ok_hardening = compat(
        &dir,
        "clang",
        &[
            "--print",
            "-O2",
            "-march=rv64imac_zicsr_zifencei",
            "-mabi=lp64",
            "-ftrivial-auto-var-init=zero",
            "-fstack-protector-strong",
            "-fstack-clash-protection",
            "-fstrict-flex-arrays=3",
            "-fstack-usage",
            "-fsave-optimization-record",
            "-mcf-branch-label-scheme=func-sig",
            "-c",
            "x.c",
        ],
    );
    assert_eq!(ok_hardening.status, 0, "{}", ok_hardening.stderr);
}
