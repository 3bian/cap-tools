// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod entry;
pub mod usage;

use cap_common::options::arguments::Arguments;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
pub use entry::Entry;
pub use usage::Usage;
use crate::image::Image;

pub const ALIGN: u8 = 3;
pub const DEFINE: u8 = 4;
pub const DISCARD: u8 = 8;
pub const ENTRY: usize = 40;
pub const FACTS: u8 = 6;

pub static FLAGS: [Flag; 45] = [
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"objects and archives, linked in this order",
    ),
    Flag::new(
        b"--align",
        Takes::Value,
        b"NAME=N",
        b"align output section NAME to N bytes",
    ),
    Flag::new(
        b"--build-id",
        Takes::Nothing,
        b"",
        b"add a .note.gnu.build-id: the SHA-1 of the written file",
    ),
    Flag::new(
        b"--compartment",
        Takes::Nothing,
        b"",
        b"write a CHERIoT compartment: a relocatable object laid out as the RTOS's compartment.ldscript (export table, import table, .text, .init_array, .rodata, .data, .bss, .sealed_objects), every relocation kept for the RTOS's firmware link",
    ),
    Flag::new(
        b"--define",
        Takes::Value,
        b"SYM=VALUE",
        b"define SYM as a number or another symbol",
    ),
    Flag::new(
        b"--discard",
        Takes::Value,
        b"PATTERN",
        b"drop input sections called PATTERN (a trailing * matches any rest), as a script's /DISCARD/",
    ),
    Flag::new(
        b"--dynamic-linker",
        Takes::Value,
        b"PATH",
        b"write a dynamic ELF executable with PT_INTERP set to PATH and DT_NEEDED entries for input shared libraries",
    ),
    Flag::new(
        b"--emit-build-manifest",
        Takes::Value,
        b"FILE",
        b"write an entry-point LISP build manifest to FILE",
    ),
    Flag::new(
        b"--emit-verdict-axioms",
        Takes::Value,
        b"FILE",
        b"write compositional .verdict.axioms manifest to FILE",
    ),
    Flag::new(
        b"--entry",
        Takes::Value,
        b"SYM",
        b"the entry point (default _start)",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the --insn streams and addr_of facts to FILE",
    ),
    Flag::new(
        b"--firmware",
        Takes::Value,
        b"FILE",
        b"link CHERIoT firmware from compartments, as the project resolved in FILE (cap-make's resolved.lisp) describes: the board's layout, the stacks, trusted stacks and shared objects, and the RTOS loader's header",
    ),
    Flag::new(
        b"--gc",
        Takes::Nothing,
        b"",
        b"drop sections unreachable from the entry",
    ),
    Flag::new(
        b"--group",
        Takes::Value,
        b"OUT=PATTERN",
        b"place input sections matching PATTERN (*, ? and [...] wildcards) into output section OUT, in rule order",
    ),
    Flag::new(
        b"--insn",
        Takes::Value,
        b"FILE",
        b"read the assembler's insn facts from FILE (repeatable)",
    ),
    Flag::new(
        b"--keep",
        Takes::Value,
        b"NAME",
        b"with --gc, keep sections called NAME",
    ),
    Flag::new(
        b"--lisp-dir",
        Takes::Value,
        b"DIR",
        b"search DIR for mirrored .lisp/.opt.lisp/.s.lisp/.s.opt.lisp files",
    ),
    Flag::new(
        b"--load-address",
        Takes::Value,
        b"NAME=ADDR",
        b"load output section NAME at ADDR (its segment's physical address), as AT(ADDR)",
    ),
    Flag::new(
        b"--load-offset",
        Takes::Value,
        b"OFFSET",
        b"subtract OFFSET from every PT_LOAD segment virtual address to compute its physical load address",
    ),
    Flag::new(
        b"--lto",
        Takes::Nothing,
        b"",
        b"run strictly intra-compartment LISP LTO over linked units",
    ),
    Flag::new(
        b"--min-size",
        Takes::Value,
        b"SEC=SIZE",
        b"ensure output section SEC exists and is at least SIZE bytes long (zero-padded)",
    ),
    Flag::new(
        b"--no-lisp",
        Takes::Nothing,
        b"",
        b"do not emit automatic <output>.build.lisp manifest",
    ),
    Flag::new(
        b"--no-relax",
        Takes::Nothing,
        b"",
        b"do not relax: keep every call, address pair, TLS sequence and alignment padding as assembled",
    ),
    Flag::new(
        b"--no-relax-gp",
        Takes::Nothing,
        b"",
        b"relax, but never to gp-relative addressing",
    ),
    Flag::new(
        b"--no-symbols",
        Takes::Nothing,
        b"",
        b"leave out .symtab and .strtab",
    ),
    Flag::new(
        b"--no-whole-archive",
        Takes::Nothing,
        b"",
        b"load only needed members of the archives that follow (the default)",
    ),
    Flag::new(
        b"--order",
        Takes::Value,
        b"NAME,...",
        b"output sections first, in this order",
    ),
    Flag::new(
        b"--page-size",
        Takes::Value,
        b"N",
        b"the segments' alignment in the file and in memory (a power of two, default 4096)",
    ),
    Flag::new(
        b"--pie",
        Takes::Nothing,
        b"",
        b"write a position-independent executable",
    ),
    Flag::new(
        b"--raw",
        Takes::Nothing,
        b"",
        b"write only the loadable bytes",
    ),
    Flag::new(
        b"--script",
        Takes::Value,
        b"FILE",
        b"read GNU linker script FILE",
    ),
    Flag::new(
        b"--section-start",
        Takes::Value,
        b"NAME=ADDR",
        b"the address of output section NAME",
    ),
    Flag::new(
        b"--single-load",
        Takes::Nothing,
        b"",
        b"place all allocated sections into a single RX PT_LOAD segment starting with ELF headers",
    ),
    Flag::new(
        b"--soname",
        Takes::Value,
        b"NAME",
        b"set DT_SONAME for shared library output",
    ),
    Flag::new(
        b"--sort-by-name",
        Takes::Value,
        b"PATTERN",
        b"put the input sections called PATTERN in name order within their output section, as SORT",
    ),
    Flag::new(
        b"--text-start",
        Takes::Value,
        b"ADDR",
        b"the address of .text",
    ),
    Flag::new(
        b"--version-script",
        Takes::Value,
        b"FILE",
        b"read GNU symbol version script FILE",
    ),
    Flag::new(
        b"--whole-archive",
        Takes::Nothing,
        b"",
        b"load every member of the archives that follow, needed or not",
    ),
    Flag::new(
        b"-Bsymbolic",
        Takes::Nothing,
        b"",
        b"bind every symbol inside the shared object",
    ),
    Flag::new(
        b"-Bsymbolic-functions",
        Takes::Nothing,
        b"",
        b"bind defined function symbols inside the shared object",
    ),
    Flag::new(
        b"-T",
        Takes::Value,
        b"FILE",
        b"read GNU linker script FILE",
    ),
    Flag::new(
        b"-flto",
        Takes::Nothing,
        b"",
        b"alias for --lto",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"the output (default a.out)"),
    Flag::new(b"-r", Takes::Nothing, b"", b"write a relocatable object"),
    Flag::new(
        b"-shared",
        Takes::Nothing,
        b"",
        b"write a shared object; its default-visibility symbols may be interposed unless -Bsymbolic",
    ),
];

