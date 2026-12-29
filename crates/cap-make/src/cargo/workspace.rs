// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::command::tool::Tool;
use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use super::list::List;
use super::manifest::{Manifest, PATH, TEXT, parse_runner};
use super::refused::Refused;
use super::request::Request;
use super::verb::Verb;

const HOST: &[u8] = b"riscv64gc-unknown-linux-gnu";
const PACKAGES: usize = 32;

#[derive(Clone, Copy)]
struct Package {
    dir: [u8; PATH],
    dir_length: usize,
    manifest: Manifest,
    selected: bool,
    state: u8,
}

struct Tally {
    failed: u32,
    filtered: u32,
    ignored: u32,
    passed: u32,
}

pub struct Workspace {
    count: usize,
    order: [usize; PACKAGES],
    ordered: usize,
    out: [u8; PATH],
    out_length: usize,
    packages: [Package; PACKAGES],
    root: [u8; PATH],
    root_length: usize,
}

impl Package {
    fn dir(&self) -> &[u8] {
        &self.dir[..self.dir_length]
    }
}

impl Workspace {
    pub fn dependency_index(&self, p: usize, path: &[u8]) -> usize {
        let mut db = [0u8; PATH];
        let dn = dependency_dir(self, p, path, &mut db);
        let mut k = 0;
        while k < self.count {
            if self.packages[k].dir() == &db[..dn] {
                return k;
            }
            k += 1;
        }
        usize::MAX
    }

    pub fn load_dependencies(&mut self, system: &mut System, dev: bool) -> Result<(), i32> {
        let mut p = 0;
        while p < self.count {
            let m = self.packages[p].manifest;
            let mut j = 0;
            while j < m.dependencies.count() {
                let mut db = [0u8; PATH];
                let dn = dependency_dir(self, p, m.dependency_paths.get(j), &mut db);
                self.load_package(system, &db[..dn])?;
                j += 1;
            }
            if dev && self.packages[p].selected {
                j = 0;
                while j < m.dev_dependencies.count() {
                    let mut db = [0u8; PATH];
                    let dn = dependency_dir(self, p, m.dev_dependency_paths.get(j), &mut db);
                    self.load_package(system, &db[..dn])?;
                    j += 1;
                }
            }
            p += 1;
        }
        Ok(())
    }

    pub fn load_package(&mut self, system: &mut System, dir: &[u8]) -> Result<usize, i32> {
        let mut k = 0;
        while k < self.count {
            if self.packages[k].dir() == dir {
                return Ok(k);
            }
            k += 1;
        }
        if self.count == PACKAGES {
            return Err(error(system, &[b"more than 32 packages"]));
        }
        let mut mb = [0u8; PATH];
        let mn = concat(&[dir, b"/Cargo.toml"], &mut mb).unwrap_or(0);
        let manifest = match Manifest::read(system, &mb[..mn]) {
            Ok(m) => m,
            Err(r) => return Err(refused(system, &mb[..mn], &r)),
        };
        if !manifest.package {
            return Err(error(system, &[&mb[..mn], b" has no [package]"]));
        }
        let p = &mut self.packages[self.count];
        p.dir[..dir.len()].copy_from_slice(dir);
        p.dir_length = dir.len();
        p.manifest = manifest;
        p.selected = false;
        p.state = 0;
        self.count += 1;
        Ok(self.count - 1)
    }

    pub fn new() -> Workspace {
        Workspace {
            count: 0,
            order: [0; PACKAGES],
            ordered: 0,
            out: [0; PATH],
            out_length: 0,
            packages: [Package {
                dir: [0; PATH],
                dir_length: 0,
                manifest: Manifest::new(),
                selected: false,
                state: 0,
            }; PACKAGES],
            root: [0; PATH],
            root_length: 0,
        }
    }

    pub fn order_package(&mut self, system: &mut System, p: usize, dev: bool) -> Result<(), i32> {
        if self.packages[p].state == 2 {
            return Ok(());
        }
        if self.packages[p].state == 1 {
            return Err(error(
                system,
                &[
                    b"a dependency cycle through `",
                    self.packages[p].manifest.name(),
                    b"`",
                ],
            ));
        }
        self.packages[p].state = 1;
        let m = self.packages[p].manifest;
        let mut j = 0;
        while j < m.dependencies.count() {
            let d = self.dependency_index(p, m.dependency_paths.get(j));
            if d != usize::MAX {
                self.order_package(system, d, false)?;
            }
            j += 1;
        }
        if dev && self.packages[p].selected {
            j = 0;
            while j < m.dev_dependencies.count() {
                let d = self.dependency_index(p, m.dev_dependency_paths.get(j));
                if d != usize::MAX {
                    self.order_package(system, d, false)?;
                }
                j += 1;
            }
        }
        self.packages[p].state = 2;
        self.order[self.ordered] = p;
        self.ordered += 1;
        Ok(())
    }

    pub fn ordered_count(&self) -> usize {
        self.ordered
    }

    pub fn ordered_package(&self, index: usize) -> usize {
        self.order[index]
    }

    pub fn package_count(&self) -> usize {
        self.count
    }

    pub fn package_dir(&self, index: usize) -> &[u8] {
        self.packages[index].dir()
    }

    pub fn package_manifest(&self, index: usize) -> &Manifest {
        &self.packages[index].manifest
    }

