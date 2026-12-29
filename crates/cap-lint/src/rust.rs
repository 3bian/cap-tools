// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod checker;
pub mod finding;
pub mod kind;
pub mod scanner;
pub mod token;

use cap_common::system::system::System;
use cap_common::text::words::one_of;
use cap_common::window::input::Input;

pub use crate::rust::checker::Checker;
pub use crate::rust::finding::Finding;
pub use crate::rust::kind::Kind;
pub use crate::rust::scanner::Scanner;
pub use crate::rust::token::Token;

pub const WORD: usize = 96;

static DERIVES: [&[u8]; 4] = [b"Clone", b"Copy", b"Eq", b"PartialEq"];
static FORBIDDEN_METHODS: [&[u8]; 10] = [
    b"chars",
    b"chunks",
    b"collect",
    b"enumerate",
    b"into_iter",
    b"iter",
    b"iter_mut",
    b"rev",
    b"windows",
    b"zip",
];
static FORBIDDEN_NAMES: [&[u8]; 24] = [
    b"Arc",
    b"BTreeMap",
    b"BTreeSet",
    b"BinaryHeap",
    b"Box",
    b"Cell",
    b"HashMap",
    b"HashSet",
    b"LinkedList",
    b"Mutex",
    b"Rc",
    b"RefCell",
    b"String",
    b"Vec",
    b"VecDeque",
    b"async",
    b"await",
    b"dyn",
    b"for",
    b"macro_rules",
    b"move",
    b"trait",
    b"where",
    b"yield",
];
static GENERIC_TYPES: [&[u8]; 2] = [b"Option", b"Result"];
const LOOK: usize = 1024;
static MACROS: [&[u8]; 1] = [b"include_bytes"];
const RING: usize = 2048;

pub fn check_layout(
    system: &mut System,
    input: &mut Input,
    path: &[u8],
    table: &[u8],
    out: &mut [Finding],
) -> usize {
    let checker = crate::layout::Layout::from_table(table);
    checker.check(system, input, path, out)
}

