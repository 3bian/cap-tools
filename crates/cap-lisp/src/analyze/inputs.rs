// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use cap_common::text::names::Names;

use crate::analyze::analyze::{Check, Kept, text};
use crate::report::Report;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::Ty;
use crate::types::types::Types;

pub const PATH: usize = 1024;
pub const INTERFACES: usize = 1024;
const PATHS: usize = 131072;
const MODULES: usize = 65536;
const DEPTH: usize = 64;
const NAMES: usize = 64;

#[derive(Clone, Copy)]
pub struct Inputs {
    directory: [u8; PATH],
    directory_length: usize,
    loc_directory: [u8; PATH],
    loc_directory_length: usize,
    paths: [u8; PATHS],
    starts: [u32; INTERFACES + 1],
    count: usize,
    modules: [u8; MODULES],
    module_starts: [u32; INTERFACES + 1],
    modules_read: bool,
    pub function_sections: bool,
    pub data_sections: bool,
    pub min_function_alignment: u64,
    pub patchable_total: u32,
    pub patchable_before: u32,
    pub shadow_call_stack: bool,
    pub sanitize_kcfi: bool,
    pub sanitize_cov_trace_pc: bool,
    pub no_cap_table_relocs: bool,
    pub save_restore: bool,
    pub only: [u8; 256],
    pub only_length: usize,
}

impl Inputs {
    pub fn new() -> Inputs {
        Inputs {
            directory: [0; PATH],
            directory_length: 0,
            loc_directory: [0; PATH],
            loc_directory_length: 0,
            paths: [0; PATHS],
            starts: [0; INTERFACES + 1],
            count: 0,
            modules: [0; MODULES],
            module_starts: [0; INTERFACES + 1],
            modules_read: false,
            function_sections: false,
            data_sections: false,
            min_function_alignment: 0,
            patchable_total: 0,
            patchable_before: 0,
            shadow_call_stack: false,
            sanitize_kcfi: false,
            sanitize_cov_trace_pc: false,
            no_cap_table_relocs: false,
            save_restore: false,
            only: [0; 256],
            only_length: 0,
        }
    }

    pub fn set_only(&mut self, prefix: &[u8]) -> bool {
        if prefix.is_empty() || prefix.len() > self.only.len() {
            return false;
        }
        self.only[..prefix.len()].copy_from_slice(prefix);
        self.only_length = prefix.len();
        true
    }

    pub fn matches_only(&self, name: &[u8]) -> bool {
        self.only_length == 0 || name.starts_with(&self.only[..self.only_length])
    }

    pub fn set_source(&mut self, path: &[u8]) {
        let mut cut = path.len();
        while cut > 0 && path[cut - 1] != b'/' {
            cut -= 1;
        }
        let n = cut.min(PATH);
        self.directory[..n].copy_from_slice(&path[..n]);
        self.directory_length = n;
    }

    pub fn set_loc(&mut self, path: &[u8]) {
        let mut cut = path.len();
        while cut > 0 && path[cut - 1] != b'/' {
            cut -= 1;
        }
        let n = cut.min(PATH);
        self.loc_directory[..n].copy_from_slice(&path[..n]);
        self.loc_directory_length = n;
    }

    pub fn resolve_loc(&self, path: &[u8], out: &mut [u8; PATH]) -> Option<usize> {
        if self.loc_directory_length == 0 || (!path.is_empty() && path[0] == b'/') {
            return None;
        }
        let d = self.loc_directory_length;
        if d + path.len() > PATH {
            return None;
        }
        out[..d].copy_from_slice(&self.loc_directory[..d]);
        out[d..d + path.len()].copy_from_slice(path);
        Some(d + path.len())
    }

    pub fn add_interface(&mut self, path: &[u8]) -> bool {
        let at = self.starts[self.count] as usize;
        if self.count == INTERFACES
            || path.len() > PATH
            || path.is_empty()
            || at + path.len() > PATHS
        {
            return false;
        }
        self.paths[at..at + path.len()].copy_from_slice(path);
        self.count += 1;
        self.starts[self.count] = (at + path.len()) as u32;
        true
    }

    pub fn has_interfaces(&self) -> bool {
        self.count > 0
    }

    pub fn interface_count(&self) -> usize {
        self.count
    }

    pub fn interface(&self, i: usize, out: &mut [u8; PATH]) -> usize {
        let from = self.starts[i] as usize;
        let to = self.starts[i + 1] as usize;
        out[..to - from].copy_from_slice(&self.paths[from..to]);
        to - from
    }

    pub fn module_of(&self, i: usize, out: &mut [u8; NAME_BYTES]) -> usize {
        if !self.modules_read || i >= self.count {
            return 0;
        }
        let from = self.module_starts[i] as usize;
        let to = self.module_starts[i + 1] as usize;
        let n = (to - from).min(NAME_BYTES);
        out[..n].copy_from_slice(&self.modules[from..from + n]);
        n
    }

    pub fn resolve(&self, path: &[u8], out: &mut [u8; PATH]) -> Option<usize> {
        if !path.is_empty() && path[0] == b'/' {
            if path.len() > PATH {
                return None;
            }
            out[..path.len()].copy_from_slice(path);
            return Some(path.len());
        }
        let d = self.directory_length;
        if d + path.len() > PATH {
            return None;
        }
        out[..d].copy_from_slice(&self.directory[..d]);
        out[d..d + path.len()].copy_from_slice(path);
        Some(d + path.len())
    }
}

pub fn digest(system: &mut System, path: &[u8]) -> Option<(u64, u64)> {
    let file = system.open(path, Access::Read).ok()?;
    let mut hash = Hash::new();
    let mut length = 0u64;
    let mut buffer = [0u8; 4096];
    loop {
        let n = match system.read(file, &mut buffer) {
            Ok(n) => n,
            Err(_) => {
                system.close(file);
                return None;
            }
        };
        if n == 0 {
            break;
        }
        hash.add(&buffer[..n]);
        length += n as u64;
    }
    system.close(file);
    Some((length, hash.finish()))
}

const DECLARING: [&[u8]; 9] = [
    b"declare",
    b"extern",
    b"defglobal",
    b"record",
    b"union",
    b"variant",
    b"enum",
    b"deftype",
    b"defconst",
];

const TYPES: [&[u8]; 5] = [b"record", b"union", b"variant", b"enum", b"deftype"];

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}

pub struct Scopes {
    names: Names,
    indexed: [u64; INTERFACES / 64],
    loading: [u32; DEPTH],
    loading_scopes: [u32; DEPTH],
    depth: usize,
    directory: [u8; PATH],
    directory_length: usize,
}

impl Scopes {
    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Scopes, Error> {
        let n = directory.len().min(PATH);
        let mut d = [0u8; PATH];
        d[..n].copy_from_slice(&directory[..n]);
        Ok(Scopes {
            names: Names::new(system, directory, 2).map_err(window)?,
            indexed: [0; INTERFACES / 64],
            loading: [0; DEPTH],
            loading_scopes: [0; DEPTH],
            depth: 0,
            directory: d,
            directory_length: n,
        })
    }

