// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use cap_common::window::output::Output;

use cap_query::problem::{Problem, window};

use crate::data::Data;
use cap_common::text::number::decimal;

const PATH: usize = 1024;
const ARGUMENTS: usize = 256;
const ARGUMENT_BYTES: usize = 64 * 1024;
const RENAMES: usize = 4096;
const EXPLAINED: usize = 512;
const TEXT: usize = 4096;

pub const EXPLANATIONS: &[u8] = b"tables/acid/explained.lisp";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Lisp,
    Assembly,
}

struct Renames {
    left: [u64; RENAMES],
    right: [u64; RENAMES],
    count: usize,
}

impl Renames {
    fn new() -> Renames {
        Renames {
            left: [0; RENAMES],
            right: [0; RENAMES],
            count: 0,
        }
    }

    fn clear(&mut self) {
        self.count = 0;
    }

    fn pair(&mut self, a: u64, b: u64) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.left[i] == a || self.right[i] == b {
                return self.left[i] == a && self.right[i] == b;
            }
            i += 1;
        }
        if self.count == RENAMES {
            return false;
        }
        self.left[self.count] = a;
        self.right[self.count] = b;
        self.count += 1;
        true
    }
}

fn hash(text: &[u8]) -> u64 {
    let mut h = Hash::new();
    h.add(text);
    h.finish()
}

fn strip_ns(text: &[u8]) -> &[u8] {
    if text.len() > 2 && text[0] == b'c' && text[1] == b'/' {
        &text[2..]
    } else if text.len() > 4
        && text[0] == b'c'
        && text[1] == b'x'
        && text[2] == b'x'
        && text[3] == b'/'
    {
        &text[4..]
    } else {
        text
    }
}

fn is_mangled(text: &[u8]) -> bool {
    text.len() > 2 && text[0] == b'_' && text[1] == b'Z'
}

fn renamable(mode: Mode, head: bool, text: &[u8]) -> bool {
    match mode {
        Mode::Assembly => text.len() > 2 && text[0] == b'.' && text[1] == b'L',
        Mode::Lisp => {
            if head || text.is_empty() || text[0] == b':' {
                return false;
            }
            let s = strip_ns(text);
            if s.is_empty() {
                return false;
            }
            let mut i = 0;
            while i < s.len() {
                if s[i] == b'/' || s[i] == b'.' {
                    return false;
                }
                i += 1;
            }
            true
        }
    }
}

fn is_loc_form(system: &mut System, data: &mut Data, idx: u32) -> Result<bool, Problem> {
    let n = data.get(system, idx)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(false);
    }
    let h = data.get(system, n.first)?;
    if h.kind != Kind::Symbol {
        return Ok(false);
    }
    let mut tb = [0u8; 32];
    if h.text_length as usize > tb.len() {
        return Ok(false);
    }
    let l = match data.nodes.text(system, &h, &mut tb) {
        Ok(n) => n,
        Err(e) => return Err(Problem::lisp(e)),
    };
    Ok(&tb[..l] == b"loc")
}

fn unwrap_return(system: &mut System, data: &mut Data, idx: u32) -> Result<Option<u32>, Problem> {
    let n = data.get(system, idx)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(None);
    }
    let h = data.get(system, n.first)?;
    if h.kind != Kind::Symbol || h.next == NO_NODE {
        return Ok(None);
    }
    let mut tb = [0u8; 32];
    if h.text_length as usize > tb.len() {
        return Ok(None);
    }
    let l = match data.nodes.text(system, &h, &mut tb) {
        Ok(n) => n,
        Err(e) => return Err(Problem::lisp(e)),
    };
    if &tb[..l] != b"return" {
        return Ok(None);
    }
    let arg = data.get(system, h.next)?;
    if arg.next != NO_NODE {
        return Ok(None);
    }
    Ok(Some(h.next))
}

fn is_cpp_name_map(system: &mut System, data: &mut Data, idx: u32) -> Result<bool, Problem> {
    let n = data.get(system, idx)?;
    if n.kind != Kind::List || n.bracket != Bracket::Curly || n.first == NO_NODE {
        return Ok(false);
    }
    let k = data.get(system, n.first)?;
    if k.kind != Kind::Symbol || k.next == NO_NODE {
        return Ok(false);
    }
    let mut tb = [0u8; 32];
    if k.text_length as usize > tb.len() {
        return Ok(false);
    }
    let l = match data.nodes.text(system, &k, &mut tb) {
        Ok(n) => n,
        Err(e) => return Err(Problem::lisp(e)),
    };
    if &tb[..l] != b":cpp/name" {
        return Ok(false);
    }
    let v = data.get(system, k.next)?;
    Ok(v.next == NO_NODE)
}

