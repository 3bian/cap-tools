// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::here;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const THREADS: usize = 2;

fn parallel<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<T>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n {
                        break;
                    }
                    let r = f(k);
                    done.lock().unwrap()[k] = Some(r);
                }
            });
        }
    });
    done.into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.unwrap())
        .collect()
}

const SCHEME: &str = "cap-lang-rustc self-import cache, scheme 1";

struct Outcome {
    status: i32,
    stdout: String,
    stderr: String,
}

fn fnv(mut h: u128, bytes: &[u8]) -> u128 {
    for b in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        h ^= *b as u128;
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
    h
}

const FNV_START: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;

fn hash_tree(mut h: u128, root: &Path, dir: &Path) -> u128 {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            h = hash_tree(h, root, &p);
        } else {
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            h = fnv(h, rel.as_bytes());
            h = fnv(h, &std::fs::read(&p).unwrap());
        }
    }
    h
}

struct Cache {
    dir: PathBuf,
    read: bool,
    base: u128,
    work: String,
    used: Mutex<BTreeSet<String>>,
    ran: Mutex<Vec<String>>,
    hits: AtomicUsize,
}

impl Cache {
    fn new(dir: &Path, read: bool, work: &Path, tables: &Path, programs: &[&Path]) -> Cache {
        let dir = dir.to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let mut base = fnv(FNV_START, SCHEME.as_bytes());
        base = hash_tree(base, tables, tables);
        for p in programs {
            base = fnv(base, p.to_string_lossy().as_bytes());
            base = fnv(base, &std::fs::read(p).unwrap());
        }
        Cache {
            dir,
            read,
            base,
            work: work.to_string_lossy().into_owned(),
            used: Mutex::new(BTreeSet::new()),
            ran: Mutex::new(Vec::new()),
            hits: AtomicUsize::new(0),
        }
    }

    fn keyed(&self, s: &str) -> String {
        s.replace(&self.work, "@WORK@")
    }

    fn unkeyed(&self, s: &str) -> String {
        s.replace("@WORK@", &self.work)
    }

    fn run(&self, program: &Path, cwd: &Path, args: &[String]) -> Outcome {
        let mut h = fnv(self.base, program.to_string_lossy().as_bytes());
        h = fnv(h, self.keyed(&cwd.to_string_lossy()).as_bytes());
        let mut outputs: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            let before = if i > 0 { args[i - 1].as_str() } else { "" };
            if before == "--temp-dir" {
                h = fnv(h, b"@TEMP@");
            } else if (before == "-o" || before == "--interface-out") && a != "/dev/null" {
                h = fnv(h, b"@OUT@");
                h = fnv(h, self.keyed(a).as_bytes());
                outputs.push(a);
            } else {
                h = fnv(h, self.keyed(a).as_bytes());
                if a.starts_with('/') && Path::new(a).is_file() {
                    h = fnv(h, &std::fs::read(a).unwrap());
                }
            }
            i += 1;
        }
        let key = format!("{h:032x}");
        let kept = self.dir.join(&key);
        self.used.lock().unwrap().insert(key.clone());
        if self.read
            && let Ok(status) = std::fs::read_to_string(kept.join("status"))
        {
            for (n, out) in outputs.iter().enumerate() {
                let file = kept.join(format!("out.{n}"));
                if file.is_file() {
                    std::fs::copy(&file, out).unwrap();
                } else {
                    let _ = std::fs::remove_file(out);
                }
            }
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Outcome {
                status: status.trim().parse().unwrap(),
                stdout: self.unkeyed(&std::fs::read_to_string(kept.join("stdout")).unwrap()),
                stderr: self.unkeyed(&std::fs::read_to_string(kept.join("stderr")).unwrap()),
            };
        }
        let out = std::process::Command::new(program)
            .current_dir(cwd)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let got = Outcome {
            status: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into(),
            stderr: String::from_utf8_lossy(&out.stderr).into(),
        };
        let command = args
            .iter()
            .find(|a| matches!(a.as_str(), "import" | "parse" | "check"))
            .map_or("", |a| a.as_str());
        let file = args
            .iter()
            .find(|a| a.ends_with(".rs"))
            .or_else(|| args.iter().find(|a| a.ends_with(".lisp")))
            .map_or("", |a| a.as_str());
        let with = if args.iter().any(|a| a == "--contracts") {
            " (with contracts)"
        } else {
            ""
        };
        self.ran.lock().unwrap().push(format!(
            "{} {command} {}{with}",
            program.file_name().unwrap().to_string_lossy(),
            self.keyed(file)
        ));
        let aside = self.dir.join(format!("{key}.{}.part", std::process::id()));
        let _ = std::fs::remove_dir_all(&aside);
        std::fs::create_dir_all(&aside).unwrap();
        std::fs::write(aside.join("status"), got.status.to_string()).unwrap();
        std::fs::write(aside.join("stdout"), self.keyed(&got.stdout)).unwrap();
        std::fs::write(aside.join("stderr"), self.keyed(&got.stderr)).unwrap();
        for (n, out) in outputs.iter().enumerate() {
            if Path::new(out).is_file() {
                std::fs::copy(out, aside.join(format!("out.{n}"))).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&kept);
        if std::fs::rename(&aside, &kept).is_err() {
            let _ = std::fs::remove_dir_all(&aside);
        }
        got
    }