pub const GROUP: u8 = 11;
pub const INSN: u8 = 7;
pub const KEEP: u8 = 5;
pub const LOAD: u8 = 10;
pub const MIN_SIZE: u8 = 12;
pub const NAME: usize = 256;
pub const ORDER: u8 = 2;
pub const PATH: usize = 1024;
pub const SECTION_START: u8 = 1;
pub const SORT: u8 = 9;
const WHOLE: u64 = 1 << 31;

pub struct Options {
    pub image: Image,
    pub symbolic: bool,
    pub symbolic_functions: bool,
    pub gc: bool,
    pub symbols: bool,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub entry: [u8; NAME],
    pub entry_length: usize,
    pub entry_given: bool,
    pub text_start: Option<u64>,
    pub whole: bool,
    pub page_size: u64,
    pub build_id: bool,
    pub relax: bool,
    pub relax_gp: bool,
    pub single_load: bool,
    pub load_offset: u64,
    pub compartment: bool,
    pub firmware: [u8; PATH],
    pub firmware_length: usize,
    pub dynamic_linker: [u8; PATH],
    pub dynamic_linker_length: usize,
    pub build_manifest: [u8; PATH],
    pub build_manifest_length: usize,
    pub lisp_dir: [u8; PATH],
    pub lisp_dir_length: usize,
    pub no_lisp: bool,
    pub lto: bool,
    pub verdict_axioms: [u8; PATH],
    pub verdict_axioms_length: usize,
    pub script: [u8; PATH],
    pub script_length: usize,
    pub soname: [u8; NAME],
    pub soname_length: usize,
    pub version_script: [u8; PATH],
    pub version_script_length: usize,
    pub inputs: Store,
    pub list: Store,
    pub texts: Bytes,
}

