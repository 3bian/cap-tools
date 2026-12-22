// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use cap_query::problem::{Problem, window};
use cap_query::query::Query;

use crate::derive::Text;
use crate::generator::{Generator, ITEM, KIND, PATH, quote};
use cap_common::text::path::join;

pub const GROUP: &[u8] = b"(view status [package kind item covered]
  (select [package kind item covered] {:from required})
  (select [package kind item covered] {:from test_covers}))
(select [package kind item (max covered)] {:from status, :group-by [package kind item]})
";

pub const MISSING: &[u8] = b"(view missing [package kind item]
  (select [package kind item] {:from result, :where (eq max-covered 0)}))
(select [package kind item] {:from missing, :order-by item})
";

fn joined(a: &[u8], b: &[u8], out: &mut [u8; PATH]) -> Result<usize, Problem> {
    match join(a, b, out) {
        Some(n) => Ok(n),
        None => Err(Problem::new(b"Q001", &[b"path too long"])),
    }
}

pub fn required(
    system: &mut System,
    generator: &mut Generator,
    path: &[u8],
) -> Result<(), Problem> {
    let file = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => return Err(Problem::new(b"C006", &[b"cannot write `", path, b"`"])),
    };
    let mut output = match Output::new(system, file, 4) {
        Ok(o) => o,
        Err(e) => {
            system.close(file);
            return Err(window(e));
        }
    };
    let result = rows(system, generator, &mut output);
    let finished = output.finish(system);
    system.close(file);
    result?;
    match finished {
        Ok(_) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn rows(
    system: &mut System,
    generator: &mut Generator,
    output: &mut Output,
) -> Result<(), Problem> {
    let head: &[u8] =
        b"(relation required [package sym, kind sym, item str, covered u64])\n(facts required";
    if let Err(e) = output.write(system, head) {
        return Err(window(e));
    }
    let count = generator.items.length();
    let mut i = 0;
    while i < count {
        let mut kind = [0u8; KIND];
        let mut item = [0u8; ITEM];
        let (k, n) = generator.item(system, i, &mut kind, &mut item)?;
        let mut t = Text::new();
        t.put(b"\n  [");
        t.put(generator.package());
        t.put(b" ");
        t.put(&kind[..k]);
        t.put(b" ");
        quote(&mut t, &item[..n]);
        t.put(b" 0]");
        if let Err(e) = output.write(system, t.get()) {
            return Err(window(e));
        }
        i += 1;
    }
    if let Err(e) = output.write(system, b")\n") {
        return Err(window(e));
    }
    Ok(())
}

pub fn check(
    system: &mut System,
    root: &[u8],
    coverage: &[u8],
    covers: &[u8],
    directory: &[u8],
    out: &mut Output,
) -> Result<u64, Problem> {
    let mut generator = Generator::new(system, root, directory)?;
    let result = generator.run(system, coverage, None);
    if let Err(p) = result {
        generator.finish(system);
        return Err(p);
    }
    let mut path = [0u8; PATH];
    let n = joined(directory, b"required.lisp", &mut path)?;
    let result = required(system, &mut generator, &path[..n]);
    generator.finish(system);
    result?;
    let mut grouped = [0u8; PATH];
    let g = joined(directory, b"grouped.lisp", &mut grouped)?;
    let mut query = Query::new(system, directory)?;
    let result = group(system, &mut query, &path[..n], covers, &grouped[..g]);
    query.finish(system);
    let _ = system.remove(&path[..n]);
    if let Err(p) = result {
        let _ = system.remove(&grouped[..g]);
        return Err(p);
    }
    let mut query = Query::new(system, directory)?;
    let result = missing(system, &mut query, &grouped[..g], out);
    query.finish(system);
    let _ = system.remove(&grouped[..g]);
    result
}

fn group(
    system: &mut System,
    query: &mut Query,
    required: &[u8],
    covers: &[u8],
    grouped: &[u8],
) -> Result<(), Problem> {
    query.facts.read(system, required)?;
    query.facts.read(system, covers)?;
    let file = match system.open(grouped, Access::Write) {
        Ok(f) => f,
        Err(_) => return Err(Problem::new(b"C006", &[b"cannot write `", grouped, b"`"])),
    };
    let mut output = match Output::new(system, file, 4) {
        Ok(o) => o,
        Err(e) => {
            system.close(file);
            return Err(window(e));
        }
    };
    let result = query.run(system, GROUP, &mut output);
    let finished = output.finish(system);
    system.close(file);
    result?;
    match finished {
        Ok(_) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn missing(
    system: &mut System,
    query: &mut Query,
    grouped: &[u8],
    out: &mut Output,
) -> Result<u64, Problem> {
    query.facts.read(system, grouped)?;
    query.run(system, MISSING, out)?;
    match query.facts.table(b"missing") {
        Some(t) => Ok(query.facts.tables[t].rows),
        None => Ok(0),
    }
}