fn skip_locs(
    system: &mut System,
    data: &mut Data,
    mut idx: u32,
    mode: Mode,
) -> Result<u32, Problem> {
    if mode != Mode::Lisp {
        return Ok(idx);
    }
    while idx != NO_NODE && is_loc_form(system, data, idx)? {
        idx = data.get(system, idx)?.next;
    }
    Ok(idx)
}

fn skip_top_level(system: &mut System, data: &mut Data, mode: Mode) -> Result<bool, Problem> {
    let mut head = [0u8; 32];
    let hn = data.head(system, 0, &mut head)?;
    let h = &head[..hn];
    match mode {
        Mode::Assembly => Ok(h == b".loc" || h == b".file"),
        Mode::Lisp => {
            if h == b"ns" || h == b"loc" || h == b"declare" {
                return Ok(true);
            }
            if h == b"deftype"
                && let Some(c1) = data.child(system, 0, 1)?
            {
                let mut tb = [0u8; 64];
                if let Some(l) = data.text(system, &c1, &mut tb)? {
                    let n = &tb[..l];
                    if n == b"long-long"
                        || n == b"unsigned-long-long"
                        || n == b"char"
                        || n == b"wchar_t"
                        || n == b"char8_t"
                        || n == b"char16_t"
                        || n == b"char32_t"
                    {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }
    }
}

fn next_kept(system: &mut System, data: &mut Data, mode: Mode) -> Result<bool, Problem> {
    while data.next(system)? {
        if !skip_top_level(system, data, mode)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn text_of(
    system: &mut System,
    data: &mut Data,
    node: &cap_common::lisp::node::Node,
    out: &mut [u8; TEXT],
) -> Result<Option<usize>, Problem> {
    if node.text_length as usize > TEXT {
        return Ok(None);
    }
    match data.nodes.text(system, node, out) {
        Ok(n) => Ok(Some(n)),
        Err(e) => Err(Problem::lisp(e)),
    }
}

#[allow(clippy::too_many_arguments)]
fn same(
    system: &mut System,
    a: &mut Data,
    ai: u32,
    b: &mut Data,
    bi: u32,
    renames: &mut Renames,
    mode: Mode,
    head: bool,
) -> Result<bool, Problem> {
    let na = a.get(system, ai)?;
    let nb = b.get(system, bi)?;
    if mode == Mode::Lisp && (na.kind != nb.kind || na.bracket != nb.bracket) {
        if let Some(inner) = unwrap_return(system, b, bi)? {
            return same(system, a, ai, b, inner, renames, mode, head);
        }
        if let Some(inner) = unwrap_return(system, a, ai)? {
            return same(system, a, inner, b, bi, renames, mode, head);
        }
        return Ok(false);
    }
    if na.kind != nb.kind || na.quote != nb.quote || na.bracket != nb.bracket {
        return Ok(false);
    }
    match na.kind {
        Kind::List => {
            if mode == Mode::Lisp {
                if let Some(inner_b) = unwrap_return(system, b, bi)?
                    && unwrap_return(system, a, ai)?.is_none()
                {
                    return same(system, a, ai, b, inner_b, renames, mode, head);
                }
                if let Some(inner_a) = unwrap_return(system, a, ai)?
                    && unwrap_return(system, b, bi)?.is_none()
                {
                    return same(system, a, inner_a, b, bi, renames, mode, head);
                }
            }
            let mut x = skip_locs(system, a, na.first, mode)?;
            let mut y = skip_locs(system, b, nb.first, mode)?;
            let mut first = true;
            let mut is_defn = false;
            let mut pos = 0usize;
            while x != NO_NODE && y != NO_NODE {
                if first && mode == Mode::Lisp {
                    let hx = a.get(system, x)?;
                    let mut tb = [0u8; 32];
                    if hx.kind == Kind::Symbol
                        && hx.text_length as usize <= tb.len()
                        && let Ok(l) = a.nodes.text(system, &hx, &mut tb)
                        && &tb[..l] == b"defn"
                    {
                        is_defn = true;
                    }
                }
                if is_defn && pos == 2 {
                    if is_cpp_name_map(system, b, y)? && !is_cpp_name_map(system, a, x)? {
                        let ny = b.get(system, y)?.next;
                        y = skip_locs(system, b, ny, mode)?;
                        continue;
                    }
                    if is_cpp_name_map(system, a, x)? && !is_cpp_name_map(system, b, y)? {
                        let nx = a.get(system, x)?.next;
                        x = skip_locs(system, a, nx, mode)?;
                        continue;
                    }
                }
                if !same(system, a, x, b, y, renames, mode, first)? {
                    return Ok(false);
                }
                first = false;
                pos += 1;
                let nx = a.get(system, x)?.next;
                let ny = b.get(system, y)?.next;
                x = skip_locs(system, a, nx, mode)?;
                y = skip_locs(system, b, ny, mode)?;
            }
            Ok(x == NO_NODE && y == NO_NODE)
        }
        Kind::Symbol | Kind::Text | Kind::Decimal | Kind::Bytes => {
            let mut ta = [0u8; TEXT];
            let mut tb = [0u8; TEXT];
            let la = match text_of(system, a, &na, &mut ta)? {
                Some(n) => n,
                None => return Ok(false),
            };
            let lb = match text_of(system, b, &nb, &mut tb)? {
                Some(n) => n,
                None => return Ok(false),
            };
            if ta[..la] == tb[..lb] {
                return Ok(true);
            }
            if na.kind == Kind::Symbol {
                let sa = if mode == Mode::Lisp {
                    strip_ns(&ta[..la])
                } else {
                    &ta[..la]
                };
                let sb = if mode == Mode::Lisp {
                    strip_ns(&tb[..lb])
                } else {
                    &tb[..lb]
                };
                if sa == sb {
                    return Ok(true);
                }
                if mode == Mode::Assembly && !head && (is_mangled(sb) || is_mangled(sa)) {
                    return Ok(renames.pair(hash(sa), hash(sb)));
                }
                if renamable(mode, head, &ta[..la]) && renamable(mode, head, &tb[..lb]) {
                    return Ok(renames.pair(hash(sa), hash(sb)));
                }
            }
            Ok(false)
        }
        _ => Ok(na.value == nb.value && na.negative == nb.negative),
    }
}

fn files_equal(
    system: &mut System,
    left: &[u8],
    right: &[u8],
    directory: &[u8],
    mode: Mode,
    renames: &mut Renames,
) -> Result<bool, Problem> {
    let mut a = match Data::open(system, left, directory) {
        Ok(d) => d,
        Err(_) => return Ok(false),
    };
    let mut b = match Data::open(system, right, directory) {
        Ok(d) => d,
        Err(_) => {
            a.close(system);
            return Ok(false);
        }
    };
    let mut equal = true;
    renames.clear();
    loop {
        let ma = next_kept(system, &mut a, mode);
        let mb = next_kept(system, &mut b, mode);
        let (ma, mb) = match (ma, mb) {
            (Ok(x), Ok(y)) => (x, y),
            _ => {
                equal = false;
                break;
            }
        };
        if ma != mb {
            equal = false;
            break;
        }
        if !ma {
            break;
        }
        if mode == Mode::Lisp {
            renames.clear();
        }
        match same(system, &mut a, 0, &mut b, 0, renames, mode, false) {
            Ok(true) => {}
            _ => {
                equal = false;
                break;
            }
        }
    }
    a.close(system);
    b.close(system);
    Ok(equal)
}

struct Path {
    bytes: [u8; PATH],
    length: usize,
}

impl Path {
    fn new() -> Path {
        Path {
            bytes: [0; PATH],
            length: 0,
        }
    }

    fn of(parts: &[&[u8]]) -> Result<Path, Problem> {
        let mut p = Path::new();
        let mut i = 0;
        while i < parts.len() {
            let s = parts[i];
            if p.length + s.len() > PATH {
                return Err(Problem::new(b"Q001", &[b"path too long"]));
            }
            p.bytes[p.length..p.length + s.len()].copy_from_slice(s);
            p.length += s.len();
            i += 1;
        }
        Ok(p)
    }

    fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

struct Arguments {
    bytes: [u8; ARGUMENT_BYTES],
    used: usize,
    starts: [usize; ARGUMENTS],
    ends: [usize; ARGUMENTS],
    count: usize,
}

impl Arguments {
    fn new() -> Arguments {
        Arguments {
            bytes: [0; ARGUMENT_BYTES],
            used: 0,
            starts: [0; ARGUMENTS],
            ends: [0; ARGUMENTS],
            count: 0,
        }
    }

    fn push(&mut self, text: &[u8]) -> Result<(), Problem> {
        if self.count == ARGUMENTS || self.used + text.len() > ARGUMENT_BYTES {
            return Err(Problem::new(b"Q001", &[b"too many manifest arguments"]));
        }
        self.bytes[self.used..self.used + text.len()].copy_from_slice(text);
        self.starts[self.count] = self.used;
        self.used += text.len();
        self.ends[self.count] = self.used;
        self.count += 1;
        Ok(())
    }

    fn get(&self, i: usize) -> &[u8] {
        &self.bytes[self.starts[i]..self.ends[i]]
    }

    fn read(system: &mut System, data: &mut Data, index: u32) -> Result<Arguments, Problem> {
        let mut a = Arguments::new();
        let node = data.get(system, index)?;
        if node.kind != Kind::List {
            return Err(Problem::new(
                b"Q001",
                &[b"a manifest entry needs two vectors"],
            ));
        }
        let mut at = node.first;
        while at != NO_NODE {
            let c = data.get(system, at)?;
            let mut t = [0u8; PATH];
            match data.text(system, &c, &mut t)? {
                Some(n) if c.kind == Kind::Text => a.push(&t[..n])?,
                _ => {
                    return Err(Problem::new(
                        b"Q001",
                        &[b"a manifest vector holds strings only"],
                    ));
                }
            }
            at = c.next;
        }
        Ok(a)
    }
}

fn run(
    system: &mut System,
    bin: &[u8],
    tool: &[u8],
    fixed: &[&[u8]],
    more: &Arguments,
    tail: &[&[u8]],
) -> Result<bool, Problem> {
    let program = Path::of(&[bin, b"/", tool])?;
    let mut list: [&[u8]; ARGUMENTS + 16] = [b""; ARGUMENTS + 16];
    let mut n = 0;
    let mut i = 0;
    while i < fixed.len() && n < list.len() {
        list[n] = fixed[i];
        n += 1;
        i += 1;
    }
    i = 0;
    while i < more.count && n < list.len() {
        list[n] = more.get(i);
        n += 1;
        i += 1;
    }
    i = 0;
    while i < tail.len() && n < list.len() {
        list[n] = tail[i];
        n += 1;
        i += 1;
    }
    match system.spawn(program.get(), &list[..n]) {
        Ok(0) => Ok(true),
        _ => Ok(false),
    }
}

struct Explained {
    modules: [u64; EXPLAINED],
    builds: [u8; EXPLAINED],
    used: [bool; EXPLAINED],
    count: usize,
}

impl Explained {
    fn read(system: &mut System, path: &[u8], directory: &[u8]) -> Result<Explained, Problem> {
        let mut e = Explained {
            modules: [0; EXPLAINED],
            builds: [0; EXPLAINED],
            used: [false; EXPLAINED],
            count: 0,
        };
        let mut data = match Data::open(system, path, directory) {
            Ok(d) => d,
            Err(_) => return Ok(e),
        };
        let result = e.forms(system, &mut data);
        data.close(system);
        result?;
        Ok(e)
    }

    fn forms(&mut self, system: &mut System, data: &mut Data) -> Result<(), Problem> {
        while data.next(system)? {
            let mut head = [0u8; 32];
            let hn = data.head(system, 0, &mut head)?;
            let module = data.child(system, 0, 1)?;
            let build = data.child(system, 0, 2)?;
            let why = data.child(system, 0, 3)?;
            let (module, build) = match (module, build, why) {
                (Some(m), Some(b), Some(w))
                    if &head[..hn] == b"explain" && w.kind == Kind::Text =>
                {
                    (m, b)
                }
                _ => {
                    return Err(Problem::new(
                        b"Q001",
                        &[b"expected (explain MODULE b|c \"why\") in the explanation list"],
                    ));
                }
            };
            let mut m = [0u8; PATH];
            let mut b = [0u8; 8];
            let mn = data.text(system, &module, &mut m)?;
            let bn = data.text(system, &build, &mut b)?;
            let (mn, bn) = match (mn, bn) {
                (Some(x), Some(y)) => (x, y),
                _ => return Err(Problem::new(b"Q001", &[b"a bad explanation entry"])),
            };
            if self.count == EXPLAINED || bn != 1 || (b[0] != b'b' && b[0] != b'c') {
                return Err(Problem::new(b"Q001", &[b"a bad explanation entry"]));
            }
            self.modules[self.count] = hash(&m[..mn]);
            self.builds[self.count] = b[0];
            self.count += 1;
        }
        Ok(())
    }

    fn explains(&mut self, module: &[u8], build: u8) -> bool {
        let h = hash(module);
        let mut i = 0;
        while i < self.count {
            if self.modules[i] == h && self.builds[i] == build {
                self.used[i] = true;
                return true;
            }
            i += 1;
        }
        false
    }

    fn stale(&self) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < self.count {
            if !self.used[i] {
                n += 1;
            }
            i += 1;
        }
        n
    }
}

struct Tally {
    modules: usize,
    failed_steps: usize,
    round_trip: usize,
    assembly: usize,
    explained: usize,
}

fn line(system: &mut System, out: &mut Output, parts: &[&[u8]]) -> Result<(), Problem> {
    let mut i = 0;
    while i < parts.len() {
        if let Err(e) = out.write(system, parts[i]) {
            return Err(window(e));
        }
        i += 1;
    }
    match out.write(system, b"\n") {
        Ok(_) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn bin_directory(system: &mut System) -> Result<Path, Problem> {
    let mut b = [0u8; PATH];
    let n = match system.program(&mut b) {
        Some(n) => n,
        None => return Err(Problem::new(b"Q001", &[b"cannot find this program's path"])),
    };
    let mut end = 0;
    let mut i = 0;
    while i < n {
        if b[i] == b'/' {
            end = i;
        }
        i += 1;
    }
    if end == 0 {
        return Path::of(&[b"."]);
    }
    Path::of(&[&b[..end]])
}

fn make_directories(system: &mut System, out: &[u8]) -> Result<(), Problem> {
    let subs: [&[u8]; 8] = [b"L", b"c", b"Lc", b"cpp", b"Lcpp", b"A", b"B", b"C"];
    let mut i = 0;
    while i < subs.len() {
        let d = Path::of(&[out, b"/", subs[i]])?;
        let _ = system.spawn(b"mkdir", &[b"-p", d.get()]);
        i += 1;
    }
    Ok(())
}

fn target_only(args: &Arguments) -> Result<Arguments, Problem> {
    let mut out = Arguments::new();
    let mut i = 0;
    while i < args.count {
        if args.get(i) == b"--target" && i + 1 < args.count {
            out.push(b"--target")?;
            out.push(args.get(i + 1))?;
            i += 2;
            continue;
        }
        i += 1;
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn assemble(
    system: &mut System,
    bin: &[u8],
    input: &[u8],
    output: &[u8],
    lisp: &Arguments,
    release: bool,
) -> Result<bool, Problem> {
    let target = target_only(lisp)?;
    let mut source = Path::of(&[input])?;
    if release {
        let optimised = Path::of(&[output, b".opt"])?;
        if !run(
            system,
            bin,
            b"cap-opt",
            &[input, b"-o", optimised.get()],
            &target,
            &[],
        )? {
            return Ok(false);
        }
        source = optimised;
    }
    let raw = if release {
        Path::of(&[output, b".raw"])?
    } else {
        Path::of(&[output])?
    };
    if !run(
        system,
        bin,
        b"cap-lisp",
        &[source.get(), b"-o", raw.get()],
        lisp,
        &[],
    )? {
        return Ok(false);
    }
    if release {
        return run(
            system,
            bin,
            b"cap-opt",
            &[raw.get(), b"-o", output],
            &target,
            &[],
        );
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn entry(
    system: &mut System,
    bin: &[u8],
    out: &[u8],
    directory: &[u8],
    name: &[u8],
    rustc: &Arguments,
    lisp: &Arguments,
    release: bool,
    explained: &mut Explained,
    renames: &mut Renames,
    report: &mut Output,
    tally: &mut Tally,
) -> Result<(), Problem> {
    let l = Path::of(&[out, b"/L/", name, b".lisp"])?;
    let c = Path::of(&[out, b"/c/", name, b".c"])?;
    let lc = Path::of(&[out, b"/Lc/", name, b".lisp"])?;
    let cpp = Path::of(&[out, b"/cpp/", name, b".cc"])?;
    let lcpp = Path::of(&[out, b"/Lcpp/", name, b".lisp"])?;
    let a = Path::of(&[out, b"/A/", name, b".s.lisp"])?;
    let b = Path::of(&[out, b"/B/", name, b".s.lisp"])?;
    let cc = Path::of(&[out, b"/C/", name, b".s.lisp"])?;
    tally.modules += 1;
    let target = target_only(lisp)?;
    if !run(
        system,
        bin,
        b"cap-lang-rustc",
        &[],
        rustc,
        &[b"-o", l.get()],
    )? {
        tally.failed_steps += 1;
        return line(system, report, &[b"acid: step 1 failed: ", name]);
    }
    let through_c = run(
        system,
        bin,
        b"cap-lang-cc",
        &[b"export", l.get(), b"-o", c.get()],
        &target,
        &[],
    )? && run(
        system,
        bin,
        b"cap-lang-cc",
        &[b"import", c.get(), b"-o", lc.get()],
        &target,
        &[],
    )?;
    let through_cpp = run(
        system,
        bin,
        b"cap-lang-cc",
        &[b"export", l.get(), b"--language", b"c++", b"-o", cpp.get()],
        &target,
        &[],
    )? && run(
        system,
        bin,
        b"cap-lang-cc",
        &[
            b"import",
            cpp.get(),
            b"--language",
            b"c++",
            b"-o",
            lcpp.get(),
        ],
        &target,
        &[],
    )?;
    if !through_c || !through_cpp {
        tally.failed_steps += 1;
        line(system, report, &[b"acid: step 3 or 4 failed: ", name])?;
    }
    if through_c && !files_equal(system, l.get(), lc.get(), directory, Mode::Lisp, renames)? {
        tally.round_trip += 1;
        line(
            system,
            report,
            &[b"acid: condition 1: Lc differs from L: ", name],
        )?;
    }
    if through_cpp && !files_equal(system, l.get(), lcpp.get(), directory, Mode::Lisp, renames)? {
        tally.round_trip += 1;
        line(
            system,
            report,
            &[b"acid: condition 1: Lc++ differs from L: ", name],
        )?;
    }
    if !assemble(system, bin, l.get(), a.get(), lisp, release)? {
        tally.failed_steps += 1;
        return line(system, report, &[b"acid: emit failed for A: ", name]);
    }
    let pairs: [(bool, &[u8], &[u8], u8); 2] = [
        (through_c, lc.get(), b.get(), b'b'),
        (through_cpp, lcpp.get(), cc.get(), b'c'),
    ];
    let mut k = 0;
    while k < pairs.len() {
        let (ok, source, target, build) = pairs[k];
        k += 1;
        if !ok {
            continue;
        }
        if !assemble(system, bin, source, target, lisp, release)? {
            tally.failed_steps += 1;
            line(
                system,
                report,
                &[
                    b"acid: emit failed for ",
                    if build == b'b' { b"B: " } else { b"C: " },
                    name,
                ],
            )?;
            continue;
        }
        if files_equal(system, a.get(), target, directory, Mode::Assembly, renames)? {
            continue;
        }
        if explained.explains(name, build) {
            tally.explained += 1;
        } else {
            tally.assembly += 1;
            line(
                system,
                report,
                &[
                    b"acid: condition 2: unexplained assembly difference, A and ",
                    if build == b'b' { b"B: " } else { b"C: " },
                    name,
                ],
            )?;
        }
    }
    Ok(())
}

pub fn acid(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    manifest: &[u8],
    out: &[u8],
    release: bool,
    report: &mut Output,
) -> Result<u8, Problem> {
    let bin = bin_directory(system)?;
    make_directories(system, out)?;
    let list = Path::of(&[root, b"/", EXPLANATIONS])?;
    let mut explained = Explained::read(system, list.get(), directory)?;
    let mut renames = Renames::new();
    let mut tally = Tally {
        modules: 0,
        failed_steps: 0,
        round_trip: 0,
        assembly: 0,
        explained: 0,
    };
    let mut data = Data::open(system, manifest, directory)?;
    let result = entries(
        system,
        &mut data,
        bin.get(),
        out,
        directory,
        release,
        &mut explained,
        &mut renames,
        report,
        &mut tally,
    );
    data.close(system);
    result?;
    let stale = explained.stale();
    let mut n = [0u8; 24];
    let k = decimal(tally.modules as u64, &mut n);
    line(
        system,
        report,
        &[
            b"acid: modules: ",
            &n[..k],
            if release { b" (--release)" } else { b"" },
        ],
    )?;
    let k = decimal(tally.failed_steps as u64, &mut n);
    line(system, report, &[b"acid: failed steps: ", &n[..k]])?;
    let k = decimal(tally.round_trip as u64, &mut n);
    line(
        system,
        report,
        &[
            b"acid: condition 1 (Lc equals L after renaming): ",
            if tally.round_trip == 0 && tally.failed_steps == 0 {
                b"pass"
            } else {
                b"FAIL, differing: "
            },
            if tally.round_trip == 0 && tally.failed_steps == 0 {
                b""
            } else {
                &n[..k]
            },
        ],
    )?;
    let k = decimal(tally.explained as u64, &mut n);
    line(
        system,
        report,
        &[
            b"acid: condition 2 (assembly of A, B and C): ",
            if tally.assembly == 0 && stale == 0 && tally.failed_steps == 0 {
                b"pass"
            } else {
                b"FAIL"
            },
            b", explained differences: ",
            &n[..k],
        ],
    )?;
    if stale > 0 {
        let k = decimal(stale as u64, &mut n);
        line(
            system,
            report,
            &[b"acid: stale entries in the explanation list: ", &n[..k]],
        )?;
    }
    line(system, report, &[b"acid: condition 3 (A, B and C give byte-identical outputs): skipped, needs execution (task 19.3)"])?;
    line(
        system,
        report,
        &[b"acid: condition 4 (B rebuilds B): skipped, needs execution (task 19.3)"],
    )?;
    line(system, report, &[b"acid: condition 5 (equal to a stock-rustc build): skipped, needs execution (task 19.3)"])?;
    let pass =
        tally.failed_steps == 0 && tally.round_trip == 0 && tally.assembly == 0 && stale == 0;
    Ok(if pass { 0 } else { 1 })
}

#[allow(clippy::too_many_arguments)]
fn entries(
    system: &mut System,
    data: &mut Data,
    bin: &[u8],
    out: &[u8],
    directory: &[u8],
    release: bool,
    explained: &mut Explained,
    renames: &mut Renames,
    report: &mut Output,
    tally: &mut Tally,
) -> Result<(), Problem> {
    while data.next(system)? {
        let mut head = [0u8; 32];
        let hn = data.head(system, 0, &mut head)?;
        let name = data.child(system, 0, 1)?;
        let rv = data.child(system, 0, 2)?;
        let lv = data.child(system, 0, 3)?;
        let (name, rv, lv) = match (name, rv, lv) {
            (Some(n), Some(r), Some(l)) if &head[..hn] == b"import" => (n, r, l),
            _ => {
                return Err(Problem::new(
                    b"Q001",
                    &[b"expected (import NAME [RUSTC-ARGS] [LISP-ARGS]) in the manifest"],
                ));
            }
        };
        let mut nb = [0u8; PATH];
        let nn = match data.text(system, &name, &mut nb)? {
            Some(n) => n,
            None => return Err(Problem::new(b"Q001", &[b"a manifest entry's NAME"])),
        };
        let _ = (rv, lv);
        let rustc_node = child_index(system, data, 2)?;
        let rustc = Arguments::read(system, data, rustc_node)?;
        let lisp_node = child_index(system, data, 3)?;
        let lisp = Arguments::read(system, data, lisp_node)?;
        entry(
            system,
            bin,
            out,
            directory,
            &nb[..nn],
            &rustc,
            &lisp,
            release,
            explained,
            renames,
            report,
            tally,
        )?;
    }
    Ok(())
}

fn child_index(system: &mut System, data: &mut Data, n: u32) -> Result<u32, Problem> {
    let mut at = data.get(system, 0)?.first;
    let mut i = 0;
    while at != NO_NODE {
        if i == n {
            return Ok(at);
        }
        at = data.get(system, at)?.next;
        i += 1;
    }
    Err(Problem::new(b"Q001", &[b"a manifest entry is too short"]))
}