impl Options {
    pub fn add_input(&mut self, system: &mut System, path: &[u8], whole: bool) -> Option<u32> {
        let at = self.text(system, path).ok()?;
        let mut record = [0u8; 12];
        Field::set(&mut record, 0, 8, at);
        Field::set(
            &mut record,
            8,
            4,
            path.len() as u64 | if whole { WHOLE } else { 0 },
        );
        let index = self.inputs.length() as u32;
        self.inputs.add(system, &record).ok()?;
        Some(index)
    }

    fn compartment(&mut self, system: &mut System) -> Result<(), Usage> {
        if self.compartment {
            return Ok(());
        }
        self.image(Image::Relocatable)?;
        self.compartment = true;
        let mut i = 0;
        while i < crate::cheriot::SECTIONS.len() {
            self.entry(system, ORDER, crate::cheriot::SECTIONS[i], 0, b"", true)?;
            i += 1;
        }
        let imports: &[u8] = b"__start_.compartment_import_table";
        self.entry(
            system,
            DEFINE,
            b"__compartment_pcc_start",
            0,
            imports,
            false,
        )?;
        self.entry(system, DEFINE, b".compartment_switcher", 0, imports, false)?;
        self.entry(
            system,
            DEFINE,
            b"__compartment_code_start",
            0,
            b"__start_.text",
            false,
        )?;
        self.entry(system, DISCARD, b".comment", 0, b"", true)
    }

    pub fn copy(&mut self, system: &mut System, at: u64, length: u32, out: &mut [u8]) -> usize {
        let mut n = 0;
        while n < length as usize && n < out.len() {
            match self.texts.get(system, at + n as u64) {
                Ok(b) => out[n] = b,
                Err(_) => break,
            }
            n += 1;
        }
        n
    }

    pub fn entry(
        &mut self,
        system: &mut System,
        kind: u8,
        name: &[u8],
        value: u64,
        text: &[u8],
        numeric: bool,
    ) -> Result<(), Usage> {
        let name_at = self.text(system, name)?;
        let text_at = self.text(system, text)?;
        let e = Entry {
            kind,
            name: name_at,
            name_length: name.len() as u32,
            value,
            text: text_at,
            text_length: text.len() as u32,
            numeric,
        };
        let mut b = [0u8; ENTRY];
        e.write(&mut b);
        if self.list.add(system, &b).is_err() {
            return Err(Usage::new(b"C006", b"a table window"));
        }
        Ok(())
    }

    pub fn finish(&self) -> Result<(), Usage> {
        if self.firmware_length > 0 && (self.compartment || self.image != Image::Executable) {
            return Err(Usage::new(
                b"C002",
                b"--firmware links an executable: not with --compartment, -r, --raw, --pie or -shared",
            ));
        }
        if self.dynamic_linker_length > 0
            && (self.compartment
                || self.firmware_length > 0
                || self.image == Image::Relocatable
                || self.image == Image::Raw
                || self.image == Image::Shared)
        {
            return Err(Usage::new(
                b"C002",
                b"--dynamic-linker is for executables only: not with -r, --raw, -shared, --compartment or --firmware",
            ));
        }
        if (self.symbolic || self.symbolic_functions) && self.image != Image::Shared {
            return Err(Usage::new(b"C002", b"-Bsymbolic needs -shared"));
        }
        if self.inputs.length() == 0 {
            return Err(Usage::new(b"C002", b"no input files"));
        }
        Ok(())
    }

    pub fn finish_windows(&mut self, system: &mut System) {
        self.inputs.finish(system);
        self.list.finish(system);
        self.texts.finish(system);
    }

    pub fn get(&mut self, system: &mut System, index: u64) -> Option<Entry> {
        let mut b = [0u8; ENTRY];
        if self.list.get(system, index, &mut b).is_err() {
            return None;
        }
        Some(Entry::read(&b))
    }

    fn image(&mut self, image: Image) -> Result<(), Usage> {
        if self.image != Image::Executable && self.image != image {
            return Err(Usage::new(
                b"C002",
                b"choose one of -r, --raw, --pie and -shared",
            ));
        }
        self.image = image;
        Ok(())
    }

