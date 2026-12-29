// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::language::Language;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::fix::Fix;
use cap_common::report::place::Place;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_query::query::Query;

use crate::error::{problem, report};
use crate::options::{Options, PATH};
use crate::rows::Rows;
use crate::rules::{Level, RULES, Rule};
use crate::rust::{Checker, Finding};
use crate::shapes;

const HITS: usize = 512;
const LINE: usize = 512;
const OVERRIDES: usize = 64;
const PAGES: u32 = 4;
const SCHEMAS: &[u8] = b"(relation node [unit u64, id u64, parent u64, ordinal u32, kind sym, \
head sym, atom str, pre u64, post u64] {:key [unit id]})
(relation span [unit u64, node u64, file u64, start u64, end u64] {:key [unit node]})
(relation def [unit u64, node u64, name str, kind sym, scope str] {:key [unit node]})
(relation type_of [unit u64, node u64, type str] {:key [unit node]})
(relation ref [unit u64, node u64, name str, kind sym, def u64] {:key [unit node]})
";
const STATEMENT: usize = 16384;

struct Answer {
    file: File,
    input: Input,
    rows: Rows,
}

struct Cursor {
    at: Position,
}

#[derive(Clone, Copy)]
struct Hit {
    rule: usize,
    node: u64,
    part: u64,
    test: u8,
    name: [u8; 64],
    name_length: usize,
    start: u64,
    end: u64,
    pre: u64,
    part_start: u64,
    part_end: u64,
    found: bool,
    level: Level,
}

#[derive(Clone, Copy)]
struct Override {
    rule: usize,
    level: Level,
    pre: u64,
    post: u64,
}

struct Text {
    bytes: [u8; STATEMENT],
    length: usize,
}

impl Answer {
    fn close(&mut self, system: &mut System) {
        self.input.finish();
        system.close(self.file);
    }

    fn next(&mut self, system: &mut System) -> bool {
        self.rows.next(system, &mut self.input).is_some()
    }
}

impl Cursor {
    fn new() -> Cursor {
        Cursor {
            at: Position::new(),
        }
    }

    fn to(&mut self, system: &mut System, input: &mut Input, offset: u64) -> Position {
        if offset < self.at.offset {
            self.at = Position::new();
        }
        while self.at.offset < offset {
            match input.byte(system, self.at.offset) {
                Ok(Some(b)) => self.at = self.at.next(b),
                _ => break,
            }
        }
        self.at
    }
}

impl Hit {
    fn new() -> Hit {
        Hit {
            rule: 0,
            node: 0,
            part: 0,
            test: 0,
            name: [0; 64],
            name_length: 0,
            start: 0,
            end: 0,
            pre: 0,
            part_start: 0,
            part_end: 0,
            found: false,
            level: Level::Off,
        }
    }
}

impl Text {
    fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    fn new() -> Text {
        Text {
            bytes: [0; STATEMENT],
            length: 0,
        }
    }

    fn number(&mut self, n: u64) -> bool {
        let mut d = [0u8; 20];
        let k = decimal(n, &mut d);
        self.put(&d[..k])
    }

