// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common_riscv::encoding::order::{self, Role, SP};
use cap_common_riscv::encoding::values::fields;
use cap_common_riscv::tables::operand::{Class, Operand};
use cap_common_riscv::tables::set::Set;
use cap_common_riscv::tables::table::{RV32, RV32E, RV64, RV64Y};

use super::assemble::{Elf, folder, run};
use super::helpers::{load, scratch};
use super::root;

#[derive(Clone, Debug)]
struct Case {
    item: String,
    kind: String,
    operand: String,
    value: i64,
}

fn parse_cases(path: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("(case opcode \"") else {
            continue;
        };
        let (item, tail) = rest.split_once('"').unwrap();
        let words: Vec<&str> = tail
            .trim()
            .trim_end_matches(')')
            .split_whitespace()
            .collect();
        let case = match words[0] {
            "operand" => Case {
                item: item.into(),
                kind: words[2].into(),
                operand: words[1].into(),
                value: words[3].parse().unwrap(),
            },
            k => Case {
                item: item.into(),
                kind: k.into(),
                operand: String::new(),
                value: 0,
            },
        };
        out.push(case);
    }
    assert!(!out.is_empty(), "{}: no cases", path.display());
    out
}

const MARKERS: [&str; 7] = ["i", "system", "s", "aliases", "xcheriot", "y", "zcy"];
const ORDER: &str = "imafdqlcbkjtpvnh";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Flavour {
    Riscv,
    Y,
    Cheriot,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Need {
    flavour: Flavour,
    base: &'static str,
    modules: BTreeSet<String>,
    drafts: BTreeSet<String>,
}

impl Need {
    fn merge(&self, other: &Need) -> Option<Need> {
        if self.flavour != other.flavour || self.base != other.base {
            return None;
        }
        let mut n = self.clone();
        n.modules.extend(other.modules.iter().cloned());
        n.drafts.extend(other.drafts.iter().cloned());
        Some(n)
    }

    fn isa(&self) -> String {
        let mut letters: Vec<&String> = self.modules.iter().filter(|m| m.len() == 1).collect();
        letters.sort_by_key(|m| ORDER.find(m.as_str()).unwrap_or(99));
        let mut s = self.base.to_string();
        for l in letters {
            s.push_str(l);
        }
        for m in self.modules.iter().filter(|m| m.len() > 1) {
            s.push('_');
            s.push_str(m);
        }
        s
    }

    fn flags(&self) -> Vec<String> {
        let isa = match self.flavour {
            Flavour::Riscv => self.isa(),
            Flavour::Y => self.isa() + "_y",
            Flavour::Cheriot => self.isa() + "_xcheriot",
        };
        let mut f = vec!["--target".to_string(), isa];
        if !self.drafts.is_empty() {
            f.push("--allow-draft".into());
            f.push(self.drafts.iter().cloned().collect::<Vec<_>>().join(","));
        }
        f
    }
}

fn select(set: &mut Set, system: &mut System, need: &Need) -> bool {
    let flags = need.flags();
    if flags[1].len() > 250 {
        return false;
    }
    let mut t = Target::new();
    let mut i = 0;
    while i < flags.len() {
        match t.parse(flags[i].as_bytes(), flags[i + 1].as_bytes()) {
            Ok(true) => {}
            _ => return false,
        }
        i += 2;
    }
    if t.check(system, &scratch()).is_err() {
        return false;
    }
    set.select(&t).is_ok() && set.validate().is_ok()
}

fn text(n: &[u8]) -> String {
    String::from_utf8_lossy(n).into_owned()
}

fn row_of(set: &Set, item: &str, operand: Option<&str>) -> usize {
    let (table, name) = item.split_once("::").unwrap();
    let t = set.table(table.as_bytes()).unwrap();
    let tb = &set.tables[t];
    if let Some(op) = operand
        && let Some(r) = (tb.first_row..tb.first_row + tb.row_count).find(|&r| {
            set.rows[r].name.get() == name.as_bytes()
                && wholes(set, r)
                    .iter()
                    .any(|&w| set.operands[w].name.get() == op.as_bytes())
        })
    {
        return r;
    }
    (tb.first_row..tb.first_row + tb.row_count)
        .find(|&r| set.rows[r].name.get() == name.as_bytes())
        .unwrap_or_else(|| panic!("{item}: no such row"))
}

fn need_of(set: &Set, r: usize) -> Need {
    let row = &set.rows[r];
    let t = &set.tables[row.table as usize];
    let modules: Vec<String> = t.modules[..t.module_count]
        .iter()
        .map(|m| text(m.get()))
        .collect();
    let flavour = if modules.iter().any(|m| m == "xcheriot") {
        Flavour::Cheriot
    } else if t.y() {
        Flavour::Y
    } else {
        Flavour::Riscv
    };
    let base = if flavour == Flavour::Cheriot || t.bases == RV32E {
        "rv32e"
    } else if t.bases & (RV64 | RV64Y) != 0 {
        "rv64i"
    } else {
        "rv32i"
    };
    let mut need = Need {
        flavour,
        base,
        modules: BTreeSet::new(),
        drafts: BTreeSet::new(),
    };
    for m in &modules {
        if !MARKERS.contains(&m.as_str()) {
            need.modules.insert(m.clone());
        }
        if m == "zcy" {
            need.modules.insert("c".into());
        }
    }
    for q in &row.requires[..row.requires_count] {
        need.modules.insert(text(q.get()));
    }
    if flavour == Flavour::Y {
        need.drafts.insert("y=0.9.10".into());
    } else if t.status.gated() {
        for m in &modules {
            if !MARKERS.contains(&m.as_str()) {
                need.drafts.insert(format!("{m}={}", text(t.version())));
            }
        }
    }
    need
}

fn group(set: &mut Set, system: &mut System, rows: &[usize]) -> Vec<(Need, Vec<usize>)> {
    let mut by_need: BTreeMap<Need, Vec<usize>> = BTreeMap::new();
    for &r in rows {
        by_need.entry(need_of(set, r)).or_default().push(r);
    }
    let mut groups: Vec<(Need, Vec<usize>)> = Vec::new();
    for (need, members) in by_need {
        assert!(
            select(set, system, &need),
            "the target {:?} is refused",
            need.flags()
        );
        for &r in &members {
            assert!(
                set.rows[r].usable,
                "{}: not usable on {:?}",
                text(set.rows[r].name.get()),
                need.flags()
            );
        }
        let mut placed = false;
        for g in groups.iter_mut() {
            let Some(merged) = g.0.merge(&need) else {
                continue;
            };
            if !select(set, system, &merged) {
                continue;
            }
            let all = g.1.iter().chain(members.iter()).all(|&r| {
                let row = &set.rows[r];
                row.usable && same_name_first(set, r)
            });
            if all {
                g.0 = merged;
                g.1.extend(members.iter().copied());
                placed = true;
                break;
            }
        }
        if !placed {
            groups.push((need, members));
        }
    }
    groups
}

fn same_name_first(set: &Set, r: usize) -> bool {
    let name = set.rows[r].name.get();
    (0..set.row_count).all(|o| o == r || !set.rows[o].usable || set.rows[o].name.get() != name)
}

fn register_field(op: &Operand, v: i64) -> u64 {
    if op.value_count > 1 {
        let values = &op.values[..op.value_count];
        let step = values[1] - values[0];
        if step > 0 && values.windows(2).all(|w| w[1] - w[0] == step) {
            let start = if values[0] >= 8 { 8 } else { 0 };
            return ((v - start) / step) as u64;
        }
        return values.iter().position(|&x| x == v).unwrap_or(0) as u64;
    }
    if op.range == Some((8, 15)) {
        return (v - 8) as u64;
    }
    v as u64
}

fn is_register(c: Class) -> bool {
    matches!(
        c,
        Class::Integer | Class::Float | Class::Vector | Class::Capability
    )
}

fn place(word: u32, bits: &cap_common_riscv::tables::bits::Bits, raw: u64) -> u32 {
    let mut w = word;
    for f in &bits.fields[..bits.count] {
        let width = (f.vhi - f.vlo + 1) as u32;
        let ones = if width >= 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        };
        let part = (raw >> f.vlo) & ones;
        w |= (part as u32) << f.lo;
    }
    w
}

