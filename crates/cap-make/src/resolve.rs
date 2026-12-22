// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::evaluate::Evaluator;
use crate::load;
use crate::merge::{merge, set_body, without};
use crate::problem::Problems;
use crate::schema::{Schema, TABLE, suggestion};
use crate::value::{NONE, Origin, PATH, Shape, Stop, Store};
use cap_common::system::system::System;
use cap_common::text::path::{dirname, join};

const DEPTH: usize = 16;
pub const OVERLAYS: usize = 16;

pub struct Choice<'a> {
    pub project: &'a [u8],
    pub overlays: &'a [&'a [u8]],
    pub board: &'a [u8],
    pub sdk: &'a [u8],
    pub firmware: &'a [u8],
    pub mode: &'a [u8],
    pub temp: &'a [u8],
}

pub struct Resolved {
    pub forms: u32,
    pub project: u32,
    pub board: u32,
    pub firmware: u32,
    pub release: bool,
}

impl Resolved {
    pub fn name(store: &Store, form: u32) -> &[u8] {
        store.text(store.child(form, 1))
    }

    pub fn body(store: &Store, form: u32) -> u32 {
        store.child(form, 2)
    }

    pub fn find(store: &Store, forms: u32, head: &[u8], name: &[u8]) -> u32 {
        let mut f = store.first(forms);
        while f != NONE {
            if store.head(f) == head && store.is(store.child(f, 1), name) {
                return f;
            }
            f = store.next(f);
        }
        NONE
    }
}

pub fn workspace(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    temp: &[u8],
    path: &[u8],
    out: &mut [[u8; PATH]; 64],
    lengths: &mut [usize; 64],
) -> Result<Option<usize>, Stop> {
    let table = store.sequence(Shape::List, Origin::NOWHERE)?;
    load::builtin(
        system,
        store,
        problems,
        temp,
        b"tables/make/forms.lisp",
        TABLE,
        table,
    )?;
    let schema = Schema { forms: table };
    let forms = store.sequence(Shape::List, Origin::NOWHERE)?;
    load::file(system, store, problems, temp, path, 0, forms)?;
    let first = store.first(forms);
    if first == NONE || store.head(first) != b"workspace" {
        return Ok(None);
    }
    if store.next(first) != NONE {
        problems.item(
            system,
            store,
            store.next(first),
            b"B002",
            b"a workspace file holds only one workspace form",
        );
        return Err(Stop::Content);
    }
    if !schema.check_form_with(system, store, problems, first, true, true) {
        return Err(Stop::Content);
    }
    let body = Resolved::body(store, first);
    let projects = store.lookup(body, b":projects");
    let mut n = 0usize;
    let mut e = if projects == NONE {
        NONE
    } else {
        store.first(projects)
    };
    while e != NONE {
        if n >= 64 {
            return Err(Stop::Full);
        }
        lengths[n] = relative(store, e, store.text(e), &mut out[n]);
        n += 1;
        e = store.next(e);
    }
    Ok(Some(n))
}

