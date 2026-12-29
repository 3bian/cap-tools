// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::tool::PATH;
use cap_common::command::words::Words;
use cap_common::language::Language;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use super::driver_command::DriverCommand;
use super::usage::Usage;

pub struct Options {
    pub command: DriverCommand,
    pub common: Common,
    pub target: Target,
    pub inputs: Words,
    pub target_flags: Words,
    pub common_flags: Words,
    pub contracts: Words,
    pub ignore_spatial: bool,
    pub ignore_temporal: bool,
    pub ignore_raii: bool,
    pub strict_safety: bool,
    pub defer_cross_tu_warnings: bool,
    pub release: bool,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub signatures: [u8; PATH],
    pub signatures_length: usize,
    pub to: Option<Language>,
    pub crate_type: [u8; 16],
    pub crate_type_length: usize,
    pub crate_name: [u8; 256],
    pub crate_name_length: usize,
    pub edition: [u8; 8],
    pub edition_length: usize,
    pub cfg: Words,
    pub externs: Words,
    pub test: bool,
    pub dep_info: [u8; PATH],
    pub dep_info_length: usize,
    pub only: [u8; 256],
    pub only_length: usize,
    pub build_dir: [u8; PATH],
    pub build_dir_length: usize,
    pub cache_dir: [u8; PATH],
    pub cache_dir_length: usize,
    pub no_cache: bool,
    pub watch: bool,
}

impl Options {
    pub fn build_dir(&self) -> &[u8] {
        if self.build_dir_length > 0 {
            &self.build_dir[..self.build_dir_length]
        } else {
            b".cap-build"
        }
    }

    pub fn cache_dir(&self) -> &[u8] {
        &self.cache_dir[..self.cache_dir_length]
    }

    pub fn facts(&self) -> &[u8] {
        &self.facts[..self.facts_length]
    }

    pub fn new(command: DriverCommand) -> Options {
        Options {
            command,
            common: Common::new(),
            target: Target::new(),
            inputs: Words::new(),
            target_flags: Words::new(),
            common_flags: Words::new(),
            contracts: Words::new(),
            ignore_spatial: false,
            ignore_temporal: false,
            ignore_raii: false,
            strict_safety: false,
            defer_cross_tu_warnings: false,
            release: false,
            output: [0; PATH],
            output_length: 0,
            facts: [0; PATH],
            facts_length: 0,
            signatures: [0; PATH],
            signatures_length: 0,
            to: None,
            crate_type: [0; 16],
            crate_type_length: 0,
            crate_name: [0; 256],
            crate_name_length: 0,
            edition: [0; 8],
            edition_length: 0,
            cfg: Words::new(),
            externs: Words::new(),
            test: false,
            dep_info: [0; PATH],
            dep_info_length: 0,
            only: [0; 256],
            only_length: 0,
            build_dir: [0; PATH],
            build_dir_length: 0,
            cache_dir: [0; PATH],
            cache_dir_length: 0,
            no_cache: false,
            watch: false,
        }
    }

    pub fn only(&self) -> &[u8] {
        &self.only[..self.only_length]
    }

    pub fn output(&self) -> &[u8] {
        &self.output[..self.output_length]
    }

    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        let mut named = false;
        loop {
            match arguments.next(system) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            if let Some(f) = arguments.flag()
                && (f.name == b"-q"
                    || f.name == b"-v"
                    || f.name == b"--color"
                    || f.name == b"--message-format"
                    || f.name == b"--window-pages")
            {
                let mut ok = self.common_flags.add(f.name);
                if f.takes == Takes::Value {
                    ok = ok && self.common_flags.add(arguments.value());
                }
                if !ok {
                    return Err(Usage::new(b"C002", &[b"the command line is too long"]));
                }
            }
            match self.common.parse(arguments) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            let flag: &[u8] = match arguments.flag() {
                Some(f) => f.name,
                None => b"",
            };
            let v = arguments.value();
            match self.target.parse(flag, v) {
                Ok(true) => {
                    if !self.target_flags.add(flag) || !self.target_flags.add(v) {
                        return Err(Usage::new(b"C002", &[b"the command line is too long"]));
                    }
                    continue;
                }
                Ok(false) => {}
                Err(p) => return Err(Usage::new(p.code, &[p.text()])),
            }
            let ok = if flag.is_empty() {
                if !named {
                    named = true;
                    true
                } else {
                    self.inputs.add(v)
                }
            } else if flag == b"-o" {
                match keep_path(&mut self.output, v) {
                    Some(n) => {
                        self.output_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--facts" {
                match keep_path(&mut self.facts, v) {
                    Some(n) => {
                        self.facts_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--emit-signatures" {
                match keep_path(&mut self.signatures, v) {
                    Some(n) => {
                        self.signatures_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--contracts" {
                self.contracts.add(flag) && self.contracts.add(v)
            } else if flag == b"--release" {
                self.release = true;
                true
            } else if flag == b"--ignore-spatial" {
                self.ignore_spatial = true;
                true
            } else if flag == b"--ignore-temporal" {
                self.ignore_temporal = true;
                true
            } else if flag == b"--ignore-raii" {
                self.ignore_raii = true;
                true
            } else if flag == b"--strict-safety" {
                self.strict_safety = true;
                true
            } else if flag == b"--defer-cross-tu-warnings" {
                self.defer_cross_tu_warnings = true;
                true
            } else if flag == b"--crate-type" {
                if v == b"bin" || v == b"lib" || v == b"rlib" {
                    self.crate_type[..v.len()].copy_from_slice(v);
                    self.crate_type_length = v.len();
                    true
                } else {
                    false
                }
            } else if flag == b"--crate-name" {
                if v.is_empty() || v.len() > self.crate_name.len() {
                    false
                } else {
                    self.crate_name[..v.len()].copy_from_slice(v);
                    self.crate_name_length = v.len();
                    true
                }
            } else if flag == b"--edition" {
                if v == b"2021" || v == b"2024" {
                    self.edition[..4].copy_from_slice(v);
                    self.edition_length = 4;
                    true
                } else {
                    false
                }
            } else if flag == b"--cfg" {
                !v.is_empty() && self.cfg.add(v)
            } else if flag == b"--extern" {
                !v.is_empty() && self.externs.add(v)
            } else if flag == b"--dep-info" {
                match keep_path(&mut self.dep_info, v) {
                    Some(n) => {
                        self.dep_info_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--only" {
                if v.is_empty() || v.len() > self.only.len() {
                    false
                } else {
                    self.only[..v.len()].copy_from_slice(v);
                    self.only_length = v.len();
                    true
                }
            } else if flag == b"--build-dir" {
                match keep_path(&mut self.build_dir, v) {
                    Some(n) => {
                        self.build_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--cache-dir" {
                match keep_path(&mut self.cache_dir, v) {
                    Some(n) => {
                        self.cache_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--no-cache" {
                self.no_cache = true;
                true
            } else if flag == b"--watch" {
                self.watch = true;
                true
            } else if flag == b"--test" {
                self.test = true;
                true
            } else if flag == b"--to" {
                self.to = Language::from_name(v);
                self.to.is_some()
            } else {
                false
            };
            if !ok {
                if flag.is_empty() {
                    return Err(Usage::new(b"C002", &[v]));
                }
                return Err(Usage::new(b"C002", &[flag, b" ", v]));
            }
        }
    }

    pub fn signatures(&self) -> &[u8] {
        &self.signatures[..self.signatures_length]
    }
}

fn keep_path(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}
