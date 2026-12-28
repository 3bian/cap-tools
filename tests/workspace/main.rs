// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod c_family;
mod checks;
mod codes;
mod coverage;
mod scan;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn assert_clean(name: &str, problems: Vec<String>) {
    assert!(
        problems.is_empty(),
        "{name} check failed:\n{}",
        problems.join("\n")
    );
}

fn copied(file: &Path) -> bool {
    if file.extension().is_some_and(|e| e == "tmp") {
        return false;
    }
    match fs::symlink_metadata(file) {
        Ok(m) => m.is_file() && m.len() <= 64 << 20,
        Err(_) => false,
    }
}

struct Copy {
    path: PathBuf,
}

impl Copy {
    fn new(label: &str) -> Copy {
        let path =
            std::env::temp_dir().join(format!("cap-workspace-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let from = root();
        for dir in ["crates", "tests", "tables"] {
            for file in checks::files(&from.join(dir), "") {
                if !copied(&file) {
                    continue;
                }
                let to = path.join(file.strip_prefix(&from).unwrap());
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                match fs::copy(&file, &to) {
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => panic!("{}: {e}", file.display()),
                }
            }
        }
        for file in ["Cargo.toml", "Cargo.lock"] {
            if from.join(file).is_file() {
                fs::copy(from.join(file), path.join(file)).unwrap();
            }
        }
        Copy { path }
    }

    fn write(&self, relative: &str, text: &str) {
        let to = self.path.join(relative);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, text).unwrap();
    }

    fn append(&self, relative: &str, text: &str) {
        let to = self.path.join(relative);
        let mut old = fs::read_to_string(&to).unwrap();
        old.push_str(text);
        fs::write(to, old).unwrap();
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn layout_passes() {
    assert_clean("layout", checks::layout(&root()));
}

#[test]
fn std_boundary_passes() {
    assert_clean("std boundary", checks::std_boundary(&root()));
}

#[test]
fn dependencies_pass() {
    assert_clean("dependencies", checks::dependencies(&root()));
}

#[test]
fn cap_kernel_tcb_dependencies_pass() {
    assert_clean(
        "cap-kernel TCB dependencies",
        checks::cap_kernel_tcb_dependencies(&root()),
    );
}

#[test]
fn cap_thin_router_dependencies_pass() {
    assert_clean(
        "cap thin-router dependencies",
        checks::cap_thin_router_dependencies(&root()),
    );
}

#[test]
fn cap_pure_frontend_modules_pass() {
    assert_clean(
        "cap pure-frontend modules",
        checks::cap_pure_frontend_modules(&root()),
    );
}

#[test]
fn base_rust_passes() {
    assert_clean("base Rust", checks::base_rust(&root()));
}

#[test]
fn misc_references_pass() {
    assert_clean("one-way optional folder", checks::misc_references(&root()));
}

#[test]
fn c_family_table_passes() {
    assert_clean("C-family table", c_family::check(&root()));
}

#[test]
fn c_family_table_fails_on_a_missing_or_wrong_row() {
    let root = root();
    let read = |p: &str| fs::read_to_string(root.join(p)).unwrap();
    let forms = read("tables/language/forms.lisp");
    let operations = read("tables/capability/operations.lisp");
    let table = read("tables/lisp/c-family.lisp");
    let missing: String = table
        .lines()
        .filter(|l| !l.starts_with("(construct swap! "))
        .map(|l| format!("{l}\n"))
        .collect();
    let p = c_family::problems(&forms, &operations, &missing);
    assert!(p.iter().any(|m| m.contains("no row for `swap!`")), "{p:?}");
    let wrong = table.replace(
        "(construct unsafe {:group :escape, :languages [:rust], :form :extension",
        "(construct unsafe {:group :escape, :languages [:rust], :form :shared",
    );
    assert_ne!(wrong, table);
    let p = c_family::problems(&forms, &operations, &wrong);
    assert!(
        p.iter().any(|m| m.contains("wants `:form :extension`")),
        "{p:?}"
    );
    let unwritten = table.replace(
        "(construct copy {:group :ownership, :languages [], :form :cap, :written-by [], :round-trips []})",
        "(construct copy {:group :ownership, :languages [], :form :cap, :written-by [], :round-trips [:c]})",
    );
    assert_ne!(unwritten, table);
    let p = c_family::problems(&forms, &operations, &unwritten);
    assert!(
        p.iter().any(|m| m.contains("`:round-trips` names")),
        "{p:?}"
    );
}

#[test]
fn c_family_lowerings_fail_when_badly_placed() {
    let root = root();
    let read = |p: &str| fs::read_to_string(root.join(p)).unwrap();
    let table = read("tables/lisp/c-family.lisp");
    let dropped = table.replace(
        ", :lowers-to sar.trap, :lowered [:c]})",
        ", :lowered [:c]})",
    );
    assert_ne!(dropped, table);
    let forms = read("tables/language/forms.lisp");
    let operations = read("tables/capability/operations.lisp");
    let shared = table.replace(
        ":written-by [:c :cpp :rust], :round-trips [:c :rust]})\n(construct add.trap",
        ":written-by [:c :cpp :rust], :round-trips [:c :rust], :lowers-to add.wrap})\n(construct add.trap",
    );
    assert_ne!(shared, table);
    let p = c_family::problems(&forms, &operations, &shared);
    assert!(
        p.iter().any(|m| m.contains("`:lowers-to` on a row")),
        "{p:?}"
    );
    let p = c_family::problems(&forms, &operations, &dropped);
    assert!(p.iter().any(|m| m.contains("`:lowered` without")), "{p:?}");
    let cpp = table.replace(
        ":lowered [:c]})\n(construct sar.trap",
        ":lowered [:cpp]})\n(construct sar.trap",
    );
    assert_ne!(cpp, table);
    let p = c_family::problems(&forms, &operations, &cpp);
    assert!(p.iter().any(|m| m.contains("`:lowered` without")), "{p:?}");
    let own = table.replace(
        ":lowered [:c]})\n(construct sar.trap",
        ":lowered [:c :rust]})\n(construct sar.trap",
    );
    assert_ne!(own, table);
    let p = c_family::problems(&forms, &operations, &own);
    assert!(p.iter().any(|m| m.contains("the row's own")), "{p:?}");
}

#[test]
fn generated_tables_pass() {
    assert_clean("generated tables", coverage::generated_tables(&root()));
}

#[test]
fn generated_tables_fail_when_the_table_changes() {
    let copy = Copy::new("tables");
    let path = "tables/lisp/c-family.lisp";
    let table = fs::read_to_string(copy.path.join(path)).unwrap();
    let changed = table.replace(
        "(construct xor {:group :arithmetic, :spelling {:c \" ^ \", :rust \" ^ \"}",
        "(construct xor {:group :arithmetic, :spelling {:c \" ^ \", :rust \" ~ \"}",
    );
    assert_ne!(changed, table);
    copy.write(path, &changed);
    let p = coverage::generated_tables(&copy.path);
    assert!(p.iter().any(|m| m.contains("spellings.rs")), "{p:?}");
    let dropped = table.replace(":spelling {:c \" / \"}, ", "");
    assert_ne!(dropped, table);
    copy.write(path, &dropped);
    assert!(!coverage::generated_tables(&copy.path).is_empty());
    let unlowered = table.replace(", :lowers-to sar.trap, :lowered [:c]})", "})");
    assert_ne!(unlowered, table);
    copy.write(path, &unlowered);
    let p = coverage::generated_tables(&copy.path);
    assert!(p.iter().any(|m| m.contains("lowerings.rs")), "{p:?}");
    let otherwise = table.replace(":else {:c \"else\", :rust \"else\"}", ":else {:c \"else\"}");
    assert_ne!(otherwise, table);
    copy.write(path, &otherwise);
    let p = coverage::generated_tables(&copy.path);
    assert!(p.iter().any(|m| m.contains("keywords.rs")), "{p:?}");
}

#[test]
fn test_folders_pass() {
    assert_clean("test folders", checks::test_folders(&root()));
}

#[test]
fn crate_folders_pass() {
    assert_clean("crate folders", checks::crate_folders(&root()));
}

#[test]
fn no_unsafe_passes() {
    assert_clean("no unsafe", checks::no_unsafe(&root()));
}

#[test]
fn layout_fails_on_planted_test() {
    let copy = Copy::new("layout");
    copy.write(
        "crates/cap-common/src/planted.rs",
        "#[cfg(test)]\nmod tests {}\n",
    );
    assert!(!checks::layout(&copy.path).is_empty());
    let copy = Copy::new("layout-dir");
    copy.write("crates/cap-lisp/tests/planted.rs", "");
    assert!(!checks::layout(&copy.path).is_empty());
}

#[test]
fn std_boundary_fails_on_planted_std() {
    let copy = Copy::new("std");
    copy.write(
        "crates/cap-lisp/src/planted.rs",
        "fn f() { let _ = std::process::id(); }\n",
    );
    assert!(!checks::std_boundary(&copy.path).is_empty());
    let copy = Copy::new("std-system");
    copy.write(
        "crates/cap-common/src/system/planted.rs",
        "fn f() { let _ = std::process::id(); }\n",
    );
    assert!(checks::std_boundary(&copy.path).is_empty());
}

#[test]
fn dependencies_fail_on_planted_crate() {
    let copy = Copy::new("deps");
    copy.append(
        "crates/cap-lisp/Cargo.toml",
        "\n[dependencies]\nlibc = \"0.2\"\n",
    );
    assert!(!checks::dependencies(&copy.path).is_empty());
    let copy = Copy::new("deps-lock");
    copy.append(
        "Cargo.lock",
        "\n[[package]]\nname = \"libc\"\nversion = \"0.2.0\"\nsource = \"registry+https://example.invalid\"\n",
    );
    assert!(!checks::dependencies(&copy.path).is_empty());
}

#[test]
fn cap_kernel_tcb_dependencies_fail_on_planted_dependency() {
    let copy = Copy::new("tcb-prove");
    copy.append(
        "crates/cap-kernel/Cargo.toml",
        "\ncap-prove = { path = \"../cap-prove\" }\n",
    );
    let problems = checks::cap_kernel_tcb_dependencies(&copy.path);
    assert!(
        problems.iter().any(|p| p.contains("cap-prove")),
        "{problems:?}"
    );

    let copy = Copy::new("tcb-dev-dep");
    copy.append(
        "crates/cap-kernel/Cargo.toml",
        "\n[dev-dependencies]\ncap-infer = { path = \"../cap-infer\" }\n",
    );
    let problems = checks::cap_kernel_tcb_dependencies(&copy.path);
    assert!(
        problems.iter().any(|p| p.contains("cap-infer")),
        "{problems:?}"
    );

    let copy = Copy::new("tcb-alias");
    copy.append(
        "crates/cap-kernel/Cargo.toml",
        "\ncap-common = { package = \"cap-opt\", path = \"../cap-opt\" }\n",
    );
    let problems = checks::cap_kernel_tcb_dependencies(&copy.path);
    assert!(!problems.is_empty(), "aliased TCB dep must be caught");
}

#[test]
fn cap_thin_router_dependencies_fail_on_planted_dependency() {
    let copy = Copy::new("thin-router-kernel");
    copy.append(
        "crates/cap/Cargo.toml",
        "\n[dev-dependencies]\ncap-kernel = { path = \"../cap-kernel\" }\n",
    );
    let problems = checks::cap_thin_router_dependencies(&copy.path);
    assert!(
        problems.iter().any(|p| p.contains("cap-kernel")),
        "{problems:?}"
    );
}

#[test]
fn cap_pure_frontend_modules_fail_on_planted_module() {
    for name in ["build.rs", "explain.rs", "install.rs", "cache.rs"] {
        let copy = Copy::new(&format!("pure-frontend-{name}"));
        copy.write(&format!("crates/cap/src/{name}"), "pub fn planted() {}\n");
        let problems = checks::cap_pure_frontend_modules(&copy.path);
        assert!(
            problems.iter().any(|p| p.contains(name)),
            "expected violation for {name}: {problems:?}"
        );
    }
}

#[test]
fn base_rust_fails_on_planted_vec() {
    let copy = Copy::new("base");
    copy.write(
        "crates/cap-query/src/planted.rs",
        "fn f() -> Vec<u8> { Vec::new() }\n",
    );
    assert!(!checks::base_rust(&copy.path).is_empty());
}

#[test]
fn misc_reference_fails_on_planted_path() {
    let copy = Copy::new("misc");
    let path = [".", "misc/git/riscv-opcodes"].concat();
    copy.write("tables/planted.lisp", &format!("; from {path}\n"));
    assert!(!checks::misc_references(&copy.path).is_empty());
}

#[test]
fn test_folders_fail_on_planted_folder() {
    let copy = Copy::new("folders");
    copy.write("tests/cap-cxx/main.rs", "");
    assert!(!checks::test_folders(&copy.path).is_empty());
    let copy = Copy::new("folders-missing");
    fs::remove_file(copy.path.join("tests/crates/cap-lisp/main.rs")).unwrap();
    assert!(!checks::test_folders(&copy.path).is_empty());
    let copy = Copy::new("helpers-planted-test");
    copy.write("tests/helpers/planted.rs", "#[test]\nfn illegal() {}\n");
    assert!(
        checks::test_folders(&copy.path)
            .iter()
            .any(|p| p.contains("tests/helpers/")),
        "tests/helpers/ must reject #[test] definitions"
    );
}

#[test]
fn crate_folders_fail_on_an_unlisted_or_missing_crate() {
    let copy = Copy::new("crates-unlisted");
    copy.write(
        "crates/cap-planted/Cargo.toml",
        "[package]\nname = \"cap-planted\"\n",
    );
    let problems = checks::crate_folders(&copy.path);
    assert!(
        problems.iter().any(|p| p.contains("crates/cap-planted/")),
        "{problems:?}"
    );
    let copy = Copy::new("crates-missing");
    let text = fs::read_to_string(copy.path.join("Cargo.toml")).unwrap();
    let planted = if text.contains("exclude = [") {
        text.replace("exclude = [", "exclude = [\"crates/cap-gone\", ")
    } else {
        text.replace(
            "[workspace]\n",
            "[workspace]\nexclude = [\"crates/cap-gone\"]\n",
        )
    };
    assert_ne!(planted, text);
    fs::write(copy.path.join("Cargo.toml"), planted).unwrap();
    let problems = checks::crate_folders(&copy.path);
    assert!(
        problems.iter().any(|p| p.contains("crates/cap-gone/")),
        "{problems:?}"
    );
    assert!(!checks::excluded(&root()).contains(&"cap-riscv".to_string()));
    assert!(checks::packages(&root()).contains(&"cap-riscv".to_string()));
}

#[test]
fn no_unsafe_fails_on_planted_unsafe_or_foreign_code() {
    let copy = Copy::new("unsafe");
    copy.write(
        "crates/cap-common/src/system/planted.rs",
        "pub fn f(p: *const u8) -> u8 { unsafe { *p } }\n",
    );
    assert_eq!(checks::no_unsafe(&copy.path).len(), 1);
    let copy = Copy::new("unsafe-extern");
    copy.write(
        "crates/cap-common/src/system/planted.rs",
        "extern \"C\" { fn isatty(fd: i32) -> i32; }\n",
    );
    assert_eq!(checks::no_unsafe(&copy.path).len(), 1);
    let copy = Copy::new("unsafe-page");
    let page = "crates/cap-common/src/window/page.rs";
    let text = std::fs::read_to_string(root().join(page)).unwrap();
    copy.write(page, &format!("{text}\nfn g() {{ unsafe {{}} }}\n"));
    assert_eq!(checks::no_unsafe(&copy.path).len(), 1);
}

fn lint(source: &str) -> Vec<String> {
    checks::base_rust_problems(&scan::tokens(source))
        .into_iter()
        .map(|(_, m)| m)
        .collect()
}

#[test]
fn base_rust_accepts_base_rust() {
    let source = r#"
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { A, B }

#[repr(C)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

static TABLE: &[u8] = include_bytes!("table.lisp");

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    pub fn next(&mut self) -> Option<u8> {
        if self.at < self.bytes.len() {
            let b = self.bytes[self.at];
            self.at += 1;
            return Some(b);
        }
        None
    }

    pub fn count(&mut self, wanted: u8) -> Result<usize, Kind> {
        let mut n = 0;
        let mut i = 0;
        while i < self.bytes.len() {
            if self.bytes[i] == wanted || self.bytes[i] != 0 && wanted >= 1 {
                n += 1;
            }
            i += 1;
        }
        let mut flags = 0u8;
        flags |= 1;
        match self.bytes.len() {
            0 | 1 => return Err(Kind::A),
            _ => {}
        }
        let text = "Vec<u8> for |x| x.iter() println!()";
        let c = '|';
        let _ = (text, c, flags, TABLE);
        Ok(n)
    }
}

pub fn check(r: &mut Reader) -> Result<u8, Kind> {
    let _ = r.count(1)?;
    loop {
        match r.next() {
            Some(b) => return Ok(b),
            None => return Err(Kind::B),
        }
    }
}
"#;
    assert_eq!(lint(source), Vec::<String>::new());
}

#[test]
fn base_rust_rejects_each_construct() {
    let cases = [
        ("fn f() { let v: Vec<u8> = Vec::new(); }", "Vec"),
        ("fn f() -> String { todo() }", "String"),
        ("fn f<T>(x: T) -> T { x }", "generic"),
        ("struct S<T> { x: T }", "generic"),
        ("fn f() { let x = parse::<u8>(); }", "turbofish"),
        ("trait T {}", "trait"),
        ("fn f(x: &dyn T) {}", "dyn"),
        ("fn f(x: impl T) {}", "impl Trait"),
        ("fn f() -> impl T { x }", "impl Trait"),
        ("impl T for S {}", "for"),
        ("fn f() { for i in 0..3 {} }", "for"),
        ("fn f() { let g = |x| x + 1; }", "closure"),
        ("fn f() { call(|| 1); }", "closure"),
        ("fn f() { let g = move || 1; }", "move"),
        ("fn f() { println!(\"x\"); }", "macro"),
        ("macro_rules! m { () => {} }", "macro_rules"),
        ("#[derive(Debug)] struct S;", "derive"),
        ("fn f(a: &[u8]) { a.iter(); }", "iterator"),
        ("async fn f() {}", "async"),
        ("fn f() { let b: Box<u8> = make(); }", "Box"),
        ("fn f() where u8: Sized {}", "where"),
    ];
    for (source, expected) in cases {
        let found = lint(source);
        assert!(
            found.iter().any(|m| m.contains(expected)),
            "expected `{expected}` for {source:?}, got {found:?}"
        );
    }
}

#[test]
fn codes_and_explain_texts_agree() {
    assert_clean("code register", codes::codes(&root()));
}

#[test]
fn codes_fail_on_planted_unexplained_code() {
    let copy = Copy::new("codes");
    copy.append("tables/codes.lisp", "(code R099 \"planted\")\n");
    let problems = codes::codes(&copy.path);
    assert!(problems.iter().any(|p| p.contains("R099")), "{problems:?}");
    let copy = Copy::new("codes-extra");
    copy.append("tables/explain/R.lisp", "(explain R098 \"planted\")\n");
    let problems = codes::codes(&copy.path);
    assert!(problems.iter().any(|p| p.contains("R098")), "{problems:?}");
}

#[test]
fn coverage_passes() {
    assert_clean("coverage", coverage::coverage(&root()));
}

#[test]
fn coverage_fails_naming_an_untested_item() {
    let path = coverage::planted(
        "untested",
        "(coverage sample (list form (items covered planted-member))\n\
         (covers form \"covered\" \"main.rs\" covered))\n",
    );
    fs::write(path.join("tests/sample/main.rs"), "fn covered() {}\n").unwrap();
    let out = path.join("tests/sample/generated");
    let status = Command::new(env!("CARGO_BIN_EXE_cap-test"))
        .args([
            "--root",
            path.to_str().unwrap(),
            "generate",
            "tests/sample/coverage.lisp",
        ])
        .arg(&out)
        .arg("--temp-dir")
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let problems = coverage::coverage(&path);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("planted-member"), "{problems:?}");
    fs::write(path.join("tests/sample/main.rs"), "fn other() {}\n").unwrap();
    let problems = coverage::coverage(&path);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("names no function `covered`")),
        "{problems:?}"
    );
    let _ = fs::remove_dir_all(&path);
}

