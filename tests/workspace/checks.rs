// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::{Path, PathBuf};

use crate::scan::{Kind, Token, tokens};

pub fn packages(root: &Path) -> Vec<String> {
    listed(root, "members")
}

pub fn excluded(root: &Path) -> Vec<String> {
    listed(root, "exclude")
}

fn listed(root: &Path, key: &str) -> Vec<String> {
    let text = read(&root.join("Cargo.toml"));
    let mut names = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if !inside {
            match line.strip_prefix(key) {
                Some(rest) if rest.trim_start().starts_with('=') => inside = true,
                _ => continue,
            }
        }
        let mut quoted = line.split('"').skip(1).step_by(2);
        for item in quoted.by_ref() {
            names.push(item.strip_prefix("crates/").unwrap_or(item).to_string());
        }
        if line.contains(']') {
            break;
        }
    }
    names.sort();
    names
}

pub fn crate_folders(root: &Path) -> Vec<String> {
    let members = packages(root);
    let outside = excluded(root);
    let mut problems = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().join("Cargo.toml").is_file()
                && !members.contains(&name)
                && !outside.contains(&name)
            {
                problems.push(format!(
                    "crates/{name}/ is neither a workspace member nor in `exclude`"
                ));
            }
        }
    }
    for name in members.iter().chain(&outside) {
        if !root.join("crates").join(name).join("Cargo.toml").is_file() {
            problems.push(format!("crates/{name}/Cargo.toml is listed but missing"));
        }
    }
    problems
}

pub fn files(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if entry.file_name() != "target" {
                    stack.push(p);
                }
            } else if p.to_string_lossy().ends_with(suffix) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn source_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in packages(root) {
        out.extend(files(&root.join("crates").join(&p).join("src"), ".rs"));
    }
    out
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn in_system(root: &Path, path: &Path) -> bool {
    path.starts_with(root.join("crates/cap-common/src/system"))
}

pub fn layout(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for p in packages(root) {
        for extra in ["tests", "benches", "examples"] {
            if root.join("crates").join(&p).join(extra).exists() {
                problems.push(format!(
                    "crates/{p}/{extra}/ exists; tests belong in tests/{p}/"
                ));
            }
        }
    }
    for file in source_files(root) {
        let t = tokens(&read(&file));
        for i in 0..t.len() {
            let attribute = t[i].punct("#") && t.get(i + 1).is_some_and(|x| x.punct("["));
            if !attribute {
                continue;
            }
            let test = t.get(i + 2).is_some_and(|x| x.ident("test"));
            let cfg_test = t.get(i + 2).is_some_and(|x| x.ident("cfg"))
                && t.get(i + 4).is_some_and(|x| x.ident("test"));
            if test || cfg_test {
                problems.push(format!(
                    "{}:{}: test code in src/",
                    relative(root, &file),
                    t[i].line
                ));
            }
        }
    }
    problems
}

pub fn std_boundary(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for file in source_files(root) {
        if in_system(root, &file) {
            continue;
        }
        let t = tokens(&read(&file));
        for i in 0..t.len() {
            let path_root = (t[i].ident("std") || t[i].ident("core") || t[i].ident("alloc"))
                && t.get(i + 1).is_some_and(|x| x.punct(":"))
                && t.get(i + 2).is_some_and(|x| x.punct(":"));
            let extern_crate =
                t[i].ident("extern") && t.get(i + 1).is_some_and(|x| x.ident("crate"));
            if path_root || extern_crate {
                problems.push(format!(
                    "{}:{}: `{}` outside cap-common/src/system/",
                    relative(root, &file),
                    t[i].line,
                    t[i].text
                ));
            }
        }
    }
    problems
}