    fn put(&mut self, b: &[u8]) -> bool {
        if self.length + b.len() > STATEMENT {
            return false;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
        true
    }
}

pub fn run(system: &mut System, o: &Options, directory: &[u8]) -> i32 {
    let rules = match crate::rules::all() {
        Some(r) => r,
        None => {
            report(
                system,
                &o.common,
                b"C002",
                b"a table of tables/lint is not valid",
            );
            return 2;
        }
    };
    let mut levels = [Level::Off; RULES];
    let mut k = 0;
    while k < RULES {
        levels[k] = rules[k].level;
        k += 1;
    }
    if let Err(at) = levels_from(o, &rules, &mut levels) {
        problem(
            system,
            &o.common,
            b"C002",
            &[
                b"--lint ",
                o.lint.get(at),
                b": give RULE=LEVEL, a rule of tables/lint and off, info, warning or error \
                  (unresolved-symbol, invalid-arity and type-mismatch are check's errors: \
                  error only)",
            ],
        );
        return 2;
    }
    let count = o.inputs.count();
    if count == 0 {
        report(system, &o.common, b"C002", b"no input files");
        return 2;
    }
    k = 0;
    while k < count {
        let input = o.inputs.get(k);
        let fits = match Language::parse(input) {
            Some(Language::Lisp) => !o.rust,
            Some(Language::Rust) => o.rust,
            _ => false,
        };
        if !fits {
            let wanted: &[u8] = if o.rust {
                b"`: cap lint --rust reads Rust (.rs)"
            } else {
                b"`: cap lint reads Cap LISP (.lisp, .cap); convert other languages first"
            };
            problem(system, &o.common, b"C002", &[b"`", input, wanted]);
            return 2;
        }
        k += 1;
    }
    let temp = o.common.temp_dir(b".");
    let codes = match Codes::new(system, temp) {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let mut reporter = Reporter::new(system, File::ERROR, o.common.format, o.common.color);
    let mut status = 0;
    if o.rust {
        let base = match crate::rules::find(&rules, b"base-rust") {
            Some(b) => b,
            None => return 2,
        };
        k = 0;
        while k < count {
            let s = rust(
                system,
                o,
                &rules[base],
                levels[base],
                o.inputs.get(k),
                &codes,
                &mut reporter,
            );
            if s > status {
                status = s;
            }
            k += 1;
        }
        reporter.summary(system);
        return status;
    }
    k = 0;
    while k < count {
        let s = lisp(
            system,
            o,
            directory,
            &rules,
            &levels,
            k,
            &codes,
            &mut reporter,
        );
        if s > status {
            status = s;
        }
        k += 1;
    }
    reporter.summary(system);
    status
}

fn ask(
    system: &mut System,
    query: &mut Query,
    temp: &[u8],
    statements: &[u8],
    code: &mut &'static [u8],
) -> Option<Answer> {
    let file = system.open(temp, Access::Temporary).ok()?;
    let mut output = match Output::new(system, file, PAGES) {
        Ok(o) => o,
        Err(_) => {
            system.close(file);
            return None;
        }
    };
    let mark = query.facts.mark();
    let result = query.run(system, statements, &mut output);
    let _ = output.finish(system);
    let _ = query.facts.rollback(system, mark);
    if let Err(p) = result {
        *code = p.code;
        system.close(file);
        return None;
    }
    let input = match Input::new(system, file, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return None;
        }
    };
    Some(Answer {
        file,
        input,
        rows: Rows::new(),
    })
}

#[allow(clippy::too_many_arguments)]
fn attributes(
    system: &mut System,
    query: &mut Query,
    temp: &[u8],
    rules: &[Rule; RULES],
    out: &mut [Override; OVERRIDES],
    count: &mut usize,
    full: &mut bool,
    code: &mut &'static [u8],
) -> bool {
    let mut maps = [(0u64, 0u64); OVERRIDES];
    let mut map_count = 0;
    let mut a = match ask(
        system,
        query,
        temp,
        b"(select [parent ordinal] {:from node :where (eq atom \":lint\")})",
        code,
    ) {
        Some(a) => a,
        None => return false,
    };
    while a.next(system) {
        if map_count < OVERRIDES {
            maps[map_count] = (a.rows.numbers[0], a.rows.numbers[1]);
            map_count += 1;
        } else {
            *full = true;
        }
    }
    a.close(system);
    let mut m = 0;
    while m < map_count {
        let (map, ordinal) = maps[m];
        m += 1;
        let mut t = Text::new();
        t.put(b"(view lint-m [unit fid] (select [unit parent] {:from node :where (eq id ");
        t.number(map);
        t.put(b")}))\n(select [pre post head] {:from node :join lint-m :where (eq id fid)})\n");
        t.put(b"(view lint-v [unit parent] (select [unit id] {:from node :where (and (eq parent ");
        t.number(map);
        t.put(b") (eq ordinal ");
        t.number(ordinal + 1);
        t.put(b"))}))\n(select [ordinal atom] {:from node :join lint-v :order-by ordinal})\n");
        let mut a = match ask(system, query, temp, t.get(), code) {
            Some(a) => a,
            None => return false,
        };
        let mut pre = 0;
        let mut post = 0;
        let mut key = [0u8; 64];
        let mut key_length = 0;
        let mut keyed = false;
        while a.rows.next(system, &mut a.input).is_some() {
            if a.rows.results == 1 {
                pre = a.rows.numbers[0];
                post = a.rows.numbers[1];
                if a.rows.text(2) == b"ns" {
                    pre = 0;
                    post = u64::MAX;
                }
                continue;
            }
            if !keyed {
                let w = a.rows.text(1);
                key_length = if w.len() > 64 { 64 } else { w.len() };
                key[..key_length].copy_from_slice(&w[..key_length]);
                keyed = true;
                continue;
            }
            keyed = false;
            let rule = crate::rules::find(rules, &key[..key_length]);
            let level = Level::parse(a.rows.text(1));
            if let (Some(r), Some(l)) = (rule, level)
                && !rules[r].check
            {
                if *count == OVERRIDES {
                    *full = true;
                    continue;
                }
                out[*count] = Override {
                    rule: r,
                    level: l,
                    pre,
                    post,
                };
                *count += 1;
            }
        }
        a.close(system);
    }
    true
}

fn bytes(system: &mut System, input: &mut Input, start: u64, end: u64, out: &mut [u8]) -> usize {
    let mut n = 0;
    let mut at = start;
    while at < end && n < out.len() {
        match input.byte(system, at) {
            Ok(Some(b)) => out[n] = b,
            _ => break,
        }
        n += 1;
        at += 1;
    }
    n
}

#[allow(clippy::too_many_arguments)]
fn collect(
    system: &mut System,
    query: &mut Query,
    temp: &[u8],
    r: usize,
    rule: &Rule,
    hits: &mut [Hit; HITS],
    count: &mut usize,
    full: &mut bool,
    code: &mut &'static [u8],
) -> bool {
    let mut a = match ask(system, query, temp, rule.statements(), code) {
        Some(a) => a,
        None => return false,
    };
    let mut name = None;
    let mut old = None;
    let mut paren = None;
    let mut even = None;
    while let Some(fresh) = a.rows.next(system, &mut a.input) {
        if fresh {
            name = match a.rows.column(b"name") {
                Some(c) => Some(c),
                None => a.rows.column(b"head"),
            };
            old = a.rows.column(b"old");
            paren = a.rows.column(b"paren");
            even = a.rows.column(b"even");
        }
        if a.rows.aggregate() && rule.has_keep && a.rows.numbers[a.rows.count - 1] != rule.keep {
            continue;
        }
        if let Some(c) = even
            && a.rows.numbers[c] % 2 != 0
        {
            continue;
        }
        let node = a.rows.numbers[0];
        let mut j = 0;
        let mut seen = false;
        while j < *count {
            if hits[j].rule == r && hits[j].node == node {
                seen = true;
            }
            j += 1;
        }
        if seen {
            continue;
        }
        if *count == HITS {
            *full = true;
            continue;
        }
        let mut hit = Hit::new();
        hit.rule = r;
        hit.node = node;
        if let Some(c) = name {
            let t = a.rows.text(c);
            let n = if t.len() > 64 { 64 } else { t.len() };
            hit.name[..n].copy_from_slice(&t[..n]);
            hit.name_length = n;
        }
        if let Some(c) = old {
            hit.part = a.rows.numbers[c];
            hit.test = 1;
        }
        if let Some(c) = paren {
            hit.part = a.rows.numbers[c];
            hit.test = 2;
        }
        hits[*count] = hit;
        *count += 1;
    }
    a.close(system);
    true
}

fn edit(
    system: &mut System,
    source: &mut Input,
    fix: &mut Fix,
    start: u64,
    end: u64,
    text: &[u8],
) -> bool {
    let mut cursor = Cursor::new();
    let at = cursor.to(system, source, start);
    let place = Place::Span(Span::new(0, at, end - start));
    if text.is_empty() {
        fix.delete(place)
    } else {
        fix.replace(place, text)
    }
}

fn levels_from(
    o: &Options,
    rules: &[Rule; RULES],
    levels: &mut [Level; RULES],
) -> Result<(), usize> {
    let mut k = 0;
    while k < o.lint.count() {
        let w = o.lint.get(k);
        let mut eq = 0;
        while eq < w.len() && w[eq] != b'=' {
            eq += 1;
        }
        if eq == w.len() {
            return Err(k);
        }
        let rule = match crate::rules::find(rules, &w[..eq]) {
            Some(r) => r,
            None => return Err(k),
        };
        let level = match Level::parse(&w[eq + 1..]) {
            Some(l) => l,
            None => return Err(k),
        };
        if rules[rule].check && level != Level::Error {
            return Err(k);
        }
        levels[rule] = level;
        k += 1;
    }
    Ok(())
}

fn line_of(system: &mut System, input: &mut Input, offset: u64, out: &mut [u8; LINE]) -> usize {
    let mut start = offset;
    while start > 0 {
        match input.byte(system, start - 1) {
            Ok(Some(b'\n')) => break,
            Ok(Some(_)) => start -= 1,
            _ => break,
        }
    }
    let mut n = 0;
    let mut at = start;
    while n < LINE {
        match input.byte(system, at) {
            Ok(Some(b'\n')) | Ok(None) | Err(_) => break,
            Ok(Some(b)) => out[n] = b,
        }
        n += 1;
        at += 1;
    }
    n
}

#[allow(clippy::too_many_arguments)]
fn lint(
    system: &mut System,
    o: &Options,
    rules: &[Rule; RULES],
    levels: &[Level; RULES],
    path: &[u8],
    facts: &[u8],
    passed: bool,
    codes: &Codes,
    reporter: &mut Reporter,
) -> i32 {
    let temp = o.common.temp_dir(b".");
    let mut query = match Query::new(system, temp) {
        Ok(q) => q,
        Err(p) => {
            report(system, &o.common, p.code, p.text());
            return 1;
        }
    };
    if let Err(p) = query.facts.read(system, facts) {
        query.finish(system);
        if !passed {
            return 0;
        }
        report(system, &o.common, p.code, p.text());
        return 1;
    }
    if !schemas(system, &mut query, temp) {
        query.finish(system);
        return 1;
    }
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            query.finish(system);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut source = match Input::new(system, file, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            query.finish(system);
            system.close(file);
            return 1;
        }
    };
    let mut full = false;
    let mut overrides = [Override {
        rule: 0,
        level: Level::Off,
        pre: 0,
        post: 0,
    }; OVERRIDES];
    let mut override_count = 0;
    let mut code: &'static [u8] = b"";
    let read = attributes(
        system,
        &mut query,
        temp,
        rules,
        &mut overrides,
        &mut override_count,
        &mut full,
        &mut code,
    );
    let mut hits = [Hit::new(); HITS];
    let mut hit_count = 0;
    let mut failed = !read;
    let mut r = 0;
    while r < RULES && !failed {
        let rule = &rules[r];
        let mut wanted = levels[r] != Level::Off;
        let mut j = 0;
        while j < override_count {
            if overrides[j].rule == r && overrides[j].level != Level::Off {
                wanted = true;
            }
            j += 1;
        }
        if wanted && !rule.check && !rule.rust && (passed || !rule.checked) {
            failed = !collect(
                system,
                &mut query,
                temp,
                r,
                rule,
                &mut hits,
                &mut hit_count,
                &mut full,
                &mut code,
            );
        }
        r += 1;
    }
    if !failed {
        failed = !locate(system, &mut query, temp, &mut hits, hit_count, &mut code);
    }
    query.finish(system);
    if failed {
        problem(
            system,
            &o.common,
            b"C002",
            &[b"a lint rule's query failed with ", code, b" (tables/lint)"],
        );
        source.finish();
        system.close(file);
        return 1;
    }
    let mut h = 0;
    while h < hit_count {
        let mut keep = hits[h].found;
        if keep && hits[h].test != 0 {
            let mut b = [0u8; 64];
            let n = bytes(
                system,
                &mut source,
                hits[h].part_start,
                hits[h].part_end,
                &mut b,
            );
            keep = if hits[h].test == 1 {
                shapes::old_list(&b[..n])
            } else {
                n > 0 && b[0] == b'('
            };
        }
        let mut level = levels[hits[h].rule];
        let mut inner = 0u64;
        let mut j = 0;
        while j < override_count {
            let v = overrides[j];
            if v.rule == hits[h].rule
                && v.pre <= hits[h].pre
                && hits[h].pre <= v.post
                && v.pre >= inner
            {
                inner = v.pre;
                level = v.level;
            }
            j += 1;
        }
        hits[h].level = if keep { level } else { Level::Off };
        h += 1;
    }
    let mut order = [0usize; HITS];
    h = 0;
    while h < hit_count {
        let mut j = h;
        while j > 0 && hits[order[j - 1]].start > hits[h].start {
            order[j] = order[j - 1];
            j -= 1;
        }
        order[j] = h;
        h += 1;
    }
    let mut status = 0;
    let mut cursor = Cursor::new();
    let mut line = [0u8; LINE];
    h = 0;
    while h < hit_count {
        let hit = hits[order[h]];
        h += 1;
        if hit.level == Level::Off {
            continue;
        }
        let rule = &rules[hit.rule];
        let at = cursor.to(system, &mut source, hit.start);
        let length = hit.end.saturating_sub(hit.start);
        let mut d = match Diagnostic::new(
            codes,
            hit.level.severity(),
            &rule.code,
            path,
            Span::new(0, at, length),
        ) {
            Some(d) => d,
            None => continue,
        };
        if hit.name_length > 0 {
            let mut detail = [0u8; 66];
            detail[0] = b'`';
            detail[1..1 + hit.name_length].copy_from_slice(&hit.name[..hit.name_length]);
            detail[1 + hit.name_length] = b'`';
            d.detail(&detail[..hit.name_length + 2]);
        }
        if rule.fix
            && let Some(f) = old_shape_fix(system, &mut source, &hit)
        {
            d.fix(f);
        }
        let ln = line_of(system, &mut source, hit.start, &mut line);
        reporter.report(system, &d, &line[..ln]);
        if hit.level == Level::Error {
            status = 1;
        }
    }
    source.finish();
    system.close(file);
    if full {
        problem(
            system,
            &o.common,
            b"R010",
            &[
                b"more than 512 lint findings or 64 {:lint} attributes in `",
                path,
                b"`: the rest were left out",
            ],
        );
        status = 1;
    }
    status
}