    pub fn run(system: &mut System, req: &Request, tool: &Tool) -> i32 {
        let manifest_path = req.manifest();
        if req.verb == Verb::LocateProject {
            return run_locate_project(system, req, manifest_path);
        }
        if req.verb == Verb::VerifyProject {
            return run_verify_project(system, manifest_path);
        }
        let mut b = Workspace::new();
        let mut slash = 0;
        let mut found = false;
        let mut i = 0;
        while i < manifest_path.len() {
            if manifest_path[i] == b'/' {
                slash = i;
                found = true;
            }
            i += 1;
        }
        let mut rb = [0u8; PATH];
        let rn = normalise(if found { &manifest_path[..slash] } else { b"." }, &mut rb);
        b.root[..rn].copy_from_slice(&rb[..rn]);
        b.root_length = rn;
        if req.verb == Verb::Clean {
            return run_clean(system, req, &rb[..rn]);
        }
        let root_manifest = match Manifest::read(system, manifest_path) {
            Ok(m) => m,
            Err(r) => return refused(system, manifest_path, &r),
        };
        let mut members = [0usize; PACKAGES];
        let mut member_count = 0;
        if root_manifest.package {
            match b.load_package(system, &rb[..rn]) {
                Ok(k) => {
                    members[0] = k;
                    member_count = 1;
                }
                Err(s) => return s,
            }
        }
        let mut m = 0;
        while m < root_manifest.members.count() {
            let given = root_manifest.members.get(m);
            m += 1;
            let mut dirs = [0u8; TEXT];
            let dn = if given.len() >= 2 && &given[given.len() - 2..] == b"/*" {
                let mut quote = [0u8; PATH];
                let qn = quoted(&rb[..rn], &mut quote);
                let mut pattern = [0u8; PATH];
                let pn = concat(&[&quote[..qn], b"/", given], &mut pattern).unwrap_or(0);
                let mut listed = [0u8; TEXT];
                let n = glob(
                    system,
                    &pattern[..pn],
                    b"-f \"$f/Cargo.toml\" ] && [ -d",
                    &mut listed,
                );
                dirs[..n].copy_from_slice(&listed[..n]);
                n
            } else {
                let mut jb = [0u8; PATH];
                let jn = concat(&[&rb[..rn], b"/", given], &mut jb).unwrap_or(0);
                dirs[..jn].copy_from_slice(&jb[..jn]);
                dirs[jn] = b'\n';
                jn + 1
            };
            let mut s = 0;
            while s < dn {
                let mut e = s;
                while e < dn && dirs[e] != b'\n' {
                    e += 1;
                }
                if e > s {
                    let mut nb = [0u8; PATH];
                    let nn = normalise(&dirs[s..e], &mut nb);
                    match b.load_package(system, &nb[..nn]) {
                        Ok(k) => {
                            if member_count < PACKAGES {
                                members[member_count] = k;
                                member_count += 1;
                            }
                        }
                        Err(st) => return st,
                    }
                }
                s = e + 1;
            }
        }
        if member_count == 0 {
            return error(
                system,
                &[
                    manifest_path,
                    b" has neither [package] nor workspace members",
                ],
            );
        }
        if req.packages.count() > 0 {
            let mut k = 0;
            while k < req.packages.count() {
                let want = req.packages.get(k);
                let mut hit = false;
                let mut j = 0;
                while j < member_count {
                    if b.packages[members[j]].manifest.name() == want {
                        b.packages[members[j]].selected = true;
                        hit = true;
                    }
                    j += 1;
                }
                if !hit {
                    return error(
                        system,
                        &[b"package `", want, b"` is not a member of the workspace"],
                    );
                }
                k += 1;
            }
        } else if req.workspace || !root_manifest.package {
            let mut j = 0;
            while j < member_count {
                b.packages[members[j]].selected = true;
                j += 1;
            }
        } else {
            b.packages[members[0]].selected = true;
        }
        let testing = req.verb == Verb::Test;
        if let Err(s) = b.load_dependencies(system, testing) {
            return s;
        }
        let target_dir = req.target_dir();
        let mut tb = [0u8; PATH];
        let tn = if target_dir.is_empty() {
            concat(&[&b.root[..b.root_length], b"/target"], &mut tb).unwrap_or(0)
        } else {
            concat(&[target_dir], &mut tb).unwrap_or(0)
        };
        if req.verb == Verb::Metadata {
            return run_metadata(system, &b, &members[..member_count], &tb[..tn]);
        }
        if req.verb == Verb::Pkgid {
            return run_pkgid(system, req, &b);
        }
        if req.verb == Verb::Tree {
            return run_tree(system, &b);
        }
        if req.verb == Verb::Fmt {
            return run_fmt(system, req, &b);
        }
        let mut p = 0;
        while p < b.count {
            if b.packages[p].selected
                && let Err(s) = b.order_package(system, p, testing)
            {
                return s;
            }
            p += 1;
        }
        let profile: &[u8] = if req.release { b"release" } else { b"debug" };
        let mut ob = [0u8; PATH];
        let on = match req.target() {
            Some(t) => concat(&[&tb[..tn], b"/", t, b"/", profile], &mut ob).unwrap_or(0),
            None => concat(&[&tb[..tn], b"/", profile], &mut ob).unwrap_or(0),
        };
        if on == 0 {
            return error(system, &[b"the target folder's path is too long"]);
        }
        b.out[..on].copy_from_slice(&ob[..on]);
        b.out_length = on;
        let mut deps = [0u8; PATH];
        let dn = concat(&[&ob[..on], b"/deps"], &mut deps).unwrap_or(0);
        if !req.print {
            let _ = system.spawn(b"mkdir", &[b"-p", &deps[..dn]]);
        }
        let check = req.verb == Verb::Check || req.verb == Verb::Clippy;
        let mut test_lists = List::new();
        let mut run_target = [0u8; PATH];
        let mut run_target_length = 0;
        let mut run_targets = 0;
        let mut k = 0;
        while k < b.ordered {
            let p = b.order[k];
            k += 1;
            let selected = b.packages[p].selected;
            let mut cn = [0u8; 256];
            let cl = crate_name(b.packages[p].manifest.name(), &mut cn);
            let mut lr = [0u8; PATH];
            let lrn = lib_root(system, &b, p, &mut lr);
            if lrn > 0 {
                let mut lo = [0u8; PATH];
                let lon = lib_output(&b, p, &mut lo);
                let status = build_crate(
                    system,
                    req,
                    &b,
                    tool,
                    p,
                    b"lib",
                    &cn[..cl],
                    &lr[..lrn],
                    &lo[..lon],
                    check,
                    false,
                    false,
                );
                if status != 0 {
                    return 101;
                }
            }
            if !selected || (req.lib_only && req.verb != Verb::Test) {
                continue;
            }
            let mut names = List::new();
            let mut roots = List::new();
            if !bins(system, &b, p, &mut names, &mut roots) {
                return error(system, &[b"too many bins in `", &cn[..cl], b"`"]);
            }
            if testing {
                let mut kinds = List::new();
                let mut test_names = List::new();
                let mut test_roots = List::new();
                if lrn > 0 {
                    let mut tnb = [0u8; PATH];
                    let tl = concat(&[&cn[..cl], b"-lib"], &mut tnb).unwrap_or(0);
                    if !test_names.add(&tnb[..tl])
                        || !test_roots.add(&lr[..lrn])
                        || !kinds.add(b"lib")
                    {
                        return error(system, &[b"too many test crates"]);
                    }
                }
                if !req.lib_only {
                    let mut j = 0;
                    while j < names.count() {
                        let mut tnb = [0u8; PATH];
                        let mut bn = [0u8; 256];
                        let bl = crate_name(names.get(j), &mut bn);
                        let tl = concat(&[&bn[..bl], b"-bin"], &mut tnb).unwrap_or(0);
                        if !test_names.add(&tnb[..tl])
                            || !test_roots.add(roots.get(j))
                            || !kinds.add(b"bin")
                        {
                            return error(system, &[b"too many test crates"]);
                        }
                        j += 1;
                    }
                    let mut quote = [0u8; PATH];
                    let qn = quoted(b.packages[p].dir(), &mut quote);
                    let mut pattern = [0u8; PATH];
                    let pn = concat(&[&quote[..qn], b"/tests/*.rs"], &mut pattern).unwrap_or(0);
                    let mut text = [0u8; TEXT];
                    let n = glob(system, &pattern[..pn], b"-f", &mut text);
                    let mut s = 0;
                    while s < n {
                        let mut e = s;
                        while e < n && text[e] != b'\n' {
                            e += 1;
                        }
                        let file = &text[s..e];
                        let mut sl = 0;
                        let mut q = 0;
                        while q < file.len() {
                            if file[q] == b'/' {
                                sl = q + 1;
                            }
                            q += 1;
                        }
                        if file.len() > sl + 3 {
                            let mut bn = [0u8; 256];
                            let bl = crate_name(&file[sl..file.len() - 3], &mut bn);
                            if !test_names.add(&bn[..bl])
                                || !test_roots.add(file)
                                || !kinds.add(b"integration")
                            {
                                return error(system, &[b"too many test crates"]);
                            }
                        }
                        s = e + 1;
                    }
                }
                let mut j = 0;
                while j < test_names.count() {
                    let mut tob = [0u8; PATH];
                    let ton =
                        concat(&[&deps[..dn], b"/", test_names.get(j), b"-test"], &mut tob)
                            .unwrap_or(0);
                    let mut bn = [0u8; 256];
                    let crate_of: &[u8] = if kinds.get(j) == b"integration" {
                        test_names.get(j)
                    } else {
                        let bl = crate_name(b.packages[p].manifest.name(), &mut bn);
                        &bn[..bl]
                    };
                    let status = build_crate(
                        system,
                        req,
                        &b,
                        tool,
                        p,
                        b"bin",
                        crate_of,
                        test_roots.get(j),
                        &tob[..ton],
                        false,
                        true,
                        kinds.get(j) != b"lib",
                    );
                    if status != 0 {
                        return 101;
                    }
                    if !test_lists.add(&tob[..ton]) {
                        return error(system, &[b"too many test crates"]);
                    }
                    j += 1;
                }
                continue;
            }
            let mut j = 0;
            while j < names.count() {
                let name = names.get(j);
                if let Some(want) = req.bin()
                    && want != name
                {
                    j += 1;
                    continue;
                }
                let mut bn = [0u8; 256];
                let bl = crate_name(name, &mut bn);
                let mut bo = [0u8; PATH];
                let bon = concat(&[&ob[..on], b"/", name], &mut bo).unwrap_or(0);
                let status = build_crate(
                    system,
                    req,
                    &b,
                    tool,
                    p,
                    b"bin",
                    &bn[..bl],
                    roots.get(j),
                    &bo[..bon],
                    check,
                    false,
                    true,
                );
                if status != 0 {
                    return 101;
                }
                run_target[..bon].copy_from_slice(&bo[..bon]);
                run_target_length = bon;
                run_targets += 1;
                j += 1;
            }
        }
        if req.print {
            return 0;
        }
        if req.verb == Verb::Run {
            if run_targets != 1 {
                return error(
                    system,
                    &[if run_targets == 0 {
                        b"no bin to run" as &[u8]
                    } else {
                        b"more than one bin: give --bin NAME"
                    }],
                );
            }
            let mut words = List::new();
            if !find_runner(system, req, &b, tool, &mut words) {
                return 1;
            }
            return run_program(
                system,
                &words,
                &run_target[..run_target_length],
                &req.extra_args,
            );
        }
        if testing {
            if req.no_run {
                return 0;
            }
            let mut words = List::new();
            if !find_runner(system, req, &b, tool, &mut words) {
                return 1;
            }
            let mut tally = Tally {
                failed: 0,
                filtered: 0,
                ignored: 0,
                passed: 0,
            };
            let mut j = 0;
            while j < test_lists.count() {
                let list = test_lists.get(j);
                let _ = system.write(File::ERROR, b"     Running ");
                let _ = system.write(File::ERROR, list);
                let _ = system.write(File::ERROR, b"\n");
                if run_tests(system, req, &words, list, &mut tally) != 0 {
                    return 101;
                }
                j += 1;
            }
            let mut a = [0u8; 12];
            let mut f = [0u8; 12];
            let mut g = [0u8; 12];
            let mut h = [0u8; 12];
            let an = decimal(tally.passed as u64, &mut a);
            let fln = decimal(tally.failed as u64, &mut f);
            let gn = decimal(tally.ignored as u64, &mut g);
            let hn = decimal(tally.filtered as u64, &mut h);
            let parts: [&[u8]; 10] = [
                b"\ntest result: ",
                if tally.failed == 0 { b"ok" } else { b"FAILED" },
                b". ",
                &a[..an],
                b" passed; ",
                &f[..fln],
                b" failed; ",
                &g[..gn],
                b" ignored; 0 measured; ",
                &h[..hn],
            ];
            let mut q = 0;
            while q < parts.len() {
                let _ = system.write(File::OUTPUT, parts[q]);
                q += 1;
            }
            let _ = system.write(File::OUTPUT, b" filtered out\n\n");
            return if tally.failed == 0 { 0 } else { 101 };
        }
        0
    }

