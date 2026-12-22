// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::problem::Problem;
use cap_common::target::target::Target;
use cap_common_riscv::tables::set::Set;

use super::root;

pub fn scratch() -> Vec<u8> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "cap-common-riscv-tables-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().as_bytes().to_vec()
}

pub fn files() -> Vec<(String, Vec<u8>)> {
    let r = root();
    let mut names: Vec<_> = std::fs::read_dir(r.join("tables/riscv"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map(|x| x == "lisp").unwrap_or(false))
        .collect();
    names.sort();
    names.push(r.join("tables/cheriot.lisp"));
    names.push(r.join("tables/rvy.lisp"));
    names
        .into_iter()
        .map(|p| (p.display().to_string(), std::fs::read(&p).unwrap()))
        .collect()
}

#[allow(clippy::result_large_err)]
pub fn load(system: &mut System, extra: Option<&[u8]>) -> Result<Box<Set>, Problem> {
    let dir = scratch();
    let mut set = Box::new(Set::new());
    let operands = std::fs::read(root().join("tables/operands.lisp")).unwrap();
    set.read_operands(system, &dir, &operands)?;
    for (name, bytes) in files() {
        set.read(system, &dir, &bytes, name.as_bytes())?;
    }
    if let Some(e) = extra {
        set.read(system, &dir, e, b"extra.lisp")?;
    }
    Ok(set)
}

pub fn target(system: &mut System, flags: &[(&str, &str)]) -> Target {
    let mut t = Target::new();
    for (f, v) in flags {
        assert!(t.parse(f.as_bytes(), v.as_bytes()).ok().unwrap(), "{f}");
    }
    if let Err(p) = t.check(system, &scratch()) {
        panic!("{flags:?}: {}", text(&p));
    }
    t
}

pub fn text(p: &Problem) -> String {
    String::from_utf8_lossy(p.text()).into_owned()
}