#[allow(clippy::too_many_arguments)]
fn lisp(
    system: &mut System,
    o: &Options,
    directory: &[u8],
    rules: &[Rule; RULES],
    levels: &[Level; RULES],
    k: usize,
    codes: &Codes,
    reporter: &mut Reporter,
) -> i32 {
    let input = o.inputs.get(k);
    let temp = o.common.temp_dir(b".");
    let mut number = [0u8; 20];
    let nn = decimal(k as u64, &mut number);
    let mut fb = [0u8; PATH];
    let mut cb = [0u8; PATH];
    let fl = match concat(&[temp, b"/cap-lint.", &number[..nn], b".facts"], &mut fb) {
        Some(n) => n,
        None => return 1,
    };
    let cl = match concat(&[temp, b"/cap-lint.", &number[..nn], b".checked"], &mut cb) {
        Some(n) => n,
        None => return 1,
    };
    let facts = &fb[..fl];
    let checked = &cb[..cl];
    let mut c = Commands::new();
    c.runner = b"cap-lint";
    c.add(b"cap-lisp");
    c.arg(b"check");
    c.arg(b"--temp-dir");
    c.arg(temp);
    let mut i = 0;
    while i < o.common_flags.count() {
        c.arg(o.common_flags.get(i));
        i += 1;
    }
    c.arg(b"--facts");
    c.arg(facts);
    c.arg(b"-o");
    c.arg(checked);
    c.arg(input);
    let mut status = c.run(system, directory);
    if status > 1 {
        let _ = system.remove(facts);
        let _ = system.remove(checked);
        return status;
    }
    let mut s = lint(
        system,
        o,
        rules,
        levels,
        input,
        facts,
        status == 0,
        codes,
        reporter,
    );
    let cs = crate::contracts::check_file(system, input, codes, reporter);
    if cs > s {
        s = cs;
    }
    if s > status {
        status = s;
    }
    let _ = system.remove(facts);
    let _ = system.remove(checked);
    status
}

