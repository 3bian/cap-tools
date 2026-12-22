// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_query::query::Query;

use crate::scratch_dir;

fn facts(n: u64) -> String {
    let mut s = String::from(
        "(relation node [unit u64, id u64, parent u64, ordinal u32, kind sym, head sym, \
         atom str, pre u64, post u64] {:key [unit id]})\n",
    );
    let mut id = 0;
    for k in 0..n {
        let list = id;
        let head = if k % 3 == 0 { "if" } else { "let" };
        s.push_str(&format!(
            "(facts node [0 {list} {list} 0 list {head} \"\" {id} {}])\n",
            id + 4
        ));
        id += 1;
        for o in 0..3 {
            s.push_str(&format!(
                "(facts node [0 {id} {list} {o} symbol _ \"x{k}\" {id} {id}])\n"
            ));
            id += 1;
        }
    }
    s
}

fn run(dir: &std::path::Path, facts: &str, statements: &str, indexed: bool) -> (String, u64) {
    let path = dir.join("f.facts");
    std::fs::write(&path, facts).unwrap();
    let out = dir.join("out");
    let mut system = System::new();
    let d = dir.to_str().unwrap().as_bytes();
    let mut q = Query::new(&mut system, d).ok().unwrap();
    q.indexed = indexed;
    q.facts
        .read(&mut system, path.to_str().unwrap().as_bytes())
        .ok()
        .unwrap();
    let file: File = system
        .open(out.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut output = Output::new(&mut system, file, 4).ok().unwrap();
    assert!(
        q.run(&mut system, statements.as_bytes(), &mut output)
            .is_ok()
    );
    let _ = output.finish(&mut system);
    system.close(file);
    let read = q.rows_read + q.indexes.read;
    q.finish(&mut system);
    (std::fs::read_to_string(&out).unwrap(), read)
}

const STATEMENTS: &str = "(view ifs [unit parent] (select [unit id] {:from node :where (eq head if)}))\n\
     (select [parent ordinal atom] {:from node :join ifs})\n\
     (view p [unit parent phead] (select [unit id head] {:from node}))\n\
     (select [id phead] {:from node :join p :where (eq ordinal 2)})\n\
     (select [parent (count id)] {:from node :join ifs :group-by [parent]})\n\
     (view kids [unit parent o a] (select [unit parent ordinal atom] {:from node}))\n\
     (select [parent o a] {:from ifs :join kids})\n";

#[test]
fn indexed_joins_give_the_scans_rows_in_its_order() {
    let dir = scratch_dir("index-same");
    let f = facts(60);
    let (indexed, _) = run(&dir, &f, STATEMENTS, true);
    let (scanned, _) = run(&dir, &f, STATEMENTS, false);
    assert_eq!(indexed, scanned);
    assert!(indexed.contains("[0 0 \"x0\"]"), "{indexed}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn indexed_joins_read_rows_in_linear_number() {
    let dir = scratch_dir("index-linear");
    let (_, small) = run(&dir, &facts(100), STATEMENTS, true);
    let (_, large) = run(&dir, &facts(400), STATEMENTS, true);
    assert!(large < small * 6, "{small} then {large}");
    let (_, scanned) = run(&dir, &facts(400), STATEMENTS, false);
    assert!(scanned > large * 20, "{large} indexed, {scanned} scanned");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_index_is_rebuilt_after_a_row_changes_in_place() {
    let dir = scratch_dir("index-update");
    let mut system = System::new();
    let mut q = Query::new(&mut system, dir.to_str().unwrap().as_bytes())
        .ok()
        .unwrap();
    let mut t = cap_query::facts::Table::new(cap_query::word::Word::new(b"totals").unwrap());
    assert!(t.add(b"group", cap_common::facts::kind::Kind::U64));
    assert!(t.add(b"total", cap_common::facts::kind::Kind::U64));
    t.keys = 1;
    let table = q.facts.create(t).ok().unwrap();
    let mut rows = [0u64; 3];
    for g in 0..3u64 {
        rows[g as usize] = q
            .facts
            .insert(&mut system, table, &[g, 10 + g])
            .ok()
            .unwrap()
            .0;
    }
    q.indexes
        .get(&mut system, &mut q.facts, table, 2)
        .ok()
        .unwrap()
        .unwrap();
    let built = q.indexes.read;
    q.facts.update(&mut system, rows[1], &[1, 77]).ok().unwrap();
    let slot = q
        .indexes
        .get(&mut system, &mut q.facts, table, 2)
        .ok()
        .unwrap()
        .unwrap();
    assert!(
        q.indexes.read > built,
        "the index was not rebuilt after the update"
    );
    let probe = |q: &mut Query, system: &mut System, values: &[u64]| {
        let x = q.indexes.index(slot).unwrap();
        let mut link = x.start(system, values).ok().unwrap();
        let mut found = Vec::new();
        while link != cap_query::facts::NONE {
            let (r, next) = x.next(system, link).ok().unwrap();
            found.push(r);
            link = next;
        }
        found
    };
    assert!(
        probe(&mut q, &mut system, &[1, 77]).contains(&rows[1]),
        "the new values miss the row"
    );
    assert!(
        !probe(&mut q, &mut system, &[1, 11]).contains(&rows[1]),
        "the old values still find it"
    );
    q.indexes.clear(&mut system);
    q.finish(&mut system);
    let _ = std::fs::remove_dir_all(&dir);
}