pub fn resolve(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    choice: &Choice,
) -> Result<Resolved, Stop> {
    let table = store.sequence(Shape::List, Origin::NOWHERE)?;
    load::builtin(
        system,
        store,
        problems,
        choice.temp,
        b"tables/make/forms.lisp",
        TABLE,
        table,
    )?;
    let schema = Schema { forms: table };

    let forms = store.sequence(Shape::List, Origin::NOWHERE)?;
    if !choice.sdk.is_empty() {
        store.set_sdk(choice.sdk);
    }
    let mut stack = [0u16; DEPTH];
    read_with_includes(
        system,
        store,
        problems,
        choice.temp,
        choice.project,
        0,
        forms,
        &mut stack,
        0,
    )?;
    duplicates(system, store, problems, forms)?;

    let board_overlays = store.sequence(Shape::List, Origin::NOWHERE)?;
    let mut o = 0;
    while o < choice.overlays.len() {
        overlay(system, store, problems, choice, forms, board_overlays, o)?;
        o += 1;
    }

    let project = only(system, store, problems, forms, b"project", b"")?;
    let firmware = only(system, store, problems, forms, b"firmware", choice.firmware)?;

    let mut sdk_form = NONE;
    let mut sf = store.first(forms);
    while sf != NONE {
        if store.head(sf) == b"sdk" {
            sdk_form = sf;
        }
        sf = store.next(sf);
    }
    if choice.sdk.is_empty() {
        let proj_sdk = store.lookup(Resolved::body(store, project), b":sdk");
        if proj_sdk != NONE && store.shape(proj_sdk) == Shape::Text {
            let mut p = [0u8; PATH];
            let n = relative(store, proj_sdk, store.text(proj_sdk), &mut p);
            store.set_sdk(&p[..n]);
        } else if sdk_form != NONE {
            let sdk_path = store.lookup(Resolved::body(store, sdk_form), b":path");
            if sdk_path != NONE && store.shape(sdk_path) == Shape::Text {
                let mut p = [0u8; PATH];
                let n = relative(store, sdk_path, store.text(sdk_path), &mut p);
                store.set_sdk(&p[..n]);
            }
        }
    }

    let mut non_firmware = false;
    let out_node = {
        let f = store.lookup(Resolved::body(store, firmware), b":output");
        if f != NONE {
            f
        } else {
            let p = store.lookup(Resolved::body(store, project), b":output");
            if p != NONE {
                p
            } else if sdk_form != NONE {
                store.lookup(Resolved::body(store, sdk_form), b":output")
            } else {
                NONE
            }
        }
    };
    if out_node != NONE
        && store.shape(out_node) == Shape::Keyword
        && !store.is(out_node, b":firmware")
    {
        non_firmware = true;
    }

    let mut board_name = [0u8; PATH];
    let mut bn = 0;
    let sdk_board = if sdk_form != NONE {
        store.lookup(Resolved::body(store, sdk_form), b":board")
    } else {
        NONE
    };
    let named = if !choice.board.is_empty() {
        let o = Origin::NOWHERE;
        store.word(
            if load::is_lisp(choice.board) {
                Shape::Text
            } else {
                Shape::Symbol
            },
            choice.board,
            o,
        )?
    } else {
        let f = store.lookup(Resolved::body(store, firmware), b":board");
        if f != NONE {
            f
        } else {
            let p = store.lookup(Resolved::body(store, project), b":board");
            if p != NONE { p } else { sdk_board }
        }
    };
    let board = if named == NONE {
        if !non_firmware {
            problems.item(system, store, project, b"B004", b":board is required here");
            return Err(Stop::Content);
        }
        NONE
    } else {
        if store.shape(named) == Shape::Text {
            let mut path = [0u8; PATH];
            let pn = relative(store, named, store.text(named), &mut path);
            let before = store.count(forms);
            read_with_includes(
                system,
                store,
                problems,
                choice.temp,
                &path[..pn],
                0,
                forms,
                &mut stack,
                0,
            )?;
            let mut f = store.child(forms, before);
            while f != NONE {
                if store.head(f) == b"board" {
                    bn = copy_text(&mut board_name, Resolved::name(store, f));
                }
                f = store.next(f);
            }
            if bn == 0 {
                problems.item(
                    system,
                    store,
                    named,
                    b"B008",
                    b"the board file holds no board form",
                );
                return Err(Stop::Content);
            }
        } else {
            bn = copy_text(&mut board_name, store.text(named));
        }
        let mut chain = [NONE; DEPTH];
        let mut board_body = flatten_board(
            system,
            store,
            problems,
            forms,
            choice.temp,
            &mut stack,
            &board_name[..bn],
            named,
            &mut chain,
            0,
        )?;
        let mut over = store.first(board_overlays);
        while over != NONE {
            board_body = merge(store, board_body, over)?;
            over = store.next(over);
        }
        let b = Resolved::find(store, forms, b"board", &board_name[..bn]);
        set_body(store, b, board_body);
        b
    };

    let mut mode: &[u8] = choice.mode;
    let pm = store.lookup(Resolved::body(store, project), b":mode");
    let mut mode_text = [0u8; 16];
    if mode.is_empty() {
        if pm != NONE && store.shape(pm) == Shape::Keyword {
            let n = copy_text(&mut mode_text, store.text(pm));
            mode = &mode_text[..n];
        } else {
            mode = b":release";
        }
    }
    let release = mode == b":release";

    let mut evaluator = Evaluator::new(&board_name[..bn], mode, forms);
    let mut f = store.first(forms);
    while f != NONE {
        let body = Resolved::body(store, f);
        if body != NONE && store.has_list(body) {
            let v = evaluator.value(system, store, problems, body)?;
            set_body(store, f, v);
        }
        f = store.next(f);
    }

    let board_waived = sdk_board != NONE;
    let mut good = true;
    let mut f = store.first(forms);
    while f != NONE {
        if !schema.check_form_with(system, store, problems, f, non_firmware, board_waived) {
            good = false;
        }
        f = store.next(f);
    }
    if !good {
        return Err(Stop::Content);
    }
    if !names(system, store, problems, forms, firmware)
        || (board != NONE && !board_rules(system, store, problems, forms, board))
    {
        return Err(Stop::Content);
    }
    Ok(Resolved {
        forms,
        project,
        board,
        firmware,
        release,
    })
}