pub fn dependencies(root: &Path) -> Vec<String> {
    let names = packages(root);
    let mut problems = Vec::new();
    let mut manifests = vec![root.join("Cargo.toml")];
    for p in &names {
        manifests.push(root.join("crates").join(p).join("Cargo.toml"));
    }
    for manifest in manifests {
        let mut in_dependencies = false;
        for (n, line) in read(&manifest).lines().enumerate() {
            let line = line.trim();
            if line.starts_with('[') {
                let header = line.trim_matches(|c| c == '[' || c == ']');
                in_dependencies = header.ends_with("dependencies");
                if header.contains("dependencies.") {
                    problems.push(format!(
                        "{}:{}: dependency table form `{line}` is not used here",
                        relative(root, &manifest),
                        n + 1
                    ));
                }
                continue;
            }
            if !in_dependencies || line.is_empty() || line.starts_with('#') {
                continue;
            }
            let name = line
                .split('=')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            let path_ok = line.contains("path = \"../") && names.iter().any(|p| p == name);
            if !path_ok {
                problems.push(format!(
                    "{}:{}: `{name}` is not a path dependency on a workspace package",
                    relative(root, &manifest),
                    n + 1
                ));
            }
        }
    }
    let lock = read(&root.join("Cargo.lock"));
    for (n, line) in lock.lines().enumerate() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("name = ") {
            let name = rest.trim_matches('"');
            if !names.iter().any(|p| p == name) {
                problems.push(format!(
                    "Cargo.lock:{}: `{name}` is not a workspace package",
                    n + 1
                ));
            }
        }
        if line.starts_with("source = ") {
            problems.push(format!(
                "Cargo.lock:{}: package from outside the workspace",
                n + 1
            ));
        }
    }
    problems
}

const FORBIDDEN_NAMES: &[&str] = &[
    "Arc",
    "BTreeMap",
    "BTreeSet",
    "BinaryHeap",
    "Box",
    "Cell",
    "HashMap",
    "HashSet",
    "LinkedList",
    "Mutex",
    "Rc",
    "RefCell",
    "String",
    "Vec",
    "VecDeque",
    "async",
    "await",
    "dyn",
    "for",
    "macro_rules",
    "move",
    "trait",
    "where",
    "yield",
];

const FORBIDDEN_METHODS: &[&str] = &[
    "chars",
    "chunks",
    "collect",
    "enumerate",
    "into_iter",
    "iter",
    "iter_mut",
    "rev",
    "windows",
    "zip",
];

const GENERIC_TYPES: &[&str] = &["Option", "Result"];
const DERIVES: &[&str] = &["Clone", "Copy", "Eq", "PartialEq"];
const MACROS: &[&str] = &["include_bytes"];

fn closure_start(t: &[Token], i: usize) -> bool {
    if !t[i].punct("|") || i == 0 {
        return false;
    }
    let before = &t[i - 1];
    if before.punct("|") && !t[i].space_before {
        return false;
    }
    if t.get(i + 1)
        .is_some_and(|x| x.punct("=") && !x.space_before)
    {
        return false;
    }
    let assign = before.punct("=")
        && !(i >= 2
            && !before.space_before
            && (t[i - 2].punct("=")
                || t[i - 2].punct("!")
                || t[i - 2].punct("<")
                || t[i - 2].punct(">")));
    let arrow = before.punct(">") && i >= 2 && t[i - 2].punct("=") && !before.space_before;
    assign
        || arrow
        || before.punct("(")
        || before.punct(",")
        || before.punct("{")
        || before.punct(";")
        || before.ident("return")
}

fn matching_angle(t: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0;
    let mut j = i;
    while j < t.len() {
        if t[j].punct("<") {
            depth += 1;
        } else if t[j].punct(">") && !(j > 0 && t[j - 1].punct("-") && !t[j].space_before) {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        } else if t[j].punct(";") || t[j].punct("{") || t[j].punct("}") {
            return None;
        }
        j += 1;
    }
    None
}