    pub fn select(&mut self, index: usize) {
        if index < self.count {
            self.packages[index].selected = true;
        }
    }
}

fn abs_path(system: &mut System, path: &[u8], out: &mut [u8; PATH]) -> usize {
    if !path.is_empty() && path[0] == b'/' {
        return normalise(path, out);
    }
    let mut pwd = [0u8; TEXT];
    let mut pn = shell(system, b"pwd", &mut pwd);
    while pn > 0 && (pwd[pn - 1] == b'\n' || pwd[pn - 1] == b'\r') {
        pn -= 1;
    }
    let mut joined = [0u8; PATH];
    let jn = if pn > 0 {
        concat(&[&pwd[..pn], b"/", path], &mut joined).unwrap_or(0)
    } else {
        concat(&[path], &mut joined).unwrap_or(0)
    };
    normalise(&joined[..jn], out)
}

fn bins(system: &mut System, b: &Workspace, p: usize, names: &mut List, roots: &mut List) -> bool {
    let m = &b.packages[p].manifest;
    let dir = b.packages[p].dir();
    if m.bin_names.count() > 0 {
        let mut i = 0;
        while i < m.bin_names.count() {
            let name = m.bin_names.get(i);
            let given = m.bin_paths.get(i);
            let mut rb = [0u8; PATH];
            let rn = if !given.is_empty() {
                concat(&[dir, b"/", given], &mut rb).unwrap_or(0)
            } else if name == m.name() {
                concat(&[dir, b"/src/main.rs"], &mut rb).unwrap_or(0)
            } else {
                concat(&[dir, b"/src/bin/", name, b".rs"], &mut rb).unwrap_or(0)
            };
            if !names.add(name) || !roots.add(&rb[..rn]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    let mut rb = [0u8; PATH];
    let rn = concat(&[dir, b"/src/main.rs"], &mut rb).unwrap_or(0);
    if rn > 0 && exists(system, &rb[..rn]) && (!names.add(m.name()) || !roots.add(&rb[..rn])) {
        return false;
    }
    let mut quote = [0u8; PATH];
    let qn = quoted(dir, &mut quote);
    let mut pattern = [0u8; PATH];
    let pn = concat(&[&quote[..qn], b"/src/bin/*.rs"], &mut pattern).unwrap_or(0);
    let mut text = [0u8; TEXT];
    let n = glob(system, &pattern[..pn], b"-f", &mut text);
    let mut s = 0;
    while s < n {
        let mut e = s;
        while e < n && text[e] != b'\n' {
            e += 1;
        }
        let file = &text[s..e];
        let mut slash = 0;
        let mut i = 0;
        while i < file.len() {
            if file[i] == b'/' {
                slash = i + 1;
            }
            i += 1;
        }
        if file.len() > slash + 3 && (!names.add(&file[slash..file.len() - 3]) || !roots.add(file))
        {
            return false;
        }
        s = e + 1;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn build_crate(
    system: &mut System,
    req: &Request,
    b: &Workspace,
    tool: &Tool,
    p: usize,
    kind: &[u8],
    name: &[u8],
    root: &[u8],
    output: &[u8],
    check: bool,
    test: bool,
    own_lib: bool,
) -> i32 {
    let mut c = Commands::new();
    c.runner = b"cap-compat-cargo";
    c.add(b"cap");
    c.arg(if check { b"check" } else { b"build" });
    push_color(system, req.color, &mut c);
    c.arg(b"--crate-type");
    c.arg(kind);
    c.arg(b"--crate-name");
    c.arg(name);
    if test {
        c.arg(b"--test");
    }
    if !crate_flags(system, req, b, p, test, own_lib, &mut c) {
        return error(system, &[b"too many --extern crates for `", name, b"`"]);
    }
    c.arg(b"-o");
    c.arg(output);
    c.arg(root);
    if run_commands(system, req, &c, tool) != 0 {
        1
    } else {
        0
    }
}

fn contains(text: &[u8], part: &[u8]) -> bool {
    if part.is_empty() {
        return true;
    }
    let mut i = 0;
    while i + part.len() <= text.len() {
        if &text[i..i + part.len()] == part {
            return true;
        }
        i += 1;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn crate_flags(
    system: &mut System,
    req: &Request,
    b: &Workspace,
    p: usize,
    dev: bool,
    own_lib: bool,
    c: &mut Commands,
) -> bool {
    let m = &b.packages[p].manifest;
    c.arg(b"--edition");
    c.arg(if m.edition_length > 0 {
        m.edition()
    } else {
        b"2015"
    });
    if req.release {
        c.arg(b"--release");
    }
    if req.quiet {
        c.arg(b"-q");
    }
    if req.verbose {
        c.arg(b"-v");
    }
    if let Some(t) = req.target() {
        c.arg(b"--target");
        c.arg(t);
    }
    let mut on = List::new();
    features(req, b, p, &mut on);
    let mut k = 0;
    while k < on.count() {
        c.arg(b"--cfg");
        c.arg_joined(&[b"feature=\"", on.get(k), b"\""]);
        k += 1;
    }
    let mut ext = List::new();
    if own_lib {
        let mut root = [0u8; PATH];
        if lib_root(system, b, p, &mut root) > 0 {
            let mut cn = [0u8; 256];
            let cl = crate_name(m.name(), &mut cn);
            let mut lb = [0u8; PATH];
            let ln = lib_output(b, p, &mut lb);
            let mut eb = [0u8; PATH];
            let en = concat(&[&cn[..cl], b"=", &lb[..ln]], &mut eb).unwrap_or(0);
            if !ext.add(&eb[..en]) {
                return false;
            }
        }
    }
    if !externs(system, b, p, dev, &mut ext) {
        return false;
    }
    k = 0;
    while k < ext.count() {
        c.arg(b"--extern");
        c.arg(ext.get(k));
        k += 1;
    }
    true
}

pub fn crate_name(name: &[u8], out: &mut [u8; 256]) -> usize {
    let n = if name.len() > 256 { 256 } else { name.len() };
    let mut i = 0;
    while i < n {
        out[i] = if name[i] == b'-' { b'_' } else { name[i] };
        i += 1;
    }
    n
}

fn dependency_dir(b: &Workspace, p: usize, path: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut joined = [0u8; PATH];
    let n = if !path.is_empty() && path[0] == b'/' {
        concat(&[path], &mut joined).unwrap_or(0)
    } else {
        concat(&[b.packages[p].dir(), b"/", path], &mut joined).unwrap_or(0)
    };
    normalise(&joined[..n], out)
}

fn enable(m: &Manifest, name: &[u8], on: &mut List, depth: u32) {
    if depth > 16 {
        return;
    }
    let mut k = 0;
    while k < on.count() {
        if on.get(k) == name {
            return;
        }
        k += 1;
    }
    let mut i = 0;
    let mut known = false;
    while i < m.features.count() {
        if m.features.get(i) == name {
            known = true;
            if name != b"default" && !on.add(name) {
                return;
            }
            let list = m.feature_lists.get(i);
            let mut s = 0;
            while s < list.len() {
                let mut e = s;
                while e < list.len() && list[e] != b' ' {
                    e += 1;
                }
                let f = &list[s..e];
                let mut plain = true;
                let mut c = 0;
                while c < f.len() {
                    if f[c] == b'/' || f[c] == b':' {
                        plain = false;
                    }
                    c += 1;
                }
                if plain && !f.is_empty() {
                    enable(m, f, on, depth + 1);
                }
                s = e + 1;
            }
        }
        i += 1;
    }
    if !known && name != b"default" {
        let _ = on.add(name);
    }
}

fn error(system: &mut System, parts: &[&[u8]]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-cargo: error: ");
    let mut k = 0;
    while k < parts.len() {
        let _ = system.write(File::ERROR, parts[k]);
        k += 1;
    }
    let _ = system.write(File::ERROR, b"\n");
    1
}

fn exists(system: &mut System, path: &[u8]) -> bool {
    system.size(path).is_ok()
}

fn externs(system: &mut System, b: &Workspace, p: usize, dev: bool, out: &mut List) -> bool {
    let m = b.packages[p].manifest;
    let mut round = 0;
    while round < 2 {
        let (names, paths) = if round == 0 {
            (&m.dependencies, &m.dependency_paths)
        } else {
            (&m.dev_dependencies, &m.dev_dependency_paths)
        };
        round += 1;
        if round == 2 && !dev {
            break;
        }
        let mut j = 0;
        while j < names.count() {
            let d = b.dependency_index(p, paths.get(j));
            j += 1;
            if d == usize::MAX {
                continue;
            }
            let mut root = [0u8; PATH];
            if lib_root(system, b, d, &mut root) > 0 {
                let mut cn = [0u8; 256];
                let c = crate_name(b.packages[d].manifest.name(), &mut cn);
                let mut lb = [0u8; PATH];
                let ln = lib_output(b, d, &mut lb);
                let mut eb = [0u8; PATH];
                let en = concat(&[&cn[..c], b"=", &lb[..ln]], &mut eb).unwrap_or(0);
                let mut seen = false;
                let mut k = 0;
                while k < out.count() {
                    if out.get(k) == &eb[..en] {
                        seen = true;
                    }
                    k += 1;
                }
                if !seen && !out.add(&eb[..en]) {
                    return false;
                }
            }
            if !externs(system, b, d, false, out) {
                return false;
            }
        }
    }
    true
}

fn features(req: &Request, b: &Workspace, p: usize, on: &mut List) {
    let m = &b.packages[p].manifest;
    let selected = b.packages[p].selected;
    if !(selected && req.no_default) {
        enable(m, b"default", on, 0);
    }
    if selected && req.all_features {
        let mut i = 0;
        while i < m.features.count() {
            enable(m, m.features.get(i), on, 0);
            i += 1;
        }
    }
    if selected {
        let mut k = 0;
        while k < req.features.count() {
            let list = req.features.get(k);
            let mut s = 0;
            while s < list.len() {
                let mut e = s;
                while e < list.len() && list[e] != b',' && list[e] != b' ' {
                    e += 1;
                }
                if e > s {
                    enable(m, &list[s..e], on, 0);
                }
                s = e + 1;
            }
            k += 1;
        }
    }
}

fn find_runner(
    system: &mut System,
    req: &Request,
    b: &Workspace,
    tool: &Tool,
    out: &mut List,
) -> bool {
    let triple: &[u8] = match req.target() {
        Some(t) => t,
        None => HOST,
    };
    let mut cb = [0u8; PATH];
    let cn = concat(&[&b.root[..b.root_length], b"/.cargo/config.toml"], &mut cb).unwrap_or(0);
    let mut text = [0u8; TEXT];
    if cn > 0 && exists(system, &cb[..cn]) {
        let mut n = 0;
        if let Ok(f) = system.open(&cb[..cn], Access::Read) {
            while n < TEXT {
                match system.read(f, &mut text[n..]) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(_) => break,
                }
            }
            system.close(f);
        }
        if parse_runner(&text[..n], triple, out) {
            return true;
        }
    }
    let mut sb = [0u8; PATH];
    if let Some(sn) = tool.path(b"cap-riscv", &mut sb)
        && exists(system, &sb[..sn])
    {
        return out.add(&sb[..sn]);
    }
    error(
        system,
        &[
            b"no runner for ",
            triple,
            b" programs: set [target.",
            triple,
            b"] runner in .cargo/config.toml or install cap-riscv beside cap-compat-cargo",
        ],
    );
    false
}

fn glob(system: &mut System, pattern: &[u8], test: &[u8], out: &mut [u8; TEXT]) -> usize {
    let mut script = [0u8; PATH];
    let n = concat(
        &[
            b"for f in ",
            pattern,
            b"; do [ ",
            test,
            b" \"$f\" ] && echo \"$f\"; done",
        ],
        &mut script,
    )
    .unwrap_or(0);
    if n == 0 {
        return 0;
    }
    shell(system, &script[..n], out)
}

fn lib_output(b: &Workspace, p: usize, out: &mut [u8; PATH]) -> usize {
    let mut cn = [0u8; 256];
    let c = crate_name(b.packages[p].manifest.name(), &mut cn);
    concat(
        &[&b.out[..b.out_length], b"/deps/lib", &cn[..c], b".rlib"],
        out,
    )
    .unwrap_or(0)
}

fn lib_root(system: &mut System, b: &Workspace, p: usize, out: &mut [u8; PATH]) -> usize {
    let m = &b.packages[p].manifest;
    let given: &[u8] = if m.lib_path_length > 0 {
        m.lib_path()
    } else {
        b"src/lib.rs"
    };
    let n = concat(&[b.packages[p].dir(), b"/", given], out).unwrap_or(0);
    if n > 0 && exists(system, &out[..n]) {
        n
    } else {
        0
    }
}

pub fn normalise(path: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut starts = [0usize; 256];
    let mut ends = [0usize; 256];
    let mut count = 0;
    let absolute = !path.is_empty() && path[0] == b'/';
    let mut i = 0;
    while i < path.len() {
        while i < path.len() && path[i] == b'/' {
            i += 1;
        }
        let s = i;
        while i < path.len() && path[i] != b'/' {
            i += 1;
        }
        let segment = &path[s..i];
        if segment.is_empty() || segment == b"." {
            continue;
        }
        if segment == b".." && count > 0 && &path[starts[count - 1]..ends[count - 1]] != b".." {
            count -= 1;
            continue;
        }
        if count < 256 {
            starts[count] = s;
            ends[count] = i;
            count += 1;
        }
    }
    let mut n = 0;
    if absolute {
        out[0] = b'/';
        n = 1;
    }
    let mut k = 0;
    while k < count {
        let segment = &path[starts[k]..ends[k]];
        if k > 0 {
            out[n] = b'/';
            n += 1;
        }
        out[n..n + segment.len()].copy_from_slice(segment);
        n += segment.len();
        k += 1;
    }
    if n == 0 {
        out[0] = b'.';
        n = 1;
    }
    n
}

fn push_color(system: &System, color: Color, c: &mut Commands) {
    match color {
        Color::Always => {
            c.arg(b"--color");
            c.arg(b"always");
        }
        Color::Never => {
            c.arg(b"--color");
            c.arg(b"never");
        }
        Color::Automatic => {
            if system.is_terminal(File::ERROR) {
                c.arg(b"--color");
                c.arg(b"always");
            }
        }
    }
}

fn quoted(word: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut n = 0;
    out[n] = b'\'';
    n += 1;
    let mut i = 0;
    while i < word.len() && n + 5 < PATH {
        if word[i] == b'\'' {
            out[n..n + 4].copy_from_slice(b"'\\''");
            n += 4;
        } else {
            out[n] = word[i];
            n += 1;
        }
        i += 1;
    }
    out[n] = b'\'';
    n + 1
}

fn refused(system: &mut System, path: &[u8], r: &Refused) -> i32 {
    let mut number = [0u8; 20];
    let d = decimal(r.line as u64, &mut number);
    if r.line == 0 {
        return error(system, &[path, b": ", r.reason()]);
    }
    error(system, &[path, b":", &number[..d], b": ", r.reason()])
}

fn run_clean(system: &mut System, req: &Request, root: &[u8]) -> i32 {
    let target_dir = req.target_dir();
    let mut tb = [0u8; PATH];
    let tn = if target_dir.is_empty() {
        concat(&[root, b"/target"], &mut tb).unwrap_or(0)
    } else {
        concat(&[target_dir], &mut tb).unwrap_or(0)
    };
    let mut dir = [0u8; PATH];
    let dn = if let Some(t) = req.target() {
        if req.release {
            concat(&[&tb[..tn], b"/", t, b"/release"], &mut dir).unwrap_or(0)
        } else {
            concat(&[&tb[..tn], b"/", t], &mut dir).unwrap_or(0)
        }
    } else if req.release {
        concat(&[&tb[..tn], b"/release"], &mut dir).unwrap_or(0)
    } else {
        concat(&[&tb[..tn]], &mut dir).unwrap_or(0)
    };
    if req.print {
        let _ = system.write(File::OUTPUT, b"rm -rf ");
        let _ = system.write(File::OUTPUT, &dir[..dn]);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if exists(system, &dir[..dn]) {
        let _ = system.spawn(b"rm", &[b"-rf", &dir[..dn]]);
    }
    0
}

fn run_commands(system: &mut System, req: &Request, c: &Commands, tool: &Tool) -> i32 {
    if c.full() {
        return error(system, &[b"the command line is too long"]);
    }
    if req.print {
        c.write(system);
        return 0;
    }
    tool.run_commands(system, c)
}

fn run_fmt(system: &mut System, req: &Request, b: &Workspace) -> i32 {
    let mut i = 0;
    while i < b.count {
        if b.packages[i].selected {
            let mut lr = [0u8; PATH];
            let lrn = lib_root(system, b, i, &mut lr);
            if lrn > 0 && req.print {
                let _ = system.write(File::OUTPUT, b"rustfmt ");
                let _ = system.write(File::OUTPUT, &lr[..lrn]);
                let _ = system.write(File::OUTPUT, b"\n");
            }
            let mut names = List::new();
            let mut roots = List::new();
            if bins(system, b, i, &mut names, &mut roots) && req.print {
                let mut j = 0;
                while j < roots.count() {
                    let _ = system.write(File::OUTPUT, b"rustfmt ");
                    let _ = system.write(File::OUTPUT, roots.get(j));
                    let _ = system.write(File::OUTPUT, b"\n");
                    j += 1;
                }
            }
        }
        i += 1;
    }
    0
}

fn run_locate_project(system: &mut System, req: &Request, manifest_path: &[u8]) -> i32 {
    if !exists(system, manifest_path) {
        return error(system, &[b"could not find `", manifest_path, b"`"]);
    }
    let mut full = [0u8; PATH];
    let fn_len = abs_path(system, manifest_path, &mut full);
    let plain = req.message_format() == Some(b"plain");
    if plain {
        let _ = system.write(File::OUTPUT, &full[..fn_len]);
        let _ = system.write(File::OUTPUT, b"\n");
    } else {
        let _ = system.write(File::OUTPUT, b"{\"root\":");
        write_json_str(system, &full[..fn_len]);
        let _ = system.write(File::OUTPUT, b"}\n");
    }
    0
}

fn run_metadata(system: &mut System, b: &Workspace, members: &[usize], target_dir: &[u8]) -> i32 {
    let mut ws_abs = [0u8; PATH];
    let wsn = abs_path(system, &b.root[..b.root_length], &mut ws_abs);
    let mut td_abs = [0u8; PATH];
    let tdn = abs_path(system, target_dir, &mut td_abs);
    let _ = system.write(File::OUTPUT, b"{\"packages\":[");
    let mut i = 0;
    while i < b.count {
        if i > 0 {
            let _ = system.write(File::OUTPUT, b",");
        }
        let m = &b.packages[i].manifest;
        let mut p_abs = [0u8; PATH];
        let pn = abs_path(system, b.packages[i].dir(), &mut p_abs);
        let mut m_abs = [0u8; PATH];
        let mn = concat(&[&p_abs[..pn], b"/Cargo.toml"], &mut m_abs).unwrap_or(0);
        let mut id = [0u8; PATH];
        let idn = concat(
            &[b"path+file://", &p_abs[..pn], b"#", m.name(), b"@0.1.0"],
            &mut id,
        )
        .unwrap_or(0);
        let ed: &[u8] = if m.edition_length > 0 {
            m.edition()
        } else {
            b"2015"
        };
        let _ = system.write(File::OUTPUT, b"{\"name\":");
        write_json_str(system, m.name());
        let _ = system.write(File::OUTPUT, b",\"version\":\"0.1.0\",\"id\":");
        write_json_str(system, &id[..idn]);
        let _ = system.write(File::OUTPUT, b",\"manifest_path\":");
        write_json_str(system, &m_abs[..mn]);
        let _ = system.write(File::OUTPUT, b",\"edition\":");
        write_json_str(system, ed);
        let _ = system.write(File::OUTPUT, b",\"dependencies\":[");
        let mut d = 0;
        while d < m.dependencies.count() {
            if d > 0 {
                let _ = system.write(File::OUTPUT, b",");
            }
            let _ = system.write(File::OUTPUT, b"{\"name\":");
            write_json_str(system, m.dependencies.get(d));
            let _ = system.write(File::OUTPUT, b",\"req\":\"*\"}");
            d += 1;
        }
        let _ = system.write(File::OUTPUT, b"]}");
        i += 1;
    }
    let _ = system.write(File::OUTPUT, b"],\"workspace_members\":[");
    i = 0;
    while i < members.len() {
        if i > 0 {
            let _ = system.write(File::OUTPUT, b",");
        }
        let p = members[i];
        let m = &b.packages[p].manifest;
        let mut p_abs = [0u8; PATH];
        let pn = abs_path(system, b.packages[p].dir(), &mut p_abs);
        let mut id = [0u8; PATH];
        let idn = concat(
            &[b"path+file://", &p_abs[..pn], b"#", m.name(), b"@0.1.0"],
            &mut id,
        )
        .unwrap_or(0);
        write_json_str(system, &id[..idn]);
        i += 1;
    }
    let _ = system.write(File::OUTPUT, b"],\"target_directory\":");
    write_json_str(system, &td_abs[..tdn]);
    let _ = system.write(File::OUTPUT, b",\"version\":1,\"workspace_root\":");
    write_json_str(system, &ws_abs[..wsn]);
    let _ = system.write(File::OUTPUT, b"}\n");
    0
}

fn run_pkgid(system: &mut System, req: &Request, b: &Workspace) -> i32 {
    let mut chosen: Option<usize> = None;
    let mut count = 0usize;
    if let Some(want) = req.filter() {
        let mut i = 0;
        while i < b.count {
            if b.packages[i].manifest.name() == want {
                chosen = Some(i);
                count += 1;
            }
            i += 1;
        }
        if count == 0 {
            return error(
                system,
                &[
                    b"package ID specification `",
                    want,
                    b"` did not match any packages",
                ],
            );
        }
    } else {
        let mut i = 0;
        while i < b.count {
            if b.packages[i].selected {
                chosen = Some(i);
                count += 1;
            }
            i += 1;
        }
        if count != 1 {
            return error(
                system,
                &[b"cannot identify a single package; specify -p <PACKAGE>"],
            );
        }
    }
    let p = match chosen {
        Some(p) => p,
        None => return 1,
    };
    let mut p_abs = [0u8; PATH];
    let pn = abs_path(system, b.packages[p].dir(), &mut p_abs);
    let _ = system.write(File::OUTPUT, b"path+file://");
    let _ = system.write(File::OUTPUT, &p_abs[..pn]);
    let _ = system.write(File::OUTPUT, b"#");
    let _ = system.write(File::OUTPUT, b.packages[p].manifest.name());
    let _ = system.write(File::OUTPUT, b"@0.1.0\n");
    0
}

fn run_program(
    system: &mut System,
    runner_words: &List,
    program: &[u8],
    extra: &cap_common::command::words::Words,
) -> i32 {
    let mut args: [&[u8]; 256] = [b""; 256];
    let mut n = 0;
    let mut k = 1;
    while k < runner_words.count() && n < 255 {
        args[n] = runner_words.get(k);
        n += 1;
        k += 1;
    }
    args[n] = program;
    n += 1;
    let mut i = 0;
    while i < extra.count() && n < 256 {
        args[n] = extra.get(i);
        n += 1;
        i += 1;
    }
    match system.spawn(runner_words.get(0), &args[..n]) {
        Ok(s) => s,
        Err(_) => error(system, &[b"cannot run ", runner_words.get(0)]),
    }
}

fn run_tests(
    system: &mut System,
    req: &Request,
    runner_words: &List,
    list: &[u8],
    tally: &mut Tally,
) -> i32 {
    let mut text = [0u8; TEXT];
    let mut n = 0;
    match system.open(list, Access::Read) {
        Ok(f) => {
            while n < TEXT {
                match system.read(f, &mut text[n..]) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(_) => break,
                }
            }
            system.close(f);
        }
        Err(_) => return error(system, &[b"cannot read the test list ", list]),
    }
    let filter: &[u8] = match req.filter() {
        Some(f) => f,
        None => b"",
    };
    let mut include_ignored = false;
    let mut i = 0;
    while i < req.extra_args.count() {
        let w = req.extra_args.get(i);
        if w == b"--ignored" || w == b"--include-ignored" {
            include_ignored = true;
        }
        i += 1;
    }
    let mut count = 0u32;
    let mut s = 0;
    while s < n {
        let mut e = s;
        while e < n && text[e] != b'\n' {
            e += 1;
        }
        if e > s {
            count += 1;
        }
        s = e + 1;
    }
    let mut number = [0u8; 12];
    let d = decimal(count as u64, &mut number);
    let _ = system.write(File::OUTPUT, b"\nrunning ");
    let _ = system.write(File::OUTPUT, &number[..d]);
    let _ = system.write(
        File::OUTPUT,
        if count == 1 { b" test\n" } else { b" tests\n" },
    );
    let empty_extra = cap_common::command::words::Words::new();
    s = 0;
    while s < n {
        let mut e = s;
        while e < n && text[e] != b'\n' {
            e += 1;
        }
        let entry = &text[s..e];
        s = e + 1;
        if entry.is_empty() {
            continue;
        }
        let mut a = 0;
        while a < entry.len() && entry[a] != b' ' {
            a += 1;
        }
        let program = &entry[..a];
        let rest = if a < entry.len() {
            &entry[a + 1..]
        } else {
            b"" as &[u8]
        };
        let mut bnd = 0;
        while bnd < rest.len() && rest[bnd] != b' ' {
            bnd += 1;
        }
        let name = &rest[..bnd];
        let marks = &rest[bnd..];
        if !contains(name, filter) {
            tally.filtered += 1;
            continue;
        }
        let _ = system.write(File::OUTPUT, b"test ");
        let _ = system.write(File::OUTPUT, name);
        let _ = system.write(File::OUTPUT, b" ... ");
        if contains(marks, b"ignore") && !include_ignored {
            let _ = system.write(File::OUTPUT, b"ignored\n");
            tally.ignored += 1;
            continue;
        }
        let status = run_program(system, runner_words, program, &empty_extra);
        let panics = contains(marks, b"should_panic");
        let ok = if panics { status != 0 } else { status == 0 };
        if ok {
            let _ = system.write(File::OUTPUT, b"ok\n");
            tally.passed += 1;
        } else {
            let _ = system.write(File::OUTPUT, b"FAILED\n");
            tally.failed += 1;
        }
    }
    0
}

fn run_tree(system: &mut System, b: &Workspace) -> i32 {
    let mut i = 0;
    while i < b.count {
        if b.packages[i].selected {
            write_tree_node(system, b, i, 0);
        }
        i += 1;
    }
    0
}

fn run_verify_project(system: &mut System, manifest_path: &[u8]) -> i32 {
    match Manifest::read(system, manifest_path) {
        Ok(_) => {
            let _ = system.write(File::OUTPUT, b"{\"success\":\"true\"}\n");
            0
        }
        Err(r) => {
            let _ = system.write(File::OUTPUT, b"{\"invalid\":");
            write_json_str(system, r.reason());
            let _ = system.write(File::OUTPUT, b"}\n");
            1
        }
    }
}

fn shell(system: &mut System, script: &[u8], out: &mut [u8; TEXT]) -> usize {
    let f = match system.spawn_piped(b"sh", &[b"-c", script], &[]) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut n = 0;
    while n < TEXT {
        match system.read(f, &mut out[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => break,
        }
    }
    system.close(f);
    n
}

fn write_json_str(system: &mut System, s: &[u8]) {
    let _ = system.write(File::OUTPUT, b"\"");
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'"' {
            let _ = system.write(File::OUTPUT, b"\\\"");
        } else if s[i] == b'\\' {
            let _ = system.write(File::OUTPUT, b"\\\\");
        } else {
            let _ = system.write(File::OUTPUT, &s[i..i + 1]);
        }
        i += 1;
    }
    let _ = system.write(File::OUTPUT, b"\"");
}

fn write_tree_node(system: &mut System, b: &Workspace, p: usize, depth: u32) {
    let m = b.packages[p].manifest;
    let _ = system.write(File::OUTPUT, m.name());
    let _ = system.write(File::OUTPUT, b" v0.1.0 (");
    let _ = system.write(File::OUTPUT, b.packages[p].dir());
    let _ = system.write(File::OUTPUT, b")\n");
    if depth >= 16 {
        return;
    }
    let n = m.dependencies.count();
    let mut j = 0;
    while j < n {
        let mut k = 0;
        while k < depth {
            let _ = system.write(File::OUTPUT, b"    ");
            k += 1;
        }
        if j + 1 < n {
            let _ = system.write(File::OUTPUT, b"|-- ");
        } else {
            let _ = system.write(File::OUTPUT, b"`-- ");
        }
        let d = b.dependency_index(p, m.dependency_paths.get(j));
        if d != usize::MAX {
            write_tree_node(system, b, d, depth + 1);
        } else {
            let _ = system.write(File::OUTPUT, m.dependencies.get(j));
            let _ = system.write(File::OUTPUT, b"\n");
        }
        j += 1;
    }
}
