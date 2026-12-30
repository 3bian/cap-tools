// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Standalone `cap-opt --lto` whole-program / intra-compartment LISP LTO
//! (`OPTC-013`, `OPTC-015`, `OPTC-010`, `OPTC-012`).
//!
//! Consumes `<output>.build.lisp` manifests or direct LISP unit inputs,
//! performs cross-language C <-> C++ <-> Base Rust `--inline-from` specialization
//! via `FormIndex`, intra-compartment constant propagation, and entry-point /
//! compartment-export reachability dead-stripping using `HashIndex` + `Worklist`,
//! strictly refusing to cross sealed CHERIoT compartment boundaries.

pub mod lto_settings;
pub mod unit_path;

mod ipa_cp;

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::hash_index::{HashIndex, hash_bytes};
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::worklist::Worklist;

use crate::barriers;
use crate::kind::InputKind;
pub use crate::lto::lto_settings::LtoSettings;
pub use crate::lto::unit_path::UnitPath;
use crate::rules::{self, Names};
use crate::run::{Failure, Summary};
use crate::source::SourceOpt;
use crate::trace::{Provenance, Trace};
use crate::tree::{self, Short};

pub const MAX_LTO_CONSTS: usize = 64;
pub const MAX_LTO_ENTRIES: usize = 32;
pub const MAX_LTO_FUNCS: usize = 256;
pub const MAX_LTO_UNITS: usize = 32;

const PATH_MAX: usize = 1024;

struct CallEdges {
    from: [u16; 1024],
    to: [u16; 1024],
    count: usize,
    caller_idx: usize,
}

#[derive(Clone, Copy)]
struct ConstDef {
    name: Short,
    value: i64,
    is_bool: bool,
    bool_val: bool,
    compartment: Short,
    has_compartment: bool,
}

#[derive(Clone, Copy)]
struct FuncMeta {
    name: Short,
    unit_idx: usize,
    compartment: Short,
    has_compartment: bool,
    exported: bool,
    sealed: bool,
}

struct ManifestAcc {
    units: [UnitPath; MAX_LTO_UNITS],
    unit_count: usize,
    entries: [Short; MAX_LTO_ENTRIES],
    entry_count: usize,
}

struct PropState<'a> {
    consts: &'a [ConstDef],
    current_comp: Option<Short>,
    fired: u64,
    bisect_limit: Option<u64>,
}

impl CallEdges {
    const fn empty() -> Self {
        Self {
            from: [0u16; 1024],
            to: [0u16; 1024],
            count: 0,
            caller_idx: 0,
        }
    }
}

impl ConstDef {
    fn comp(&self) -> Option<Short> {
        if self.has_compartment {
            Some(self.compartment)
        } else {
            None
        }
    }

    fn empty() -> ConstDef {
        ConstDef {
            name: Short::empty(),
            value: 0,
            is_bool: false,
            bool_val: false,
            compartment: Short::empty(),
            has_compartment: false,
        }
    }
}

impl FuncMeta {
    fn comp(&self) -> Option<Short> {
        if self.has_compartment {
            Some(self.compartment)
        } else {
            None
        }
    }

    fn empty() -> FuncMeta {
        FuncMeta {
            name: Short::empty(),
            unit_idx: 0,
            compartment: Short::empty(),
            has_compartment: false,
            exported: false,
            sealed: false,
        }
    }
}

impl ManifestAcc {
    fn empty() -> Self {
        Self {
            units: [UnitPath::empty(); MAX_LTO_UNITS],
            unit_count: 0,
            entries: [Short::empty(); MAX_LTO_ENTRIES],
            entry_count: 0,
        }
    }
}