pub fn base_rust_problems(t: &[Token]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for i in 0..t.len() {
        let x = &t[i];
        let next = t.get(i + 1);
        if x.kind == Kind::Ident && FORBIDDEN_NAMES.contains(&x.text.as_str()) {
            found.push((x.line, format!("`{}` is outside base Rust", x.text)));
        }
        if x.kind == Kind::Ident
            && next.is_some_and(|n| n.punct("<") && !n.space_before)
            && !GENERIC_TYPES.contains(&x.text.as_str())
        {
            let lifetimes_only = match matching_angle(t, i + 1) {
                Some(end) => t[i + 2..end]
                    .iter()
                    .all(|y| y.kind == Kind::Lifetime || y.punct(",")),
                None => false,
            };
            if !lifetimes_only {
                found.push((
                    x.line,
                    format!("generic `{}<...>` is outside base Rust", x.text),
                ));
            }
        }
        if x.punct(":")
            && next.is_some_and(|n| n.punct(":") && !n.space_before)
            && t.get(i + 2)
                .is_some_and(|n| n.punct("<") && !n.space_before)
        {
            found.push((x.line, String::from("turbofish `::<` is outside base Rust")));
        }
        if x.ident("impl") && i > 0 {
            let b = &t[i - 1];
            if b.punct(":") || b.punct(">") || b.punct("(") || b.punct(",") || b.punct("&") {
                found.push((x.line, String::from("`impl Trait` is outside base Rust")));
            }
        }
        if x.kind == Kind::Ident
            && next.is_some_and(|n| n.punct("!") && !n.space_before)
            && t.get(i + 2)
                .is_some_and(|n| n.punct("(") || n.punct("[") || n.punct("{"))
            && !MACROS.contains(&x.text.as_str())
        {
            found.push((x.line, format!("macro `{}!` is outside base Rust", x.text)));
        }
        if x.punct("#")
            && next.is_some_and(|n| n.punct("["))
            && t.get(i + 2).is_some_and(|n| n.ident("derive"))
        {
            let mut j = i + 4;
            while j < t.len() && !t[j].punct(")") {
                if t[j].kind == Kind::Ident && !DERIVES.contains(&t[j].text.as_str()) {
                    found.push((
                        t[j].line,
                        format!("derive `{}` is outside base Rust", t[j].text),
                    ));
                }
                j += 1;
            }
        }
        if x.punct(".")
            && next.is_some_and(|n| {
                n.kind == Kind::Ident && FORBIDDEN_METHODS.contains(&n.text.as_str())
            })
            && t.get(i + 2).is_some_and(|n| n.punct("("))
        {
            found.push((
                x.line,
                format!(
                    "iterator method `.{}()` is outside base Rust",
                    t[i + 1].text
                ),
            ));
        }
        if closure_start(t, i) {
            found.push((x.line, String::from("closure is outside base Rust")));
        }
    }
    found
}

pub fn base_rust(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for file in source_files(root) {
        if in_system(root, &file) {
            continue;
        }
        for (line, message) in base_rust_problems(&tokens(&read(&file))) {
            problems.push(format!("{}:{line}: {message}", relative(root, &file)));
        }
    }
    problems
}

pub fn no_unsafe(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for file in source_files(root) {
        let t = tokens(&read(&file));
        for i in 0..t.len() {
            let foreign =
                t[i].ident("extern") && t.get(i + 1).is_some_and(|x| x.kind == Kind::Literal);
            if t[i].ident("unsafe") || foreign {
                let what = if foreign { "extern \"...\"" } else { "unsafe" };
                problems.push(format!(
                    "{}:{}: `{what}`; ess uses the standard library alone",
                    relative(root, &file),
                    t[i].line
                ));
            }
        }
    }
    problems
}

pub fn misc_references(root: &Path) -> Vec<String> {
    let needle = [".", "misc"].concat();
    let mut paths = vec![root.join("Cargo.toml")];
    for dir in ["crates", "tests", "tables"] {
        paths.extend(files(&root.join(dir), ""));
    }
    let mut problems = Vec::new();
    for path in paths {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (n, line) in text.lines().enumerate() {
            if line.contains(&needle) {
                problems.push(format!(
                    "{}:{}: names {needle}",
                    relative(root, &path),
                    n + 1
                ));
            }
        }
    }
    problems
}

const TAXONOMY_DIRS: &[&str] = &[
    "unit",
    "integration",
    "e2e",
    "property",
    "fuzz",
    "differential",
    "regression",
    "perf",
    "formal",
    "helpers",
];