fn locate(
    system: &mut System,
    query: &mut Query,
    temp: &[u8],
    hits: &mut [Hit; HITS],
    count: usize,
    code: &mut &'static [u8],
) -> bool {
    if count == 0 {
        return true;
    }
    let mut a = match ask(
        system,
        query,
        temp,
        b"(select [node start end] {:from span})\n(select [id pre] {:from node})\n",
        code,
    ) {
        Some(a) => a,
        None => return false,
    };
    while a.rows.next(system, &mut a.input).is_some() {
        let result = a.rows.results;
        let node = a.rows.numbers[0];
        let mut h = 0;
        while h < count {
            if result == 1 && hits[h].node == node {
                hits[h].start = a.rows.numbers[1];
                hits[h].end = a.rows.numbers[2];
                hits[h].found = true;
            }
            if result == 1 && hits[h].test != 0 && hits[h].part == node {
                hits[h].part_start = a.rows.numbers[1];
                hits[h].part_end = a.rows.numbers[2];
            }
            if result == 2 && hits[h].node == node {
                hits[h].pre = a.rows.numbers[1];
            }
            h += 1;
        }
    }
    a.close(system);
    true
}

fn old_shape_fix(system: &mut System, source: &mut Input, hit: &Hit) -> Option<Fix> {
    let mut part = [0u8; shapes::TEXT * 4];
    if hit.part_end <= hit.part_start || hit.part_end - hit.part_start > part.len() as u64 {
        return None;
    }
    let n = bytes(system, source, hit.part_start, hit.part_end, &mut part);
    let part = &part[..n];
    let mut head = [0u8; 32];
    let mut at = hit.start + 1;
    let mut b = [0u8; 1];
    while bytes(system, source, at, at + 1, &mut b) == 1
        && (b[0] == b' ' || b[0] == b'\n' || b[0] == b'\t')
    {
        at += 1;
    }
    let hn = bytes(system, source, at, at + 32, &mut head);
    let mut hl = 0;
    while hl < hn && head[hl] != b' ' && head[hl] != b'\n' && head[hl] != b'\t' && head[hl] != b')'
    {
        hl += 1;
    }
    let head = &head[..hl];
    let mut fix = Fix::new();
    if head == b"let" {
        let t = shapes::bindings(part)?;
        if !edit(
            system,
            source,
            &mut fix,
            hit.part_start,
            hit.part_end,
            t.get()?,
        ) {
            return None;
        }
        return Some(fix);
    }
    if head == b"if-some" {
        let t = shapes::bracket(part)?;
        if !edit(
            system,
            source,
            &mut fix,
            hit.part_start,
            hit.part_end,
            t.get()?,
        ) {
            return None;
        }
        return Some(fix);
    }
    let t = shapes::attributes(part)?;
    let text = t.get()?;
    let mut start = hit.part_start;
    if text.is_empty() {
        while start > hit.start
            && bytes(system, source, start - 1, start, &mut b) == 1
            && b[0] == b' '
        {
            start -= 1;
        }
    }
    if !edit(system, source, &mut fix, start, hit.part_end, text) {
        return None;
    }
    if head == b"defn" || head == b"declare" || head == b"extern" {
        let mut p = [0u8; shapes::TEXT * 4];
        let pn = bytes(system, source, hit.part_end, hit.end, &mut p);
        let mut s = 0;
        while s < pn && (p[s] == b' ' || p[s] == b'\n' || p[s] == b'\t') {
            s += 1;
        }
        if s < pn && p[s] == b'(' {
            let e = shapes::datum_end(&p[..pn], s);
            if let Some(v) = shapes::parameters(&p[s..e]) {
                let from = hit.part_end + s as u64;
                if !edit(
                    system,
                    source,
                    &mut fix,
                    from,
                    from + (e - s) as u64,
                    v.get()?,
                ) {
                    return None;
                }
            }
        }
    }
    Some(fix)
}