    pub fn input(&mut self, system: &mut System, index: u32, out: &mut [u8]) -> usize {
        let mut record = [0u8; 12];
        if self.inputs.get(system, index as u64, &mut record).is_err() {
            return 0;
        }
        let at = Field::get(&record, 0, 8);
        let length = (Field::get(&record, 8, 4) & !WHOLE) as u32;
        self.copy(system, at, length, out)
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Option<Options> {
        let inputs = match Store::new(system, directory, 12, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let list = match Store::new(system, directory, ENTRY, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let texts = match Bytes::new(system, directory, pages) {
            Ok(b) => b,
            Err(_) => return None,
        };
        let mut options = Options {
            image: Image::Executable,
            symbolic: false,
            symbolic_functions: false,
            gc: false,
            symbols: true,
            output: [0; PATH],
            output_length: 5,
            entry: [0; NAME],
            entry_length: 6,
            entry_given: false,
            text_start: None,
            whole: false,
            page_size: crate::placement::PAGE,
            build_id: false,
            relax: true,
            relax_gp: true,
            single_load: false,
            load_offset: 0,
            compartment: false,
            firmware: [0; PATH],
            firmware_length: 0,
            dynamic_linker: [0; PATH],
            dynamic_linker_length: 0,
            build_manifest: [0; PATH],
            build_manifest_length: 0,
            lisp_dir: [0; PATH],
            lisp_dir_length: 0,
            no_lisp: false,
            lto: false,
            verdict_axioms: [0; PATH],
            verdict_axioms_length: 0,
            script: [0; PATH],
            script_length: 0,
            soname: [0; NAME],
            soname_length: 0,
            version_script: [0; PATH],
            version_script_length: 0,
            inputs,
            list,
            texts,
        };
        options.output[..5].copy_from_slice(b"a.out");
        options.entry[..6].copy_from_slice(b"_start");
        Some(options)
    }

    pub fn set_entry(&mut self, name: &[u8]) {
        if !name.is_empty() && name.len() <= NAME {
            self.entry[..name.len()].copy_from_slice(name);
            self.entry_length = name.len();
            self.entry_given = true;
        }
    }

    pub fn take(&mut self, system: &mut System, arguments: &Arguments) -> Result<(), Usage> {
        let v = arguments.value();
        if arguments.flag().is_none() {
            if v.is_empty() {
                return Err(Usage::new(b"C002", b"an empty input name"));
            }
            let whole = self.whole;
            return match self.add_input(system, v, whole) {
                Some(_) => Ok(()),
                None => Err(Usage::new(b"C006", b"a table window")),
            };
        }
        if arguments.is(b"-o") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.output[..v.len()].copy_from_slice(v);
            self.output_length = v.len();
        } else if arguments.is(b"--entry") {
            if v.is_empty() || v.len() > NAME {
                return Err(Usage::new(b"C002", v));
            }
            self.entry[..v.len()].copy_from_slice(v);
            self.entry_length = v.len();
            self.entry_given = true;
        } else if arguments.is(b"--text-start") {
            match number(v) {
                Some(n) => self.text_start = Some(n),
                None => return Err(Usage::new(b"C002", v)),
            }
        } else if arguments.is(b"--section-start") || arguments.is(b"--align") {
            let kind = if arguments.is(b"--align") {
                ALIGN
            } else {
                SECTION_START
            };
            let (name, value) = match split(v) {
                Some(p) => p,
                None => return Err(Usage::new(b"C002", v)),
            };
            let n = match number(value) {
                Some(n) => n,
                None => return Err(Usage::new(b"C002", v)),
            };
            if kind == ALIGN && n != 0 && n & (n - 1) != 0 {
                return Err(Usage::new(b"C002", v));
            }
            let val = if kind == ALIGN && n == 0 { 1 } else { n };
            self.entry(system, kind, name, val, b"", true)?;
        } else if arguments.is(b"--define") {
            let (name, value) = match split(v) {
                Some(p) => p,
                None => return Err(Usage::new(b"C002", v)),
            };
            match number(value) {
                Some(n) => self.entry(system, DEFINE, name, n, b"", true)?,
                None => self.entry(system, DEFINE, name, 0, value, false)?,
            }
        } else if arguments.is(b"--facts") || arguments.is(b"--insn") {
            if v.is_empty() {
                return Err(Usage::new(b"C002", v));
            }
            let kind = if arguments.is(b"--facts") {
                FACTS
            } else {
                INSN
            };
            self.entry(system, kind, v, 0, b"", true)?;
        } else if arguments.is(b"--keep") {
            if v.is_empty() {
                return Err(Usage::new(b"C002", v));
            }
            self.entry(system, KEEP, v, 0, b"", true)?;
        } else if arguments.is(b"--discard") || arguments.is(b"--sort-by-name") {
            if v.is_empty() || v.len() > NAME {
                return Err(Usage::new(b"C002", v));
            }
            let kind = if arguments.is(b"--discard") {
                DISCARD
            } else {
                SORT
            };
            self.entry(system, kind, v, 0, b"", true)?;
        } else if arguments.is(b"--load-address") {
            let (name, value) = match split(v) {
                Some(p) => p,
                None => return Err(Usage::new(b"C002", v)),
            };
            match number(value) {
                Some(n) => self.entry(system, LOAD, name, n, b"", true)?,
                None => return Err(Usage::new(b"C002", v)),
            }
        } else if arguments.is(b"--group") {
            let (out, pat) = match split(v) {
                Some(p) => p,
                None => return Err(Usage::new(b"C002", v)),
            };
            if out.is_empty() || pat.is_empty() || out.len() > NAME || pat.len() > NAME {
                return Err(Usage::new(b"C002", v));
            }
            self.entry(system, GROUP, pat, 0, out, false)?;
        } else if arguments.is(b"--load-offset") {
            match number(v) {
                Some(n) => self.load_offset = n,
                None => return Err(Usage::new(b"C002", v)),
            }
        } else if arguments.is(b"--min-size") {
            let (name, value) = match split(v) {
                Some(p) => p,
                None => return Err(Usage::new(b"C002", v)),
            };
            match number(value) {
                Some(n) => self.entry(system, MIN_SIZE, name, n, b"", true)?,
                None => return Err(Usage::new(b"C002", v)),
            }
        } else if arguments.is(b"--single-load") {
            self.single_load = true;
        } else if arguments.is(b"--soname") {
            if v.is_empty() || v.len() > NAME {
                return Err(Usage::new(b"C002", v));
            }
            self.soname[..v.len()].copy_from_slice(v);
            self.soname_length = v.len();
        } else if arguments.is(b"--version-script") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.version_script[..v.len()].copy_from_slice(v);
            self.version_script_length = v.len();
        } else if arguments.is(b"--emit-build-manifest") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.build_manifest[..v.len()].copy_from_slice(v);
            self.build_manifest_length = v.len();
        } else if arguments.is(b"--lisp-dir") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.lisp_dir[..v.len()].copy_from_slice(v);
            self.lisp_dir_length = v.len();
        } else if arguments.is(b"--no-lisp") {
            self.no_lisp = true;
        } else if arguments.is(b"--lto") || arguments.is(b"-flto") {
            self.lto = true;
        } else if arguments.is(b"--emit-verdict-axioms") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.verdict_axioms[..v.len()].copy_from_slice(v);
            self.verdict_axioms_length = v.len();
        } else if arguments.is(b"-T") || arguments.is(b"--script") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            if self.script_length > 0 {
                return Err(Usage::new(b"C002", b"more than one linker script"));
            }
            self.script[..v.len()].copy_from_slice(v);
            self.script_length = v.len();
        } else if arguments.is(b"--order") {
            let mut start = 0;
            let mut i = 0;
            while i <= v.len() {
                if i == v.len() || v[i] == b',' {
                    if i == start {
                        return Err(Usage::new(b"C002", v));
                    }
                    self.entry(system, ORDER, &v[start..i], 0, b"", true)?;
                    start = i + 1;
                }
                i += 1;
            }
        } else if arguments.is(b"--gc") {
            self.gc = true;
        } else if arguments.is(b"-r") {
            return self.image(Image::Relocatable);
        } else if arguments.is(b"--raw") {
            return self.image(Image::Raw);
        } else if arguments.is(b"--pie") {
            return self.image(Image::Pie);
        } else if arguments.is(b"-shared") {
            return self.image(Image::Shared);
        } else if arguments.is(b"-Bsymbolic") {
            self.symbolic = true;
        } else if arguments.is(b"-Bsymbolic-functions") {
            self.symbolic_functions = true;
        } else if arguments.is(b"--no-symbols") {
            self.symbols = false;
        } else if arguments.is(b"--build-id") {
            self.build_id = true;
        } else if arguments.is(b"--no-relax") {
            self.relax = false;
        } else if arguments.is(b"--no-relax-gp") {
            self.relax_gp = false;
        } else if arguments.is(b"--page-size") {
            match number(v) {
                Some(n) if n >= 4096 && n.is_power_of_two() => self.page_size = n,
                _ => return Err(Usage::new(b"C002", v)),
            }
        } else if arguments.is(b"--whole-archive") {
            self.whole = true;
        } else if arguments.is(b"--compartment") {
            return self.compartment(system);
        } else if arguments.is(b"--firmware") {
            if v.is_empty() || v.len() > PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.firmware[..v.len()].copy_from_slice(v);
            self.firmware_length = v.len();
        } else if arguments.is(b"--dynamic-linker") {
            if v.is_empty() || v.len() >= PATH {
                return Err(Usage::new(b"C002", v));
            }
            self.dynamic_linker[..v.len()].copy_from_slice(v);
            self.dynamic_linker_length = v.len();
        } else if arguments.is(b"--no-whole-archive") {
            self.whole = false;
        } else {
            return Err(Usage::new(b"C001", v));
        }
        Ok(())
    }

    fn text(&mut self, system: &mut System, text: &[u8]) -> Result<u64, Usage> {
        match self.texts.add(system, text) {
            Ok(at) => Ok(at),
            Err(_) => Err(Usage::new(b"C006", b"a table window")),
        }
    }

    pub fn whole_archive(&mut self, system: &mut System, index: u32) -> bool {
        let mut record = [0u8; 12];
        if self.inputs.get(system, index as u64, &mut record).is_err() {
            return false;
        }
        Field::get(&record, 8, 4) & WHOLE != 0
    }
}