pub fn test_folders(root: &Path) -> Vec<String> {
    let names = packages(root);
    let outside = excluded(root);
    let mut problems = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("tests")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir()
                && name != "workspace"
                && name != "crates"
                && !TAXONOMY_DIRS.contains(&name.as_str())
                && !outside.contains(&name)
            {
                problems.push(format!(
                    "tests/{name}/ matches no top-level test category (crate suites belong under tests/crates/)"
                ));
            }
        }
    }
    let crates_tests = root.join("tests").join("crates");
    if let Ok(entries) = fs::read_dir(&crates_tests) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() && !names.contains(&name) && !outside.contains(&name) {
                problems.push(format!("tests/crates/{name}/ matches no package"));
            }
        }
    }
    for p in &names {
        if !crates_tests.join(p).join("main.rs").is_file() {
            problems.push(format!("package {p} has no tests/crates/{p}/main.rs"));
        }
    }
    for cat in TAXONOMY_DIRS {
        let dir = root.join("tests").join(cat);
        if !dir.is_dir() {
            problems.push(format!("missing test taxonomy folder tests/{cat}/"));
            continue;
        }
        if *cat == "helpers" {
            for file in files(&dir, ".rs") {
                let t = tokens(&read(&file));
                for i in 0..t.len() {
                    if t[i].punct("#")
                        && t.get(i + 1).is_some_and(|x| x.punct("["))
                        && t.get(i + 2).is_some_and(|x| x.ident("test"))
                    {
                        problems.push(format!(
                            "{}:{}: #[test] is forbidden inside tests/helpers/",
                            relative(root, &file),
                            t[i].line
                        ));
                    }
                }
            }
        } else if !dir.join("main.rs").is_file() {
            problems.push(format!("test taxonomy folder tests/{cat}/ has no main.rs"));
        }
        if *cat == "fuzz" && files(&dir.join("corpus"), "").is_empty() {
            problems.push(String::from(
                "tests/fuzz/corpus/ must contain offline seed files",
            ));
        }
    }
    problems
}

const CAP_KERNEL_TCB_DEPS: &[&str] = &["cap-common", "cap-common-elf", "cap-common-riscv"];

pub fn cap_kernel_tcb_dependencies(root: &Path) -> Vec<String> {
    let manifest = root.join("crates/cap-kernel/Cargo.toml");
    let text = read(&manifest);
    if text.is_empty() {
        return vec![String::from("crates/cap-kernel/Cargo.toml is missing")];
    }
    let mut problems = Vec::new();
    let mut in_dependencies = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            in_dependencies = header.ends_with("dependencies");
            if header.contains("dependencies.") {
                problems.push(format!(
                    "crates/cap-kernel/Cargo.toml:{}: unexpected dependency table `{line}`",
                    n + 1
                ));
            }
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line
            .split('=')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"');
        let expected_path = format!("path = \"../{name}\"");
        if !CAP_KERNEL_TCB_DEPS.contains(&name) || !line.contains(&expected_path) {
            problems.push(format!(
                "crates/cap-kernel/Cargo.toml:{}: `{name}` violates cap-kernel TCB allowlist {CAP_KERNEL_TCB_DEPS:?}",
                n + 1
            ));
        }
    }
    problems
}

const CAP_THIN_ROUTER_DEPS: &[&str] = &["cap-common"];

pub fn cap_thin_router_dependencies(root: &Path) -> Vec<String> {
    let manifest = root.join("crates/cap/Cargo.toml");
    let text = read(&manifest);
    if text.is_empty() {
        return vec![String::from("crates/cap/Cargo.toml is missing")];
    }
    let mut problems = Vec::new();
    let mut in_dependencies = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            in_dependencies = header.ends_with("dependencies");
            if header.contains("dependencies.") {
                problems.push(format!(
                    "crates/cap/Cargo.toml:{}: unexpected dependency table `{line}`",
                    n + 1
                ));
            }
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line
            .split('=')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"');
        let expected_path = format!("path = \"../{name}\"");
        if !CAP_THIN_ROUTER_DEPS.contains(&name) || !line.contains(&expected_path) {
            problems.push(format!(
                "crates/cap/Cargo.toml:{}: `{name}` violates cap thin-router allowlist {CAP_THIN_ROUTER_DEPS:?}",
                n + 1
            ));
        }
    }
    problems
}