fn rust(
    system: &mut System,
    o: &Options,
    rule: &Rule,
    level: Level,
    path: &[u8],
    codes: &Codes,
    reporter: &mut Reporter,
) -> i32 {
    if crate::rust::in_system(path) || level == Level::Off {
        return 0;
    }
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut input = match Input::new(system, file, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return 1;
        }
    };
    let mut checker = Checker::new();
    let mut found = [
        Finding::empty(),
        Finding::empty(),
        Finding::empty(),
        Finding::empty(),
    ];
    let mut status = 0;
    let mut line = [0u8; LINE];
    while let Some(n) = checker.step(system, &mut input, &mut found) {
        let mut i = 0;
        while i < n {
            let f = &found[i];
            let at = Position {
                offset: f.offset,
                line: f.line,
                column: f.column,
            };
            if let Some(mut d) = Diagnostic::new(
                codes,
                level.severity(),
                &rule.code,
                path,
                Span::new(0, at, 1),
            ) {
                d.detail(f.message());
                let ln = line_of(system, &mut input, f.offset, &mut line);
                reporter.report(system, &d, &line[..ln]);
                if level == Level::Error {
                    status = 1;
                }
            }
            i += 1;
        }
    }
    if o.layout {
        let mut layout_found = [
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
            Finding::empty(),
        ];
        let n = crate::rust::check_layout(
            system,
            &mut input,
            path,
            rule.statements(),
            &mut layout_found,
        );
        let mut i = 0;
        while i < n {
            let f = &layout_found[i];
            let at = Position {
                offset: f.offset,
                line: f.line,
                column: f.column,
            };
            if let Some(mut d) = Diagnostic::new(
                codes,
                level.severity(),
                &rule.code,
                path,
                Span::new(0, at, 1),
            ) {
                d.detail(f.message());
                let ln = line_of(system, &mut input, f.offset, &mut line);
                reporter.report(system, &d, &line[..ln]);
                if level == Level::Error {
                    status = 1;
                }
            }
            i += 1;
        }
    }
    input.finish();
    system.close(file);
    status
}

fn schemas(system: &mut System, query: &mut Query, temp: &[u8]) -> bool {
    let file = match system.open(temp, Access::Temporary) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = system.write(file, SCHEMAS).is_ok()
        && system.seek(file, 0).is_ok()
        && query.facts.read_file(system, file).is_ok();
    system.close(file);
    ok
}