pub fn in_system(path: &[u8]) -> bool {
    let needle: &[u8] = b"cap-common/src/system/";
    if path.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= path.len() {
        if &path[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn closure_start(s: &mut Scanner, system: &mut System, input: &mut Input, i: usize) -> bool {
    let t = match s.get(system, input, i) {
        Some(t) => t,
        None => return false,
    };
    if !t.punct(b"|") || i == 0 {
        return false;
    }
    let before = match s.get(system, input, i - 1) {
        Some(b) => b,
        None => return false,
    };
    if before.punct(b"|") && !t.space_before {
        return false;
    }
    if let Some(n) = s.get(system, input, i + 1)
        && n.punct(b"=")
        && !n.space_before
    {
        return false;
    }
    let mut two_before = Token::empty();
    if i >= 2
        && let Some(b) = s.get(system, input, i - 2)
    {
        two_before = b;
    }
    let assign = before.punct(b"=")
        && !(i >= 2
            && !before.space_before
            && (two_before.punct(b"=")
                || two_before.punct(b"!")
                || two_before.punct(b"<")
                || two_before.punct(b">")));
    let arrow = before.punct(b">") && i >= 2 && two_before.punct(b"=") && !before.space_before;
    assign
        || arrow
        || before.punct(b"(")
        || before.punct(b",")
        || before.punct(b"{")
        || before.punct(b";")
        || before.ident(b"return")
}

fn ident_continue(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphanumeric() || c >= 0x80
}

fn ident_start(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphabetic() || c >= 0x80
}

fn matching_angle(
    s: &mut Scanner,
    system: &mut System,
    input: &mut Input,
    i: usize,
) -> Option<usize> {
    let mut depth = 0;
    let mut j = i;
    while j < i + LOOK {
        let t = s.get(system, input, j)?;
        if t.punct(b"<") {
            depth += 1;
        } else if t.punct(b">")
            && !(j > 0 && punct_at(s, system, input, j - 1, b"-") && !t.space_before)
        {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        } else if t.punct(b";") || t.punct(b"{") || t.punct(b"}") {
            return None;
        }
        j += 1;
    }
    None
}

fn punct_at(s: &mut Scanner, system: &mut System, input: &mut Input, k: usize, p: &[u8]) -> bool {
    match s.get(system, input, k) {
        Some(t) => t.punct(p),
        None => false,
    }
}

fn push(out: &mut [Finding], count: &mut usize, f: Finding) {
    if *count < out.len() {
        out[*count] = f;
        *count += 1;
    }
}

fn token(
    s: &mut Scanner,
    system: &mut System,
    input: &mut Input,
    i: usize,
    out: &mut [Finding],
    count: &mut usize,
) {
    let x = match s.get(system, input, i) {
        Some(x) => x,
        None => return,
    };
    let next = s.get(system, input, i + 1);
    let after = s.get(system, input, i + 2);
    if x.kind == Kind::Ident && one_of(x.text(), &FORBIDDEN_NAMES) {
        push(
            out,
            count,
            Finding::new(&x, &[b"`", x.text(), b"` is outside base Rust"]),
        );
    }
    let next_angle = match next {
        Some(t) => t.punct(b"<") && !t.space_before,
        None => false,
    };
    if x.kind == Kind::Ident && next_angle && !one_of(x.text(), &GENERIC_TYPES) {
        let lifetimes_only = match matching_angle(s, system, input, i + 1) {
            Some(end) => {
                let mut all = true;
                let mut k = i + 2;
                while k < end {
                    match s.get(system, input, k) {
                        Some(y) => {
                            if !(y.kind == Kind::Lifetime || y.punct(b",")) {
                                all = false;
                            }
                        }
                        None => all = false,
                    }
                    k += 1;
                }
                all
            }
            None => false,
        };
        if !lifetimes_only {
            push(
                out,
                count,
                Finding::new(
                    &x,
                    &[b"generic `", x.text(), b"<...>` is outside base Rust"],
                ),
            );
        }
    }
    let next_colon = match next {
        Some(t) => t.punct(b":") && !t.space_before,
        None => false,
    };
    let after_angle = match after {
        Some(t) => t.punct(b"<") && !t.space_before,
        None => false,
    };
    if x.punct(b":") && next_colon && after_angle {
        push(
            out,
            count,
            Finding::new(&x, &[b"turbofish `::<` is outside base Rust"]),
        );
    }
    if x.ident(b"impl")
        && i > 0
        && let Some(b) = s.get(system, input, i - 1)
        && (b.punct(b":") || b.punct(b">") || b.punct(b"(") || b.punct(b",") || b.punct(b"&"))
    {
        push(
            out,
            count,
            Finding::new(&x, &[b"`impl Trait` is outside base Rust"]),
        );
    }
    let next_bang = match next {
        Some(t) => t.punct(b"!") && !t.space_before,
        None => false,
    };
    let after_open = match after {
        Some(t) => t.punct(b"(") || t.punct(b"[") || t.punct(b"{"),
        None => false,
    };
    if x.kind == Kind::Ident && next_bang && after_open && !one_of(x.text(), &MACROS) {
        push(
            out,
            count,
            Finding::new(&x, &[b"macro `", x.text(), b"!` is outside base Rust"]),
        );
    }
    let next_bracket = match next {
        Some(t) => t.punct(b"["),
        None => false,
    };
    let after_derive = match after {
        Some(t) => t.ident(b"derive"),
        None => false,
    };
    if x.punct(b"#") && next_bracket && after_derive {
        let mut j = i + 4;
        while let Some(t) = s.get(system, input, j) {
            if t.punct(b")") {
                break;
            }
            if t.kind == Kind::Ident && !one_of(t.text(), &DERIVES) && *count < out.len() {
                out[*count] = Finding::new(&t, &[b"derive `", t.text(), b"` is outside base Rust"]);
                *count += 1;
            }
            j += 1;
            if j > i + LOOK {
                break;
            }
        }
    }
    let method = match next {
        Some(t) => t.kind == Kind::Ident && one_of(t.text(), &FORBIDDEN_METHODS),
        None => false,
    };
    let after_paren = match after {
        Some(t) => t.punct(b"("),
        None => false,
    };
    if x.punct(b".")
        && method
        && after_paren
        && *count < out.len()
        && let Some(m) = next
    {
        out[*count] = Finding::new(
            &x,
            &[b"iterator method `.", m.text(), b"()` is outside base Rust"],
        );
        *count += 1;
    }
    if closure_start(s, system, input, i) && *count < out.len() {
        out[*count] = Finding::new(&x, &[b"closure is outside base Rust"]);
        *count += 1;
    }
}

fn white(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == 0x0b || c == 0x0c
}

fn width(c: u8) -> u64 {
    if c >= 0xf0 {
        4
    } else if c >= 0xe0 {
        3
    } else if c >= 0xc0 {
        2
    } else {
        1
    }
}