const CAP_PURE_FRONTEND_ALLOWED_SRC: &[&str] = &[
    "command.rs",
    "command/entry.rs",
    "command/route.rs",
    "error.rs",
    "help.rs",
    "lib.rs",
    "main.rs",
];

pub fn cap_pure_frontend_modules(root: &Path) -> Vec<String> {
    let dir = root.join("crates/cap/src");
    let mut problems = Vec::new();
    for file in files(&dir, ".rs") {
        let rel = file
            .strip_prefix(&dir)
            .unwrap_or(&file)
            .to_string_lossy()
            .into_owned();
        if !CAP_PURE_FRONTEND_ALLOWED_SRC.contains(&rel.as_str()) {
            problems.push(format!(
                "crates/cap/src/{rel}: forbidden embedded workflow/utility module; crates/cap/src/ allows only {CAP_PURE_FRONTEND_ALLOWED_SRC:?}"
            ));
        }
    }
    problems
}

pub fn no_mod_rs(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for dir in ["crates", "tests"] {
        for file in files(&root.join(dir), ".rs") {
            if file.file_name().is_some_and(|n| n == "mod.rs") {
                problems.push(format!(
                    "{}: legacy mod.rs module layout is forbidden; use modern Rust <name>.rs + <name>/ layout",
                    relative(root, &file)
                ));
            }
        }
    }
    problems
}

pub fn strict_ascii(root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    for top in ["README.md", "THREAT_MODEL.md", "LICENSE", "commit.sh"] {
        let p = root.join(top);
        if p.is_file() {
            paths.push(p);
        }
    }
    paths.extend(files(&root.join("examples/cheribsd"), ".sh"));
    paths.extend(files(&root.join("examples/cheri-linux"), ".sh"));
    paths.extend(files(&root.join("skills"), "SKILL.md"));
    paths.extend(files(&root.join("crates"), ".rs"));
    paths.extend(files(&root.join("tables"), ""));
    let mut problems = Vec::new();
    for path in paths {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        for (idx, line) in bytes.split(|&b| b == b'\n').enumerate() {
            if line.windows(3).any(|w| w == [0xe2, 0x80, 0x94] || w == [0xe2, 0x80, 0x93]) {
                problems.push(format!(
                    "{}:{}: Unicode em-dash/en-dash found (ALL-030 forbids em-dashes and en-dashes)",
                    relative(root, &path),
                    idx + 1
                ));
                break;
            }
            if line.iter().any(|&b| b >= 0x80) {
                problems.push(format!(
                    "{}:{}: non-ASCII byte found (ALL-025 requires strict 7-bit ASCII)",
                    relative(root, &path),
                    idx + 1
                ));
                break;
            }
        }
    }
    problems
}

const HEADING_MINOR_WORDS: &[&str] = &[
    "a", "an", "and", "at", "but", "by", "for", "from", "in", "into", "nor", "of", "on", "or",
    "outside", "over", "the", "to", "under", "vs", "with", "within",
];

const AMERICAN_HEADING_WORDS: &[&str] = &[
    "behavior",
    "behaviors",
    "color",
    "colored",
    "coloring",
    "colors",
    "flavor",
    "flavors",
    "license",
    "licenses",
    "optimization",
    "optimizations",
];

const VERBATIM_HEADING_PHRASES: &[&str] = &[
    "Apache License, Version 2.0",
    "MIT License",
    "Apache-2.0 WITH LLVM-exception",
    "MIT OR Apache-2.0",
    "CC-BY-4.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Apache-2.0",
    "CHERI-Linux",
    "CHERI-Zephyr",
    "CHERIoT-LLVM",
    "RISC-V",
    "Out-of-TCB",
    "Drop-in",
    "Re-checking",
];