fn wholes(set: &Set, r: usize) -> Vec<usize> {
    let row = &set.rows[r];
    let mut v = Vec::new();
    for &o in &row.operands[..row.operand_count] {
        let w = order::whole(set, o as usize);
        if !v.contains(&w) {
            v.push(w);
        }
    }
    v
}

fn default_value(op: &Operand, taken: &[i64], step: i64) -> i64 {
    if is_register(op.class) {
        for v in [
            10, 11, 12, 13, 14, 15, 9, 8, 6, 7, 5, 18, 19, 20, 1, 2, 3, 4, 16, 17, 0,
        ] {
            if op.allows(v) && !taken.contains(&v) {
                return v;
            }
        }
        for v in [10, 11, 12, 8, 9, 2, 1, 0] {
            if op.allows(v) {
                return v;
            }
        }
        if op.value_count > 0 {
            return op.values[0];
        }
        panic!("no register for {}", text(op.name.get()));
    }
    if op.class == Class::Csr {
        return 0x340;
    }
    if op.value_count > 0 {
        return op.values[op.value_count / 2];
    }
    let (lo, hi) = op.limits();
    let scale = (op.scale.max(1) as i64).max(step);
    let align = |v: i64| v / scale * scale;
    for v in [
        align(hi / 3),
        align(hi / 2),
        align(lo / 3),
        scale,
        hi,
        lo,
        0,
    ] {
        if v >= lo && v <= hi && op.allows(v) {
            return v;
        }
    }
    panic!("no value for {}", text(op.name.get()));
}

