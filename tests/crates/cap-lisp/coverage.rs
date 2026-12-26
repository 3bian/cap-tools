// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::HashMap;

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_lisp::emit::rules::{COMBINE, FILES, Rules, SELECT, VECTOR};

use crate::root;

const PSEUDO: [&str; 7] = [
    "fload",
    "fstore",
    "lit",
    "normalize",
    "rnormalize",
    "value-source",
    "scalar-loop",
];

fn cases() -> Vec<(String, String, String)> {
    let path = root().join("tests/crates/cap-lisp/generated/rule.lisp");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("(case rule \"")) {
        let rest = &line["(case rule \"".len()..];
        let (item, rest) = rest.split_once('"').unwrap();
        let rest = rest.trim().trim_end_matches(')');
        let (verb, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        out.push((item.to_string(), verb.to_string(), rest.to_string()));
    }
    assert!(!out.is_empty(), "no cases in generated/rule.lisp");
    out
}

#[derive(Debug)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

impl Sexp {
    fn atom(&self) -> &str {
        match self {
            Sexp::Atom(a) => a,
            Sexp::List(_) => "",
        }
    }

    fn list(&self) -> &[Sexp] {
        match self {
            Sexp::List(l) => l,
            Sexp::Atom(_) => &[],
        }
    }

    fn part(&self, key: &str) -> &[Sexp] {
        for p in self.list() {
            if p.list().first().map(|h| h.atom()) == Some(key) {
                return &p.list()[1..];
            }
        }
        &[]
    }

    fn variables(&self, out: &mut Vec<String>) {
        match self {
            Sexp::Atom(a) if a.starts_with('?') => out.push(a.clone()),
            Sexp::Atom(_) => {}
            Sexp::List(l) => l.iter().for_each(|s| s.variables(out)),
        }
    }
}

fn parse(text: &str) -> Vec<Sexp> {
    let mut stack: Vec<(char, Vec<Sexp>)> = vec![(' ', Vec::new())];
    let mut atom = String::new();
    let mut comment = false;
    for c in text.chars() {
        if comment {
            comment = c != '\n';
            continue;
        }
        if c == ';' || "()[]{},".contains(c) || c.is_whitespace() {
            if !atom.is_empty() {
                stack
                    .last_mut()
                    .unwrap()
                    .1
                    .push(Sexp::Atom(std::mem::take(&mut atom)));
            }
            match c {
                ';' => comment = true,
                '(' | '[' | '{' => stack.push((c, Vec::new())),
                ')' | ']' => {
                    let (_, l) = stack.pop().unwrap();
                    let parent = stack.last_mut().unwrap();
                    if c == ']' && parent.0 == '{' {
                        parent.1.push(Sexp::Atom("[".to_string()));
                    }
                    parent.1.push(Sexp::List(l));
                }
                '}' => {
                    let (_, l) = stack.pop().unwrap();
                    let mut parts = Vec::new();
                    let mut items = l.into_iter();
                    while let Some(key) = items.next() {
                        let mut part = vec![key];
                        match items.next() {
                            Some(Sexp::Atom(a)) if a == "[" || a == "{" => {
                                if let Some(Sexp::List(v)) = items.next() {
                                    part.extend(v);
                                }
                            }
                            Some(v) => part.push(v),
                            None => {}
                        }
                        parts.push(Sexp::List(part));
                    }
                    let parent = stack.last_mut().unwrap();
                    if parent.0 == '{' {
                        parent.1.push(Sexp::Atom("{".to_string()));
                        parent.1.push(Sexp::List(parts));
                    } else {
                        parent.1.extend(parts);
                    }
                }
                _ => {}
            }
        } else {
            atom.push(c);
        }
    }
    stack.pop().unwrap().1
}

fn rows() -> HashMap<String, Vec<(String, Sexp)>> {
    let mut out: HashMap<String, Vec<(String, Sexp)>> = HashMap::new();
    for (_, text) in FILES {
        for row in parse(std::str::from_utf8(text).unwrap()) {
            let head = row.list()[0].atom().to_string();
            let name = row.list()[1].atom().to_string();
            let same = out.entry(name.clone()).or_default();
            assert!(same.iter().all(|r| r.0 != head), "{name} twice");
            same.push((head, row));
        }
    }
    out
}