#[test]
fn coverage_fails_on_stale_or_unrun_cases() {
    let path = coverage::planted("stale", "(coverage sample (relocations \"rel.lisp\"))\n");
    fs::write(path.join("rel.lisp"), "(relocation BRANCH 16 static)\n").unwrap();
    let out = path.join("tests/sample/generated");
    let generate = || {
        Command::new(env!("CARGO_BIN_EXE_cap-test"))
            .args([
                "--root",
                path.to_str().unwrap(),
                "generate",
                "tests/sample/coverage.lisp",
            ])
            .arg(&out)
            .arg("--temp-dir")
            .arg(&path)
            .status()
            .unwrap()
    };
    assert!(generate().success());
    let problems = coverage::coverage(&path);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no test in tests/sample/ runs these cases")),
        "{problems:?}"
    );
    fs::write(
        path.join("tests/sample/main.rs"),
        "const CASES: &str = \"generated/relocation.lisp\";\n",
    )
    .unwrap();
    assert_clean("coverage", coverage::coverage(&path));
    fs::remove_file(out.join("relocation.lisp")).unwrap();
    let problems = coverage::coverage(&path);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("relocation.lisp is missing")),
        "{problems:?}"
    );
    assert!(generate().success());
    fs::write(
        path.join("rel.lisp"),
        "(relocation BRANCH 16 static)\n(relocation JAL 17 static)\n",
    )
    .unwrap();
    let problems = coverage::coverage(&path);
    assert!(
        problems.iter().any(|p| p.contains("out of date")),
        "{problems:?}"
    );
    let _ = fs::remove_dir_all(&path);
}