struct Line {
    case: Vec<Case>,
    text: String,
    word: u32,
    size: usize,
}

fn instruction(set: &Set, r: usize, set_to: Option<(&str, i64)>) -> (String, u32) {
    let row = &set.rows[r];
    let ws = wholes(set, r);
    let mut values: BTreeMap<usize, i64> = BTreeMap::new();
    let mut taken = Vec::new();
    for &w in &ws {
        let bits = fields(set, r, w);
        let low = bits.fields[..bits.count]
            .iter()
            .map(|f| f.vlo)
            .min()
            .unwrap_or(0);
        let v = default_value(&set.operands[w], &taken, 1i64 << low.min(62));
        if is_register(set.operands[w].class) {
            taken.push(v);
        }
        values.insert(w, v);
    }
    if let Some((name, v)) = set_to {
        let w = *ws
            .iter()
            .find(|&&w| set.operands[w].name.get() == name.as_bytes())
            .unwrap_or_else(|| panic!("{}: no operand {name}", text(row.name.get())));
        values.insert(w, v);
    }
    let mut word = row.matched;
    for &w in &ws {
        let op = &set.operands[w];
        let v = values[&w];
        let raw = if is_register(op.class) && v >= 0 {
            register_field(op, v)
        } else {
            v as u64
        };
        word = place(word, &fields(set, r, w), raw);
    }
    for &(a, b) in &row.same[..row.same_count] {
        let (a, b) = (a as usize, b as usize);
        let (missing, from) = if ws.contains(&a) { (b, a) } else { (a, b) };
        if !ws.contains(&missing) {
            let v = values[&from];
            let op = &set.operands[missing];
            let raw = if is_register(op.class) {
                register_field(op, v)
            } else {
                v as u64
            };
            word = place(word, &op.bits, raw);
        }
    }
    let o = order::of(set, r);
    let mut parts = vec![text(row.name.get())];
    let mut mem_done = false;
    let mut base = String::from("sp");
    let mut offset = 0i64;
    for s in &o.slots[..o.count] {
        if s.operand != SP && s.role == Role::Base {
            base = spell(set, r, s.operand as usize, values[&(s.operand as usize)]);
        }
        if s.operand != SP && s.role == Role::Offset {
            offset = values[&(s.operand as usize)];
        }
    }
    for s in &o.slots[..o.count] {
        let in_mem = o.memory && (s.operand == SP || s.role != Role::Value);
        if in_mem {
            if !mem_done {
                parts.push(format!("(mem {base} {offset})"));
                mem_done = true;
            }
            continue;
        }
        if s.operand == SP {
            parts.push("sp".into());
            continue;
        }
        let w = s.operand as usize;
        parts.push(spell(set, r, w, values[&w]));
    }
    if o.memory && !mem_done {
        parts.push(format!("(mem {base} {offset})"));
    }
    (format!("({})", parts.join(" ")), word)
}

