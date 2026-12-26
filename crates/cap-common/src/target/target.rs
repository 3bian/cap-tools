// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! The target (draft section 7, design D23): one name, `--target ISA[-VARIANT...]`,
//! from which the capability format, their realisation, the pointer model
//! and the default ABI are worked out; with the code model, environment and
//! draft modules, checked against each other; and the feature names that
//! `cond-expand`, `:requires` and table rows test. Everything is decided by
//! the flags, never by the machine running the compiler.

use super::abi::Abi;
use super::base::Base;
use super::capabilities::{Capabilities, Checked, Format};
use super::environment::Environment;
use super::extensions::Extensions;
use super::isa::Isa;
use super::model::Model;
use super::problem::Problem;
use super::profiles::Profiles;
use crate::options::flag::Flag;
use crate::options::takes::Takes;
use crate::system::system::System;
use crate::text::nearest::distance;

/// The target flags, for a program's flag table: every program shows
/// these, with the same names, order and wording.
pub const TARGET_FLAGS: [Flag; 5] = [
    Flag::new(
        b"--target",
        Takes::Value,
        b"ISA[-VARIANT]",
        b"ISA or profile, -softcaps, -hybrid (default rv64imac)",
    ),
    Flag::new(
        b"--abi",
        Takes::Value,
        b"ABI",
        b"psABI override (default from the target)",
    ),
    Flag::new(
        b"--code-model",
        Takes::Value,
        b"medlow|medany",
        b"code model (default medlow)",
    ),
    Flag::new(
        b"--allow-draft",
        Takes::Value,
        b"MODULE=VER,...",
        b"enable draft or unratified modules",
    ),
    Flag::new(
        b"--environment",
        Takes::Value,
        b"hosted|freestanding|kernel",
        b"runtime environment (default hosted)",
    ),
];

pub const DEFAULT_ISA: &[u8] = b"rv64imac";
const ALLOWED: usize = 16;
const TEXT: usize = 256;
/// The variants, in the order a canonical name lists them.
const VARIANTS: [&[u8]; 2] = [b"softcaps", b"hybrid"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    pub module: [u8; 32],
    pub module_length: usize,
    pub version: [u8; 64],
    pub version_length: usize,
}

pub struct Target {
    /// `--target` as given.
    pub given: [u8; TEXT],
    pub given_length: usize,
    /// `--abi` as given; after `check`, the ABI used.
    pub abi: Option<Abi>,
    pub model: Model,
    pub environment: Environment,
    pub allowed: [Allowed; ALLOWED],
    pub allowed_count: usize,
    /// Filled in by `check`.
    pub base: Base,
    /// The extensions, implied ones included.
    pub isa: Isa,
    /// The extensions named (a profile's and `g`'s expanded, and
    /// `zyhybrid` when `-hybrid` implies it): the recorded ISA.
    pub named: Isa,
    pub capabilities: Capabilities,
}

fn value_problem(flag: &[u8], value: &[u8]) -> Problem {
    Problem::new(b"C002", &[flag, b" does not take `", value, b"`"])
}

/// The ISA part of a target name: before its first `-`.
fn isa_part(name: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < name.len() && name[i] != b'-' {
        i += 1;
    }
    &name[..i]
}

/// A name built in a fixed buffer, for suggestions.
struct Name {
    bytes: [u8; 2048],
    length: usize,
}

impl Name {
    fn new() -> Name {
        Name {
            bytes: [0; 2048],
            length: 0,
        }
    }

    fn put(&mut self, text: &[u8]) -> &mut Name {
        self.length = put(&mut self.bytes, self.length, text);
        self
    }

    /// The canonical string of `isa`.
    fn isa(&mut self, isa: &Isa) -> &mut Name {
        let mut out = [0u8; 2048];
        let n = isa.isa_string(&mut out);
        self.put(&out[..n])
    }

    fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

/// `isa` with `remove` taken out and `add` put in (empty: none).
fn altered(isa: &Isa, remove: &[&[u8]], add: &[u8]) -> Isa {
    let mut copy = *isa;
    let mut i = 0;
    while i < remove.len() {
        copy.extensions.remove(remove[i]);
        i += 1;
    }
    if !add.is_empty() {
        copy.extension(add);
    }
    copy
}

impl Target {
    pub fn new() -> Target {
        let mut t = Target {
            given: [0; TEXT],
            given_length: 0,
            abi: None,
            model: Model::Medlow,
            environment: Environment::Hosted,
            allowed: [Allowed {
                module: [0; 32],
                module_length: 0,
                version: [0; 64],
                version_length: 0,
            }; ALLOWED],
            allowed_count: 0,
            base: Base::Rv64i,
            isa: Isa::new(64),
            named: Isa::new(64),
            capabilities: Capabilities::erased(),
        };
        t.given[..DEFAULT_ISA.len()].copy_from_slice(DEFAULT_ISA);
        t.given_length = DEFAULT_ISA.len();
        t
    }

    /// Takes one target flag. `Ok(false)` if `flag` is not a target flag;
    /// `Err` (C002) for a value the flag does not take.
    pub fn parse(&mut self, flag: &[u8], value: &[u8]) -> Result<bool, Problem> {
        match flag {
            b"--target" => {
                if value.is_empty() || value.len() > TEXT {
                    return Err(value_problem(flag, value));
                }
                self.given[..value.len()].copy_from_slice(value);
                self.given_length = value.len();
            }
            b"--abi" => match Abi::parse(value) {
                Some(a) => self.abi = Some(a),
                None => {
                    return Err(Problem::new(
                        b"C002",
                        &[
                            b"--abi does not take `",
                            value,
                            b"` (it takes lp64, lp64f, lp64d, lp64e, ilp32, ilp32f, ilp32d or ilp32e)",
                        ],
                    ));
                }
            },
            b"--code-model" => match Model::parse(value) {
                Some(m) => self.model = m,
                None => return Err(value_problem(flag, value)),
            },
            b"--environment" => match Environment::parse(value) {
                Some(e) => self.environment = e,
                None => return Err(value_problem(flag, value)),
            },
            b"--allow-draft" => self.allow(value)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Adds extension `name` to the ISA part of the `--target` given
    /// (`rv32emc` with `xcheriot` is `rv32emc_xcheriot`); false if the
    /// name would not fit.
    pub fn add_extension(&mut self, name: &[u8]) -> bool {
        let length = self.given_length;
        if length + 1 + name.len() > TEXT {
            return false;
        }
        let at = isa_part(&self.given[..length]).len();
        let mut rest = [0u8; TEXT];
        rest[..length - at].copy_from_slice(&self.given[at..length]);
        self.given[at] = b'_';
        self.given[at + 1..at + 1 + name.len()].copy_from_slice(name);
        let after = at + 1 + name.len();
        self.given[after..after + length - at].copy_from_slice(&rest[..length - at]);
        self.given_length = length + 1 + name.len();
        true
    }

    /// `MODULE=VERSION,...`.
    fn allow(&mut self, value: &[u8]) -> Result<(), Problem> {
        let mut at = 0;
        while at < value.len() {
            let mut end = at;
            while end < value.len() && value[end] != b',' {
                end += 1;
            }
            let item = &value[at..end];
            let mut eq = 0;
            while eq < item.len() && item[eq] != b'=' {
                eq += 1;
            }
            if eq == 0
                || eq + 1 >= item.len()
                || eq > 32
                || item.len() - eq - 1 > 64
                || self.allowed_count == ALLOWED
            {
                return Err(value_problem(b"--allow-draft", value));
            }
            let a = &mut self.allowed[self.allowed_count];
            a.module[..eq].copy_from_slice(&item[..eq]);
            a.module_length = eq;
            a.version[..item.len() - eq - 1].copy_from_slice(&item[eq + 1..]);
            a.version_length = item.len() - eq - 1;
            self.allowed_count += 1;
            at = end + 1;
        }
        Ok(())
    }

    /// The version `--allow-draft` gives for `module`.
    pub fn allowed_version(&self, module: &[u8]) -> Option<&[u8]> {
        let mut i = 0;
        while i < self.allowed_count {
            let a = &self.allowed[i];
            if &a.module[..a.module_length] == module {
                return Some(&a.version[..a.version_length]);
            }
            i += 1;
        }
        None
    }

    /// Is a draft or unratified module at `spec_version` enabled? A
    /// `-draft` suffix on the table's version is ignored.
    pub fn allows(&self, module: &[u8], spec_version: &[u8]) -> bool {
        let mut v = spec_version;
        if v.len() > 6 && &v[v.len() - 6..] == b"-draft" {
            v = &v[..v.len() - 6];
        }
        match self.allowed_version(module) {
            Some(given) => given == v,
            None => false,
        }
    }

    /// The ISA of the ISA part `text`: an ISA string, or a profile name
    /// with extensions after it (`rva23u64y`, `rv64lya`).
    fn read_isa(system: &mut System, directory: &[u8], text: &[u8]) -> Result<Isa, Problem> {
        // Check exact profile names first so pinned profiles starting with `rv32`/`rv64`
        // (such as `rv32y`, `rv64y`, `rv64lya`) resolve before raw ISA parsing.
        match Profiles::find(system, directory, text) {
            Ok(Some(isa)) => return Ok(isa),
            Ok(None) => {}
            Err(_) => {
                return Err(Problem::new(
                    b"C006",
                    &[b"the profile table could not be read"],
                ));
            }
        }
        if let Some(isa) = Isa::parse(text)? {
            return Ok(isa);
        }
        let mut length = text.len();
        while length >= 4 {
            match Profiles::find(system, directory, &text[..length]) {
                Ok(Some(mut isa)) => {
                    isa.extend(text, length)?;
                    return Ok(isa);
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(Problem::new(
                        b"C006",
                        &[b"the profile table could not be read"],
                    ));
                }
            }
            length -= 1;
        }
        Err(Problem::new(
            b"C004",
            &[b"`", text, b"` is neither an ISA string nor a profile"],
        ))
    }

    /// Resolves the target name: its ISA (or profile) and variants, the
    /// capabilities and pointer model they give, implied extensions and the
    /// ABI; refuses (C004) what does not fit together, naming a corrected
    /// target. `directory` holds a temporary file while the profile table
    /// is read.
    pub fn check(&mut self, system: &mut System, directory: &[u8]) -> Result<(), Problem> {
        let given_length = self.given_length;
        let mut given = [0u8; TEXT];
        given[..given_length].copy_from_slice(&self.given[..given_length]);
        let given = &given[..given_length];
        let isa_text = isa_part(given);
        // The variants, each once.
        let mut softcaps = false;
        let mut hybrid = false;
        let mut at = isa_text.len();
        while at < given.len() {
            let start = at + 1;
            let mut end = start;
            while end < given.len() && given[end] != b'-' {
                end += 1;
            }
            let word = &given[start..end];
            let seen = match word {
                b"softcaps" => {
                    let s = softcaps;
                    softcaps = true;
                    s
                }
                b"hybrid" => {
                    let s = hybrid;
                    hybrid = true;
                    s
                }
                _ => {
                    let a = distance(word, VARIANTS[0]);
                    let b = distance(word, VARIANTS[1]);
                    let near = if b < a { VARIANTS[1] } else { VARIANTS[0] };
                    return Err(Problem::new(
                        b"C004",
                        &[
                            b"`",
                            given,
                            b"`: unknown variant `",
                            word,
                            b"`; did you mean `",
                            near,
                            b"`? (variants: softcaps, hybrid)",
                        ],
                    ));
                }
            };
            if seen {
                return Err(Problem::new(
                    b"C004",
                    &[b"`", given, b"` names variant `", word, b"` twice"],
                ));
            }
            at = end;
        }
        let mut named = Target::read_isa(system, directory, isa_text)?;
        let y = named.extensions.has(b"y");
        let cheriot = named.extensions.has(b"xcheriot");
        let rv32e = named.bits == 32 && named.embedded;
        if y && cheriot {
            return Err(Problem::new(
                b"C004",
                &[
                    b"`",
                    given,
                    b"` names two capability formats, `y` (RVY) and `xcheriot` (CHERIoT); choose one",
                ],
            ));
        }
        if cheriot && !rv32e {
            return Err(Problem::new(
                b"C004",
                &[
                    b"CHERIoT is RV32E only; `",
                    given,
                    b"` is not an rv32e base (for example `rv32emc_xcheriot`)",
                ],
            ));
        }
        if y && (named.bits != 64 || named.embedded) {
            let mut n = Name::new();
            let mut hint: &[u8] = b"";
            if named.bits == 64 {
                hint = b"; Y needs an rv64i base";
            } else if !hybrid {
                n.isa(&altered(&named, &[b"y"], b"")).put(b"-softcaps");
                hint = b"; CHERIoT capabilities in software are `";
            }
            return Err(Problem::new(
                b"C004",
                &[
                    b"the Y format is RV64 only for now (RV32Y is not a target yet); `",
                    given,
                    b"` is not an rv64i target",
                    hint,
                    n.get(),
                    if n.length > 0 { b"`" as &[u8] } else { b"" },
                ],
            ));
        }
        if named.extensions.has(b"zyhybrid") && !y {
            return Err(Problem::new(
                b"C004",
                &[
                    b"`",
                    given,
                    b"`: zyhybrid is part of Y; name `y` too, or use -hybrid with -softcaps",
                ],
            ));
        }
        if softcaps && (y || cheriot) {
            let hardware = if y { b"y" as &[u8] } else { b"xcheriot" };
            let mut kept = Name::new();
            kept.isa(&named);
            if hybrid {
                kept.put(b"-hybrid");
            }
            let mut soft = Name::new();
            soft.isa(&altered(&named, &[b"y", b"zyhybrid", b"xcheriot"], b""))
                .put(b"-softcaps");
            if hybrid {
                soft.put(b"-hybrid");
            }
            return Err(Problem::new(
                b"C004",
                &[
                    b"`",
                    given,
                    b"`: -softcaps checks capabilities in software, so the hardware's `",
                    hardware,
                    b"` would be ignored; use `",
                    kept.get(),
                    b"` or `",
                    soft.get(),
                    b"`",
                ],
            ));
        }
        let format = if y || (softcaps && named.bits == 64) {
            Format::Y
        } else if cheriot || softcaps {
            Format::Cheriot
        } else {
            Format::None
        };
        if hybrid && format == Format::None {
            let mut n = Name::new();
            if named.bits == 64 && !named.embedded {
                n.put(b"; use `")
                    .isa(&altered(&named, &[], b"y"))
                    .put(b"-hybrid` or `")
                    .isa(&named)
                    .put(b"-softcaps-hybrid`");
            } else {
                n.put(b"; hybrid pointers are the Y format's, which is RV64 only");
            }
            return Err(Problem::new(
                b"C004",
                &[
                    b"`",
                    given,
                    b"`: -hybrid mixes integer pointers with capabilities, and this target has none",
                    n.get(),
                ],
            ));
        }
        if hybrid && format == Format::Cheriot {
            let mut n = Name::new();
            n.isa(&named);
            if softcaps {
                n.put(b"-softcaps");
            }
            return Err(Problem::new(
                b"C004",
                &[
                    b"`",
                    given,
                    b"`: CHERIoT is purecap only, with no integer-pointer mode; use `",
                    n.get(),
                    b"`",
                ],
            ));
        }
        let checked = if y || cheriot {
            Checked::Hardware
        } else if softcaps {
            Checked::Software
        } else {
            Checked::Erased
        };
        let capabilities = Capabilities {
            format,
            checked,
            hybrid,
        };
        // -hybrid on hardware Y is Zyhybrid's integer-pointer mode.
        if hybrid && checked == Checked::Hardware {
            named.extension(b"zyhybrid");
        }
        let mut isa = named;
        Target::imply(&mut isa, capabilities);
        Target::exclusions(&isa.extensions, capabilities)?;
        self.base = match (isa.bits, isa.embedded, capabilities.y_hardware()) {
            (64, _, true) => Base::Rv64y,
            (32, true, _) => Base::Rv32e,
            (32, false, _) => Base::Rv32i,
            (_, true, _) => Base::Rv64e,
            _ => Base::Rv64i,
        };
        let abi = match self.abi {
            Some(a) => a,
            None => Target::default_abi(&isa),
        };
        Target::abi_fits(abi, &isa)?;
        self.abi = Some(abi);
        self.isa = isa;
        self.named = named;
        self.capabilities = capabilities;
        Ok(())
    }

    /// Adds implied extensions (draft section 7.1): `d` gives `f`, `f` and
    /// `xcheriot` give `zicsr`, `b` gives `zba zbb zbs`; `c` gives `zca`, with `zcf` (RV32
    /// with `f`) and `zcd` (with `d`), or with `zcy` instead for RVY
    /// purecap code. The compressed extensions all give `zca`.
    fn imply(isa: &mut Isa, capabilities: Capabilities) {
        let e = &mut isa.extensions;
        if e.has(b"q") {
            e.add(b"d");
        }
        if e.has(b"d") {
            e.add(b"f");
        }
        if e.has(b"f") {
            e.add(b"zicsr");
        }
        // CHERIoT's core has Zicsr (its ISA document, and clang's CHERIoT
        // target: the RTOS's loader writes `mtvec` and `mie`; 11.F).
        if capabilities.cheriot_hardware() {
            e.add(b"zicsr");
        }
        if e.has(b"b") {
            e.add(b"zba");
            e.add(b"zbb");
            e.add(b"zbs");
        }
        if e.has(b"c") {
            e.add(b"zca");
            if capabilities.y_hardware() && !capabilities.hybrid {
                e.add(b"zcy");
            } else {
                if e.has(b"f") && isa.bits == 32 && !capabilities.cheriot_hardware() {
                    e.add(b"zcf");
                }
                if e.has(b"d") {
                    e.add(b"zcd");
                }
            }
        }
        if e.has(b"zcb")
            || e.has(b"zcd")
            || e.has(b"zcf")
            || e.has(b"zcmp")
            || e.has(b"zcmt")
            || e.has(b"zcy")
        {
            e.add(b"zca");
        }
    }

    /// Extensions that share encodings may not be enabled together.
    fn exclusions(e: &Extensions, capabilities: Capabilities) -> Result<(), Problem> {
        let pairs: [(&[u8], &[u8]); 6] = [
            (b"zcd", b"zcmp"),
            (b"zcd", b"zcmt"),
            (b"zcf", b"zclsd"),
            (b"zcy", b"zcd"),
            (b"zcy", b"zcmp"),
            (b"zcy", b"zcmt"),
        ];
        let mut i = 0;
        while i < pairs.len() {
            let (a, b) = pairs[i];
            if e.has(a) && e.has(b) {
                return Err(Problem::new(
                    b"C004",
                    &[
                        a,
                        b" and ",
                        b,
                        b" share encodings and cannot be enabled together",
                    ],
                ));
            }
            i += 1;
        }
        if capabilities.y_hardware() && e.has(b"zcy") && (e.has(b"zcf") || e.has(b"zclsd")) {
            return Err(Problem::new(
                b"C004",
                &[b"zcy shares encodings with zcf and zclsd"],
            ));
        }
        if capabilities.cheriot_hardware() && e.has(b"zclsd") {
            // Zclsd's c.ld/c.ldsp are CHERIoT's c.clc/c.clcsp (the
            // author's decision of 10 December 2026, section 7.1).
            return Err(Problem::new(
                b"C004",
                &[b"zclsd shares encodings with CHERIoT's capability loads and stores"],
            ));
        }
        Ok(())
    }

    /// As Clang: `d` gives lp64d/ilp32d, `f` lp64f/ilp32f, `e` ilp32e
    /// (lp64e), otherwise lp64/ilp32.
    fn default_abi(isa: &Isa) -> Abi {
        let d = isa.extensions.has(b"d");
        let f = isa.extensions.has(b"f");
        match (isa.bits, isa.embedded) {
            (32, true) => Abi::Ilp32e,
            (32, false) if d => Abi::Ilp32d,
            (32, false) if f => Abi::Ilp32f,
            (32, false) => Abi::Ilp32,
            (_, true) => Abi::Lp64e,
            _ if d => Abi::Lp64d,
            _ if f => Abi::Lp64f,
            _ => Abi::Lp64,
        }
    }

    fn abi_fits(abi: Abi, isa: &Isa) -> Result<(), Problem> {
        if abi.bits() != isa.bits {
            return Err(refuse(abi, b"does not match the base width"));
        }
        if abi.embedded() && !isa.embedded {
            return Err(refuse(
                abi,
                b"ilp32e and lp64e go with an rv32e or rv64e base",
            ));
        }
        if isa.embedded && !abi.embedded() {
            return Err(refuse(
                abi,
                b"an rv32e base takes ilp32e, and an rv64e base lp64e",
            ));
        }
        if let Some(f) = abi.float()
            && !isa.extensions.has(f)
        {
            return Err(refuse(
                abi,
                b"needs the floating-point extension it passes arguments in",
            ));
        }
        Ok(())
    }

    /// Does a feature name of draft section 7.2 hold for this target?
    pub fn has(&self, feature: &[u8]) -> bool {
        let c = self.capabilities;
        match feature {
            b"riscv" => true,
            b"rv32" => self.isa.bits == 32,
            b"rv64" => self.isa.bits == 64,
            b"rve" => self.isa.embedded,
            b"cheri" => c.hardware(),
            // The format, in hardware or software.
            b"rvy" => c.format == Format::Y,
            b"cheriot" => c.format == Format::Cheriot,
            b"purecap" => c.purecap(),
            b"hybrid" => c.hybrid,
            b"soft-caps" => c.software(),
            // Software CHERIoT checks these too (task 7.7.2).
            b"sealing-otypes" => {
                c.format == Format::Cheriot
                    || (c.y_hardware() && self.isa.extensions.has(b"zyseal"))
            }
            b"load-filter" | b"store-local" => c.format == Format::Cheriot,
            b"revocation" => c.revokes(),
            // A is Zaamo and Zalrsc: a row that `:requires` either (RVY's
            // `amoswap.y`, `lr.y`, `sc.y`) holds with A.
            b"zaamo" | b"zalrsc" => {
                self.isa.extensions.has(b"a") || self.isa.extensions.has(feature)
            }
            _ => {
                if let Some(abi) = self.abi
                    && abi.name() == feature
                {
                    return true;
                }
                self.model.name() == feature
                    || self.environment.name() == feature
                    || self.isa.extensions.has(feature)
            }
        }
    }

    /// The canonical target name: the named ISA, then `-softcaps` and
    /// `-hybrid` when they apply.
    pub fn name(&self, out: &mut [u8]) -> usize {
        let mut n = self.named.isa_string(out);
        if self.capabilities.software() {
            n = put(out, n, b"-softcaps");
        }
        if self.capabilities.hybrid {
            n = put(out, n, b"-hybrid");
        }
        n
    }

    /// Writes the target as one LISP form, for objects and facts:
    /// `(target {:name "..." :isa "..." :abi ... :capabilities {:format ...
    /// :checked ... :hybrid ...} :code-model ... :environment ... :allow-draft
    /// {MODULE "VERSION" ...}})`.
    pub fn write(&self, out: &mut [u8]) -> usize {
        let mut name = [0u8; 2048];
        let nl = self.name(&mut name);
        let mut isa = [0u8; 2048];
        let n = self.named.isa_string(&mut isa);
        let abi: &[u8] = match self.abi {
            Some(a) => a.name(),
            None => b"none",
        };
        let c = self.capabilities;
        let mut at = 0;
        let parts: [&[u8]; 19] = [
            b"(target {:name \"",
            &name[..nl],
            b"\" :isa \"",
            &isa[..n],
            b"\" :abi :",
            abi,
            b" :capabilities {:format :",
            c.format.name(),
            b" :checked :",
            c.checked.name(),
            b" :hybrid ",
            if c.hybrid { b"true" } else { b"false" },
            b"} :code-model :",
            self.model.name(),
            b" :environment :",
            self.environment.name(),
            b" :allow-draft {",
            b"",
            b"",
        ];
        let mut i = 0;
        while i < parts.len() {
            at = put(out, at, parts[i]);
            i += 1;
        }
        i = 0;
        while i < self.allowed_count {
            let a = &self.allowed[i];
            if i > 0 {
                at = put(out, at, b" ");
            }
            at = put(out, at, &a.module[..a.module_length]);
            at = put(out, at, b" \"");
            at = put(out, at, &a.version[..a.version_length]);
            at = put(out, at, b"\"");
            i += 1;
        }
        put(out, at, b"}})")
    }
}

fn refuse(abi: Abi, why: &[u8]) -> Problem {
    Problem::new(b"C004", &[b"--abi ", abi.name(), b": ", why])
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut n = at;
    let mut i = 0;
    while i < bytes.len() && n < out.len() {
        out[n] = bytes[i];
        n += 1;
        i += 1;
    }
    n
}