pub fn relative(store: &Store, at: u32, name: &[u8], out: &mut [u8; PATH]) -> usize {
    if name.starts_with(b"{sdk}/") && !store.sdk().is_empty() {
        return join(store.sdk(), &name[6..], out).unwrap_or(0);
    }
    if !name.is_empty() && name[0] == b'/' {
        return copy_text(out, name);
    }
    let from = store.path(store.origin(at).file);
    let folder = dirname(from);
    let folder: &[u8] = if folder.is_empty() { b"." } else { folder };
    join(folder, name, out).unwrap_or(0)
}

fn copy_text(out: &mut [u8], from: &[u8]) -> usize {
    cap_common::text::words::copy(out, from)
}

#[allow(clippy::too_many_arguments)]
fn read_with_includes(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    temp: &[u8],
    path: &[u8],
    layer: u16,
    forms: u32,
    stack: &mut [u16; DEPTH],
    depth: usize,
) -> Result<(), Stop> {
    let number = store.file(path)?;
    let mut i = 0;
    while i < depth {
        if stack[i] == number {
            problems.parts(
                system,
                store,
                NONE,
                b"B007",
                &[b"the files include each other: ", path],
            );
            return Err(Stop::Content);
        }
        i += 1;
    }
    if depth == DEPTH {
        problems.parts(
            system,
            store,
            NONE,
            b"B013",
            &[b"includes nest more than 16 deep at ", path],
        );
        return Err(Stop::Content);
    }
    stack[depth] = number;
    let read = store.sequence(Shape::List, Origin::NOWHERE)?;
    load::file(system, store, problems, temp, path, layer, read)?;
    let mut f = store.first(read);
    while f != NONE {
        let after = store.next(f);
        if store.head(f) == b"sdk" {
            let body = Resolved::body(store, f);
            let sdk_path = store.lookup(body, b":path");
            if sdk_path != NONE && store.shape(sdk_path) == Shape::Text && store.sdk().is_empty() {
                let mut p = [0u8; PATH];
                let n = relative(store, sdk_path, store.text(sdk_path), &mut p);
                store.set_sdk(&p[..n]);
            }
            let files = store.lookup(body, b":files");
            if files != NONE && store.shape(files) == Shape::Vector {
                let mut e = store.first(files);
                while e != NONE {
                    if store.shape(e) == Shape::Text {
                        let mut p = [0u8; PATH];
                        let n = relative(store, e, store.text(e), &mut p);
                        read_with_includes(
                            system,
                            store,
                            problems,
                            temp,
                            &p[..n],
                            layer,
                            forms,
                            stack,
                            depth + 1,
                        )?;
                    }
                    e = store.next(e);
                }
            }
        }
        if store.head(f) == b"project" {
            let body = Resolved::body(store, f);
            let sdk = store.lookup(body, b":sdk");
            if sdk != NONE && store.shape(sdk) == Shape::Text && store.sdk().is_empty() {
                let mut p = [0u8; PATH];
                let n = relative(store, sdk, store.text(sdk), &mut p);
                store.set_sdk(&p[..n]);
            }
            let mut k = 0;
            while k < 2 {
                let list = store.lookup(body, if k == 0 { b":include" } else { b":boards" });
                if list != NONE && store.shape(list) == Shape::Vector {
                    let mut e = store.first(list);
                    while e != NONE {
                        if store.shape(e) == Shape::Text {
                            let mut p = [0u8; PATH];
                            let n = relative(store, e, store.text(e), &mut p);
                            read_with_includes(
                                system,
                                store,
                                problems,
                                temp,
                                &p[..n],
                                layer,
                                forms,
                                stack,
                                depth + 1,
                            )?;
                        }
                        e = store.next(e);
                    }
                }
                k += 1;
            }
        }
        store.push(forms, f);
        f = after;
    }
    Ok(())
}