    fn finish(&self, work: &Path) {
        let used = self.used.lock().unwrap();
        for entry in std::fs::read_dir(&self.dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".part") && !used.contains(&name) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let ran = self.ran.lock().unwrap();
        let mut list = ran.clone();
        list.sort();
        std::fs::write(
            work.join("ran.txt"),
            list.iter().map(|l| format!("{l}\n")).collect::<String>(),
        )
        .unwrap();
        eprintln!(
            "self-import: {} tool runs, {} from the cache (CAP_SELF_IMPORT_CACHE={}), {} run (listed in ran.txt)",
            used.len(),
            self.hits.load(Ordering::Relaxed),
            if self.read { "on" } else { "off" },
            ran.len()
        );
    }
}

fn excluded(root: &Path) -> Vec<PathBuf> {
    let manifest = std::fs::read_to_string(root.join("../Cargo.toml")).unwrap();
    let mut found = Vec::new();
    for line in manifest.lines() {
        if let Some(rest) = line.trim().strip_prefix("exclude") {
            for part in rest.split('"').skip(1).step_by(2) {
                found.push(root.join("..").join(part));
            }
        }
    }
    found
}

fn sources(root: &Path) -> Vec<PathBuf> {
    let skip = excluded(root);
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !skip
                    .iter()
                    .any(|s| s.canonicalize().ok() == path.canonicalize().ok())
                {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.ends_with("cap-common/src/system/system.rs")
                && !path.ends_with("cap-common/src/system/pool.rs")
                && !path.ends_with("cap-common/src/system/region.rs")
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn places(file: &Path) -> (PathBuf, PathBuf) {
    let mut src = file.parent().unwrap();
    while !src.ends_with("src") {
        src = src.parent().unwrap();
    }
    let name = file.file_stem().unwrap().to_str().unwrap();
    let module = if matches!(name, "mod" | "lib" | "main") {
        file.parent().unwrap().to_path_buf()
    } else {
        file.with_extension("")
    };
    (src.to_path_buf(), module)
}

fn module_of(file: &Path) -> String {
    let (src, _) = places(file);
    let krate = src.parent().unwrap().file_name().unwrap().to_str().unwrap();
    let mut name = krate.replace('-', "_");
    let rest = file.strip_prefix(&src).unwrap().with_extension("");
    let rest = rest.to_str().unwrap();
    let rest = rest.strip_suffix("/mod").unwrap_or(rest);
    if rest == "main" && src.join("lib.rs").exists() {
        name.push_str(".main");
    } else if !matches!(rest, "lib" | "main" | "mod") {
        name.push('.');
        name.push_str(&rest.replace('/', "."));
    }
    name
}

fn path_modules(files: &[PathBuf]) -> BTreeMap<PathBuf, (String, PathBuf)> {
    let mut found: BTreeMap<PathBuf, (String, PathBuf)> = BTreeMap::new();
    for f in files {
        let (src, folder) = places(f);
        if f.file_name().is_some_and(|n| n == "main.rs") && src.join("lib.rs").exists() {
            found.insert(f.clone(), (module_of(f), folder));
        }
    }
    for f in files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let mut path: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("#[path = \"") {
                path = rest.strip_suffix("\"]").map(str::to_string);
                continue;
            }
            if let Some(p) = path.take() {
                let declared = line
                    .strip_prefix("pub mod ")
                    .or_else(|| line.strip_prefix("pub(crate) mod "))
                    .or_else(|| line.strip_prefix("mod "))
                    .and_then(|m| m.strip_suffix(';'));
                if let Some(m) = declared {
                    let target = f.parent().unwrap().join(&p);
                    let (_, folder) = places(f);
                    let parent = match found.get(f) {
                        Some((name, _)) => name.clone(),
                        None => module_of(f),
                    };
                    found.insert(target, (format!("{parent}.{m}"), folder.join(m)));
                }
            }
        }
    }
    found
}

