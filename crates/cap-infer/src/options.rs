// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod path;

use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::color::Color;
use cap_common::report::format::Format;
use cap_common::target::capabilities::Format as CapFormat;
use cap_common::target::target::Target;

use crate::ignore::Ignore;
pub use crate::options::path::Path;
use crate::report::ReportView;
use crate::safety::Checks;
use crate::safety::Enforcement;

pub const CONTRACTS: usize = 32;

pub const FLAGS: [Flag; 9] = [
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"extern contracts for functions defined elsewhere",
    ),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Takes::Nothing,
        b"",
        b"defer unproven external-callee warnings to Stage 5 manifest inference",
    ),
    Flag::new(
        b"--emit-signatures",
        Takes::Value,
        b"FILE",
        b"write this file's inferred signatures as extern contracts",
    ),
    Flag::new(
        b"--format",
        Takes::Value,
        b"FMT",
        b"report output format: human or lisp",
    ),
    Flag::new(
        b"--ignore-raii",
        Takes::Nothing,
        b"",
        b"allow unproven RAII resource ownership even under --strict-safety",
    ),
    Flag::new(
        b"--ignore-spatial",
        Takes::Nothing,
        b"",
        b"compile regions whose spatial safety is unproven, wrapped as (unsafe {:ignore :spatial})",
    ),
    Flag::new(
        b"--ignore-temporal",
        Takes::Nothing,
        b"",
        b"compile regions whose temporal safety is unproven, wrapped as (unsafe {:ignore :temporal})",
    ),
    Flag::new(
        b"--report",
        Takes::Value,
        b"VIEW",
        b"emit unified report: summary, hotspots, purecap, or all",
    ),
    Flag::new(
        b"--strict-safety",
        Takes::Nothing,
        b"",
        b"treat unproven RAII, temporal, and spatial sites as errors unless ignored",
    ),
];

pub const PATH: usize = 1024;

pub struct Options {
    pub ignore: Ignore,
    pub strict_safety: bool,
    pub defer_cross_tu_warnings: bool,
    pub contracts: [Path; CONTRACTS],
    pub contract_count: usize,
    pub emit_signatures: Path,
    pub facts: Path,
    pub unit: u64,
    pub node_base: u64,
    pub pointer_bytes: u64,
    pub address_bytes: u64,
    pub checks: Checks,
    pub enforcement: Option<Enforcement>,
    pub format: Format,
    pub color: Color,
    pub directory: Path,
    pub source: Option<cap_common::system::file::File>,
    pub map_locations: bool,
    pub quiet: bool,
    pub report: ReportView,
    pub report_only: bool,
}

impl Options {
    pub fn effective_enforcement(&self) -> Enforcement {
        match self.enforcement {
            Some(e) => e,
            None => Enforcement::from_checks(self.checks),
        }
    }

    pub fn new() -> Options {
        Options {
            ignore: Ignore::new(),
            strict_safety: false,
            defer_cross_tu_warnings: false,
            contracts: [Path::new(); CONTRACTS],
            contract_count: 0,
            emit_signatures: Path::new(),
            facts: Path::new(),
            unit: 0,
            node_base: 0,
            pointer_bytes: 8,
            address_bytes: 8,
            checks: Checks::none(),
            enforcement: None,
            format: Format::Human,
            color: Color::Automatic,
            directory: match Path::from(b".") {
                Some(p) => p,
                None => Path::new(),
            },
            source: None,
            map_locations: false,
            quiet: false,
            report: ReportView::None,
            report_only: false,
        }
    }

    pub fn parse(&mut self, flag: &[u8], value: &[u8]) -> bool {
        if self.ignore.parse(flag) {
            return true;
        }
        if flag == b"--strict-safety" {
            self.strict_safety = true;
            return true;
        }
        if flag == b"--defer-cross-tu-warnings" {
            self.defer_cross_tu_warnings = true;
            return true;
        }
        if flag == b"--contracts" {
            if self.contract_count == CONTRACTS {
                return false;
            }
            return match Path::from(value) {
                Some(p) => {
                    self.contracts[self.contract_count] = p;
                    self.contract_count += 1;
                    true
                }
                None => false,
            };
        }
        if flag == b"--format" {
            return match value {
                b"human" => {
                    self.format = Format::Human;
                    true
                }
                b"lisp" => {
                    self.format = Format::Lisp;
                    true
                }
                _ => false,
            };
        }
        if flag == b"--report" {
            return match ReportView::parse(value) {
                Some(view) => {
                    self.report = view;
                    true
                }
                None => false,
            };
        }
        if flag == b"--emit-signatures" {
            return match Path::from(value) {
                Some(p) => {
                    self.emit_signatures = p;
                    true
                }
                None => false,
            };
        }
        false
    }

    pub fn set_target(&mut self, target: &Target) {
        let addr = target.base.bits() as u64 / 8;
        self.address_bytes = addr;
        self.pointer_bytes = if target.capabilities.purecap() {
            match target.capabilities.format {
                CapFormat::Y => addr * 2,
                CapFormat::Cheriot => 8,
                CapFormat::None => addr,
            }
        } else {
            addr
        };
        self.checks = Checks::from_target(target);
        self.enforcement = Some(Enforcement::from_target(target));
    }
}