fn duplicates(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    forms: u32,
) -> Result<(), Stop> {
    let mut bad = false;
    let mut f = store.first(forms);
    while f != NONE {
        let name = store.child(f, 1);
        let mut e = store.first(forms);
        while e != f {
            if store.head(e) == store.head(f)
                && name != NONE
                && store.is(store.child(e, 1), store.text(name))
            {
                problems.parts(
                    system,
                    store,
                    f,
                    b"B006",
                    &[store.head(f), b" ", store.text(name), b" is defined twice"],
                );
                bad = true;
                break;
            }
            e = store.next(e);
        }
        f = store.next(f);
    }
    if bad { Err(Stop::Content) } else { Ok(()) }
}

fn overlay(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    choice: &Choice,
    forms: u32,
    board_overlays: u32,
    n: usize,
) -> Result<(), Stop> {
    let read = store.sequence(Shape::List, Origin::NOWHERE)?;
    load::file(
        system,
        store,
        problems,
        choice.temp,
        choice.overlays[n],
        1 + n as u16,
        read,
    )?;
    let mut f = store.first(read);
    while f != NONE {
        let after = store.next(f);
        let name = store.child(f, 1);
        if store.head(f) == b"board" && name != NONE && store.shape(name) == Shape::Map {
            store.push(board_overlays, name);
            f = after;
            continue;
        }
        let existing = if name == NONE {
            NONE
        } else {
            Resolved::find(store, forms, store.head(f), store.text(name))
        };
        let over = Resolved::body(store, f);
        if existing != NONE && over != NONE && store.shape(over) == Shape::Map {
            let merged = merge(store, Resolved::body(store, existing), over)?;
            set_body(store, existing, merged);
        } else {
            store.push(forms, f);
        }
        f = after;
    }
    Ok(())
}

fn only(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    forms: u32,
    head: &[u8],
    name: &[u8],
) -> Result<u32, Stop> {
    if !name.is_empty() {
        let f = Resolved::find(store, forms, head, name);
        if f == NONE {
            problems.parts(
                system,
                store,
                NONE,
                b"B008",
                &[b"there is no ", head, b" named ", name],
            );
            return Err(Stop::Usage);
        }
        return Ok(f);
    }
    let mut found = NONE;
    let mut list = [0u8; 200];
    let mut ln = 0;
    let mut several = false;
    let mut f = store.first(forms);
    while f != NONE {
        if store.head(f) == head {
            if found != NONE {
                several = true;
            }
            found = f;
            ln = cap_common::text::words::append(&mut list, ln, b" ");
            ln = cap_common::text::words::append(&mut list, ln, Resolved::name(store, f));
        }
        f = store.next(f);
    }
    if found == NONE {
        problems.parts(
            system,
            store,
            NONE,
            b"B008",
            &[b"the project has no ", head, b" form"],
        );
        return Err(Stop::Content);
    }
    if several {
        problems.parts(
            system,
            store,
            NONE,
            b"B008",
            &[
                b"there are several ",
                head,
                b" forms; choose one with --",
                head,
                b":",
                &list[..ln],
            ],
        );
        return Err(Stop::Usage);
    }
    Ok(found)
}