fn module_file(base: &Path, segments: &[&str]) -> Option<PathBuf> {
    let mut n = segments.len();
    while n > 0 {
        let mut p = base.to_path_buf();
        for s in &segments[..n] {
            p.push(s);
        }
        let file = p.with_extension("rs");
        if file.is_file() {
            return Some(file);
        }
        let module = p.join("mod.rs");
        if module.is_file() {
            return Some(module);
        }
        n -= 1;
    }
    None
}

fn dependencies(
    crates: &Path,
    file: &Path,
    lisp: &str,
    paths: &BTreeMap<PathBuf, (String, PathBuf)>,
    named_only: bool,
) -> Vec<PathBuf> {
    let (src, mut module) = places(file);
    if let Some((_, folder)) = paths.get(file) {
        module = folder.clone();
    }
    let mut found = Vec::new();
    for line in lisp.lines() {
        let Some(rest) = line.strip_prefix("(import ") else {
            continue;
        };
        let path = rest.split([' ', ')']).next().unwrap();
        let segments: Vec<&str> = path.split('.').collect();
        let names: Vec<&str> = rest
            .split_once('[')
            .map(|(_, n)| {
                n.trim_end_matches(&[']', ')'][..])
                    .split_whitespace()
                    .collect()
            })
            .unwrap_or_default();
        let (base, tail) = match segments[0] {
            "crate" => (src.clone(), &segments[1..]),
            "super" => {
                let mut b = module.parent().unwrap().to_path_buf();
                let mut i = 1;
                while i < segments.len() && segments[i] == "super" {
                    b = b.parent().unwrap().to_path_buf();
                    i += 1;
                }
                (b, &segments[i..])
            }
            "self" => (module.clone(), &segments[1..]),
            "core" | "std" | "alloc" => continue,
            first if first.starts_with("cap_") => (
                crates.join(first.replace('_', "-")).join("src"),
                &segments[1..],
            ),
            _ => (module.clone(), &segments[..]),
        };
        if named_only && !names.iter().any(|n| !n.starts_with(':') && *n != "as") {
            continue;
        }
        let mut wanted: Vec<PathBuf> = Vec::new();
        for name in &names {
            if name.starts_with(':') || *name == "as" {
                continue;
            }
            let mut full: Vec<&str> = tail.to_vec();
            full.push(name);
            if let Some(f) = module_file(&base, &full) {
                wanted.push(f);
            }
        }
        if wanted.is_empty()
            && let Some(f) = module_file(&base, tail)
        {
            wanted.push(f);
        }
        for f in wanted {
            if f != file && !found.contains(&f) {
                found.push(f);
            }
        }
    }
    found
}

fn untyped(lisp: &str) -> usize {
    let methods = lisp.matches("(.").count();
    let mut lets = 0;
    for head in ["(let [", "(let [^:mut ", ", "] {
        for (at, _) in lisp.match_indices(head) {
            let rest = &lisp[at + head.len()..];
            if let Some((name, value)) = rest.split_once(' ')
                && !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && head != ", "
                && !value.starts_with("(the ")
            {
                lets += 1;
            }
        }
    }
    methods + lets
}