#[test]
fn completeness_every_generator_kind_and_code_letter_is_claimed() {
    let r = root();
    let codes_text = fs::read_to_string(r.join("tables/codes.lisp")).unwrap();
    let mut letters = std::collections::BTreeSet::new();
    for line in codes_text.lines() {
        if let Some(rest) = line.trim().strip_prefix("(code ")
            && let Some(ch) = rest.chars().next()
            && ch.is_ascii_uppercase()
        {
            letters.insert(ch);
        }
    }
    let mut all_cov = String::new();
    for pkg in coverage::packages(&r) {
        let p = r.join("tests").join(&pkg).join("coverage.lisp");
        all_cov.push_str(&fs::read_to_string(&p).unwrap());
        all_cov.push('\n');
    }
    let mut claimed_letters = std::collections::BTreeSet::new();
    for line in all_cov.lines() {
        if let Some(idx) = line.find("(codes \"tables/codes.lisp\"") {
            let tail = &line[idx + "(codes \"tables/codes.lisp\"".len()..];
            let tail = tail.split("(except").next().unwrap_or(tail);
            for tok in tail.split(|c: char| c.is_whitespace() || c == ')' || c == '"') {
                if tok.len() == 1 {
                    let ch = tok.chars().next().unwrap();
                    if ch.is_ascii_uppercase() {
                        claimed_letters.insert(ch);
                    }
                }
            }
        }
    }
    let missing_letters: Vec<char> = letters.difference(&claimed_letters).copied().collect();
    assert!(
        missing_letters.is_empty(),
        "unclaimed code letters in coverage.lisp: {missing_letters:?}"
    );
    for kind in [
        "grammar",
        "opcodes",
        "rules",
        "codes",
        "relocations",
        "flags",
        "list",
    ] {
        assert!(
            all_cov.contains(&format!("({kind} ")),
            "unclaimed generator kind `{kind}` across coverage.lisp files"
        );
    }
}