fn collect_calls(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    fn_index: &mut HashIndex,
    funcs: &[FuncMeta],
    edges: &mut CallEdges,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.length > 0 {
            let kh = hash_bytes(h.get());
            let mut probe = fn_index.probe(kh);
            while let Some((_, idx)) = fn_index.probe_next(system, kh, &mut probe).map_err(window)? {
                let target = idx as usize;
                if target < funcs.len() && funcs[target].name.get() == h.get() && edges.count < 1024
                {
                    edges.from[edges.count] = edges.caller_idx as u16;
                    edges.to[edges.count] = target as u16;
                    edges.count += 1;
                    break;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        collect_calls(
            system,
            nodes,
            at,
            fn_index,
            funcs,
            edges,
            depth + 1,
        )?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn lisp(e: Error) -> Failure {
    Failure::Lisp(e)
}

fn parse_manifest(
    system: &mut System,
    directory: &[u8],
    manifest_path: &[u8],
    pages: u32,
    acc: &mut ManifestAcc,
) -> Result<(), Failure> {
    let file = match system.open(manifest_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Failure::Table),
    };
    let input = match Input::new(system, file, None, pages) {
        Ok(i) => i,
        Err(e) => {
            system.close(file);
            return Err(lisp(Error::Window(e)));
        }
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = match Nodes::new(system, directory, pages) {
        Ok(n) => n,
        Err(e) => {
            reader.input.finish();
            system.close(file);
            return Err(lisp(e));
        }
    };
    let base_dir = cap_common::text::path::dirname(manifest_path);
    loop {
        match reader.run(system, &mut nodes) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                nodes.finish(system);
                reader.input.finish();
                system.close(file);
                return Err(lisp(e));
            }
        }
        let h = match tree::head(system, &mut nodes, 0) {
            Ok(h) => h,
            Err(e) => {
                nodes.finish(system);
                reader.input.finish();
                system.close(file);
                return Err(lisp(e));
            }
        };
        let hw = h.get();
        if hw == b"entry" || hw == b"export" {
            let arg = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
            if arg != NO_NODE {
                let n = nodes.get(system, arg).map_err(lisp)?;
                if n.kind == Kind::List && n.bracket == Bracket::Square {
                    let mut at = n.first;
                    while at != NO_NODE && acc.entry_count < MAX_LTO_ENTRIES {
                        let s = tree::text(system, &mut nodes, at).map_err(lisp)?;
                        if s.length > 0 {
                            acc.entries[acc.entry_count] = s;
                            acc.entry_count += 1;
                        }
                        at = nodes.get(system, at).map_err(lisp)?.next;
                    }
                } else {
                    let s = tree::text(system, &mut nodes, arg).map_err(lisp)?;
                    if s.length > 0 && acc.entry_count < MAX_LTO_ENTRIES {
                        acc.entries[acc.entry_count] = s;
                        acc.entry_count += 1;
                    }
                }
            }
        } else if hw == b"unit" && acc.unit_count < MAX_LTO_UNITS {
            let c1 = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
            let c2 = tree::child(system, &mut nodes, 0, 2).map_err(lisp)?;
            let mut path_buf = [0u8; PATH_MAX];
            let mut path_len = 0usize;
            let mut comp: Option<Short> = None;
            let map_node = if c1 != NO_NODE && nodes.get(system, c1).map_err(lisp)?.bracket == Bracket::Curly {
                c1
            } else {
                if c1 != NO_NODE {
                    let n1 = nodes.get(system, c1).map_err(lisp)?;
                    let k = nodes.text(system, &n1, &mut path_buf).map_err(lisp)?;
                    path_len = if k > PATH_MAX { PATH_MAX } else { k };
                }
                c2
            };
            if map_node != NO_NODE && nodes.get(system, map_node).map_err(lisp)?.bracket == Bracket::Curly {
                comp = barriers::attr_compartment(system, &mut nodes, map_node).map_err(lisp)?;
                let mut k = nodes.get(system, map_node).map_err(lisp)?.first;
                while k != NO_NODE {
                    let v = nodes.get(system, k).map_err(lisp)?.next;
                    if v == NO_NODE {
                        break;
                    }
                    let kt = tree::text(system, &mut nodes, k).map_err(lisp)?;
                    if kt.get() == b":lisp" || (kt.get() == b":path" && path_len == 0) {
                        let vn = nodes.get(system, v).map_err(lisp)?;
                        let got = nodes.text(system, &vn, &mut path_buf).map_err(lisp)?;
                        path_len = if got > PATH_MAX { PATH_MAX } else { got };
                    }
                    k = nodes.get(system, v).map_err(lisp)?.next;
                }
            }
            if path_len > 0 {
                let mut resolved = [0u8; PATH_MAX];
                let rlen = if path_buf[0] == b'/' {
                    resolved[..path_len].copy_from_slice(&path_buf[..path_len]);
                    path_len
                } else {
                    cap_common::text::path::join(base_dir, &path_buf[..path_len], &mut resolved)
                        .unwrap_or(0)
                };
                if rlen > 0
                    && let Some(up) = UnitPath::from_slice(&resolved[..rlen], comp)
                {
                    acc.units[acc.unit_count] = up;
                    acc.unit_count += 1;
                }
            }
        }
    }
    nodes.finish(system);
    reader.input.finish();
    system.close(file);
    Ok(())
}

fn propagate_constants(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    state: &mut PropState<'_>,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    if let Some(lim) = state.bisect_limit
        && state.fired >= lim
    {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        // Never propagate into effect barriers, set! LHS, or def declarations.
        if barriers::is_effect_barrier(h.get())
            || h.get() == b"loc"
            || h.get() == b"quote"
            || h.get() == b"def"
        {
            return Ok(());
        }
        if h.get() == b"set!" {
            let rhs = tree::child(system, nodes, node, 2)?;
            return propagate_constants(system, nodes, provenance, rhs, state, depth + 1);
        }
        let mut at = tree::next(system, nodes, n.first)?;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            propagate_constants(system, nodes, provenance, at, state, depth + 1)?;
            at = following;
        }
        return Ok(());
    }
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        let mut i = 0;
        while i < state.consts.len() {
            if state.consts[i].name.get() == t.get()
                && barriers::same_compartment(state.current_comp, state.consts[i].comp())
            {
                let parent = n.parent;
                if parent != NO_NODE {
                    let rep = if state.consts[i].is_bool {
                        tree::boolean(system, nodes, NO_NODE, state.consts[i].bool_val)?
                    } else {
                        tree::integer(system, nodes, NO_NODE, state.consts[i].value as i128)?
                    };
                    let orig_id = n.id;
                    tree::replace(system, nodes, node, rep)?;
                    provenance.made(system, nodes, rep, rules::LTO_CONST_PROP, orig_id)?;
                    provenance.link(
                        system,
                        nodes,
                        rep,
                        rules::LTO_CONST_PROP,
                        orig_id,
                        Role::Merged,
                    )?;
                    provenance.fired(system, nodes, rep, rules::LTO_CONST_PROP)?;
                    state.fired += 1;
                }
                return Ok(());
            }
            i += 1;
        }
    }
    Ok(())
}