fn index() -> HashMap<String, (String, Option<String>)> {
    let text =
        std::fs::read_to_string(root().join("tests/crates/cap-lisp/data/rules/rows.lisp")).unwrap();
    let mut out = HashMap::new();
    for line in text.lines().filter(|l| l.starts_with("(row ")) {
        let words: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        out.insert(
            words[0].to_string(),
            (words[1].to_string(), words.get(2).map(|w| w.to_string())),
        );
    }
    out
}

fn flags(label: &str) -> Vec<&str> {
    vec![label]
}

struct Chained {
    usable: HashMap<String, bool>,
    chains: HashMap<String, Vec<String>>,
    ops: HashMap<String, String>,
}

fn chained(label: &str) -> Chained {
    let dir =
        std::env::temp_dir().join(format!("cap-lisp-coverage-{}-{label}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.to_str().unwrap().to_string();
    let mut system = System::new();
    let mut t = Target::new();
    let mut f = vec!["--target"];
    f.extend(flags(label));
    for pair in f.chunks(2) {
        assert!(matches!(
            t.parse(pair[0].as_bytes(), pair[1].as_bytes()),
            Ok(true)
        ));
    }
    assert!(t.check(&mut system, dir.as_bytes()).is_ok(), "{label}");
    let mut rules = Rules::new(&mut system, dir.as_bytes()).ok().unwrap();
    let bad = rules.read(&mut system, dir.as_bytes(), &t).ok().unwrap();
    assert!(bad.is_none(), "the tables do not validate on {label}");
    let mut c = Chained {
        usable: HashMap::new(),
        chains: HashMap::new(),
        ops: HashMap::new(),
    };
    let mut i = 0;
    while (i as u64) < rules.count() {
        let r = rules.rule(&mut system, i).ok().unwrap();
        let name = String::from_utf8_lossy(r.name.get()).into_owned();
        let op = String::from_utf8_lossy(r.op.get()).into_owned();
        let key = format!("{}:{name}", r.kind);
        c.usable.insert(key.clone(), r.usable);
        c.ops.insert(key, op);
        i += 1;
    }
    let ops: Vec<String> = c.ops.values().cloned().collect();
    for op in ops {
        if c.chains.contains_key(&op) {
            continue;
        }
        let mut chain = Vec::new();
        let mut at = rules.first(&mut system, op.as_bytes()).ok().unwrap();
        while at != u32::MAX {
            let r = rules.rule(&mut system, at).ok().unwrap();
            chain.push(String::from_utf8_lossy(r.name.get()).into_owned());
            at = r.next;
        }
        c.chains.insert(op, chain);
    }
    rules.finish(&mut system);
    let _ = std::fs::remove_dir_all(&dir);
    c
}

fn key(head: &str, name: &str) -> String {
    let kind = match head {
        "select-rule" => SELECT,
        "vector-row" => VECTOR,
        _ => COMBINE,
    };
    format!("{kind}:{name}")
}

fn lowered(source: &str, target: &str) -> String {
    let dir = root().join("tests/crates/cap-lisp/data/rules");
    let text = std::fs::read_to_string(dir.join(format!("{source}.lisp"))).unwrap();
    let r = crate::lower::lower_with(&flags(target), &text);
    assert_eq!(r.status, 0, "{source} on {target}: {}", r.stderr);
    let golden = if source == target {
        dir.join(format!("{source}.lowered"))
    } else {
        dir.join(format!("{source}.on-{target}.lowered"))
    };
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
    r.stdout
}

fn body(text: &str, name: &str) -> Vec<String> {
    let start = format!("(function row-{name} ");
    let mut out = Vec::new();
    for line in text.lines().skip_while(|l| !l.starts_with(&start)) {
        out.push(line.to_string());
        if line.starts_with("(end-function") {
            break;
        }
    }
    out
}

fn mnemonics(lines: &[String]) -> Vec<&str> {
    lines
        .iter()
        .filter_map(|l| l.strip_prefix('('))
        .map(|l| l.split([' ', ')']).next().unwrap())
        .collect()
}

fn in_order(want: &[&str], have: &[&str]) -> bool {
    let mut at = 0;
    for w in want {
        match have[at..].iter().position(|h| h == w) {
            Some(p) => at += p + 1,
            None => return false,
        }
    }
    true
}

fn strip_mined(lines: &[String]) -> bool {
    let Some(set) = lines.iter().position(|l| l.starts_with("(vsetvli ")) else {
        return false;
    };
    let words: Vec<&str> = lines[set].split(' ').collect();
    let (granted, left) = (words[1], words[2]);
    let counted = lines[set..]
        .iter()
        .any(|l| *l == format!("(sub {left} {left} {granted})"));
    let back = lines[set..].iter().any(|l| {
        l.strip_prefix("(jal zero ").is_some_and(|t| {
            let target = format!("(label {}", t.trim_end_matches(')'));
            lines[..set].iter().any(|m| m.starts_with(&target))
        })
    });
    counted && back
}

struct Run {
    rows: HashMap<String, Vec<(String, Sexp)>>,
    index: HashMap<String, (String, Option<String>)>,
    chained: HashMap<String, Chained>,
    lowered: HashMap<(String, String), String>,
    instructions: String,
}

impl Run {
    fn chained(&mut self, label: &str) -> &Chained {
        self.chained
            .entry(label.to_string())
            .or_insert_with(|| chained(label))
    }

    fn body(&mut self, source: &str, target: &str, name: &str) -> Vec<String> {
        let text = self
            .lowered
            .entry((source.to_string(), target.to_string()))
            .or_insert_with(|| lowered(source, target));
        body(text, name)
    }

    fn case(&mut self, item: &str, verb: &str, rest: &str) -> Result<(), String> {
        let Some(found) = self.rows.get(item) else {
            return Err("no such row in the tables".into());
        };
        let heads: Vec<String> = found.iter().map(|r| r.0.clone()).collect();
        let Some((fires, fallback)) = self.index.get(item).cloned() else {
            return Err("no entry in data/rules/rows.lisp".into());
        };
        let mut ran = 0;
        for (k, head) in heads.iter().enumerate() {
            match (verb, head.as_str()) {
                ("fires", _) => self.fires(item, k, head, &fires)?,
                ("fallback", _) => match &fallback {
                    Some(f) => self.fallback(item, head, &fires, f, rest)?,
                    None => return Err("rows.lisp gives no fallback target".into()),
                },
                ("equal", "combine-rule") => self.equal(item, k)?,
                ("vlen", "vector-row") => self.vlen(item, k, &fires)?,
                _ => continue,
            }
            ran += 1;
        }
        if ran == 0 {
            return Err(format!("unknown case {verb} for {heads:?}"));
        }
        Ok(())
    }

    fn fires(&mut self, item: &str, k: usize, head: &str, fires: &str) -> Result<(), String> {
        let key = key(head, item);
        let c = self.chained(fires);
        if c.usable.get(&key) != Some(&true) {
            return Err(format!("not usable on {fires}"));
        }
        let op = c.ops[&key].clone();
        let chain = c.chains.get(&op).cloned().unwrap_or_default();
        if head == "combine-rule" {
            return if chain.iter().any(|n| n == item) {
                Ok(())
            } else {
                Err(format!("not chained for {op} on {fires}"))
            };
        }
        let lines = self.body(fires, fires, item);
        if lines.is_empty() {
            return Err(format!("no function row-{item} in {fires}.lisp"));
        }
        let have = mnemonics(&lines);
        let row = &self.rows[item][k].1;
        let want: Vec<&str> = row
            .part(":emit")
            .iter()
            .map(|s| s.list()[0].atom())
            .filter(|m| !PSEUDO.contains(m))
            .collect();
        if !in_order(&want, &have) {
            return Err(format!("{want:?} not in the lowering on {fires}"));
        }
        if head == "vector-row" {
            if chain.first().map(|n| n.as_str()) != Some(item) {
                return Err(format!("not first for {op} on {fires}: {chain:?}"));
            }
            let scalar = row.part(":emit")[0].list()[0].atom() == "scalar-loop";
            let vector = have.iter().any(|m| m.starts_with('v'));
            if scalar == vector {
                return Err(format!("vector instructions: {vector}"));
            }
            if !scalar {
                let sew = row.part(":vtype")[0].list()[1].atom();
                let e = format!(" e{sew} ");
                if !lines
                    .iter()
                    .any(|l| l.starts_with("(vsetvli ") && l.contains(&e))
                {
                    return Err(format!("no vsetvli for e{sew}"));
                }
            }
        }
        Ok(())
    }

    fn fallback(
        &mut self,
        item: &str,
        head: &str,
        fires: &str,
        fallback: &str,
        features: &str,
    ) -> Result<(), String> {
        let key = key(head, item);
        let c = self.chained(fallback);
        if c.usable.get(&key) != Some(&false) {
            return Err(format!("usable on {fallback}, which lacks {features}"));
        }
        if head == "combine-rule" {
            return Ok(());
        }
        let with = self.body(fires, fires, item);
        let without = self.body(fires, fallback, item);
        if without.is_empty() || without[1..] == with[1..] {
            return Err(format!("no other lowering on {fallback}"));
        }
        if head == "vector-row" && mnemonics(&without).iter().any(|m| m.starts_with('v')) {
            return Err(format!("vector instructions on {fallback}"));
        }
        Ok(())
    }

    fn equal(&mut self, item: &str, k: usize) -> Result<(), String> {
        let row = &self.rows[item][k].1;
        let matched = row.part(":match");
        let emitted = row.part(":emit");
        if matched.is_empty() || emitted.len() != 1 {
            return Err("needs :match and one :emit instruction".into());
        }
        let mut inputs = Vec::new();
        matched.iter().for_each(|m| m.variables(&mut inputs));
        let mut used = Vec::new();
        emitted[0].variables(&mut used);
        if let Some(v) = used.iter().find(|v| !inputs.contains(v)) {
            return Err(format!("{v} is not matched"));
        }
        let result = |s: &Sexp| s.list().get(1).map(|a| a.atom().to_string());
        if result(&emitted[0]) != result(matched.last().unwrap()) {
            return Err("the result is not the last matched instruction's".into());
        }
        for d in row.part(":dead") {
            if !inputs.iter().any(|v| v == d.atom()) || used.iter().any(|v| v == d.atom()) {
                return Err(format!("dead {} is not matched only", d.atom()));
            }
        }
        let m = emitted[0].list()[0].atom();
        if !self.instructions.contains(&format!("(insn {m} "))
            && !self.instructions.contains(&format!("(alias {m} "))
        {
            return Err(format!("{m} is no instruction"));
        }
        Ok(())
    }

    fn vlen(&mut self, item: &str, k: usize, fires: &str) -> Result<(), String> {
        let lines = self.body(fires, fires, item);
        let scalar = self.rows[item][k].1.part(":emit")[0].list()[0].atom() == "scalar-loop";
        let ok = if scalar {
            !mnemonics(&lines).iter().any(|m| m.starts_with('v'))
        } else {
            strip_mined(&lines)
        };
        if ok {
            Ok(())
        } else {
            Err("the loop depends on the vector length".into())
        }
    }
}

#[test]
fn rule_cases() {
    let mut instructions = String::new();
    for e in std::fs::read_dir(root().join("tables/riscv")).unwrap() {
        instructions.push_str(&std::fs::read_to_string(e.unwrap().path()).unwrap());
    }
    let mut run = Run {
        rows: rows(),
        index: index(),
        chained: HashMap::new(),
        lowered: HashMap::new(),
        instructions,
    };
    let mut failures = Vec::new();
    let mut fell_back = Vec::new();
    for (item, verb, rest) in cases() {
        if verb == "fallback" {
            fell_back.push(item.clone());
        }
        if let Err(e) = run.case(&item, &verb, &rest) {
            failures.push(format!("{item} {verb} {rest}: {e}"));
        }
    }
    let mut more: Vec<(String, String, String)> = Vec::new();
    for (name, (fires, fallback)) in &run.index {
        if let Some(f) = fallback
            && !fell_back.contains(name)
        {
            more.push((name.clone(), fires.clone(), f.clone()));
        }
    }
    more.sort();
    for (name, fires, fallback) in more {
        let heads: Vec<String> = run.rows[&name].iter().map(|r| r.0.clone()).collect();
        for head in heads {
            if let Err(e) = run.fallback(&name, &head, &fires, &fallback, "its :requires") {
                failures.push(format!("{name} fallback: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_row_has_a_program() {
    let rows = rows();
    let index = index();
    for name in rows.keys() {
        assert!(index.contains_key(name), "{name}");
    }
}