#[test]
fn no_mod_rs_passes() {
    assert_clean("no legacy mod.rs", checks::no_mod_rs(&root()));
}

#[test]
fn no_mod_rs_fails_on_planted_mod_rs() {
    let c = Copy::new("no-mod-rs");
    let planted = c.path.join("crates/cap-common/src/planted/mod.rs");
    fs::create_dir_all(planted.parent().unwrap()).unwrap();
    fs::write(&planted, "// planted\n").unwrap();
    let problems = checks::no_mod_rs(&c.path);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("crates/cap-common/src/planted/mod.rs")),
        "expected planted mod.rs to fail check: {problems:?}"
    );
}

#[test]
fn strict_ascii_passes() {
    assert_clean("strict 7-bit ASCII", checks::strict_ascii(&root()));
}

#[test]
fn strict_ascii_fails_on_planted_non_ascii() {
    let c = Copy::new("strict-ascii");
    let planted = c.path.join("crates/cap-common/src/planted_ascii.rs");
    fs::write(&planted, b"// em-dash \xe2\x80\x94 forbidden\n").unwrap();
    let problems = checks::strict_ascii(&c.path);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("crates/cap-common/src/planted_ascii.rs")),
        "expected planted non-ASCII byte to fail check: {problems:?}"
    );
}