fn replace_backtick_spans(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`'
            && let Some(end_rel) = raw[i + 1..].find('`')
        {
            out.push_str(" CODE ");
            i = i + 1 + end_rel + 1;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_leading_number_prefix(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        text[i..].trim()
    } else {
        text.trim()
    }
}

fn split_heading_clauses(cleaned: &str) -> Vec<&str> {
    let bytes = cleaned.as_bytes();
    let mut clauses = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'(' || b == b')' {
            clauses.push(&cleaned[start..i]);
            i += 1;
            start = i;
            continue;
        }
        if b == b':' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_whitespace() {
            clauses.push(&cleaned[start..i]);
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            start = i;
            continue;
        }
        if b.is_ascii_whitespace() {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len()
                && bytes[j] == b'-'
                && j + 1 < bytes.len()
                && bytes[j + 1].is_ascii_whitespace()
            {
                clauses.push(&cleaned[start..i]);
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                i = j;
                start = i;
                continue;
            }
        }
        i += 1;
    }
    clauses.push(&cleaned[start..]);
    clauses
}

fn heading_tokens(clause: &str) -> Vec<&str> {
    let bytes = clause.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'\''
                    || bytes[i] == b'+'
                    || bytes[i] == b'-')
            {
                i += 1;
            }
            out.push(&clause[start..i]);
        } else {
            i += 1;
        }
    }
    out
}

fn is_table_separator(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('|') else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    rest.starts_with("---")
}

pub fn check_heading_title(raw_title: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let no_code = replace_backtick_spans(raw_title);
    let mut cleaned = strip_leading_number_prefix(&no_code).to_string();
    for phrase in VERBATIM_HEADING_PHRASES {
        cleaned = cleaned.replace(phrase, " PROPER ");
    }
    for clause in split_heading_clauses(&cleaned) {
        for (idx, tok) in heading_tokens(clause).into_iter().enumerate() {
            if tok == "CODE" || tok == "PROPER" {
                continue;
            }
            for (pidx, part) in tok.split('-').enumerate() {
                let Some(&first) = part.as_bytes().first() else {
                    continue;
                };
                if !first.is_ascii_alphabetic() {
                    continue;
                }
                let low = part.to_ascii_lowercase();
                if AMERICAN_HEADING_WORDS.contains(&low.as_str()) {
                    errs.push(format!("American spelling `{part}` in `{raw_title}`"));
                }
                let is_initial = idx == 0 && pidx == 0;
                if is_initial {
                    if !first.is_ascii_uppercase() {
                        errs.push(format!(
                            "uncapitalised initial word `{tok}` in `{raw_title}`"
                        ));
                    }
                } else if HEADING_MINOR_WORDS.contains(&low.as_str()) {
                    if part != low {
                        errs.push(format!("capitalised minor word `{tok}` in `{raw_title}`"));
                    }
                } else if !first.is_ascii_uppercase() {
                    errs.push(format!("uncapitalised major word `{tok}` in `{raw_title}`"));
                }
            }
        }
    }
    errs
}

pub fn doc_headings(root: &Path) -> Vec<String> {
    let mut docs = Vec::new();
    for top in ["README.md", "THREAT_MODEL.md", "THIRD_PARTY_NOTICES.md"] {
        let p = root.join(top);
        if p.is_file() {
            docs.push(p);
        }
    }
    docs.extend(files(&root.join("skills"), "SKILL.md"));
    let mut problems = Vec::new();
    for doc in docs {
        let text = read(&doc);
        let lines: Vec<&str> = text.lines().collect();
        let mut in_code = false;
        for (idx, line) in lines.iter().enumerate() {
            let lineno = idx + 1;
            if line.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                continue;
            }
            if line.starts_with('#') {
                let heading = line.trim_start_matches('#').trim();
                for err in check_heading_title(heading) {
                    problems.push(format!("{}:{lineno}: {err}", relative(root, &doc)));
                }
            } else if line.starts_with('|')
                && lineno < lines.len()
                && is_table_separator(lines[lineno])
            {
                let trimmed = line.trim().trim_matches('|');
                for cell in trimmed.split('|') {
                    let cell = cell.trim();
                    if !cell.is_empty() {
                        for err in check_heading_title(cell) {
                            problems.push(format!(
                                "{}:{lineno} (table header): {err}",
                                relative(root, &doc)
                            ));
                        }
                    }
                }
            }
        }
    }
    problems
}