#[test]
#[ignore = "the full self-import: run with --ignored"]
fn every_crate_imports_with_no_x_diagnostic() {
    let crates = here().join("../../../crates");
    let crates = crates.canonicalize().unwrap();
    let files = sources(&crates);
    assert!(files.len() > 300, "{} files", files.len());
    let work = crate::scratch_dir("self-import");
    let paths = path_modules(&files);
    let checker = cap_lisp_with_interfaces();
    let importer = PathBuf::from(env!("CARGO_BIN_EXE_cap-lang-rustc"));
    assert!(
        checker.is_some(),
        "no cap-lisp taking --interface beside {}: build it first, with the same \
         CARGO_TARGET_DIR (cargo build -p cap-lisp)",
        importer.display()
    );
    let mut programs: Vec<&Path> = vec![&importer];
    if let Some(c) = &checker {
        programs.push(c);
    }
    let cache = Cache::new(
        &Path::new(env!("CARGO_TARGET_TMPDIR")).join("self-import-cache"),
        std::env::var("CAP_SELF_IMPORT_CACHE").as_deref() != Ok("off"),
        &work,
        &crates.join("../tables"),
        &programs,
    );
    let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lang-rustc-temp");
    std::fs::create_dir_all(&temp).unwrap();
    let run = |args: &[&str]| -> Outcome {
        let mut all: Vec<String> = vec!["--temp-dir".into(), temp.to_str().unwrap().into()];
        all.extend(args.iter().map(|a| a.to_string()));
        cache.run(&importer, &work, &all)
    };
    let mut alone: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut faces: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut parsed: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut problems = Vec::new();
    let first = parallel(files.len(), |k| {
        let f = &files[k];
        let out = work.join(format!("{k}.lisp"));
        let face = work.join(format!("{k}.cpi"));
        let mut args = vec![
            "import",
            f.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--interface-out",
            face.to_str().unwrap(),
        ];
        if let Some((name, _)) = paths.get(f) {
            args.push("--module");
            args.push(name);
        }
        let alone = run(&args);
        let mut args = vec!["parse", f.to_str().unwrap()];
        if let Some((name, _)) = paths.get(f) {
            args.push("--module");
            args.push(name);
        }
        (alone, run(&args))
    });
    for (k, (f, (alone_run, parse_run))) in files.iter().zip(first).enumerate() {
        let out = work.join(format!("{k}.lisp"));
        let face = work.join(format!("{k}.cpi"));
        let err = alone_run.stderr;
        if alone_run.status != 0 || err.contains("error[X") {
            problems.push(format!("{}: {err}", f.display()));
        }
        let lisp = std::fs::read_to_string(&out).unwrap_or_default();
        let got = std::fs::read_to_string(&face).unwrap_or_default();
        if crate::import::interface_matches(&got, &lisp).is_err() {
            problems.push(format!(
                "{}: the interface is not its declarations",
                f.display()
            ));
        }
        faces.insert(f.clone(), face);
        parsed.insert(f.clone(), parse_run.stdout);
        alone.insert(f.clone(), out);
    }
    let mut untyped_alone = 0;
    let mut untyped_with = 0;
    let mut most = 0;
    let mut std_methods: Vec<String> = Vec::new();
    let mut refused = Vec::new();
    let mut typed_faces: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut pending: Vec<(usize, PathBuf, String, Vec<PathBuf>)> = Vec::new();
    for (file, table, module) in [
        ("system.rs", "system.lisp", "cap_common.system.system"),
        ("pool.rs", "pool.lisp", "cap_common.system.pool"),
        ("region.rs", "region.lisp", "cap_common.system.region"),
    ] {
        let source = crates.join("cap-common/src/system").join(file);
        let contracts =
            std::fs::read_to_string(crates.join("../tables/contracts").join(table)).unwrap();
        let face = work.join(table).with_extension("cpi");
        let text: String = contracts
            .lines()
            .map(|l| {
                if l.starts_with("(ns ") {
                    format!("(ns {module})")
                } else {
                    l.to_string()
                }
            })
            .map(|l| l + "\n")
            .collect();
        std::fs::write(&face, text).unwrap();
        alone.insert(source.clone(), face.clone());
        faces.insert(source, face);
    }
    let crate_of = |f: &Path| -> PathBuf {
        let rel = f.strip_prefix(&crates).unwrap();
        crates.join(rel.components().next().unwrap())
    };
    let mut method_files: BTreeMap<(PathBuf, String), Vec<PathBuf>> = BTreeMap::new();
    let mut file_of: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut type_homes: BTreeMap<(PathBuf, String), usize> = BTreeMap::new();
    let mut declaring: BTreeSet<PathBuf> = BTreeSet::new();
    for (source, lisp) in &alone {
        let text = std::fs::read_to_string(lisp).unwrap_or_default();
        if text.lines().any(|l| {
            (l.starts_with('(')
                && !["(ns ", "(import ", "(loc "]
                    .iter()
                    .any(|h| l.starts_with(h)))
                || (l.starts_with("(import ") && !l.ends_with(" [])"))
        }) {
            declaring.insert(source.clone());
        }
        if let Some(rest) = text.lines().find_map(|l| l.strip_prefix("(ns ")) {
            let m = rest.split([' ', ')']).next().unwrap_or("");
            file_of.insert(m.to_string(), source.clone());
        }
        let c = crate_of(source);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("(declare ")
                && let Some((t, _)) = rest.split_once('.')
                && t.starts_with(|c: char| c.is_ascii_uppercase())
            {
                let list = method_files.entry((c.clone(), t.to_string())).or_default();
                if !list.contains(source) {
                    list.push(source.clone());
                }
            }
            for head in ["(record ", "(variant ", "(enum "] {
                if let Some(rest) = line.strip_prefix(head)
                    && let Some(t) = rest.split([' ', ')']).next()
                {
                    *type_homes.entry((c.clone(), t.to_string())).or_default() += 1;
                }
            }
        }
    }
    let second_runs = parallel(files.len(), |k| {
        let f = &files[k];
        let deps = dependencies(&crates, f, &parsed[f], &paths, false);
        let typed_face = work.join(format!("{k}.typed.cpi"));
        let mut args: Vec<String> = vec![
            "import".into(),
            f.to_str().unwrap().into(),
            "--interface-out".into(),
            typed_face.to_str().unwrap().into(),
        ];
        if let Some((name, _)) = paths.get(f) {
            args.push("--module".into());
            args.push(name.clone());
        }
        let mut given = 0;
        for d in &deps {
            if let Some(lisp) = alone.get(d) {
                args.push("--contracts".into());
                args.push(lisp.to_str().unwrap().into());
                given += 1;
            }
        }
        let own = std::fs::read_to_string(&alone[f]).unwrap_or_default();
        let c = crate_of(f);
        let mut extra: Vec<&PathBuf> = Vec::new();
        let mut second: Vec<PathBuf> = Vec::new();
        let dep_crates: BTreeSet<PathBuf> = deps.iter().map(|d| crate_of(d)).collect();
        for ((mc, t), declaring) in &method_files {
            if (*mc != c && !dep_crates.contains(mc))
                || type_homes
                    .get(&(mc.clone(), t.clone()))
                    .copied()
                    .unwrap_or(0)
                    > 1
                || (!own.contains(&format!("({t}.")) && !own.contains(&format!(".{t}.")))
            {
                continue;
            }
            for s in declaring {
                if s != f && !deps.contains(s) && !extra.contains(&s) && given < 256 {
                    args.push("--contracts".into());
                    args.push(alone[s].to_str().unwrap().into());
                    extra.push(s);
                    given += 1;
                }
            }
        }
        for (m, s) in &file_of {
            if given < 256
                && s != f
                && declaring.contains(s)
                && !deps.contains(s)
                && !extra.contains(&s)
                && (own.contains(&format!(" {m}."))
                    || own.contains(&format!("({m}."))
                    || own.contains(&format!("(import {m} ")))
            {
                args.push("--contracts".into());
                args.push(alone[s].to_str().unwrap().into());
                extra.push(s);
                given += 1;
            }
        }
        let mut type_decls: BTreeMap<PathBuf, Vec<(PathBuf, String)>> = BTreeMap::new();
        for ((mc, t), declaring) in &method_files {
            if type_homes
                .get(&(mc.clone(), t.clone()))
                .copied()
                .unwrap_or(0)
                == 1
            {
                for s in declaring {
                    type_decls
                        .entry(s.clone())
                        .or_default()
                        .push((mc.clone(), t.clone()));
                }
            }
        }
        let mut queue: Vec<PathBuf> = deps.clone();
        queue.extend(extra.iter().map(|e| (*e).clone()));
        for own_crate in [true, false] {
            let mut q = 0;
            while q < queue.len() && given < 256 {
                let d = queue[q].clone();
                q += 1;
                if let Some(ts) = type_decls.get(&d) {
                    for (mc, t) in ts {
                        if !own_crate || *mc == c {
                            for s in &method_files[&(mc.clone(), t.clone())] {
                                if given < 256
                                    && s != f
                                    && !deps.contains(s)
                                    && !extra.contains(&s)
                                    && !second.contains(s)
                                {
                                    args.push("--contracts".into());
                                    args.push(alone[s].to_str().unwrap().into());
                                    second.push(s.clone());
                                    queue.push(s.clone());
                                    given += 1;
                                }
                            }
                        }
                    }
                }
                if !parsed.contains_key(&d) {
                    continue;
                }
                for dd in dependencies(&crates, &d, &parsed[&d], &paths, true) {
                    if given < 256
                        && (!own_crate || crate_of(&dd) == c)
                        && declaring.contains(&dd)
                        && dd != *f
                        && !deps.contains(&dd)
                        && !extra.contains(&&dd)
                        && !second.contains(&dd)
                        && let Some(lisp) = alone.get(&dd)
                    {
                        args.push("--contracts".into());
                        args.push(lisp.to_str().unwrap().into());
                        given += 1;
                        second.push(dd.clone());
                        queue.push(dd);
                    }
                }
            }
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let line = format!("{}\n", args.join(" "));
        (deps, run(&refs), line, args)
    });
    let mut imports = String::new();
    let mut import_args: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for (k, (f, (deps, with, line, args))) in files.iter().zip(second_runs).enumerate() {
        imports.push_str(&line);
        import_args.insert(f.clone(), args);
        most = most.max(deps.len());
        assert!(
            deps.len() <= 64,
            "{} names {} files",
            f.display(),
            deps.len()
        );
        let typed_face = work.join(format!("{k}.typed.cpi"));
        let (status, text, err) = (with.status, with.stdout, with.stderr);
        if status != 0 || err.contains("error[X") {
            problems.push(format!("{} with contracts: {err}", f.display()));
        }
        untyped_with += untyped(&text);
        if status == 0 && std::fs::metadata(&typed_face).is_ok_and(|m| m.len() > 0) {
            typed_faces.insert(f.clone(), typed_face);
        }
        foreign(&text, &mut std_methods);
        untyped_alone += untyped(&std::fs::read_to_string(&alone[f]).unwrap());
        pending.push((k, f.clone(), text, deps));
    }
    for (f, face) in typed_faces {
        faces.insert(f, face);
    }
    let mut by_module: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut imports_of: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for face in faces.values() {
        let text = std::fs::read_to_string(face).unwrap_or_default();
        let mut imported = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("(ns ") {
                let name = rest.split([' ', ')']).next().unwrap_or("");
                by_module.insert(name.to_string(), face.clone());
            } else if let Some(rest) = line.strip_prefix("(import ") {
                imported.push(rest.split([' ', ')']).next().unwrap_or("").to_string());
            }
        }
        imports_of.insert(face.clone(), imported);
    }
    let qualified_in = |text: &str| -> Vec<String> {
        by_module
            .keys()
            .filter(|m| text.contains(&format!(" {m}.")) || text.contains(&format!("({m}.")))
            .cloned()
            .collect()
    };
    for face in faces.values() {
        let text = std::fs::read_to_string(face).unwrap_or_default();
        let named = qualified_in(&text);
        imports_of.get_mut(face).unwrap().extend(named);
    }
    let mut methods_of: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for face in faces.values() {
        let text = std::fs::read_to_string(face).unwrap_or_default();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("(declare ")
                && let Some((t, _)) = rest.split_once('.')
                && t.starts_with(|c: char| c.is_ascii_uppercase())
            {
                let list = methods_of.entry(t.to_string()).or_default();
                if !list.contains(face) {
                    list.push(face.clone());
                }
            }
        }
    }
    let tree = work.join("tree");
    let root = crates.parent().unwrap();
    if checker.is_some() {
        std::fs::create_dir_all(&tree).unwrap();
        std::os::unix::fs::symlink(root.join("tables"), tree.join("tables")).unwrap();
    }
    let checks = parallel(pending.len(), |n| {
        let (k, f, text, deps) = &pending[n];
        let (k, f, text) = (*k, f, text.as_str());
        let cap_lisp = checker.as_ref()?;
        let typed = tree
            .join(f.strip_prefix(root).unwrap())
            .with_extension(format!("{k}.lisp"));
        std::fs::create_dir_all(typed.parent().unwrap()).unwrap();
        std::fs::write(&typed, text).unwrap();
        let mut args: Vec<String> = vec!["--temp-dir".into(), work.to_str().unwrap().into()];
        for a in [
            "check",
            "--target",
            "rv64imac",
            typed.to_str().unwrap(),
            "-o",
            "/dev/null",
        ] {
            args.push(a.into());
        }
        let mut given: Vec<PathBuf> = deps.iter().filter_map(|d| faces.get(d).cloned()).collect();
        for (t, declaring) in &methods_of {
            if text.contains(&format!("({t}.")) || text.contains(&format!(".{t}.")) {
                for face in declaring {
                    if !given.contains(face) && Some(face) != faces.get(f) {
                        given.push(face.clone());
                    }
                }
            }
        }
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("(import ") {
                let m = rest.split([' ', ')']).next().unwrap_or("");
                if let Some(face) = by_module.get(m)
                    && !given.contains(face)
                    && Some(face) != faces.get(f)
                {
                    given.push(face.clone());
                }
            }
        }
        for m in qualified_in(text) {
            if let Some(face) = by_module.get(&m)
                && !given.contains(face)
                && Some(face) != faces.get(f)
            {
                given.push(face.clone());
            }
        }
        let mut at = 0;
        while at < given.len() {
            for m in imports_of.get(&given[at]).cloned().unwrap_or_default() {
                if let Some(face) = by_module.get(&m)
                    && !given.contains(face)
                    && Some(face) != faces.get(f)
                {
                    given.push(face.clone());
                }
            }
            at += 1;
        }
        for face in &given {
            args.push("--interface".into());
            args.push(face.to_str().unwrap().into());
        }
        let mut c = std::process::Command::new(cap_lisp);
        c.current_dir(&work).args(&args);
        let line = format!("{c:?}\n");
        Some((line, cache.run(cap_lisp, &work, &args), args))
    });
    let mut script = String::new();
    let mut acid = String::new();
    let mut acid_names: BTreeSet<String> = BTreeSet::new();
    for ((_, f, _, _), check) in pending.iter().zip(checks) {
        let Some((line, r, check_args)) = check else {
            continue;
        };
        script.push_str(&line);
        let module = match paths.get(f) {
            Some((name, _)) => name.clone(),
            None => module_of(f),
        };
        let mut name = module.clone();
        let mut n = 2;
        while acid_names.contains(&name) {
            name = format!("{module}_{n}");
            n += 1;
        }
        acid_names.insert(name.clone());
        acid.push_str(&format!(
            "(import {name} {} {})\n",
            lisp_strings(&without(&import_args[f], &["--interface-out"], &[])),
            lisp_strings(&without(
                &check_args,
                &["--temp-dir", "-o"],
                &["check", typed_input(&check_args)]
            ))
        ));
        if r.status != 0 {
            let first = r
                .stderr
                .lines()
                .find(|l| l.starts_with("error"))
                .unwrap_or("");
            refused.push(format!("{}: {first}", f.display()));
        }
    }
    if std::env::var_os("CAP_SELF_IMPORT_KEEP").is_some() {
        std::fs::write(work.join("checks.txt"), script).unwrap();
        std::fs::write(work.join("imports.txt"), imports).unwrap();
        std::fs::write(work.join("acid.lisp"), acid).unwrap();
        let listed: String = refused.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(work.join("refused.txt"), listed).unwrap();
    }
    cache.finish(&work);
    if std::env::var_os("CAP_SELF_IMPORT_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&work);
    } else {
        eprintln!("self-import: kept {}", work.display());
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    match &checker {
        Some(_) => {
            eprintln!(
                "self-import: cap-lisp check refuses {} of {} imports",
                refused.len(),
                files.len()
            );
            let root = crates.parent().unwrap();
            let name = |f: &str| -> String {
                let path = f.split(": ").next().unwrap_or(f);
                Path::new(path)
                    .strip_prefix(root)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| path.to_string())
            };
            let mut now: Vec<String> = refused.iter().map(|r| name(r)).collect();
            now.sort();
            let list = here().join("data/refused.txt");
            if std::env::var_os("CAP_SELF_IMPORT_BLESS").is_some() {
                std::fs::write(
                    &list,
                    now.iter().map(|l| format!("{l}\n")).collect::<String>(),
                )
                .unwrap();
            }
            let allowed: Vec<String> = std::fs::read_to_string(&list)
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
            let new: Vec<&String> = refused
                .iter()
                .filter(|r| !allowed.contains(&name(r)))
                .collect();
            let fixed: Vec<&String> = allowed.iter().filter(|a| !now.contains(a)).collect();
            assert!(
                new.is_empty() && fixed.is_empty(),
                "cap-lisp check refuses {} of {} imports; data/refused.txt allows {}.\n\
                 Refused but not listed:\n{}\nListed but accepted (take them off):\n{:?}",
                refused.len(),
                files.len(),
                allowed.len(),
                new.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                fixed
            )
        }
        None => unreachable!("checked above"),
    }
    eprintln!(
        "self-import: {} files, at most {most} dependencies, {untyped_alone} untyped alone, {untyped_with} with contracts",
        files.len()
    );
    assert!(untyped_with < untyped_alone);
    const WAITING: [&str; 4] = [
        "rust/option.as_ref",
        "rust/result.map_err",
        "rust/slice.Name.contains",
        "rust/slice.slice-u8-:region-static.contains",
    ];
    let library =
        std::fs::read_to_string(here().join("../../../tables/lib/rust.lisp")).unwrap_or_default();
    std_methods.sort();
    let missing: Vec<&String> = std_methods
        .iter()
        .filter(|m| !library.contains(&format!("(defn {} ", &m[5..])))
        .filter(|m| !WAITING.contains(&m.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "not in tables/lib/rust.lisp: {missing:?}"
    );
}