/// Run standalone `cap-opt --lto` across manifest/unit LISP inputs strictly respecting
/// compartment boundaries and `--bisect-limit`.
pub fn run(system: &mut System, settings: &LtoSettings) -> Result<Summary, Failure> {
    let dir = settings.directory;
    let pages = settings.pages;
    let mut acc = ManifestAcc::empty();

    let mut ei = 0;
    while ei < settings.entries.len() && acc.entry_count < MAX_LTO_ENTRIES {
        acc.entries[acc.entry_count] = settings.entries[ei];
        acc.entry_count += 1;
        ei += 1;
    }

    if !settings.manifest.is_empty() {
        parse_manifest(system, dir, settings.manifest, pages, &mut acc)?;
    }
    if !settings.primary_input.is_empty()
        && acc.unit_count < MAX_LTO_UNITS
        && let Some(up) = UnitPath::from_slice(settings.primary_input, settings.compartment)
    {
        acc.units[acc.unit_count] = up;
        acc.unit_count += 1;
    }
    let mut li = 0;
    while li < settings.libraries.len() && acc.unit_count < MAX_LTO_UNITS {
        acc.units[acc.unit_count] = settings.libraries[li];
        acc.unit_count += 1;
        li += 1;
    }
    let units = &mut acc.units;
    let unit_count = acc.unit_count;
    let entries = &acc.entries;
    let entry_count = acc.entry_count;

    let mut funcs = [FuncMeta::empty(); MAX_LTO_FUNCS];
    let mut func_count = 0usize;
    let mut ipa = [ipa_cp::IpaFunc::empty(); MAX_LTO_FUNCS];
    let mut consts = [ConstDef::empty(); MAX_LTO_CONSTS];
    let mut const_count = 0usize;

    let mut fn_index = match HashIndex::new(system, dir, 4) {
        Ok(h) => h,
        Err(e) => return Err(lisp(Error::Window(e))),
    };

    // Pass 1: discover all `defn`s, exports, compartments, and `def ^:const` constants.
    let mut u = 0usize;
    while u < unit_count {
        let up = units[u];
        let file = match system.open(up.path(), Access::Read) {
            Ok(f) => f,
            Err(_) => {
                fn_index.finish(system);
                return Err(Failure::Table);
            }
        };
        let input = match Input::new(system, file, None, pages) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                fn_index.finish(system);
                return Err(lisp(Error::Window(e)));
            }
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, dir, pages) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                system.close(file);
                fn_index.finish(system);
                return Err(lisp(e));
            }
        };
        let mut unit_comp = up.compartment_opt();
        while reader.run(system, &mut nodes).map_err(lisp)? {
            let h = tree::head(system, &mut nodes, 0).map_err(lisp)?;
            let hw = h.get();
            if hw == b"ns" {
                let c2 = tree::child(system, &mut nodes, 0, 2).map_err(lisp)?;
                if let Some(c) = barriers::attr_compartment(system, &mut nodes, c2).map_err(lisp)? {
                    unit_comp = Some(c);
                }
            } else if hw == b"def" && const_count < MAX_LTO_CONSTS {
                // Match `(def ^:const NAME TY LIT)` or `(def NAME {:const true} TY LIT)`
                let c1 = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
                let mut is_const = false;
                let mut name_node = c1;
                let mut after_name = tree::next(system, &mut nodes, c1).map_err(lisp)?;
                if tree::head(system, &mut nodes, c1).map_err(lisp)?.get() == b"meta" {
                    let meta_tag = tree::child(system, &mut nodes, c1, 1).map_err(lisp)?;
                    if tree::text(system, &mut nodes, meta_tag).map_err(lisp)?.get() == b":const" {
                        is_const = true;
                    }
                    name_node = tree::child(system, &mut nodes, c1, 2).map_err(lisp)?;
                } else if after_name != NO_NODE
                    && nodes.get(system, after_name).map_err(lisp)?.bracket == Bracket::Curly
                {
                    if tree::mentions(system, &mut nodes, after_name, b":const").map_err(lisp)? {
                        is_const = true;
                    }
                    after_name = tree::next(system, &mut nodes, after_name).map_err(lisp)?;
                }
                if is_const && after_name != NO_NODE {
                    let val_node = tree::next(system, &mut nodes, after_name).map_err(lisp)?;
                    if val_node != NO_NODE {
                        let cname = tree::text(system, &mut nodes, name_node).map_err(lisp)?;
                        let vn = nodes.get(system, val_node).map_err(lisp)?;
                        if cname.length > 0 && vn.kind == Kind::Integer && vn.value <= i64::MAX as u128 {
                            let val = vn.value as i64;
                            let signed = if vn.negative { -val } else { val };
                            let mut cd = ConstDef::empty();
                            cd.name = cname;
                            cd.value = signed;
                            if let Some(comp) = unit_comp {
                                cd.compartment = comp;
                                cd.has_compartment = true;
                            }
                            consts[const_count] = cd;
                            const_count += 1;
                        } else if cname.length > 0 && vn.kind == Kind::Boolean {
                            let mut cd = ConstDef::empty();
                            cd.name = cname;
                            cd.is_bool = true;
                            cd.bool_val = vn.value != 0;
                            if let Some(comp) = unit_comp {
                                cd.compartment = comp;
                                cd.has_compartment = true;
                            }
                            consts[const_count] = cd;
                            const_count += 1;
                        }
                    }
                }
            } else if hw == b"defn" && func_count < MAX_LTO_FUNCS {
                let nnode = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
                let fname = tree::text(system, &mut nodes, nnode).map_err(lisp)?;
                let attr = tree::next(system, &mut nodes, nnode).map_err(lisp)?;
                let fn_comp = match barriers::attr_compartment(system, &mut nodes, attr).map_err(lisp)? {
                    Some(c) => Some(c),
                    None => unit_comp,
                };
                let exported = barriers::is_export_attr(system, &mut nodes, attr).map_err(lisp)?
                    || fname.get() == b"main";
                let sealed = barriers::is_sealed_attr(system, &mut nodes, attr).map_err(lisp)?;
                if fname.length > 0 {
                    let idx = func_count;
                    let mut fm = FuncMeta::empty();
                    fm.name = fname;
                    fm.unit_idx = u;
                    fm.exported = exported;
                    fm.sealed = sealed;
                    if let Some(c) = fn_comp {
                        fm.compartment = c;
                        fm.has_compartment = true;
                    }
                    funcs[idx] = fm;
                    let mut is_entry = false;
                    let mut ei = 0;
                    while ei < entry_count {
                        if fname.get() == entries[ei].get() {
                            is_entry = true;
                        }
                        ei += 1;
                    }
                    ipa_cp::analyze_defn_params(
                        system,
                        &mut nodes,
                        &funcs[idx],
                        is_entry,
                        &mut ipa[idx],
                    )
                    .map_err(lisp)?;
                    func_count += 1;
                    let kh = hash_bytes(fname.get());
                    let _ = fn_index.insert(system, kh, idx as u64, idx as u64);
                }
            }
        }
        if let Some(c) = unit_comp {
            units[u].compartment = c;
            units[u].has_compartment = true;
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        u += 1;
    }

    // Pass 2: build call graph across functions & compute entry/export reachability with `Worklist`.
    let mut edges = CallEdges::empty();
    let mut fn_cursor = 0usize;
    let mut u = 0usize;
    while u < unit_count {
        let file = match system.open(units[u].path(), Access::Read) {
            Ok(f) => f,
            Err(_) => {
                fn_index.finish(system);
                return Err(Failure::Table);
            }
        };
        let input = match Input::new(system, file, None, pages) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                fn_index.finish(system);
                return Err(lisp(Error::Window(e)));
            }
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = Nodes::new(system, dir, pages).map_err(lisp)?;
        while reader.run(system, &mut nodes).map_err(lisp)? {
            if tree::head(system, &mut nodes, 0).map_err(lisp)?.get() == b"defn"
                && fn_cursor < func_count
            {
                let cur_fn = fn_cursor;
                fn_cursor += 1;
                let nnode = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
                let mut at = tree::next(system, &mut nodes, nnode).map_err(lisp)?;
                if at != NO_NODE && nodes.get(system, at).map_err(lisp)?.bracket == Bracket::Curly {
                    at = tree::next(system, &mut nodes, at).map_err(lisp)?;
                }
                let res = tree::next(system, &mut nodes, at).map_err(lisp)?;
                let mut body = if res != NO_NODE {
                    tree::next(system, &mut nodes, res).map_err(lisp)?
                } else {
                    NO_NODE
                };
                edges.caller_idx = cur_fn;
                let caller_comp = funcs[cur_fn].comp();
                while body != NO_NODE {
                    collect_calls(
                        system,
                        &mut nodes,
                        body,
                        &mut fn_index,
                        &funcs[..func_count],
                        &mut edges,
                        0,
                    )
                    .map_err(lisp)?;
                    ipa_cp::observe_calls(
                        system,
                        &mut nodes,
                        body,
                        caller_comp,
                        &mut fn_index,
                        &funcs[..func_count],
                        &consts[..const_count],
                        &mut ipa,
                        0,
                    )
                    .map_err(lisp)?;
                    body = tree::next(system, &mut nodes, body).map_err(lisp)?;
                }
            }
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        u += 1;
    }

    let mut wl = match Worklist::new(system, dir, 4) {
        Ok(w) => w,
        Err(e) => {
            fn_index.finish(system);
            return Err(lisp(Error::Window(e)));
        }
    };
    let mut fi = 0usize;
    while fi < func_count {
        let mut is_root = funcs[fi].exported;
        let mut ei = 0;
        while ei < entry_count {
            if funcs[fi].name.get() == entries[ei].get() {
                is_root = true;
            }
            ei += 1;
        }
        if is_root {
            let _ = wl.push_if_new(system, fi as u32);
        }
        fi += 1;
    }
    while let Some(cur) = wl.pop(system).map_err(win_fail)? {
        let mut e = 0;
        while e < edges.count {
            if edges.from[e] as u32 == cur {
                let _ = wl.push_if_new(system, edges.to[e] as u32);
            }
            e += 1;
        }
    }
    let has_roots = wl.visited_count() > 0;

    // Pass 3: optimize each selected unit with `SourceOpt` (using `FormIndex` donor libraries
    // strictly within the same compartment!), constant propagation, and dead-stripping.
    let mut out = match Output::new(system, settings.output, pages) {
        Ok(o) => o,
        Err(e) => {
            wl.finish(system);
            fn_index.finish(system);
            return Err(lisp(Error::Window(e)));
        }
    };
    let mut trace = match settings.facts {
        Some(f) => {
            let fo = match Output::new(system, f, 4) {
                Ok(o) => o,
                Err(e) => {
                    let _ = out.finish(system);
                    wl.finish(system);
                    fn_index.finish(system);
                    return Err(lisp(Error::Window(e)));
                }
            };
            let mut tr = Trace::new(system, dir, fo, settings.unit).map_err(lisp)?;
            tr.start(InputKind::Source);
            Some(tr)
        }
        None => None,
    };

    let mut source_opt = SourceOpt::new(system, dir).map_err(lisp)?;
    source_opt.bisect_limit = settings.bisect_limit;
    source_opt.compartment = settings.compartment;
    // Register all same-compartment units as `FormIndex`-indexed donor libraries!
    let mut donor_files = [File::INPUT; MAX_LTO_UNITS];
    let mut donor_count = 0usize;
    let mut u = 0usize;
    while u < unit_count {
        let comp_match = match settings.compartment {
            Some(req) => barriers::same_compartment(Some(req), units[u].compartment_opt()),
            None => true,
        };
        if comp_match
            && let Ok(df) = system.open(units[u].path(), Access::Read)
        {
            donor_files[donor_count] = df;
            donor_count += 1;
            let _ = source_opt.library_with_compartment(system, df, units[u].compartment_opt());
        }
        u += 1;
    }

    let mut printer = Printer::new();
    let mut provenance = Provenance::new(system, dir).map_err(lisp)?;
    let mut names = Names { rules: None };
    let mut wrote_ns = false;
    let mut fn_idx = 0usize;
    let mut u = 0usize;
    while u < unit_count {
        let unit_comp = units[u].compartment_opt();
        let emit_unit = match settings.compartment {
            Some(req) => barriers::same_compartment(Some(req), unit_comp),
            None => true,
        };
        let file = match system.open(units[u].path(), Access::Read) {
            Ok(f) => f,
            Err(_) => {
                u += 1;
                continue;
            }
        };
        let input = match Input::new(system, file, None, pages) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(lisp(Error::Window(e)));
            }
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = Nodes::new(system, dir, pages).map_err(lisp)?;
        while reader.run(system, &mut nodes).map_err(lisp)? {
            let h = tree::head(system, &mut nodes, 0).map_err(lisp)?;
            let hw = h.get();
            if hw == b"defn" {
                let cur_fn = fn_idx;
                fn_idx += 1;
                if !emit_unit {
                    continue;
                }
                if has_roots
                    && cur_fn < func_count
                    && !wl.is_visited(system, cur_fn as u32).map_err(win_fail)?
                {
                    let can_strip = match settings.bisect_limit {
                        Some(lim) => source_opt.fired < lim,
                        None => true,
                    };
                    if can_strip {
                        source_opt.fired += 1;
                        continue;
                    }
                }
                if let Some(t) = &mut trace {
                    t.input(system, &mut nodes).map_err(lisp)?;
                }
                provenance.clear();
                let fn_comp = if cur_fn < func_count {
                    funcs[cur_fn].comp()
                } else {
                    unit_comp
                };
                source_opt.compartment = fn_comp;
                // Propagate intra-compartment constants into this `defn` body.
                let nnode = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
                let mut at = tree::next(system, &mut nodes, nnode).map_err(lisp)?;
                if at != NO_NODE && nodes.get(system, at).map_err(lisp)?.bracket == Bracket::Curly {
                    at = tree::next(system, &mut nodes, at).map_err(lisp)?;
                }
                let res = tree::next(system, &mut nodes, at).map_err(lisp)?;
                let mut body = if res != NO_NODE {
                    tree::next(system, &mut nodes, res).map_err(lisp)?
                } else {
                    NO_NODE
                };
                let mut pstate = PropState {
                    consts: &consts[..const_count],
                    current_comp: fn_comp,
                    fired: source_opt.fired,
                    bisect_limit: settings.bisect_limit,
                };
                while body != NO_NODE {
                    let following = tree::next(system, &mut nodes, body).map_err(lisp)?;
                    propagate_constants(system, &mut nodes, &mut provenance, body, &mut pstate, 0)
                        .map_err(lisp)?;
                    body = following;
                }
                source_opt.fired = pstate.fired;
                if cur_fn < func_count {
                    ipa_cp::specialize_defn(
                        system,
                        &mut nodes,
                        &mut provenance,
                        &ipa[cur_fn],
                        &mut source_opt.fired,
                        settings.bisect_limit,
                    )
                    .map_err(lisp)?;
                }
                let _ = source_opt
                    .form(system, &mut nodes, &mut provenance)
                    .map_err(lisp)?;
                // Strip eliminated constant arguments from any surviving calls to specialized helpers.
                let nnode2 = tree::child(system, &mut nodes, 0, 1).map_err(lisp)?;
                let mut at2 = tree::next(system, &mut nodes, nnode2).map_err(lisp)?;
                if at2 != NO_NODE && nodes.get(system, at2).map_err(lisp)?.bracket == Bracket::Curly
                {
                    at2 = tree::next(system, &mut nodes, at2).map_err(lisp)?;
                }
                let res2 = tree::next(system, &mut nodes, at2).map_err(lisp)?;
                let mut body2 = if res2 != NO_NODE {
                    tree::next(system, &mut nodes, res2).map_err(lisp)?
                } else {
                    NO_NODE
                };
                while body2 != NO_NODE {
                    let next2 = tree::next(system, &mut nodes, body2).map_err(lisp)?;
                    ipa_cp::strip_call_args(
                        system,
                        &mut nodes,
                        &mut provenance,
                        body2,
                        &mut fn_index,
                        &funcs[..func_count],
                        &ipa,
                        &mut source_opt.fired,
                        settings.bisect_limit,
                        0,
                    )
                    .map_err(lisp)?;
                    body2 = next2;
                }
                printer.datum(system, &mut nodes, 0, &mut out).map_err(lisp)?;
                out.write(system, b"\n").map_err(win_fail)?;
                if let Some(t) = &mut trace {
                    t.output(system, &mut nodes, &mut provenance, 0, &mut names)
                        .map_err(lisp)?;
                }
            } else {
                if !emit_unit {
                    continue;
                }
                if hw == b"ns" {
                    if wrote_ns {
                        continue;
                    }
                    wrote_ns = true;
                }
                if let Some(t) = &mut trace {
                    t.input(system, &mut nodes).map_err(lisp)?;
                }
                provenance.clear();
                printer.datum(system, &mut nodes, 0, &mut out).map_err(lisp)?;
                out.write(system, b"\n").map_err(win_fail)?;
                if let Some(t) = &mut trace {
                    t.output(system, &mut nodes, &mut provenance, 0, &mut names)
                        .map_err(lisp)?;
                }
            }
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        u += 1;
    }

    let fired = source_opt.fired;
    source_opt.finish(system);
    let mut d = 0;
    while d < donor_count {
        system.close(donor_files[d]);
        d += 1;
    }
    provenance.finish(system);
    if let Some(t) = &mut trace {
        let label = if !settings.manifest.is_empty() {
            settings.manifest
        } else {
            settings.primary_input
        };
        t.end(system, label, out.length(), 0).map_err(lisp)?;
        t.finish(system).map_err(lisp)?;
    }
    let _ = out.finish(system).map_err(win_fail)?;
    wl.finish(system);
    fn_index.finish(system);
    Ok(Summary {
        kind: InputKind::Source,
        fired,
    })
}

fn win_fail(e: cap_common::window::error::Error) -> Failure {
    Failure::Lisp(Error::Window(e))
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