pub fn commit_script(root: &Path) -> Vec<String> {
    let path = root.join("commit.sh");
    if !path.is_file() {
        return vec![String::from("commit.sh is missing")];
    }
    let text = read(&path);
    let mut code = String::new();
    for line in text.lines() {
        if !line.trim_start().starts_with('#') {
            code.push_str(line);
            code.push('\n');
        }
    }
    let mut problems = Vec::new();
    let forbidden = [
        String::from(".acceptance"),
        [".", "misc"].concat(),
        String::from(".thirdparty"),
        String::from("AGENTS.md"),
        String::from(".agents"),
        String::from(".github"),
    ];
    for pat in &forbidden {
        if code.contains(pat.as_str()) {
            problems.push(format!(
                "commit.sh must never include or reference `{pat}`"
            ));
        }
    }

    let bytes = code.as_bytes();
    let needle = b"commit_if_staged";
    let mut msgs = Vec::new();
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_')
        {
            let mut j = i + needle.len();
            let mut ws = 0;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
                ws += 1;
            }
            if ws > 0 && j < bytes.len() && bytes[j] == b'"' {
                j += 1;
                let start = j;
                while j < bytes.len() && bytes[j] != b'"' {
                    if bytes[j] == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                if j < bytes.len() {
                    msgs.push(code[start..j].to_string());
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    if msgs.is_empty() {
        problems.push(String::from(
            "expected at least one commit_if_staged message in commit.sh",
        ));
    }
    for msg in msgs {
        if msg != msg.to_lowercase() {
            problems.push(format!(
                "commit.sh message must be all-lowercase: `{msg}`"
            ));
        }
        if msg.contains('\n') || msg.contains('\r') {
            problems.push(format!(
                "commit.sh message must be single-line: `{msg}`"
            ));
        }
        if msg.len() > 100 {
            problems.push(format!(
                "commit.sh message must be <= 100 chars ({} chars): `{msg}`",
                msg.len()
            ));
        }
        if msg.contains(". ") {
            problems.push(format!(
                "commit.sh message must be a single sentence: `{msg}`"
            ));
        }
    }
    problems
}

const REMOTE_CI_PATHS: &[&str] = &[
    ".github/workflows",
    ".gitlab-ci.yml",
    ".circleci",
    ".travis.yml",
    "Jenkinsfile",
    "azure-pipelines.yml",
];

pub fn local_only_ci(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for rel in REMOTE_CI_PATHS {
        if root.join(rel).exists() {
            problems.push(format!(
                "remote CI definition `{rel}` is forbidden (ALL-018 requires local-only CI)"
            ));
        }
    }
    problems
}

pub fn cap_tool_router_parity(root: &Path) -> Vec<String> {
    use std::collections::BTreeSet;
    let mut problems = Vec::new();
    let mut bin_crates = BTreeSet::new();
    let crates_dir = root.join("crates");
    if let Ok(entries) = std::fs::read_dir(&crates_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("src/main.rs").is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    bin_crates.insert(name.to_string());
                }
            }
        }
    }

    let mut expected_tools: BTreeSet<String> = bin_crates
        .iter()
        .filter_map(|c| c.strip_prefix("cap-").map(|s| s.to_string()))
        .collect();
    for alias in ["cc", "c++", "rustc"] {
        expected_tools.insert(alias.to_string());
    }

    let mut expected_programs: BTreeSet<String> = bin_crates.clone();
    for alias in ["cap-cc", "cap-c++", "cap-rustc", "cap-lang-c++"] {
        expected_programs.insert(alias.to_string());
    }

    let cmd_path = root.join("crates/cap/src/command.rs");
    let cmd_text = std::fs::read_to_string(&cmd_path).unwrap_or_default();
    let actual_tools = extract_byte_strings_in_block(&cmd_text, "pub static TOOL_NAMES:");
    for missing in expected_tools.difference(&actual_tools) {
        problems.push(format!(
            "crates/cap/src/command.rs TOOL_NAMES is missing `{missing}`"
        ));
    }
    for extra in actual_tools.difference(&expected_tools) {
        problems.push(format!(
            "crates/cap/src/command.rs TOOL_NAMES has stale entry `{extra}`"
        ));
    }

    let inst_path = root.join("crates/cap-make/src/install.rs");
    let inst_text = std::fs::read_to_string(&inst_path).unwrap_or_default();
    let actual_programs = extract_second_tuple_byte_strings(&inst_text, "pub static PROGRAMS:");
    for missing in expected_programs.difference(&actual_programs) {
        problems.push(format!(
            "crates/cap-make/src/install.rs PROGRAMS is missing `{missing}`"
        ));
    }
    for extra in actual_programs.difference(&expected_programs) {
        problems.push(format!(
            "crates/cap-make/src/install.rs PROGRAMS has stale entry `{extra}`"
        ));
    }
    problems
}