#[test]
fn the_self_import_cache_reruns_what_reads_a_changed_file() {
    let base = crate::scratch_dir("self-import-cache");
    let kept = base.join("cache");
    let importer = PathBuf::from(env!("CARGO_BIN_EXE_cap-lang-rustc"));
    let tables = here().join("../../../tables");
    let import = |c: &Cache, work: &Path| -> (Outcome, Vec<u8>) {
        let (source, out) = (work.join("a.rs"), work.join("a.lisp"));
        let args: Vec<String> = [
            "--temp-dir",
            work.to_str().unwrap(),
            "import",
            source.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ]
        .iter()
        .map(|a| a.to_string())
        .collect();
        let r = c.run(&importer, work, &args);
        let written = std::fs::read(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        (r, written)
    };
    let one = base.join("one");
    std::fs::create_dir_all(&one).unwrap();
    std::fs::write(one.join("a.rs"), "pub fn f() -> u32 {\n    1\n}\n").unwrap();
    let c = Cache::new(&kept, true, &one, &tables, &[&importer]);
    let (first, first_out) = import(&c, &one);
    assert_eq!(first.status, 0, "{}", first.stderr);
    assert_eq!(c.hits.load(Ordering::Relaxed), 0);
    let (again, again_out) = import(&c, &one);
    assert_eq!(c.hits.load(Ordering::Relaxed), 1);
    assert_eq!((again.status, &again.stdout), (first.status, &first.stdout));
    assert_eq!(again_out, first_out);
    let two = base.join("two");
    std::fs::create_dir_all(&two).unwrap();
    std::fs::write(two.join("a.rs"), "pub fn f() -> u32 {\n    1\n}\n").unwrap();
    let c2 = Cache::new(&kept, true, &two, &tables, &[&importer]);
    let (_, two_out) = import(&c2, &two);
    assert_eq!(c2.hits.load(Ordering::Relaxed), 1);
    assert_eq!(two_out, first_out);
    std::fs::write(one.join("a.rs"), "pub fn f() -> u32 {\n    2\n}\n").unwrap();
    let (_, changed_out) = import(&c, &one);
    assert_eq!(c.hits.load(Ordering::Relaxed), 1);
    assert_ne!(changed_out, first_out);
    let off = Cache::new(&kept, false, &one, &tables, &[&importer]);
    let (_, off_out) = import(&off, &one);
    assert_eq!(off.hits.load(Ordering::Relaxed), 0);
    assert_eq!(off_out, changed_out);
    let _ = std::fs::remove_dir_all(&base);
}

fn without(args: &[String], flags: &[&str], words: &[&str]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if flags.contains(&args[i].as_str()) {
            i += 2;
            continue;
        }
        if !words.contains(&args[i].as_str()) {
            kept.push(args[i].clone());
        }
        i += 1;
    }
    kept
}

