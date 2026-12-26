// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn cap_test(root: &Path, temp: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-test"))
        .current_dir(root)
        .arg("--root")
        .arg(root)
        .arg("--temp-dir")
        .arg(temp)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into(),
        String::from_utf8_lossy(&out.stderr).into(),
    )
}

pub fn packages(root: &Path) -> Vec<String> {
    let mut v = Vec::new();
    for e in fs::read_dir(root.join("tests")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name == "crates" && p.is_dir() {
            for c in fs::read_dir(&p).unwrap() {
                let cp = c.unwrap().path();
                if !cp.is_dir() {
                    continue;
                }
                let cname = cp.file_name().unwrap().to_string_lossy().into_owned();
                if cp.join("coverage.lisp").is_file() {
                    v.push(format!("crates/{cname}"));
                }
                for f in fs::read_dir(&cp).unwrap() {
                    let q = f.unwrap().path();
                    if q.join("coverage.lisp").is_file() && !q.ends_with("data") {
                        v.push(format!(
                            "crates/{cname}/{}",
                            q.file_name().unwrap().to_string_lossy()
                        ));
                    }
                }
            }
            continue;
        }
        if p.join("coverage.lisp").is_file() {
            v.push(name.clone());
        }
        if p.is_dir() {
            for f in fs::read_dir(&p).unwrap() {
                let q = f.unwrap().path();
                if q.join("coverage.lisp").is_file() && !q.ends_with("data") {
                    v.push(format!(
                        "{name}/{}",
                        q.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
    }
    v.sort();
    v
}

fn listing(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries {
            let p = e.unwrap().path();
            v.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            ));
        }
    }
    v.sort();
    v
}

fn sources(dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(fs::read_to_string(&p).unwrap());
        }
    }
}

pub fn generated_tables(root: &Path) -> Vec<String> {
    let temp = std::env::temp_dir().join(format!(
        "cap-tables-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&temp);
    let out = temp.join("out");
    fs::create_dir_all(&out).unwrap();
    let mut problems = Vec::new();
    let (status, _, stderr) = cap_test(root, &temp, &["tables", out.to_str().unwrap()]);
    let written = crate::checks::files(&out, "");
    if status != 0 {
        problems.push(format!("cap-test tables failed:\n{stderr}"));
    } else if written.is_empty() {
        problems.push("cap-test tables wrote nothing".to_string());
    }
    for file in written {
        let relative = file.strip_prefix(&out).unwrap();
        if fs::read(root.join(relative)).ok() != fs::read(&file).ok() {
            problems.push(format!(
                "{} is not what `cap-test tables` writes; regenerate with `cargo run -p cap-test -- tables .`",
                relative.display()
            ));
        }
    }
    let _ = fs::remove_dir_all(&temp);
    problems
}

pub fn coverage(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for package in packages(root) {
        let temp = std::env::temp_dir().join(format!(
            "cap-coverage-{}-{}-{:?}",
            package.replace('/', "-"),
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(temp.join("out")).unwrap();
        check_package(root, &package, &temp, &mut problems);
        let _ = fs::remove_dir_all(&temp);
    }
    problems
}

fn check_package(root: &Path, package: &str, temp: &Path, problems: &mut Vec<String>) {
    let tests = root.join("tests").join(package);
    let generated = tests.join("generated");
    let coverage = format!("tests/{package}/coverage.lisp");
    let out = temp.join("out");
    let (status, _, stderr) = cap_test(root, temp, &["generate", &coverage, out.to_str().unwrap()]);
    if status != 0 {
        problems.push(format!("{coverage}: generation failed:\n{stderr}"));
        return;
    }
    let fresh = listing(&out);
    let committed = listing(&generated);
    let regenerate = format!(
        "regenerate with `cargo run -p cap-test -- generate {coverage} tests/{package}/generated`"
    );
    for (name, bytes) in &fresh {
        match committed.iter().find(|c| &c.0 == name) {
            None => problems.push(format!(
                "tests/{package}/generated/{name} is missing; {regenerate}"
            )),
            Some(c) if &c.1 != bytes => problems.push(format!(
                "tests/{package}/generated/{name} is out of date; {regenerate}"
            )),
            _ => {}
        }
    }
    for (name, _) in &committed {
        if !fresh.iter().any(|f| &f.0 == name) {
            problems.push(format!(
                "tests/{package}/generated/{name} is not generated any more; {regenerate}"
            ));
        }
    }
    let (runner, part) = if let Some(rest) = package.strip_prefix("crates/") {
        match rest.split_once('/') {
            Some((p, part)) => (root.join("tests/crates").join(p), format!("{part}/")),
            None => (tests.clone(), String::new()),
        }
    } else {
        match package.split_once('/') {
            Some((p, part)) => (root.join("tests").join(p), format!("{part}/")),
            None => (tests.clone(), String::new()),
        }
    };
    let mut texts = Vec::new();
    sources(&runner, &mut texts);
    for (name, bytes) in &fresh {
        if name == "covers.lisp" {
            for line in String::from_utf8_lossy(bytes).lines() {
                let row = line.trim_end_matches(')').trim_end_matches(']');
                let Some(test) = row.rsplit(" \"").next() else {
                    continue;
                };
                let test = test.trim_end_matches('"');
                if let Some((file, function)) = test.split_once("::") {
                    let path = tests.join(file);
                    let found = fs::read_to_string(&path)
                        .map(|t| t.contains(&format!("fn {function}(")))
                        .unwrap_or(false);
                    if !found {
                        problems.push(format!(
                            "{coverage}: hand cover `{test}` names no function `{function}` in tests/{package}/{file}"
                        ));
                    }
                }
            }
        } else {
            let needle = format!("{part}generated/{name}");
            if !texts.iter().any(|t| t.contains(&needle)) {
                problems.push(format!(
                    "tests/{package}/generated/{name}: no test in tests/{package}/ runs these cases"
                ));
            }
        }
    }
    let covers = generated.join("covers.lisp");
    if !covers.is_file() {
        return;
    }
    let (status, stdout, stderr) =
        cap_test(root, temp, &["check", &coverage, covers.to_str().unwrap()]);
    match status {
        0 => {}
        1 if stderr.is_empty() => {
            for line in stdout.lines().filter(|l| l.starts_with("  [")) {
                problems.push(format!("{coverage}: no test covers {}", line.trim()));
            }
        }
        _ => problems.push(format!("{coverage}: the coverage check failed:\n{stderr}")),
    }
}

pub fn planted(label: &str, coverage: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "cap-coverage-planted-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("tests/sample/generated")).unwrap();
    fs::write(path.join("tests/sample/coverage.lisp"), coverage).unwrap();
    path
}