fn spell(set: &Set, r: usize, w: usize, v: i64) -> String {
    match order::class_in(set, r, w) {
        Class::Integer => format!("x{v}"),
        Class::Float => format!("f{v}"),
        Class::Vector => format!("v{v}"),
        Class::Capability => format!("c{v}"),
        _ => format!("{v}"),
    }
}

fn allowed(set: &Set, r: usize, name: &str, v: i64) -> bool {
    wholes(set, r)
        .iter()
        .find(|&&w| set.operands[w].name.get() == name.as_bytes())
        .map(|&w| set.operands[w].allows(v))
        .unwrap_or(true)
}

fn diagnostics(stderr: &str) -> BTreeMap<usize, Vec<String>> {
    let mut out: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut code = String::new();
    for l in stderr.lines() {
        if let Some(rest) = l.strip_prefix("error[") {
            code = rest.split(']').next().unwrap().to_string();
        } else if let Some(at) = l.trim_start().strip_prefix("--> ") {
            let parts: Vec<&str> = at.rsplitn(3, ':').collect();
            if parts.len() == 3 {
                out.entry(parts[1].parse().unwrap())
                    .or_default()
                    .push(code.clone());
            }
        }
    }
    out
}

fn assemble_file(dir: &Path, name: &str, source: &str, flags: &[String]) -> super::assemble::Run {
    let path = dir.join(name);
    std::fs::write(&path, source).unwrap();
    let mut args: Vec<&str> = flags.iter().map(|s| s.as_str()).collect();
    args.push(path.to_str().unwrap());
    run(dir, &args, b"")
}