#[allow(clippy::too_many_arguments)]
fn flatten_board(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    forms: u32,
    temp: &[u8],
    stack: &mut [u16; DEPTH],
    name: &[u8],
    at: u32,
    chain: &mut [u32; DEPTH],
    depth: usize,
) -> Result<u32, Stop> {
    let mut board = Resolved::find(store, forms, b"board", name);
    if board == NONE && at != NONE && depth > 0 {
        let mut file = [0u8; PATH];
        let mut fl = copy_text(&mut file, name);
        fl += copy_text(&mut file[fl..], b".lisp");
        let mut path = [0u8; PATH];
        let pn = relative(store, at, &file[..fl], &mut path);
        if pn > 0 && load::exists(system, &path[..pn]) {
            read_with_includes(
                system,
                store,
                problems,
                temp,
                &path[..pn],
                0,
                forms,
                stack,
                0,
            )?;
            board = Resolved::find(store, forms, b"board", name);
        }
    }
    if board == NONE {
        let mut names: [&[u8]; 64] = [b""; 64];
        let mut n = 0;
        let mut f = store.first(forms);
        while f != NONE && n < 64 {
            if store.head(f) == b"board" {
                names[n] = Resolved::name(store, f);
                n += 1;
            }
            f = store.next(f);
        }
        let mut hint = [0u8; 128];
        let h = suggestion(name, &names[..n], b"", &mut hint);
        problems.parts(
            system,
            store,
            at,
            b"B008",
            &[b"there is no board named ", name, &hint[..h]],
        );
        return Err(Stop::Content);
    }
    let mut i = 0;
    while i < depth {
        if chain[i] == board {
            let mut text = [0u8; 256];
            let mut t = 0;
            let mut j = i;
            while j < depth {
                t = cap_common::text::words::append(&mut text, t, Resolved::name(store, chain[j]));
                t = cap_common::text::words::append(&mut text, t, " -> ".as_bytes());
                j += 1;
            }
            t = cap_common::text::words::append(&mut text, t, name);
            problems.parts(
                system,
                store,
                board,
                b"B007",
                &[b"boards inherit in a cycle: ", &text[..t]],
            );
            return Err(Stop::Content);
        }
        i += 1;
    }
    if depth == DEPTH {
        problems.item(
            system,
            store,
            board,
            b"B013",
            b"boards inherit more than 16 deep",
        );
        return Err(Stop::Content);
    }
    chain[depth] = board;
    let body = Resolved::body(store, board);
    let parent = store.lookup(body, b":inherit");
    if parent == NONE || store.shape(parent) != Shape::Symbol {
        return store.duplicate(body);
    }
    let mut parent_name = [0u8; PATH];
    let pn = copy_text(&mut parent_name, store.text(parent));
    let base = flatten_board(
        system,
        store,
        problems,
        forms,
        temp,
        stack,
        &parent_name[..pn],
        parent,
        chain,
        depth + 1,
    )?;
    let own = without(store, body, b":inherit")?;
    merge(store, base, own)
}

fn names(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    forms: u32,
    firmware: u32,
) -> bool {
    let body = Resolved::body(store, firmware);
    let mut good = true;
    let compartments = store.lookup(body, b":compartments");
    good &= each_defined(system, store, problems, forms, compartments, b"compartment");
    good &= each_defined(
        system,
        store,
        problems,
        forms,
        store.lookup(body, b":libraries"),
        b"library",
    );
    let threads = store.lookup(body, b":threads");
    let mut t = if threads == NONE {
        NONE
    } else {
        store.first(threads)
    };
    while t != NONE {
        let c = store.lookup(t, b":compartment");
        if c != NONE && !listed(store, compartments, store.text(c)) {
            let mut names: [&[u8]; 64] = [b""; 64];
            let n = texts(store, compartments, &mut names);
            let mut hint = [0u8; 128];
            let h = suggestion(
                store.text(c),
                &names[..n],
                b"; add it to the firmware's :compartments",
                &mut hint,
            );
            problems.parts(
                system,
                store,
                c,
                b"B008",
                &[
                    store.text(c),
                    b" is not one of this firmware's compartments",
                    &hint[..h],
                ],
            );
            good = false;
        }
        t = store.next(t);
    }
    let mut f = store.first(forms);
    while f != NONE {
        let head = store.head(f);
        if head == b"compartment" || head == b"library" {
            good &= each_defined(
                system,
                store,
                problems,
                forms,
                store.lookup(Resolved::body(store, f), b":needs"),
                b"library",
            );
        }
        f = store.next(f);
    }
    good &= stacks(system, store, problems, store.lookup(body, b":threads"));
    good
}