fn extract_byte_strings_in_block(text: &str, marker: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let Some(start) = text.find(marker) else {
        return out;
    };
    let rest = &text[start..];
    let Some(eq) = rest.find('=') else {
        return out;
    };
    let Some(end) = rest[eq..].find("];") else {
        return out;
    };
    let body = &rest[eq..eq + end];
    let bytes = body.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'b' && bytes[i + 1] == b'"' {
            i += 2;
            let s = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if let Ok(val) = std::str::from_utf8(&bytes[s..i]) {
                out.insert(val.to_string());
            }
        }
        i += 1;
    }
    out
}

fn extract_second_tuple_byte_strings(
    text: &str,
    marker: &str,
) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let Some(start) = text.find(marker) else {
        return out;
    };
    let rest = &text[start..];
    let Some(eq) = rest.find('=') else {
        return out;
    };
    let Some(end) = rest[eq..].find("];") else {
        return out;
    };
    let body = &rest[eq..eq + end];
    let bytes = body.as_bytes();
    let mut i = 0;
    let mut index = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'b' && bytes[i + 1] == b'"' {
            i += 2;
            let s = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if index % 2 == 1 {
                if let Ok(val) = std::str::from_utf8(&bytes[s..i]) {
                    out.insert(val.to_string());
                }
            }
            index += 1;
        }
        i += 1;
    }
    out
}

pub fn self_hosting_subset(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let crates_dir = root.join("crates");
    let mut stack = vec![crates_dir];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .strip_prefix(root)
                    .ok()
                    .and_then(|p| p.to_str())
                    == Some("crates/cap-common/src/system")
                {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let stripped = strip_rust_comments_and_strings(&text);
            for (idx, line) in stripped.lines().enumerate() {
                let line_no = idx + 1;
                for (needle, why) in [
                    ("async fn ", "`async fn` is outside the self-hosted Base Rust subset"),
                    ("async move ", "`async move` is outside the self-hosted Base Rust subset"),
                    ("macro_rules!", "`macro_rules!` is outside the self-hosted Base Rust subset"),
                    ("&dyn ", "`&dyn` trait objects are outside the self-hosted Base Rust subset"),
                    ("&mut dyn ", "`&mut dyn` trait objects are outside the self-hosted Base Rust subset"),
                    ("Box<dyn ", "`Box<dyn>` is outside the self-hosted Base Rust subset"),
                ] {
                    if line.contains(needle) {
                        problems.push(format!("{rel}:{line_no}: {why}"));
                    }
                }
            }
        }
    }
    problems.sort();
    problems
}

fn strip_rust_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    let mut block_depth = 0usize;
    while i < bytes.len() {
        if block_depth > 0 {
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            out.push(' ');
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}