fn run_group(
    dir: &Path,
    set: &Set,
    flags: &[String],
    rows: &[usize],
    cases: &BTreeMap<usize, Vec<Case>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let short: String = flags[1].chars().take(32).collect();
    let mut good: Vec<Line> = Vec::new();
    let mut bad: Vec<(Case, String)> = Vec::new();
    for &r in rows {
        let size = if set.rows[r].wide { 4 } else { 2 };
        let mut encode_cases = Vec::new();
        for c in &cases[&r] {
            match c.kind.as_str() {
                "encode" | "roundtrip" => encode_cases.push(c.clone()),
                "min" | "max" if !allowed(set, r, &c.operand, c.value) => {
                    let (t, _) = instruction(set, r, Some((&c.operand, c.value)));
                    bad.push((c.clone(), t));
                }
                "min" | "max" | "allowed" => {
                    let (t, w) = instruction(set, r, Some((&c.operand, c.value)));
                    good.push(Line {
                        case: vec![c.clone()],
                        text: t,
                        word: w,
                        size,
                    });
                }
                "below" | "above" | "forbidden" => {
                    let (t, _) = instruction(set, r, Some((&c.operand, c.value)));
                    bad.push((c.clone(), t));
                }
                "absent" => {}
                k => problems.push(format!("{}: unknown case {k}", c.item)),
            }
        }
        let (t, w) = instruction(set, r, None);
        if let Some(path) = std::env::var_os("CAP_AS_ROWS_DUMP") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap();
            let item = encode_cases
                .first()
                .map(|c| c.item.clone())
                .unwrap_or_default();
            let o = order::of(set, r);
            let names: Vec<String> = o.slots[..o.count]
                .iter()
                .map(|s| {
                    if s.operand == SP {
                        "sp".to_string()
                    } else {
                        text(set.operands[s.operand as usize].name.get())
                    }
                })
                .collect();
            writeln!(
                f,
                "{}\t{item}\t{t}\t{w:#x}\t{size}\t{}",
                flags.join(" "),
                names.join(" ")
            )
            .unwrap();
        }
        good.push(Line {
            case: encode_cases,
            text: t,
            word: w,
            size,
        });
    }
    let mut source = String::from("(.text)\n(.option norvc)\n");
    for l in &good {
        source.push_str(&l.text);
        source.push('\n');
    }
    let r = assemble_file(dir, "good.lisp", &source, flags);
    if r.status != 0 {
        let d = diagnostics(&r.stderr);
        for (line, codes) in d.iter().take(20) {
            let l = &good[line - 3];
            problems.push(format!(
                "{} {:?}: `{}` gave {codes:?}",
                short,
                l.case
                    .first()
                    .map(|c| format!("{} {} {} {}", c.item, c.kind, c.operand, c.value)),
                l.text
            ));
        }
        if d.is_empty() {
            problems.push(format!("{short}: {}", r.stderr));
        }
        return problems;
    }
    let object = r.stdout;
    let bytes = Elf::read(object.clone()).section(".text").to_vec();
    let mut at = 0;
    for l in &good {
        if at + l.size > bytes.len() {
            problems.push(format!("{}: the object ends early", l.text));
            break;
        }
        let mut w = 0u32;
        for k in 0..l.size {
            w |= (bytes[at + k] as u32) << (8 * k);
        }
        if w != l.word {
            problems.push(format!(
                "{short} `{}`: {w:#x}, expected {:#x} ({:?})",
                l.text,
                l.word,
                l.case.first().map(|c| format!("{} {}", c.item, c.kind))
            ));
        }
        at += l.size;
    }
    let obj = dir.join("good.o");
    std::fs::write(&obj, &object).unwrap();
    let mut args: Vec<&str> = flags.iter().map(|s| s.as_str()).collect();
    args.push("--disassemble");
    args.push(obj.to_str().unwrap());
    let d = run(dir, &args, b"");
    if d.status != 0 {
        problems.push(format!("{short}: disassembly failed: {}", d.stderr));
    } else {
        let text = String::from_utf8_lossy(&d.stdout).into_owned();
        let again = assemble_file(dir, "again.lisp", &text, flags);
        if again.status != 0 {
            let dg = diagnostics(&again.stderr);
            let lines: Vec<&str> = text.lines().collect();
            for (line, codes) in dg.iter().take(20) {
                problems.push(format!(
                    "{short}: round trip: `{}` gave {codes:?}",
                    lines.get(line - 1).unwrap_or(&"?")
                ));
            }
        } else if again.stdout != object {
            let b2 = Elf::read(again.stdout).section(".text").to_vec();
            let first = (0..bytes.len().min(b2.len()))
                .find(|&i| bytes[i] != b2[i])
                .unwrap_or(bytes.len().min(b2.len()));
            problems.push(format!(
                "{short}: the round trip differs from byte {first:#x} of .text"
            ));
        }
    }
    for chunk in bad.chunks(999) {
        let mut source = String::from("(.text)\n");
        for (_, t) in chunk {
            source.push_str(t);
            source.push('\n');
        }
        let r = assemble_file(dir, "bad.lisp", &source, flags);
        let d = diagnostics(&r.stderr);
        for (i, (c, t)) in chunk.iter().enumerate() {
            match d.get(&(i + 2)) {
                Some(codes) if codes.len() == 1 && codes[0] == "A002" => {}
                other => problems.push(format!(
                    "{short}: {} {} {} {}: `{t}` gave {other:?}, expected A002",
                    c.item, c.kind, c.operand, c.value
                )),
            }
        }
    }
    problems
}

fn big<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

fn run_flavour(part: &'static str) {
    let problems = big(move || run_flavour_inner(part));
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems[..problems.len().min(60)].join("\n")
    );
}