fn board_rules(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    forms: u32,
    board: u32,
) -> bool {
    let body = Resolved::body(store, board);
    let mut good = true;
    let tick = store.lookup(body, b":tick-rate");
    let clock = store.lookup(body, b":clock");
    if tick != NONE {
        let t = store.get(tick);
        if t.negative || t.value == 0 || (clock != NONE && t.value > store.get(clock).value) {
            problems.item(
                system,
                store,
                tick,
                b"B005",
                b"a tick rate is positive and at most the board's :clock",
            );
            good = false;
        }
    }
    let start = store.lookup(body, b":revocable-start");
    let mut f = store.first(forms);
    while f != NONE {
        let revocable = store.lookup(Resolved::body(store, f), b":revocable-memory");
        if start == NONE && revocable != NONE && store.get(revocable).value == 1 {
            problems.parts(
                system,
                store,
                revocable,
                b"B004",
                &[
                    Resolved::name(store, f),
                    b" asks for :revocable-memory; the board needs :revocable-start",
                ],
            );
            good = false;
        }
        let shared = store.lookup(Resolved::body(store, f), b":shared-objects");
        let mut s = if shared == NONE {
            NONE
        } else {
            store.first(shared)
        };
        while s != NONE {
            if (store.lookup(s, b":size") == NONE) == (store.lookup(s, b":size-per-thread") == NONE)
            {
                problems.item(
                    system,
                    store,
                    s,
                    b"B004",
                    b"a shared object has exactly one of :size and :size-per-thread",
                );
                good = false;
            }
            s = store.next(s);
        }
        f = store.next(f);
    }
    good
}

const STACK_MOST: u64 = 65280;

fn stacks(system: &mut System, store: &Store, problems: &mut Problems, threads: u32) -> bool {
    let mut good = true;
    let mut t = if threads == NONE {
        NONE
    } else {
        store.first(threads)
    };
    while t != NONE {
        let size = store.lookup(t, b":stack-size");
        if size != NONE
            && (store.get(size).negative
                || store.get(size).value == 0
                || !store.get(size).value.is_multiple_of(16)
                || store.get(size).value > STACK_MOST)
        {
            problems.item(
                system,
                store,
                size,
                b"B005",
                b"a stack size is a positive multiple of 16 bytes, at most 65280",
            );
            good = false;
        }
        let frames = store.lookup(t, b":trusted-stack-frames");
        if frames != NONE && (store.get(frames).negative || store.get(frames).value == 0) {
            problems.item(
                system,
                store,
                frames,
                b"B005",
                b"a thread needs at least one trusted-stack frame",
            );
            good = false;
        }
        t = store.next(t);
    }
    good
}

fn each_defined(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    forms: u32,
    list: u32,
    head: &[u8],
) -> bool {
    let mut good = true;
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    while e != NONE {
        if Resolved::find(store, forms, head, store.text(e)) == NONE {
            let mut names: [&[u8]; 64] = [b""; 64];
            let mut n = 0;
            let mut f = store.first(forms);
            while f != NONE && n < 64 {
                if store.head(f) == head {
                    names[n] = Resolved::name(store, f);
                    n += 1;
                }
                f = store.next(f);
            }
            let mut hint = [0u8; 128];
            let h = suggestion(store.text(e), &names[..n], b"", &mut hint);
            problems.parts(
                system,
                store,
                e,
                b"B008",
                &[b"there is no ", head, b" named ", store.text(e), &hint[..h]],
            );
            good = false;
        }
        e = store.next(e);
    }
    good
}

fn listed(store: &Store, list: u32, name: &[u8]) -> bool {
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    while e != NONE {
        if store.text(e) == name {
            return true;
        }
        e = store.next(e);
    }
    false
}

fn texts<'s>(store: &'s Store, list: u32, out: &mut [&'s [u8]; 64]) -> usize {
    let mut n = 0;
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    while e != NONE && n < 64 {
        out[n] = store.text(e);
        n += 1;
        e = store.next(e);
    }
    n
}