fn typed_input(args: &[String]) -> &str {
    args.iter()
        .find(|a| a.ends_with(".lisp"))
        .map_or("", String::as_str)
}

fn lisp_strings(args: &[String]) -> String {
    let quoted: Vec<String> = args
        .iter()
        .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(" "))
}

fn foreign(lisp: &str, found: &mut Vec<String>) {
    for (at, _) in lisp.match_indices("(rust/") {
        let rest = &lisp[at + 1..];
        let end = rest.find([' ', ')']).unwrap_or(rest.len());
        let name = rest[..end].to_string();
        if !name.starts_with("rust/System.") && !found.contains(&name) {
            found.push(name);
        }
    }
}

pub fn cap_lisp_with_interfaces() -> Option<PathBuf> {
    let exe = Path::new(env!("CARGO_BIN_EXE_cap-lang-rustc"));
    let cap_lisp = exe.parent()?.join("cap-lisp");
    let help = std::process::Command::new(&cap_lisp)
        .arg("--help")
        .output()
        .ok()?;
    let text =
        String::from_utf8_lossy(&help.stdout).to_string() + &String::from_utf8_lossy(&help.stderr);
    if text.contains("--interface") {
        Some(cap_lisp)
    } else {
        None
    }
}

#[test]
fn system_s_contract_layout_is_the_real_type_s() {
    let text =
        std::fs::read_to_string(here().join("../../../tables/contracts/system.lisp")).unwrap();
    let line = text
        .lines()
        .find(|l| l.starts_with("(deftype System (opaque System"))
        .expect("System's deftype");
    let number = |key: &str| -> usize {
        let at = line.find(key).unwrap_or_else(|| panic!("{key} in {line}")) + key.len();
        line[at..]
            .trim_start()
            .split([',', '}', ' '])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    use cap_common::system::system::System;
    assert_eq!(number(":size"), std::mem::size_of::<System>(), "{line}");
    assert_eq!(number(":align"), std::mem::align_of::<System>(), "{line}");
}