fn run_flavour_inner(part: &str) -> Vec<String> {
    let path = root().join("tests/crates/cap-as").join(part);
    let cases = parse_cases(&path);
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let mut by_row: BTreeMap<usize, Vec<Case>> = BTreeMap::new();
    for c in cases {
        let op = if !c.operand.is_empty() {
            Some(c.operand.as_str())
        } else {
            None
        };
        by_row.entry(row_of(&set, &c.item, op)).or_default().push(c);
    }
    let rows: Vec<usize> = by_row.keys().copied().collect();
    let mut problems = Vec::new();
    let mut absent: BTreeMap<&'static str, Vec<usize>> = BTreeMap::new();
    for &r in &rows {
        if !by_row[&r].iter().any(|c| c.kind == "absent") {
            continue;
        }
        let need = need_of(&set, r);
        let bare = Need {
            flavour: Flavour::Riscv,
            base: need.base,
            modules: BTreeSet::new(),
            drafts: BTreeSet::new(),
        };
        if need.flavour == Flavour::Riscv && need.modules.is_empty() {
            let t = set.tables[set.rows[r].table as usize];
            for (bit, base) in [(RV32, "rv32i"), (RV64, "rv64i"), (RV32E, "rv32e")] {
                if t.bases & bit == 0 {
                    continue;
                }
                let n = Need {
                    base,
                    ..bare.clone()
                };
                assert!(select(&mut set, &mut system, &n));
                if !set.rows[r].usable {
                    problems.push(format!(
                        "{}: needs no extension but is not usable on {base}",
                        text(set.rows[r].name.get())
                    ));
                }
            }
            continue;
        }
        absent.entry(need.base).or_default().push(r);
    }
    let dir = folder(&format!("rows-{}", part.split('/').next().unwrap()));
    for (base, list) in &absent {
        let flags = vec!["--target".to_string(), base.to_string()];
        for chunk in list.chunks(999) {
            let mut source = String::from("(.text)\n");
            for &r in chunk {
                source.push_str(&instruction(&set, r, None).0);
                source.push('\n');
            }
            let out = assemble_file(&dir, "absent.lisp", &source, &flags);
            let d = diagnostics(&out.stderr);
            for (i, &r) in chunk.iter().enumerate() {
                match d.get(&(i + 2)) {
                    Some(codes) if codes.len() == 1 && codes[0] == "A001" => {}
                    other => problems.push(format!(
                        "{} absent on {base}: gave {other:?}, expected A001",
                        text(set.rows[r].name.get())
                    )),
                }
            }
        }
    }
    let groups = group(&mut set, &mut system, &rows);
    let set: &Set = &set;
    let chunks: Vec<&[(Need, Vec<usize>)]> = groups.chunks(groups.len().div_ceil(3)).collect();
    let mut found: Vec<Vec<String>> = Vec::new();
    thread::scope(|s| {
        let handles: Vec<_> = chunks
            .iter()
            .enumerate()
            .map(|(k, chunk)| {
                let by_row = &by_row;
                let dir: PathBuf = dir.join(format!("t{k}"));
                thread::Builder::new()
                    .stack_size(16 << 20)
                    .spawn_scoped(s, move || {
                        std::fs::create_dir_all(&dir).unwrap();
                        let mut p = Vec::new();
                        for (need, rows) in chunk.iter() {
                            p.extend(run_group(&dir, set, &need.flags(), rows, by_row));
                        }
                        p
                    })
                    .unwrap()
            })
            .collect();
        for h in handles {
            found.push(h.join().unwrap());
        }
    });
    for f in found {
        problems.extend(f);
    }
    problems
}

#[test]
fn riscv_rows() {
    run_flavour("riscv/generated/opcode.lisp");
}

#[test]
fn riscv_y_rows() {
    run_flavour("riscv-y/generated/opcode.lisp");
}

#[test]
fn riscv_cheriot_rows() {
    run_flavour("riscv-cheriot/generated/opcode.lisp");
}