    fn add(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<(), Error> {
        let mut key = [0u8; crate::types::types::SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let d = self.directory;
        self.names
            .add(system, &d[..self.directory_length], &key[..kl])
            .map_err(window)?;
        Ok(())
    }

    fn has(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        let mut key = [0u8; crate::types::types::SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        Ok(self
            .names
            .find(system, &key[..kl])
            .map_err(window)?
            .is_some())
    }

    fn is_loading(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        let id = match self.names.find(system, name).map_err(window)? {
            Some(n) => n.index,
            None => return Ok(false),
        };
        let mut i = 0;
        while i < self.depth {
            if self.loading_scopes[i] == scope && self.loading[i] == id {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn push(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        if self.depth == DEPTH {
            return Ok(false);
        }
        let d = self.directory;
        let id = self
            .names
            .add(system, &d[..self.directory_length], name)
            .map_err(window)?
            .index;
        self.loading[self.depth] = id;
        self.loading_scopes[self.depth] = scope;
        self.depth += 1;
        Ok(true)
    }

    fn pop(&mut self) {
        self.depth -= 1;
    }
}

pub const LINKS: usize = 2048;
const REEXPORTS: u32 = 8;

const ALIASES: usize = 16;

#[derive(Clone, Copy)]
pub struct Aliases {
    names: [(u32, u32, u32); ALIASES],
    count: usize,
}

impl Aliases {
    pub(crate) fn new() -> Aliases {
        Aliases {
            names: [(0, 0, 0); ALIASES],
            count: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Links {
    names: [(u32, u32); LINKS],
    count: usize,
}

impl Links {
    pub(crate) fn new() -> Links {
        Links {
            names: [(0, 0); LINKS],
            count: 0,
        }
    }
}

pub const NO_SPELLING: u32 = u32::MAX;

pub const PRIVATE: u32 = u32::MAX - 1;

fn local_of(name: u32, alias: u32) -> u32 {
    if alias != NO_SPELLING { alias } else { name }
}

impl Check {
    pub(crate) fn spell(&mut self, system: &mut System, word: &[u8]) -> Result<u32, Error> {
        let n = self
            .spelled
            .add(system, &self.directory[..self.directory_length], word)
            .map_err(window)?;
        Ok(n.index)
    }

    pub(crate) fn spelled_as(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<Option<u32>, Error> {
        match self.spelled.find(system, word).map_err(window)? {
            Some(n) => Ok(Some(n.index)),
            None => Ok(None),
        }
    }

    pub(crate) fn spelling(
        &mut self,
        system: &mut System,
        id: u32,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        let n = self
            .spelled
            .get(system, cap_common::text::name::Name { index: id }, out)
            .map_err(window)?;
        Ok(n.min(NAME_BYTES))
    }

    fn alias_find(
        &mut self,
        system: &mut System,
        scope: u32,
        alias: &[u8],
        out: &mut [u8; NAME_BYTES],
    ) -> Result<Option<usize>, Error> {
        let id = match self.spelled_as(system, alias)? {
            Some(id) => id,
            None => return Ok(None),
        };
        let mut i = 0;
        while i < self.aliases.count {
            let (s, a, m) = self.aliases.names[i];
            if s == scope && a == id {
                return Ok(Some(self.spelling(system, m, out)?));
            }
            i += 1;
        }
        Ok(None)
    }

    fn alias_add(
        &mut self,
        system: &mut System,
        scope: u32,
        alias: &[u8],
        module: &[u8],
    ) -> Result<bool, Error> {
        if self.aliases.count == ALIASES {
            return Ok(false);
        }
        let a = self.spell(system, alias)?;
        let m = self.spell(system, module)?;
        self.aliases.names[self.aliases.count] = (scope, a, m);
        self.aliases.count += 1;
        Ok(true)
    }

    fn link_add(&mut self, system: &mut System, local: &[u8], own: &[u8]) -> Result<bool, Error> {
        let l = self.spell(system, local)?;
        let o = self.spell(system, own)?;
        let mut i = 0;
        while i < self.links.count {
            if self.links.names[i].0 == l {
                self.links.names[i].1 = o;
                return Ok(true);
            }
            i += 1;
        }
        if self.links.count == LINKS {
            return Ok(false);
        }
        self.links.names[self.links.count] = (l, o);
        self.links.count += 1;
        Ok(true)
    }

    pub fn link_set(
        &mut self,
        system: &mut System,
        local: &[u8],
        own: &[u8],
    ) -> Result<bool, Error> {
        self.link_add(system, local, own)
    }

    pub fn link_find(
        &mut self,
        system: &mut System,
        local: &[u8],
        out: &mut [u8; NAME_BYTES],
    ) -> Result<Option<usize>, Error> {
        let id = match self.spelled_as(system, local)? {
            Some(id) => id,
            None => return Ok(None),
        };
        let mut i = 0;
        while i < self.links.count {
            let (l, o) = self.links.names[i];
            if l == id {
                return Ok(Some(self.spelling(system, o, out)?));
            }
            i += 1;
        }
        Ok(None)
    }
}

pub struct Opened {
    pub filter: Filter,
    file: File,
    sink: File,
    parked: bool,
    saved: [u8; crate::report::FILE],
    saved_length: usize,
    outer: u32,
    pub scope: u32,
}

pub struct Interface {
    pub opened: Opened,
    names: [u32; NAMES],
    aliases: [u32; NAMES],
    at_nodes: [u32; NAMES],
    found: [bool; NAMES],
    clash: [bool; NAMES],
    count: usize,
    pending: usize,
    module: u32,
    path: [u8; PATH],
    path_length: usize,
    pub head: crate::shape::word::Word,
    pub original: u32,
}

fn declared_name(
    system: &mut System,
    nodes: &mut Nodes,
    out: &mut [u8; NAME_BYTES],
    values: bool,
) -> Result<usize, Error> {
    let root = nodes.get(system, 0)?;
    if root.kind != Kind::List || root.first == NO_NODE {
        return Ok(0);
    }
    let mut h = [0u8; NAME_BYTES];
    let hl = form_head(system, nodes, root.first, &mut h)?;
    let value = values && (&h[..hl] == b"defconst" || &h[..hl] == b"defglobal");
    if &h[..hl] != b"declare" && &h[..hl] != b"extern" && !value {
        return Ok(0);
    }
    let name_at = nodes.get(system, root.first)?.next;
    word(system, nodes, name_at, out)
}

fn imported_as(
    system: &mut System,
    nodes: &mut Nodes,
    name: &[u8],
    module: &mut [u8; NAME_BYTES],
    own: &mut [u8; NAME_BYTES],
) -> Result<Option<(usize, usize)>, Error> {
    let root = nodes.get(system, 0)?;
    if root.kind != Kind::List || root.first == NO_NODE {
        return Ok(None);
    }
    let mut h = [0u8; NAME_BYTES];
    let hl = word(system, nodes, root.first, &mut h)?;
    let name_at = nodes.get(system, root.first)?.next;
    if &h[..hl] != b"import" || name_at == NO_NODE {
        return Ok(None);
    }
    let list = crate::shape::shape::import_parts(system, nodes, name_at)?.0;
    if list == NO_NODE {
        return Ok(None);
    }
    let mut at = nodes.get(system, list)?.first;
    while at != NO_NODE {
        let mut t = [0u8; NAME_BYTES];
        let tl = word(system, nodes, at, &mut t)?;
        let mut local = t;
        let mut ll = tl;
        at = nodes.get(system, at)?.next;
        let mut a = [0u8; NAME_BYTES];
        if word(system, nodes, at, &mut a)? == 3 && &a[..3] == b":as" {
            at = nodes.get(system, at)?.next;
            ll = word(system, nodes, at, &mut local)?;
            if at != NO_NODE {
                at = nodes.get(system, at)?.next;
            }
        }
        if tl > 0 && &local[..ll] == name {
            let ml = word(system, nodes, name_at, module)?;
            own[..tl].copy_from_slice(&t[..tl]);
            return Ok(Some((ml, tl)));
        }
    }
    Ok(None)
}

fn form_head(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let n = word(system, nodes, at, out)?;
    if &out[..n] != b"def" {
        return Ok(n);
    }
    let root = nodes.get(system, at)?.parent;
    let name: &[u8] = if crate::shape::shape::is_const_def(system, nodes, root)? {
        b"defconst"
    } else {
        b"defglobal"
    };
    out[..name.len()].copy_from_slice(name);
    Ok(name.len())
}

fn word(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    if at == NO_NODE {
        return Ok(0);
    }
    let n = nodes.get(system, at)?;
    if n.kind != Kind::Symbol {
        return Ok(0);
    }
    text(system, nodes, &n, out)
}

impl Check {
    pub(crate) fn import_interface(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let mut it = match self.interface_open(system, nodes, name, report)? {
            Some(it) => it,
            None => return Ok(false),
        };
        let mut result = Ok(());
        loop {
            match self.interface_next(system, &mut it, report) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            let mut kept = Kept::new();
            if let Err(e) = self.top(system, &mut it.opened.filter.nodes, 0, report, &mut kept) {
                result = Err(e);
                break;
            }
        }
        self.interface_close(system, nodes, it, report)?;
        match result {
            Ok(()) => Ok(true),
            Err(e) => Err(e),
        }
    }

    fn read_modules(&mut self, system: &mut System) -> Result<(), Error> {
        if self.inputs.modules_read {
            return Ok(());
        }
        self.inputs.modules_read = true;
        let mut i = 0;
        while i < self.inputs.count {
            let mut name = [0u8; NAME_BYTES];
            let mut nl = 0;
            if let Some(mut o) = self.open_file(system, i)? {
                if o.filter.next(system).unwrap_or(false) {
                    let fnodes = &mut o.filter.nodes;
                    let root = fnodes.get(system, 0)?;
                    if root.kind == Kind::List && root.first != NO_NODE {
                        let head = fnodes.get(system, root.first)?;
                        if fnodes.is(system, &head, b"ns")? {
                            nl = word(system, fnodes, head.next, &mut name)?;
                        }
                    }
                }
                self.close_file(system, o);
            }
            let at = self.inputs.module_starts[i] as usize;
            let n = if at + nl > MODULES { 0 } else { nl };
            self.inputs.modules[at..at + n].copy_from_slice(&name[..n]);
            self.inputs.module_starts[i + 1] = (at + n) as u32;
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn module_of_scope(&self, scope: u32, out: &mut [u8; NAME_BYTES]) -> usize {
        let i = (scope as usize).saturating_sub(1);
        if !self.inputs.modules_read || i >= self.inputs.count {
            return 0;
        }
        let from = self.inputs.module_starts[i] as usize;
        let to = self.inputs.module_starts[i + 1] as usize;
        let n = (to - from).min(NAME_BYTES);
        out[..n].copy_from_slice(&self.inputs.modules[from..from + n]);
        n
    }

    pub fn scope_of(&mut self, system: &mut System, module: &[u8]) -> Result<Option<u32>, Error> {
        if let Some(s) = self.module_scope(system, module)? {
            return Ok(Some(s));
        }
        let mut m = [0u8; NAME_BYTES];
        let scope = self.types.scope;
        match self.alias_find(system, scope, module, &mut m)? {
            Some(ml) => self.module_scope(system, &m[..ml]),
            None => Ok(None),
        }
    }

    pub(crate) fn note_own_module(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
    ) -> Result<(), Error> {
        if name != NO_NODE {
            let mut m = [0u8; NAME_BYTES];
            let n = nodes.get(system, name)?;
            let ml = text(system, nodes, &n, &mut m)?;
            self.own_module = self.spell(system, &m[..ml])?;
        }
        Ok(())
    }

    fn type_scope_of(&mut self, system: &mut System, module: &[u8]) -> Result<Option<u32>, Error> {
        if self.own_module != NO_SPELLING
            && self.spelled_as(system, module)? == Some(self.own_module)
        {
            return Ok(Some(0));
        }
        self.scope_of(system, module)
    }

    fn own_type(&mut self, system: &mut System, name: &[u8]) -> Result<Option<Ty>, Error> {
        if self.types.user_in(system, PRIVATE, name)?.is_some() {
            return Ok(None);
        }
        self.types.user_in(system, 0, name)
    }

    fn module_scope(&mut self, system: &mut System, module: &[u8]) -> Result<Option<u32>, Error> {
        self.read_modules(system)?;
        let mut i = 0;
        while i < self.inputs.count {
            let from = self.inputs.module_starts[i] as usize;
            let to = self.inputs.module_starts[i + 1] as usize;
            if to > from && &self.inputs.modules[from..to] == module {
                return Ok(Some(i as u32 + 1));
            }
            i += 1;
        }
        Ok(None)
    }

    fn open_file(&mut self, system: &mut System, i: usize) -> Result<Option<Opened>, Error> {
        let mut path = [0u8; PATH];
        let pl = self.inputs.interface(i, &mut path);
        let file = match system.open(&path[..pl], Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(None),
        };
        let dl = self.directory_length;
        let mut directory = [0u8; 1024];
        directory[..dl].copy_from_slice(&self.directory[..dl]);
        let sink = match system.open(&directory[..dl], Access::Temporary) {
            Ok(f) => f,
            Err(_) => {
                system.close(file);
                return Ok(None);
            }
        };
        let filter = Filter::new(system, &directory[..dl], file, None, sink, 2)?;
        Ok(Some(Opened {
            filter,
            file,
            sink,
            parked: false,
            saved: [0; crate::report::FILE],
            saved_length: 0,
            outer: self.types.scope,
            scope: self.types.scope,
        }))
    }

    fn close_file(&mut self, system: &mut System, mut o: Opened) {
        let _ = o.filter.finish(system);
        system.close(o.file);
        system.close(o.sink);
    }

    fn enter(
        &mut self,
        system: &mut System,
        scope: u32,
        report: &mut Report,
    ) -> Result<Option<Opened>, Error> {
        let i = (scope - 1) as usize;
        let mut o = match self.open_file(system, i)? {
            Some(o) => o,
            None => {
                let mut path = [0u8; PATH];
                let pl = self.inputs.interface(i, &mut path);
                report.bare(system, b"C006", &path[..pl]);
                return Ok(None);
            }
        };
        let _ = o.filter.next(system);
        o.scope = scope;
        if self.facts.is_some() {
            self.parked_facts = self.facts.take();
            o.parked = true;
        }
        o.saved_length = report.file(&mut o.saved);
        let mut path = [0u8; PATH];
        let pl = self.inputs.interface(i, &mut path);
        report.set_file(&path[..pl]);
        self.types.scope = scope;
        Ok(Some(o))
    }

    fn leave(&mut self, system: &mut System, mut o: Opened, report: &mut Report) {
        report.set_file(&o.saved[..o.saved_length]);
        if o.parked {
            self.facts = self.parked_facts.take();
            o.parked = false;
        }
        self.types.scope = o.outer;
        self.close_file(system, o);
    }

    fn index_scope(
        &mut self,
        system: &mut System,
        scope: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let i = (scope - 1) as usize;
        if self.scopes.indexed[i / 64] & (1 << (i % 64)) != 0 {
            return Ok(());
        }
        self.scopes.indexed[i / 64] |= 1 << (i % 64);
        let mut o = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => return Ok(()),
        };
        let mut result = Ok(());
        loop {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            let nodes = &mut o.filter.nodes;
            let root = nodes.get(system, 0)?;
            if root.kind != Kind::List || root.first == NO_NODE {
                continue;
            }
            let mut h = [0u8; NAME_BYTES];
            let hl = form_head(system, nodes, root.first, &mut h)?;
            let name_at = nodes.get(system, root.first)?.next;
            let mut t = [0u8; NAME_BYTES];
            if TYPES.contains(&&h[..hl]) || &h[..hl] == b"defconst" {
                let tl = word(system, nodes, name_at, &mut t)?;
                self.scopes.add(system, scope, &t[..tl])?;
            } else if &h[..hl] == b"import" && name_at != NO_NODE {
                let list = crate::shape::shape::import_parts(system, nodes, name_at)?.0;
                if list == NO_NODE {
                    continue;
                }
                let mut at = nodes.get(system, list)?.first;
                while at != NO_NODE {
                    let mut tl = word(system, nodes, at, &mut t)?;
                    at = nodes.get(system, at)?.next;
                    let mut a = [0u8; NAME_BYTES];
                    if word(system, nodes, at, &mut a)? == 3 && &a[..3] == b":as" {
                        at = nodes.get(system, at)?.next;
                        tl = word(system, nodes, at, &mut t)?;
                        if at != NO_NODE {
                            at = nodes.get(system, at)?.next;
                        }
                    }
                    if tl > 0 {
                        self.scopes.add(system, scope, &t[..tl])?;
                    }
                }
            }
        }
        self.leave(system, o, report);
        result
    }

    pub(crate) fn find_method(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        name: &[u8],
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.find_member(system, nodes, at, name, false, report)
    }

    pub(crate) fn find_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        name: &[u8],
        values: bool,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if self.inputs.count == 0 {
            return Ok(false);
        }
        let mut dot = name.len();
        while dot > 0 && name[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < 2 || dot == name.len() || name.contains(&b'/') {
            return Ok(false);
        }
        let x = &name[..dot - 1];
        let method = &name[dot - 1..];
        if let Some(s) = self.scope_of(system, x)? {
            return self.module_member(system, s, name, &name[dot..], values, report);
        }
        let mut split = dot - 1;
        while split > 0 {
            split -= 1;
            if name[split] == b'.'
                && split > 0
                && let Some(s) = self.scope_of(system, &name[..split])?
                && self.module_member(system, s, name, &name[split + 1..], values, report)?
            {
                return Ok(true);
            }
        }
        let scope = self.types.scope;
        if self.types.user_in(system, scope, x)?.is_none() {
            self.resolve(system, scope, x, report)?;
        }
        let ty = match self.types.user_in(system, scope, x)? {
            Some(t) => t,
            None => return Ok(false),
        };
        let mut found = 0u32;
        let mut form = 0u32;
        let mut own = [0u8; NAME_BYTES];
        let mut own_length = 0;
        let mut others = 0;
        let mut other = 0u32;
        let mut i = 0;
        while i < self.inputs.count {
            let s = i as u32 + 1;
            i += 1;
            let mut o = match self.enter(system, s, report)? {
                Some(o) => o,
                None => continue,
            };
            let mut k = 0u32;
            let mut result = Ok(());
            loop {
                match o.filter.next(system) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
                k += 1;
                let mut t = [0u8; NAME_BYTES];
                let tl = match declared_name(system, &mut o.filter.nodes, &mut t, values) {
                    Ok(l) => l,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                };
                if tl <= method.len() || &t[tl - method.len()..tl] != method {
                    continue;
                }
                let y = &t[..tl - method.len()];
                let mut same = false;
                if let Err(e) = self.same_type(system, s, y, ty, &mut same, report) {
                    result = Err(e);
                    break;
                }
                if !same {
                    continue;
                }
                if found == 0 {
                    found = s;
                    form = k;
                    own[..tl].copy_from_slice(&t[..tl]);
                    own_length = tl;
                } else {
                    others += 1;
                    other = s;
                }
            }
            self.leave(system, o, report);
            result?;
        }
        if found == 0 {
            return Ok(false);
        }
        if others > 0 {
            let mut a = [0u8; NAME_BYTES];
            let al = self.module_of_scope(found, &mut a);
            let mut b = [0u8; NAME_BYTES];
            let bl = self.module_of_scope(other, &mut b);
            let mut m = Message::new();
            m.put(b"`")
                .put(name)
                .put(b"` is declared for one type by two interfaces, of `")
                .put(&a[..al])
                .put(b"` and `")
                .put(&b[..bl])
                .put(b"`; a type has one method of a name");
            report.error(system, nodes, b"E002", at, m.get());
        }
        self.load_declaration(system, found, form, name, &own[..own_length], report)?;
        Ok(true)
    }

    fn module_member(
        &mut self,
        system: &mut System,
        scope: u32,
        local: &[u8],
        own: &[u8],
        values: bool,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let mut o = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => return Ok(false),
        };
        let mut k = 0u32;
        let mut form = 0u32;
        let mut result = Ok(());
        loop {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            k += 1;
            let mut t = [0u8; NAME_BYTES];
            match declared_name(system, &mut o.filter.nodes, &mut t, values) {
                Ok(l) if &t[..l] == own => {
                    form = k;
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.leave(system, o, report);
        result?;
        if form == 0 {
            return Ok(false);
        }
        self.load_declaration(system, scope, form, local, own, report)?;
        Ok(true)
    }

    fn same_type(
        &mut self,
        system: &mut System,
        scope: u32,
        y: &[u8],
        ty: crate::types::info::Ty,
        same: &mut bool,
        report: &mut Report,
    ) -> Result<(), Error> {
        if y.is_empty() || Types::is_built_in(y) {
            return Ok(());
        }
        if self.types.user_in(system, scope, y)?.is_none() {
            self.resolve(system, scope, y, report)?;
        }
        *same = self.types.user_in(system, scope, y)? == Some(ty);
        Ok(())
    }

    fn load_declaration(
        &mut self,
        system: &mut System,
        scope: u32,
        form: u32,
        local: &[u8],
        own: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut o = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => return Ok(()),
        };
        let mut k = 0;
        let mut result = Ok(());
        while k < form {
            match o.filter.next(system) {
                Ok(true) => k += 1,
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        if result.is_ok() && k == form {
            result = self.declare_as(system, &mut o.filter.nodes, scope, local, own, report);
        }
        self.leave(system, o, report);
        result
    }

    fn declare_as(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        scope: u32,
        local: &[u8],
        own: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        crate::shape::shape::normalise_def(system, nodes, 0)?;
        let root = nodes.get(system, 0)?;
        let head_node = nodes.get(system, root.first)?;
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head_node, &mut hb)?;
        let name_at = head_node.next;
        let attrs_at = nodes.get(system, name_at)?.next;
        let is_extern = &hb[..hl] == b"extern";
        let is_value = &hb[..hl] == b"declare"
            || &hb[..hl] == b"def"
            || &hb[..hl] == b"defconst"
            || &hb[..hl] == b"defglobal";
        let unmangled = is_extern || has_unmangled_attr(system, nodes, attrs_at)?;
        let mut qual = [0u8; NAME_BYTES];
        let mut mod_buf = [0u8; NAME_BYTES];
        let ql = if is_value && !unmangled && scope > 0 {
            let ml = self.inputs.module_of((scope - 1) as usize, &mut mod_buf);
            qualify_symbol(&mod_buf[..ml], own, &mut qual)
        } else {
            None
        };
        if local != own {
            let mut n = nodes.get(system, name_at)?;
            n.text = nodes.add_value(system, local)?;
            n.text_length = local.len() as u64;
            nodes.set(system, name_at, &n)?;
        }
        let target: &[u8] = match ql {
            Some(len) => &qual[..len],
            None => own,
        };
        if (local != target || is_extern || unmangled) && !self.link_add(system, local, target)? {
            let mut m = Message::new();
            m.put(b"`")
                .put(local)
                .put(b"` would link to `")
                .put(target)
                .put(b"`, past 2048 such names");
            report.bare(system, b"R010", m.get());
            return Ok(());
        }
        self.prefetch(system, nodes, 0, scope, report)?;
        if self.deferring && self.missing_own_type {
            return Ok(());
        }
        let mut kept = Kept::new();
        self.top(system, nodes, 0, report, &mut kept)
    }

    fn reexported(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
        local: &[u8],
        depth: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if depth == REEXPORTS {
            return Ok(false);
        }
        let mut module = [0u8; NAME_BYTES];
        let mut ml = 0;
        let mut own = [0u8; NAME_BYTES];
        let mut ol = 0;
        let mut o = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => return Ok(false),
        };
        let mut result = Ok(());
        while ml == 0 {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            match imported_as(system, &mut o.filter.nodes, name, &mut module, &mut own) {
                Ok(Some((m, n))) => {
                    ml = m;
                    ol = n;
                }
                Ok(None) => {}
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.leave(system, o, report);
        result?;
        if ml == 0 {
            return Ok(false);
        }
        let from = match self.scope_of(system, &module[..ml])? {
            Some(s) => s,
            None => return Ok(false),
        };
        let mut o = match self.enter(system, from, report)? {
            Some(o) => o,
            None => return Ok(false),
        };
        let mut form = 0u32;
        let mut k = 0u32;
        let mut result = Ok(());
        loop {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            k += 1;
            let mut t = [0u8; NAME_BYTES];
            match declared_name(system, &mut o.filter.nodes, &mut t, true) {
                Ok(l) if l > 0 && t[..l] == own[..ol] => {
                    form = k;
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.leave(system, o, report);
        result?;
        if form == 0 {
            return self.reexported(system, from, &own[..ol], local, depth + 1, report);
        }
        self.load_declaration(system, from, form, local, &own[..ol], report)?;
        Ok(true)
    }

    pub fn resolve(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
        report: &mut Report,
    ) -> Result<bool, Error> {
        if let Some(ty) = self.types.user_in(system, scope, name)?
            && self.types.info(system, ty)?.complete
        {
            return Ok(true);
        }
        if self.types.constant_in(system, scope, name)?.is_some() {
            return Ok(true);
        }
        if Types::is_built_in(name) {
            return Ok(false);
        }
        let mut dot = name.len();
        while dot > 0 && name[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot > 1 && dot < name.len() {
            let from = match self.type_scope_of(system, &name[..dot - 1])? {
                Some(s) => s,
                None => return Ok(false),
            };
            if from == 0 {
                return self.own_bound(system, scope, name, &name[dot..]);
            }
            if !self.resolve(system, from, &name[dot..], report)? {
                return Ok(false);
            }
            if let Some(ty) = self.types.user_in(system, from, &name[dot..])? {
                self.types.set_user_in(system, scope, name, ty)?;
                return Ok(true);
            }
            if let Some(v) = self.types.constant_in(system, from, &name[dot..])? {
                self.types.set_constant_in(system, scope, name, v)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if scope == 0 {
            return Ok(false);
        }
        self.index_scope(system, scope, report)?;
        if !self.scopes.has(system, scope, name)? || self.scopes.is_loading(system, scope, name)? {
            return Ok(false);
        }
        if !self.scopes.push(system, scope, name)? {
            let mut m = Message::new();
            m.put(b"type `")
                .put(name)
                .put(b"` needs more than 64 nested loads of types from interfaces (each interface loading a type of the next); import it more directly");
            report.bare(system, b"R010", m.get());
            return Ok(false);
        }
        let mut o = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => {
                self.scopes.pop();
                return Ok(false);
            }
        };
        let mut found = false;
        let mut result = Ok(());
        while !found {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            match self.resolve_form(system, &mut o.filter.nodes, scope, name, report) {
                Ok(f) => found = f,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.leave(system, o, report);
        self.scopes.pop();
        result?;
        Ok(found)
    }

    fn own_bound(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
        own: &[u8],
    ) -> Result<bool, Error> {
        let ty = if scope == 0 {
            self.types.user_in(system, 0, own)?
        } else {
            self.own_type(system, own)?
        };
        if let Some(ty) = ty {
            self.types.set_user_in(system, scope, name, ty)?;
            return Ok(true);
        }
        if let Some(v) = self.types.constant_in(system, 0, own)? {
            self.types.set_constant_in(system, scope, name, v)?;
            return Ok(true);
        }
        if scope != 0 {
            self.missing_own_type = true;
        }
        Ok(false)
    }

    fn resolve_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        scope: u32,
        name: &[u8],
        report: &mut Report,
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        if root.kind != Kind::List || root.first == NO_NODE {
            return Ok(false);
        }
        let mut h = [0u8; NAME_BYTES];
        let hl = form_head(system, nodes, root.first, &mut h)?;
        let name_at = nodes.get(system, root.first)?.next;
        let mut t = [0u8; NAME_BYTES];
        if TYPES.contains(&&h[..hl]) {
            let tl = word(system, nodes, name_at, &mut t)?;
            if &t[..tl] != name {
                return Ok(false);
            }
            if &h[..hl] == b"record" || &h[..hl] == b"union" {
                let _ = self.types.declare_record(system, nodes, name_at)?;
            }
            self.prefetch(system, nodes, 0, scope, report)?;
            if self.deferring && self.missing_own_type {
                return Ok(false);
            }
            let mut kept = Kept::new();
            self.top(system, nodes, 0, report, &mut kept)?;
            return Ok(true);
        }
        if &h[..hl] == b"defconst" {
            let tl = word(system, nodes, name_at, &mut t)?;
            if &t[..tl] != name {
                return Ok(false);
            }
            let ty = nodes.get(system, name_at)?.next;
            if ty != NO_NODE {
                let expr = nodes.get(system, ty)?.next;
                if expr != NO_NODE {
                    self.prefetch(system, nodes, expr, scope, report)?;
                }
                if expr != NO_NODE
                    && let Some(v) = self.amount(system, nodes, expr)?
                    && v <= u64::MAX as u128
                {
                    self.types.set_constant_in(system, scope, name, v as u64)?;
                }
            }
            return Ok(true);
        }
        if &h[..hl] != b"import" || name_at == NO_NODE {
            return Ok(false);
        }
        let mut m = [0u8; NAME_BYTES];
        let ml = word(system, nodes, name_at, &mut m)?;
        let list = crate::shape::shape::import_parts(system, nodes, name_at)?.0;
        if list == NO_NODE {
            return Ok(false);
        }
        let mut at = nodes.get(system, list)?.first;
        while at != NO_NODE {
            let tl = word(system, nodes, at, &mut t)?;
            let mut local = t;
            let mut ll = tl;
            at = nodes.get(system, at)?.next;
            let mut a = [0u8; NAME_BYTES];
            if word(system, nodes, at, &mut a)? == 3 && &a[..3] == b":as" {
                at = nodes.get(system, at)?.next;
                ll = word(system, nodes, at, &mut local)?;
                if at != NO_NODE {
                    at = nodes.get(system, at)?.next;
                }
            }
            if &local[..ll] != name {
                continue;
            }
            let from = match self.type_scope_of(system, &m[..ml])? {
                Some(s) => s,
                None => return Ok(false),
            };
            if from == 0 {
                return self.own_bound(system, scope, name, &t[..tl]);
            }
            if !self.resolve(system, from, &t[..tl], report)? {
                return Ok(false);
            }
            if let Some(ty) = self.types.user_in(system, from, &t[..tl])? {
                self.types.set_user_in(system, scope, name, ty)?;
                return Ok(true);
            }
            if let Some(v) = self.types.constant_in(system, from, &t[..tl])? {
                self.types.set_constant_in(system, scope, name, v)?;
                return Ok(true);
            }
            return Ok(false);
        }
        Ok(false)
    }

    pub(crate) fn prefetch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        scope: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut at = at;
        while at != NO_NODE {
            let n = nodes.get(system, at)?;
            if n.kind == Kind::List {
                self.prefetch(system, nodes, n.first, scope, report)?;
            } else if n.kind == Kind::Symbol {
                let mut t = [0u8; NAME_BYTES];
                let tl = text(system, nodes, &n, &mut t)?;
                if tl > 0 && t[0] != b':' && !Types::is_built_in(&t[..tl]) {
                    let loaded = match self.types.user_in(system, scope, &t[..tl])? {
                        Some(ty) => self.types.info(system, ty)?.complete,
                        None => self.types.constant_in(system, scope, &t[..tl])?.is_some(),
                    };
                    if !loaded {
                        self.resolve(system, scope, &t[..tl], report)?;
                    }
                }
            }
            if at == 0 {
                break;
            }
            at = n.next;
        }
        Ok(())
    }

    fn note_alias(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        alias: u32,
        module: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        let an = nodes.get(system, alias)?;
        let mut a = [0u8; NAME_BYTES];
        let al = text(system, nodes, &an, &mut a)?;
        let scope = self.types.scope;
        let mut m = [0u8; NAME_BYTES];
        let clash = match self.alias_find(system, scope, &a[..al], &mut m)? {
            Some(ml) => &m[..ml] != module,
            None => self.module_scope(system, &a[..al])?.is_some(),
        };
        if clash {
            let mut e = Message::new();
            e.put(b"`")
                .put(&a[..al])
                .put(b"` already names a module; an alias names one module, and no module is named by another's alias");
            report.error(system, nodes, b"E002", alias, e.get());
            return Ok(());
        }
        if self.alias_find(system, scope, &a[..al], &mut m)?.is_none()
            && !self.alias_add(system, scope, &a[..al], module)?
        {
            let mut e = Message::new();
            e.put(b"`")
                .put(&a[..al])
                .put(b"`: more than 16 module aliases");
            report.error(system, nodes, b"R010", alias, e.get());
        }
        Ok(())
    }

    pub fn interface_open(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        report: &mut Report,
    ) -> Result<Option<Interface>, Error> {
        if self.inputs.count == 0 {
            return Ok(None);
        }
        let mn = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let ml = text(system, nodes, &mn, &mut t)?;
        let scope = match self.scope_of(system, &t[..ml])? {
            Some(s) => s,
            None => return Ok(None),
        };
        let module = self.spell(system, &t[..ml])?;
        let alias = crate::shape::shape::import_parts(system, nodes, name)?.1;
        if alias != NO_NODE {
            self.note_alias(system, nodes, alias, &t[..ml], report)?;
        }
        let mut path = [0u8; PATH];
        let pl = self.inputs.interface((scope - 1) as usize, &mut path);
        let opened = match self.enter(system, scope, report)? {
            Some(o) => o,
            None => return Ok(None),
        };
        let mut it = Interface {
            opened,
            names: [NO_SPELLING; NAMES],
            aliases: [NO_SPELLING; NAMES],
            at_nodes: [NO_NODE; NAMES],
            found: [false; NAMES],
            clash: [false; NAMES],
            count: 0,
            pending: 0,
            module,
            path,
            path_length: pl,
            head: crate::shape::word::Word::empty(),
            original: NO_SPELLING,
        };
        let names = crate::shape::shape::import_parts(system, nodes, name)?.0;
        let list = nodes.get(system, names)?;
        let mut at = list.first;
        while at != NO_NODE && it.count < NAMES {
            let k = it.count;
            let n = nodes.get(system, at)?;
            let l = text(system, nodes, &n, &mut t)?;
            it.names[k] = self.spell(system, &t[..l])?;
            it.at_nodes[k] = at;
            at = n.next;
            let is_as = if at == NO_NODE {
                false
            } else {
                let an = nodes.get(system, at)?;
                nodes.is(system, &an, b":as")?
            };
            if is_as {
                let a = nodes.get(system, at)?.next;
                at = NO_NODE;
                if a != NO_NODE {
                    let an = nodes.get(system, a)?;
                    let l = text(system, nodes, &an, &mut t)?;
                    if l > 0 {
                        it.aliases[k] = self.spell(system, &t[..l])?;
                    }
                    at = an.next;
                }
            }
            it.count += 1;
        }
        Ok(Some(it))
    }

    fn give_name(
        &mut self,
        system: &mut System,
        it: &mut Interface,
        k: usize,
    ) -> Result<(), Error> {
        let scope = it.opened.scope;
        let mut t = [0u8; NAME_BYTES];
        let l = self.spelling(system, it.names[k], &mut t)?;
        let ty = match self.types.user_in(system, scope, &t[..l])? {
            Some(ty) => ty,
            None => return Ok(()),
        };
        let local = local_of(it.names[k], it.aliases[k]);
        let ll = self.spelling(system, local, &mut t)?;
        let outer = it.opened.outer;
        match self.types.user_in(system, outer, &t[..ll])? {
            Some(other) if other != ty => it.clash[k] = true,
            _ => self.types.set_user_in(system, outer, &t[..ll], ty)?,
        }
        Ok(())
    }

    pub fn interface_next(
        &mut self,
        system: &mut System,
        it: &mut Interface,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if it.pending > 0 {
            let k = it.pending - 1;
            it.pending = 0;
            self.give_name(system, it, k)?;
        }
        let scope = it.opened.scope;
        loop {
            match it.opened.filter.next(system) {
                Ok(true) => {}
                Ok(false) => return Ok(false),
                Err(e) => return Err(e),
            }
            let nodes = &mut it.opened.filter.nodes;
            let root = nodes.get(system, 0)?;
            if root.kind != Kind::List || root.first == NO_NODE {
                continue;
            }
            let mut head = nodes.get(system, root.first)?;
            let mut t = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &head, &mut t)?;
            let hl = if &t[..hl] == b"def" {
                let hl = form_head(system, nodes, root.first, &mut t)?;
                head = nodes.get(system, root.first)?;
                hl
            } else {
                hl
            };
            it.head = crate::shape::word::Word::new(&t[..hl])
                .unwrap_or(crate::shape::word::Word::empty());
            let h = it.head.get();
            if !DECLARING.contains(&h) || head.next == NO_NODE {
                continue;
            }
            let is_type = TYPES.contains(&h);
            let is_function = h == b"declare" || h == b"extern";
            let is_constant = h == b"defconst";
            let is_record = h == b"record" || h == b"union";
            let name_at = head.next;
            let nn = nodes.get(system, name_at)?;
            if cap_common::lisp::shape::is_private(system, nodes, nn.next)? {
                continue;
            }
            let tl = text(system, nodes, &nn, &mut t)?;
            let mut dot = 0;
            let mut ns = 0;
            while dot < tl && t[dot] != b'.' {
                if t[dot] == b'/' {
                    ns = dot + 1;
                }
                dot += 1;
            }
            let mut k = it.count;
            if let Some(id) = self.spelled_as(system, &t[..tl])? {
                k = 0;
                while k < it.count && (it.found[k] || it.names[k] != id) {
                    k += 1;
                }
            }
            let mut method = false;
            if k == it.count
                && (is_function || is_constant)
                && dot < tl
                && let Some(id) = self.spelled_as(system, &t[ns..dot])?
            {
                k = 0;
                while k < it.count && it.names[k] != id {
                    k += 1;
                }
                method = k < it.count;
            }
            if k == it.count {
                continue;
            }
            it.original = NO_SPELLING;
            let nodes = &mut it.opened.filter.nodes;
            if method {
                if it.aliases[k] != NO_SPELLING {
                    let mut alias = [0u8; NAME_BYTES];
                    let al = self.spelling(system, it.aliases[k], &mut alias)?;
                    let rl = ns + al + tl - dot;
                    if rl > NAME_BYTES {
                        report.bare(
                            system,
                            b"E002",
                            b"an import's alias makes a method name longer than 260 bytes; use a shorter alias",
                        );
                        continue;
                    }
                    let mut renamed_text = [0u8; NAME_BYTES];
                    renamed_text[..ns].copy_from_slice(&t[..ns]);
                    renamed_text[ns..ns + al].copy_from_slice(&alias[..al]);
                    renamed_text[ns + al..rl].copy_from_slice(&t[dot..tl]);
                    it.original = self.spell(system, &t[..tl])?;
                    let mut renamed = nn;
                    renamed.text = nodes.add_value(system, &renamed_text[..rl])?;
                    renamed.text_length = rl as u64;
                    nodes.set(system, name_at, &renamed)?;
                }
            } else {
                it.found[k] = true;
                if is_type {
                    if let Some(ty) = self.types.user_in(system, scope, &t[..tl])?
                        && self.types.info(system, ty)?.complete
                    {
                        self.give_name(system, it, k)?;
                        continue;
                    }
                    it.pending = k + 1;
                } else if it.aliases[k] != NO_SPELLING {
                    it.original = self.spell(system, &t[..tl])?;
                    let mut alias = [0u8; NAME_BYTES];
                    let al = self.spelling(system, it.aliases[k], &mut alias)?;
                    let mut renamed = nn;
                    renamed.text = nodes.add_value(system, &alias[..al])?;
                    renamed.text_length = al as u64;
                    nodes.set(system, name_at, &renamed)?;
                }
            }
            let pushed = is_type && self.scopes.push(system, scope, &t[..tl])?;
            if is_function || is_constant || h == b"def" || h == b"defglobal" {
                let nodes = &mut it.opened.filter.nodes;
                let cur_nn = nodes.get(system, name_at)?;
                let mut local_buf = [0u8; NAME_BYTES];
                let local_len = text(system, nodes, &cur_nn, &mut local_buf)?;
                let unmangled = h == b"extern" || has_unmangled_attr(system, nodes, cur_nn.next)?;
                let mut qual = [0u8; NAME_BYTES];
                let mut mod_buf = [0u8; NAME_BYTES];
                let ql = if !unmangled && scope > 0 {
                    let ml = self.inputs.module_of((scope - 1) as usize, &mut mod_buf);
                    qualify_symbol(&mod_buf[..ml], &t[..tl], &mut qual)
                } else {
                    None
                };
                if let Some(len) = ql {
                    let _ = self.link_add(system, &local_buf[..local_len], &qual[..len])?;
                    it.original = NO_SPELLING;
                } else if unmangled {
                    let _ = self.link_add(system, &local_buf[..local_len], &t[..tl])?;
                    it.original = NO_SPELLING;
                }
            }
            if is_record {
                let _ = self
                    .types
                    .declare_record(system, &mut it.opened.filter.nodes, name_at)?;
            }
            let prev_deferring = self.deferring;
            self.deferring = true;
            self.missing_own_type = false;
            let r = self.prefetch(system, &mut it.opened.filter.nodes, 0, scope, report);
            let deferred = self.missing_own_type;
            self.missing_own_type = false;
            self.deferring = prev_deferring;
            if pushed {
                self.scopes.pop();
            }
            r?;
            if deferred {
                if !method {
                    it.pending = 0;
                    let local = local_of(it.names[k], it.aliases[k]);
                    self.defer_import(scope, it.names[k], local, is_type);
                }
                continue;
            }
            return Ok(true);
        }
    }

    pub fn interface_close(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut it: Interface,
        report: &mut Report,
    ) -> Result<(), Error> {
        if it.pending > 0 {
            let k = it.pending - 1;
            it.pending = 0;
            self.give_name(system, &mut it, k)?;
        }
        let scope = it.opened.scope;
        let mut n = [0u8; NAME_BYTES];
        let mut local = [0u8; NAME_BYTES];
        let mut k = 0;
        while k < it.count {
            if !it.found[k] {
                let nl = self.spelling(system, it.names[k], &mut n)?;
                let prev_deferring = self.deferring;
                self.deferring = true;
                self.missing_own_type = false;
                let resolved = self.resolve(system, scope, &n[..nl], report)?;
                let deferred = self.missing_own_type;
                self.missing_own_type = false;
                self.deferring = prev_deferring;
                if resolved && self.types.user_in(system, scope, &n[..nl])?.is_some() {
                    it.found[k] = true;
                    self.give_name(system, &mut it, k)?;
                } else if deferred {
                    it.found[k] = true;
                    let local = local_of(it.names[k], it.aliases[k]);
                    self.defer_import(scope, it.names[k], local, true);
                } else {
                    let l = local_of(it.names[k], it.aliases[k]);
                    let ll = self.spelling(system, l, &mut local)?;
                    if self.reexported(system, scope, &n[..nl], &local[..ll], 0, report)? {
                        it.found[k] = true;
                    }
                }
            }
            k += 1;
        }
        let o = it.opened;
        self.leave(system, o, report);
        let mut k = 0;
        while k < it.count {
            if !it.found[k] {
                let nl = self.spelling(system, it.names[k], &mut n)?;
                let ml = self.spelling(system, it.module, &mut local)?;
                let mut m = Message::new();
                m.put(b"`")
                    .put(&n[..nl])
                    .put(b"` is not in the interface of module `")
                    .put(&local[..ml])
                    .put(b"`");
                report.error(system, nodes, b"E003", it.at_nodes[k], m.get());
            } else if it.clash[k] {
                let l = local_of(it.names[k], it.aliases[k]);
                let ll = self.spelling(system, l, &mut local)?;
                let mut m = Message::new();
                m.put(b"`")
                    .put(&local[..ll])
                    .put(b"` already names another type here; import it `:as` another name");
                report.error(system, nodes, b"E002", it.at_nodes[k], m.get());
            }
            k += 1;
        }
        let path = &it.path[..it.path_length];
        if let Some(f) = self.facts.as_mut()
            && let Some((length, hash)) = digest(system, path)
        {
            f.input(system, path, length, hash)?;
        }
        Ok(())
    }

    fn defer_import(&mut self, scope: u32, own: u32, local: u32, is_type: bool) {
        let mut i = 0;
        while i < self.deferred_imports_count {
            let (s, o, l, t) = self.deferred_imports[i];
            if s == scope && o == own && l == local && t == is_type {
                return;
            }
            i += 1;
        }
        if self.deferred_imports_count < self.deferred_imports.len() {
            self.deferred_imports[self.deferred_imports_count] = (scope, own, local, is_type);
            self.deferred_imports_count += 1;
        }
    }

    pub(crate) fn drain_deferred_imports(
        &mut self,
        system: &mut System,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut progress = true;
        while progress && self.deferred_imports_count > 0 {
            progress = false;
            let mut i = 0;
            while i < self.deferred_imports_count {
                let (scope, own_id, local_id, is_type) = self.deferred_imports[i];
                let mut own = [0u8; NAME_BYTES];
                let ol = self.spelling(system, own_id, &mut own)?;
                let mut local = [0u8; NAME_BYTES];
                let ll = self.spelling(system, local_id, &mut local)?;
                let prev_deferring = self.deferring;
                self.deferring = true;
                self.missing_own_type = false;
                let ok = if is_type {
                    let r = self.resolve(system, scope, &own[..ol], report)?;
                    if r && !self.missing_own_type
                        && let Some(ty) = self.types.user_in(system, scope, &own[..ol])?
                    {
                        self.types.set_user_in(system, 0, &local[..ll], ty)?;
                    }
                    r && !self.missing_own_type
                } else {
                    let r =
                        self.module_member(system, scope, &local[..ll], &own[..ol], true, report)?;
                    r && !self.missing_own_type
                };
                self.missing_own_type = false;
                self.deferring = prev_deferring;
                if ok {
                    let mut j = i + 1;
                    while j < self.deferred_imports_count {
                        self.deferred_imports[j - 1] = self.deferred_imports[j];
                        j += 1;
                    }
                    self.deferred_imports_count -= 1;
                    progress = true;
                } else {
                    i += 1;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn qualify_symbol(
    module: &[u8],
    own: &[u8],
    out: &mut [u8; NAME_BYTES],
) -> Option<usize> {
    if own.is_empty() || module.is_empty() {
        return None;
    }
    let mut has_dot = false;
    let mut i = 0;
    while i < module.len() {
        if module[i] == b'.' {
            has_dot = true;
            break;
        }
        i += 1;
    }
    if !has_dot {
        return None;
    }
    let mut k = 0;
    while k < own.len() {
        if own[k] == b'/' {
            return None;
        }
        if k + 1 < own.len() && own[k] == b'_' && own[k + 1] == b'_' {
            return None;
        }
        k += 1;
    }
    let total = module.len() + 2 + own.len();
    if total > NAME_BYTES {
        return None;
    }
    out[..module.len()].copy_from_slice(module);
    out[module.len()] = b'_';
    out[module.len() + 1] = b'_';
    out[module.len() + 2..total].copy_from_slice(own);
    Some(total)
}

pub(crate) fn has_unmangled_attr(
    system: &mut System,
    nodes: &mut Nodes,
    attrs: u32,
) -> Result<bool, Error> {
    if attrs == NO_NODE {
        return Ok(false);
    }
    let an = nodes.get(system, attrs)?;
    if !cap_common::lisp::shape::is_map(&an) {
        return Ok(false);
    }
    let mut t = [0u8; NAME_BYTES];
    if let Some(n) = crate::shape::shape::attr_text(system, nodes, attrs, b":no_mangle", &mut t)?
        && &t[..n] == b"true"
    {
        return Ok(true);
    }
    if let Some(n) = crate::shape::shape::attr_text(system, nodes, attrs, b":no-mangle", &mut t)?
        && &t[..n] == b"true"
    {
        return Ok(true);
    }
    if let Some(n) = crate::shape::shape::attr_text(system, nodes, attrs, b":abi", &mut t)?
        && (&t[..n] == b"c" || &t[..n] == b":c")
    {
        return Ok(true);
    }
    Ok(false)
}