fn match_class(pattern: &[u8], start: usize, ch: u8) -> Option<usize> {
    let mut i = start + 1;
    if i >= pattern.len() {
        return None;
    }
    let negate = pattern[i] == b'!' || pattern[i] == b'^';
    if negate {
        i += 1;
    }
    let mut matched = false;
    let mut first = true;
    while i < pattern.len() {
        if !first && pattern[i] == b']' {
            return if matched != negate { Some(i + 1) } else { None };
        }
        first = false;
        let lo = pattern[i];
        if i + 2 < pattern.len() && pattern[i + 1] == b'-' && pattern[i + 2] != b']' {
            let hi = pattern[i + 2];
            if ch >= lo && ch <= hi {
                matched = true;
            }
            i += 3;
        } else {
            if ch == lo {
                matched = true;
            }
            i += 1;
        }
    }
    None
}

pub fn matches(pattern: &[u8], name: &[u8]) -> bool {
    let mut pi = 0usize;
    let mut ni = 0usize;
    let mut star_p = usize::MAX;
    let mut star_n = 0usize;
    while ni < name.len() {
        if pi < pattern.len() && pattern[pi] == b'[' {
            if let Some(next_p) = match_class(pattern, pi, name[ni]) {
                pi = next_p;
                ni += 1;
            } else if star_p != usize::MAX {
                pi = star_p + 1;
                star_n += 1;
                ni = star_n;
            } else {
                return false;
            }
        } else if pi < pattern.len() && (pattern[pi] == b'?' || pattern[pi] == name[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star_p = pi;
            star_n = ni;
            pi += 1;
        } else if star_p != usize::MAX {
            pi = star_p + 1;
            star_n += 1;
            ni = star_n;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

pub fn number(text: &[u8]) -> Option<u64> {
    let (digits, base) = if text.len() > 2 && (&text[..2] == b"0x" || &text[..2] == b"0X") {
        (&text[2..], 16u64)
    } else {
        (text, 10u64)
    };
    if digits.is_empty() {
        return None;
    }
    let mut value = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let c = digits[i];
        let d = if c.is_ascii_digit() {
            (c - b'0') as u64
        } else if base == 16 && (b'a'..=b'f').contains(&c) {
            (c - b'a' + 10) as u64
        } else if base == 16 && (b'A'..=b'F').contains(&c) {
            (c - b'A' + 10) as u64
        } else if c == b'_' {
            i += 1;
            continue;
        } else {
            return None;
        };
        value = value.checked_mul(base)?.checked_add(d)?;
        i += 1;
    }
    Some(value)
}

fn split(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'=' {
            if i == 0 || i + 1 == text.len() {
                return None;
            }
            return Some((&text[..i], &text[i + 1..]));
        }
        i += 1;
    }
    None
}
