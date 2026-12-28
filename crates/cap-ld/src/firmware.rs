// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::access;
use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::error::Error as LispError;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::{align_up, decimal, hex, parse_decimal};
use cap_common::text::words::{append, copy};
use cap_common::window::input::Input;
use cap_common_elf::flags::Flags;
use cap_common_elf::section_names::family;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::options::{DISCARD, ORDER, SECTION_START};
use crate::part::{LIVE, Part};
use crate::section::{INPUTS, Section};
use crate::slots::Target;
use crate::symbols::{ABSOLUTE, UNDEFINED};

pub const TABLE: &[u8] = include_bytes!("../../../tables/make/loader.lisp");

pub const HEAD: u8 = 5;
pub const TAIL: u8 = 6;
pub const THREADS_TABLE: u8 = 7;
pub const RESERVED: u8 = 8;

pub const DECLARED: u32 = 0xf1;

pub const PARTS: usize = 256;
pub const THREADS: usize = 256;
pub const DEVICES: usize = 128;
pub const SHARED: usize = 256;
pub const SORTED: usize = 1024;
pub const FIELDS: usize = 128;
pub const RECORDS: usize = 32;
pub const LABEL: usize = 64;
pub const BYTES: usize = 16384;
const PAGE: u64 = 8;
const GUARD_PAGE_SIZE: u64 = 0x1000;
const HEAP_MAXIMUM: u64 = 512 * 1024;
const ORDERED: usize = 3 * PARTS + 3 * THREADS + SHARED + 32;

#[derive(Clone, Copy)]
pub struct Label {
    pub bytes: [u8; LABEL],
    pub length: usize,
}

impl Label {
    pub fn new() -> Label {
        Label {
            bytes: [0; LABEL],
            length: 0,
        }
    }

    pub fn of(text: &[u8]) -> Label {
        let mut l = Label::new();
        l.length = copy(&mut l.bytes, text);
        l
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Ordinary,
    Scheduler,
    Allocator,
    TokenLibrary,
    SoftwareRevoker,
    Switcher,
    Loader,
}

impl Role {
    fn of(keyword: &[u8]) -> Option<Role> {
        match keyword {
            b":scheduler" => Some(Role::Scheduler),
            b":allocator" => Some(Role::Allocator),
            b":token-library" => Some(Role::TokenLibrary),
            b":software-revoker" => Some(Role::SoftwareRevoker),
            b":switcher" => Some(Role::Switcher),
            b":loader" => Some(Role::Loader),
            _ => None,
        }
    }

    fn sections(self) -> Option<(&'static [u8], &'static [u8])> {
        match self {
            Role::Scheduler => Some((b"scheduler_code", b".scheduler_globals")),
            Role::Allocator => Some((b"allocator_code", b".allocator_globals")),
            Role::TokenLibrary => Some((b"token_library_code", b"")),
            Role::SoftwareRevoker => Some((b"software_revoker_code", b".software_revoker_globals")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Component {
    pub name: Label,
    pub library: bool,
    pub role: Role,
    pub object: u32,
    pub member: bool,
    pub code: u32,
    pub globals: u32,
    pub imports_at: u64,
    pub imports_size: u64,
    pub bss_offset: u64,
    pub export_section: u32,
    pub export_at: u64,
    pub export_size: u64,
    pub sealed_section: u32,
    pub sealed_at: u64,
    pub sealed_size: u64,
}

impl Component {
    fn new(name: Label, library: bool, role: Role) -> Component {
        Component {
            name,
            library,
            role,
            object: NONE,
            member: false,
            code: NONE,
            globals: NONE,
            imports_at: 0,
            imports_size: 0,
            bss_offset: 0,
            export_section: NONE,
            export_at: 0,
            export_size: 0,
            sealed_section: NONE,
            sealed_at: 0,
            sealed_size: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Thread {
    pub name: Label,
    pub compartment: Label,
    pub entry: Label,
    pub priority: u64,
    pub stack_size: u64,
    pub frames: u64,
    pub guard_page: bool,
    pub guard: u32,
    pub guard_label: Label,
    pub stack: u32,
    pub trusted: u32,
    pub entry_symbol: u32,
}

#[derive(Clone, Copy)]
pub struct Device {
    pub name: Label,
    pub address: u64,
    pub size: u64,
}

#[derive(Clone, Copy)]
pub struct Shared {
    pub name: Label,
    pub size: u64,
    pub section: u32,
}

#[derive(Clone, Copy)]
pub struct Region {
    pub origin: u64,
    pub size: u64,
    pub given: bool,
}

#[derive(Clone, Copy)]
pub struct LoaderField {
    pub record: Label,
    pub name: Label,
    pub kind: Label,
    pub shift: u32,
    pub round_up: bool,
    pub value: Label,
    pub integer: u64,
    pub compartment: Label,
    pub when_revoker: bool,
    pub library_zero: bool,
}

#[derive(Clone, Copy)]
pub struct LoaderRecord {
    pub name: Label,
    pub size: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Span {
    Whole,
    Head,
    Tail,
}

#[derive(Clone, Copy)]
pub struct Firmware {
    pub components: [Component; PARTS],
    pub component_count: usize,
    pub members: usize,
    pub ordinary: [usize; PARTS],
    pub ordinary_count: usize,
    pub library_count: u64,
    pub compartment_count: u64,
    pub threads: [Thread; THREADS],
    pub thread_count: usize,
    pub guard_pages: bool,
    pub devices: [Device; DEVICES],
    pub device_count: usize,
    pub shared: [Shared; SHARED],
    pub shared_count: usize,
    pub ram: Region,
    pub code: Region,
    pub data: Region,
    pub software_revoker: bool,
    pub fields: [LoaderField; FIELDS],
    pub field_count: usize,
    pub records: [LoaderRecord; RECORDS],
    pub record_count: usize,
    pub order: [u32; ORDERED],
    pub order_count: usize,
    pub rw_first: usize,
    pub loader_code: u32,
    pub switcher_code: u32,
    pub last_code: u32,
    pub trusted_stack: u32,
    pub last_stack: u32,
    pub cgps_first: u32,
    pub cgps_last: u32,
    pub sealed: u32,
    pub initialisers: u32,
    pub heap_start: u32,
    pub heap: u64,
    pub headers: u32,
    pub thread_config: u32,
    pub ephemeral_code: u32,
    pub ephemeral_data: u32,
}

impl Firmware {
    pub fn new() -> Firmware {
        let region = Region {
            origin: 0,
            size: 0,
            given: false,
        };
        let thread = Thread {
            name: Label::new(),
            compartment: Label::new(),
            entry: Label::new(),
            priority: 0,
            stack_size: 0,
            frames: 0,
            guard_page: false,
            guard: NONE,
            guard_label: Label::new(),
            stack: NONE,
            trusted: NONE,
            entry_symbol: NONE,
        };
        let field = LoaderField {
            record: Label::new(),
            name: Label::new(),
            kind: Label::new(),
            shift: 0,
            round_up: false,
            value: Label::new(),
            integer: 0,
            compartment: Label::new(),
            when_revoker: false,
            library_zero: false,
        };
        Firmware {
            components: [Component::new(Label::new(), false, Role::Ordinary); PARTS],
            component_count: 0,
            members: 0,
            ordinary: [0; PARTS],
            ordinary_count: 0,
            library_count: 0,
            compartment_count: 0,
            threads: [thread; THREADS],
            thread_count: 0,
            guard_pages: false,
            devices: [Device {
                name: Label::new(),
                address: 0,
                size: 0,
            }; DEVICES],
            device_count: 0,
            shared: [Shared {
                name: Label::new(),
                size: 0,
                section: NONE,
            }; SHARED],
            shared_count: 0,
            ram: region,
            code: region,
            data: region,
            software_revoker: false,
            fields: [field; FIELDS],
            field_count: 0,
            records: [LoaderRecord {
                name: Label::new(),
                size: 0,
            }; RECORDS],
            record_count: 0,
            order: [NONE; ORDERED],
            order_count: 0,
            rw_first: 0,
            loader_code: NONE,
            switcher_code: NONE,
            last_code: NONE,
            trusted_stack: NONE,
            last_stack: NONE,
            cgps_first: NONE,
            cgps_last: NONE,
            sealed: NONE,
            initialisers: NONE,
            heap_start: NONE,
            heap: 0,
            headers: NONE,
            thread_config: NONE,
            ephemeral_code: NONE,
            ephemeral_data: NONE,
        }
    }

    fn find(&self, name: &[u8]) -> usize {
        let mut i = 0;
        while i < self.component_count {
            if self.components[i].name.get() == name {
                return i;
            }
            i += 1;
        }
        usize::MAX
    }

    fn with_role(&self, role: Role) -> usize {
        let mut i = 0;
        while i < self.component_count {
            if self.components[i].role == role && self.components[i].object != NONE {
                return i;
            }
            i += 1;
        }
        usize::MAX
    }

    fn record_size(&self, name: &[u8]) -> u64 {
        let mut i = 0;
        while i < self.record_count {
            if self.records[i].name.get() == name {
                return self.records[i].size;
            }
            i += 1;
        }
        0
    }

    fn privileged(&self, k: usize) -> Option<Role> {
        let roles = [
            Role::Scheduler,
            Role::Allocator,
            Role::TokenLibrary,
            Role::SoftwareRevoker,
        ];
        if k >= roles.len() || (roles[k] == Role::SoftwareRevoker && !self.software_revoker) {
            return None;
        }
        Some(roles[k])
    }
}

fn text_of(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8],
) -> Result<usize, LispError> {
    if index == NO_NODE {
        return Ok(0);
    }
    let n = nodes.get(system, index)?;
    if n.kind != Kind::Symbol && n.kind != Kind::Text {
        return Ok(0);
    }
    let full = nodes.text(system, &n, out)?;
    Ok(if full > out.len() { out.len() } else { full })
}

fn label_of(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Label, LispError> {
    let mut l = Label::new();
    l.length = text_of(system, nodes, index, &mut l.bytes)?;
    Ok(l)
}

fn integer_of(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
) -> Result<Option<u64>, LispError> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, index)?;
    if n.kind == Kind::Integer && !n.negative && n.value <= u64::MAX as u128 {
        return Ok(Some(n.value as u64));
    }
    if n.kind == Kind::Symbol {
        let l = label_of(system, nodes, index)?;
        return Ok(crate::options::number(l.get()));
    }
    Ok(None)
}

fn key_integer(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
) -> Result<Option<u64>, LispError> {
    let v = access::lookup(system, nodes, map, key)?;
    integer_of(system, nodes, v)
}

fn key_label(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
) -> Result<Label, LispError> {
    let v = access::lookup(system, nodes, map, key)?;
    label_of(system, nodes, v)
}

fn key_boolean(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
) -> Result<Option<bool>, LispError> {
    let v = access::lookup(system, nodes, map, key)?;
    if v == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, v)?;
    if n.kind == Kind::Boolean {
        return Ok(Some(n.value != 0));
    }
    Ok(None)
}

struct Choice {
    board: Label,
    firmware: Label,
    board_matched: bool,
    firmware_matched: bool,
    boards: u32,
    firmwares: u32,
}

impl Linker {
    pub fn firmware_layout(&mut self) -> Result<(), Stop> {
        if self.options.firmware_length == 0 {
            return Ok(());
        }
        if !self.cheriot() {
            return Err(self.error(
                b"K004",
                &[b"--firmware links CHERIoT objects (a target with xcheriot)"],
            ));
        }
        let mut fw = Firmware::new();
        self.read_project(&mut fw)?;
        self.read_loader_table(&mut fw)?;
        self.match_objects(&mut fw)?;
        self.options.relax = false;
        self.options.page_size = PAGE;
        self.lay_out(&mut fw)?;
        self.check_placed(&fw)?;
        self.declare_threads(&mut fw)?;
        self.each_symbol(&fw, false)?;
        self.firmware = Some(fw);
        Ok(())
    }

    fn read_project(&mut self, fw: &mut Firmware) -> Result<(), Stop> {
        let mut path = [0u8; crate::options::PATH];
        let n = self.options.firmware_length;
        path[..n].copy_from_slice(&self.options.firmware[..n]);
        let path = &path[..n];
        let file = match self.system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(self.error(b"C006", &[path, b": cannot be opened"])),
        };
        let input = match Input::new(&mut self.system, file, None, self.pages) {
            Ok(i) => i,
            Err(_) => {
                self.system.close(file);
                return Err(self.error(b"C006", &[path, b": cannot be read"]));
            }
        };
        let mut reader = Lisp::new(input, 0, Limits::new());
        let dir = self.dir();
        let mut nodes =
            match Nodes::new(&mut self.system, &dir[..self.directory_length], self.pages) {
                Ok(x) => x,
                Err(_) => {
                    reader.input.finish();
                    self.system.close(file);
                    return Err(self.window());
                }
            };
        let mut choice = Choice {
            board: Label::new(),
            firmware: Label::new(),
            board_matched: false,
            firmware_matched: false,
            boards: 0,
            firmwares: 0,
        };
        let mut result = Ok(());
        loop {
            match reader.run(&mut self.system, &mut nodes) {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    result = Err(false);
                    break;
                }
            }
            match self.project_form(&mut nodes, fw, &mut choice) {
                Ok(true) => {}
                Ok(false) => {
                    result = Err(true);
                    break;
                }
                Err(_) => {
                    result = Err(false);
                    break;
                }
            }
        }
        nodes.finish(&mut self.system);
        reader.input.finish();
        self.system.close(file);
        match result {
            Ok(()) => {}
            Err(true) => return Err(Stop),
            Err(false) => return Err(self.error(b"C006", &[path, b": not readable as Cap LISP"])),
        }
        if !choice.board_matched && choice.boards != 1 {
            return Err(self.error(b"K004", &[path, b": no board form for the chosen board"]));
        }
        if !choice.firmware_matched && choice.firmwares != 1 {
            return Err(self.error(
                b"K004",
                &[path, b": no firmware form for the chosen firmware"],
            ));
        }
        if !fw.ram.given && !fw.code.given {
            return Err(self.error(
                b"K004",
                &[
                    path,
                    b": the board has no :memory region :ram, or :code and :data",
                ],
            ));
        }
        Ok(())
    }

    fn project_form(
        &mut self,
        nodes: &mut Nodes,
        fw: &mut Firmware,
        choice: &mut Choice,
    ) -> Result<bool, LispError> {
        let system = &mut self.system;
        let inner = access::child(system, nodes, 0, 0)?;
        let head = label_of(system, nodes, inner)?;
        let name_node = access::child(system, nodes, 0, 1)?;
        if head.get() == b"chosen" {
            choice.board = key_label(system, nodes, name_node, b":board")?;
            choice.firmware = key_label(system, nodes, name_node, b":firmware")?;
            return Ok(true);
        }
        let name = label_of(system, nodes, name_node)?;
        let body = access::child(system, nodes, 0, 2)?;
        match head.get() {
            b"board" => {
                choice.boards += 1;
                if choice.board_matched {
                    return Ok(true);
                }
                choice.board_matched = name.get() == choice.board.get();
                self.board_form(nodes, fw, body)
            }
            b"firmware" => {
                choice.firmwares += 1;
                if choice.firmware_matched {
                    return Ok(true);
                }
                choice.firmware_matched = name.get() == choice.firmware.get();
                self.firmware_form(nodes, fw, body)
            }
            b"compartment" | b"library" => {
                let role_text = key_label(system, nodes, body, b":role")?;
                let role = match Role::of(role_text.get()) {
                    Some(r) => r,
                    None => Role::Ordinary,
                };
                if fw.component_count == PARTS {
                    self.error(
                        b"K003",
                        &[b"--firmware: more than 256 compartments and libraries"],
                    );
                    return Ok(false);
                }
                fw.components[fw.component_count] =
                    Component::new(name, head.get() == b"library", role);
                fw.component_count += 1;
                Ok(true)
            }
            b"shared" => {
                let size = match key_integer(system, nodes, body, b":size")? {
                    Some(x) => x,
                    None => 0,
                };
                if fw.shared_count == SHARED {
                    self.error(b"K003", &[b"--firmware: more than 256 shared objects"]);
                    return Ok(false);
                }
                fw.shared[fw.shared_count] = Shared {
                    name,
                    size,
                    section: NONE,
                };
                fw.shared_count += 1;
                Ok(true)
            }
            b"member" => {
                let c = fw.find(name.get());
                if c == usize::MAX {
                    self.error(b"K004", &[b"--firmware: resolved.lisp names a member with no compartment or library form: ", name.get()]);
                    return Ok(false);
                }
                fw.components[c].member = true;
                fw.members += 1;
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    fn board_form(
        &mut self,
        nodes: &mut Nodes,
        fw: &mut Firmware,
        body: u32,
    ) -> Result<bool, LispError> {
        let system = &mut self.system;
        fw.device_count = 0;
        fw.ram.given = false;
        fw.code.given = false;
        fw.data.given = false;
        fw.software_revoker = key_label(system, nodes, body, b":revoker")?.get() == b":software";
        let memory = access::lookup(system, nodes, body, b":memory")?;
        let mut k = access::first(system, nodes, memory)?;
        while k != NO_NODE {
            let v = access::next(system, nodes, k)?;
            if v == NO_NODE {
                break;
            }
            let key = label_of(system, nodes, k)?;
            let region = Region {
                origin: match key_integer(system, nodes, v, b":origin")? {
                    Some(x) => x,
                    None => 0,
                },
                size: match key_integer(system, nodes, v, b":size")? {
                    Some(x) => x,
                    None => 0,
                },
                given: true,
            };
            match key.get() {
                b":ram" => fw.ram = region,
                b":code" => fw.code = region,
                b":data" => fw.data = region,
                _ => {}
            }
            k = access::next(system, nodes, v)?;
        }
        let devices = access::lookup(system, nodes, body, b":devices")?;
        let mut k = access::first(system, nodes, devices)?;
        while k != NO_NODE {
            let v = access::next(system, nodes, k)?;
            if v == NO_NODE {
                break;
            }
            if fw.device_count < DEVICES {
                let key = label_of(system, nodes, k)?;
                let bare = if key.length > 0 && key.bytes[0] == b':' {
                    &key.get()[1..]
                } else {
                    key.get()
                };
                fw.devices[fw.device_count] = Device {
                    name: Label::of(bare),
                    address: match key_integer(system, nodes, v, b":address")? {
                        Some(x) => x,
                        None => 0,
                    },
                    size: match key_integer(system, nodes, v, b":size")? {
                        Some(x) => x,
                        None => 0,
                    },
                };
                fw.device_count += 1;
            }
            k = access::next(system, nodes, v)?;
        }
        Ok(true)
    }

    fn firmware_form(
        &mut self,
        nodes: &mut Nodes,
        fw: &mut Firmware,
        body: u32,
    ) -> Result<bool, LispError> {
        let system = &mut self.system;
        fw.thread_count = 0;
        fw.guard_pages = key_boolean(system, nodes, body, b":guard-pages")?.unwrap_or(false);
        fw.heap = match key_integer(system, nodes, body, b":heap")? {
            Some(x) => x,
            None => 0,
        };
        let threads = access::lookup(system, nodes, body, b":threads")?;
        let mut t = access::first(system, nodes, threads)?;
        while t != NO_NODE {
            if fw.thread_count == THREADS {
                self.error(b"K003", &[b"--firmware: more than 256 threads"]);
                return Ok(false);
            }
            let mut thread = fw.threads[fw.thread_count];
            thread.name = key_label(system, nodes, t, b":name")?;
            thread.compartment = key_label(system, nodes, t, b":compartment")?;
            thread.entry = key_label(system, nodes, t, b":entry")?;
            thread.priority = match key_integer(system, nodes, t, b":priority")? {
                Some(x) => x,
                None => 0,
            };
            thread.stack_size = match key_integer(system, nodes, t, b":stack-size")? {
                Some(x) => x,
                None => 0,
            };
            thread.frames = match key_integer(system, nodes, t, b":trusted-stack-frames")? {
                Some(x) => x,
                None => 0,
            };
            thread.guard_page = match key_boolean(system, nodes, t, b":guard-page")? {
                Some(v) => v,
                None => fw.guard_pages,
            };
            thread.guard = NONE;
            thread.guard_label = Label::new();
            fw.threads[fw.thread_count] = thread;
            fw.thread_count += 1;
            t = access::next(system, nodes, t)?;
        }
        Ok(true)
    }

    fn read_loader_table(&mut self, fw: &mut Firmware) -> Result<(), Stop> {
        let dir = self.dir();
        let d = &dir[..self.directory_length];
        let mut reader = match Builtin::open(&mut self.system, d, TABLE) {
            Ok(r) => r,
            Err(_) => return Err(self.error(b"C006", &[b"tables/make/loader.lisp cannot be read"])),
        };
        let mut nodes = match Nodes::new(&mut self.system, d, 4) {
            Ok(n) => n,
            Err(_) => {
                reader.input.finish();
                self.system.close(reader.input.source());
                return Err(self.window());
            }
        };
        let mut ok = true;
        loop {
            match reader.run(&mut self.system, &mut nodes) {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    ok = false;
                    break;
                }
            }
            if self.loader_form(&mut nodes, fw).is_err() {
                ok = false;
                break;
            }
        }
        nodes.finish(&mut self.system);
        reader.input.finish();
        self.system.close(reader.input.source());
        if !ok || fw.field_count == FIELDS || fw.record_count == RECORDS {
            return Err(self.error(b"C006", &[b"tables/make/loader.lisp is malformed"]));
        }
        let mut r = 0;
        while r < fw.record_count {
            let record = fw.records[r];
            r += 1;
            if record.size == 0 {
                continue;
            }
            let mut sum = 0u64;
            let mut has_fields = false;
            let mut f = 0;
            while f < fw.field_count {
                if fw.fields[f].record.get() == record.name.get() {
                    has_fields = true;
                    sum += width(fw, &fw.fields[f]);
                }
                f += 1;
            }
            if has_fields && sum != record.size {
                return Err(self.error(
                    b"C006",
                    &[
                        b"tables/make/loader.lisp: the fields of `",
                        record.name.get(),
                        b"` do not add up to its :size",
                    ],
                ));
            }
        }
        Ok(())
    }

    fn loader_form(&mut self, nodes: &mut Nodes, fw: &mut Firmware) -> Result<(), LispError> {
        let system = &mut self.system;
        let inner = access::child(system, nodes, 0, 0)?;
        let head = label_of(system, nodes, inner)?;
        if head.get() == b"record" && fw.record_count < RECORDS {
            let inner = access::child(system, nodes, 0, 1)?;
            let name = label_of(system, nodes, inner)?;
            let map = access::child(system, nodes, 0, 2)?;
            fw.records[fw.record_count] = LoaderRecord {
                name,
                size: match key_integer(system, nodes, map, b":size")? {
                    Some(x) => x,
                    None => 0,
                },
            };
            fw.record_count += 1;
        } else if head.get() == b"field" && fw.field_count < FIELDS {
            let inner = access::child(system, nodes, 0, 1)?;
            let record = label_of(system, nodes, inner)?;
            let inner = access::child(system, nodes, 0, 2)?;
            let name = label_of(system, nodes, inner)?;
            let map = access::child(system, nodes, 0, 3)?;
            let value_node = access::lookup(system, nodes, map, b":value")?;
            let integer = integer_of(system, nodes, value_node)?;
            fw.fields[fw.field_count] = LoaderField {
                record,
                name,
                kind: key_label(system, nodes, map, b":kind")?,
                shift: match key_integer(system, nodes, map, b":shift")? {
                    Some(x) => x as u32,
                    None => 0,
                },
                round_up: key_label(system, nodes, map, b":round")?.get() == b":up",
                value: if integer.is_some() {
                    Label::new()
                } else {
                    label_of(system, nodes, value_node)?
                },
                integer: match integer {
                    Some(x) => x,
                    None => 0,
                },
                compartment: key_label(system, nodes, map, b":compartment")?,
                when_revoker: key_label(system, nodes, map, b":when")?.get()
                    == b":software-revoker",
                library_zero: key_label(system, nodes, map, b":library")?.get() == b":zero",
            };
            fw.field_count += 1;
        }
        Ok(())
    }

    fn match_objects(&mut self, fw: &mut Firmware) -> Result<(), Stop> {
        let mut index = 0;
        while (index as u64) < self.objects.length() {
            let o = self.object(index)?;
            let mut path = [0u8; NAME];
            let n = self.object_name(&o, &mut path);
            let path = &path[..n];
            let mut base = 0;
            let mut i = 0;
            while i < path.len() {
                if path[i] == b'/' {
                    base = i + 1;
                }
                i += 1;
            }
            let file = &path[base..];
            let (stem, library) = if o.member == 0 && file.ends_with(b".compartment.o") {
                (&file[..file.len() - 14], false)
            } else if o.member == 0 && file.ends_with(b".library.o") {
                (&file[..file.len() - 10], true)
            } else {
                return Err(self.error(
                    b"K004",
                    &[path, b": a firmware input is named NAME.compartment.o or NAME.library.o (cap-ld --compartment's output)"],
                ));
            };
            let c = fw.find(stem);
            if c == usize::MAX || fw.components[c].library != library {
                return Err(self.error(
                    b"K004",
                    &[path, b": the project has no such compartment or library"],
                ));
            }
            if !fw.components[c].member {
                return Err(self.error(
                    b"K004",
                    &[
                        path,
                        b": not one of the firmware's parts (cap-make's member list)",
                    ],
                ));
            }
            if fw.components[c].object != NONE {
                return Err(self.error(b"K004", &[path, b": a second object for the same part"]));
            }
            if fw.components[c].role == Role::SoftwareRevoker && !fw.software_revoker {
                return Err(self.error(
                    b"K004",
                    &[
                        path,
                        b": the software revoker, on a board without :revoker :software",
                    ],
                ));
            }
            fw.components[c].object = index;
            index += 1;
        }
        if fw.members == 0 {
            return Err(self.error(
                b"K004",
                &[b"--firmware: resolved.lisp has no (member ...) rows (write it with cap-make)"],
            ));
        }
        let mut m = 0;
        while m < fw.component_count {
            let part = &fw.components[m];
            m += 1;
            if part.member && part.object == NONE {
                let name = part.name;
                return Err(self.error(
                    b"K004",
                    &[
                        b"--firmware: no object for the part ",
                        name.get(),
                        b" (NAME.compartment.o or NAME.library.o)",
                    ],
                ));
            }
        }
        let required = [
            (Role::Scheduler, &b"the scheduler"[..]),
            (Role::Allocator, &b"the allocator"[..]),
            (Role::TokenLibrary, &b"the token library"[..]),
            (Role::Switcher, &b"the switcher"[..]),
            (Role::Loader, &b"the loader"[..]),
            (Role::SoftwareRevoker, &b"the software revoker"[..]),
        ];
        let mut r = 0;
        while r < required.len() {
            let (role, what) = required[r];
            r += 1;
            if role == Role::SoftwareRevoker && !fw.software_revoker {
                continue;
            }
            if fw.with_role(role) == usize::MAX {
                return Err(self.error(
                    b"K004",
                    &[
                        b"--firmware: no object for ",
                        what,
                        b" (a part with that :role)",
                    ],
                ));
            }
        }
        let mut pass = 0;
        while pass < 2 {
            let mut c = 0;
            while c < fw.component_count {
                let k = fw.components[c];
                if k.role == Role::Ordinary && k.object != NONE && k.library == (pass == 0) {
                    fw.ordinary[fw.ordinary_count] = c;
                    fw.ordinary_count += 1;
                    if k.library {
                        fw.library_count += 1;
                    } else {
                        fw.compartment_count += 1;
                    }
                }
                c += 1;
            }
            pass += 1;
        }
        Ok(())
    }

    fn ordered(
        &mut self,
        fw: &mut Firmware,
        name: &[u8],
        kind: SectionType,
        flags: u64,
        align: u64,
    ) -> Result<u32, Stop> {
        let make = Section::new(kind.number(), flags, align, INPUTS);
        let id = self.output_section(name, &make)?;
        self.order_name(fw, name, id)?;
        Ok(id)
    }

    fn order_name(&mut self, fw: &mut Firmware, name: &[u8], id: u32) -> Result<(), Stop> {
        if self
            .options
            .entry(&mut self.system, ORDER, name, 0, b"", false)
            .is_err()
        {
            return Err(self.window());
        }
        if fw.order_count == ORDERED {
            return Err(self.error(b"K003", &[b"--firmware: too many output sections"]));
        }
        fw.order[fw.order_count] = id;
        fw.order_count += 1;
        Ok(())
    }

    fn place(&mut self, object: u32, id: u32, families: &[&[u8]]) -> Result<u64, Stop> {
        if object != NONE {
            let o = self.object(object)?;
            let mut i = 1;
            while i < o.section_count {
                let index = o.parts as u32 + i;
                i += 1;
                let p = self.part(index)?;
                if p.special() || !p.live() || p.output != NONE {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n = self.part_name(index, &mut name)?;
                let mut f = 0;
                while f < families.len() {
                    if family(&name[..n], families[f]) {
                        self.add_to_section(id, index)?;
                        break;
                    }
                    f += 1;
                }
            }
        }
        Ok(self.section(id)?.size)
    }

    fn place_by_priority(
        &mut self,
        fw: &Firmware,
        id: u32,
        family_name: &[u8],
    ) -> Result<(), Stop> {
        let mut parts = [0u32; SORTED];
        let mut priorities = [0u64; SORTED];
        let mut count = 0;
        let mut c = 0;
        while c < fw.component_count {
            let object = fw.components[c].object;
            c += 1;
            if object == NONE {
                continue;
            }
            let o = self.object(object)?;
            let mut i = 1;
            while i < o.section_count {
                let index = o.parts as u32 + i;
                i += 1;
                let p = self.part(index)?;
                if p.special() || !p.live() || p.output != NONE {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n = self.part_name(index, &mut name)?;
                if !family(&name[..n], family_name) {
                    continue;
                }
                if count == SORTED {
                    self.error(b"K003", &[b"--firmware: more than 256 initialisers"]);
                    return Err(Stop);
                }
                let mut priority = 65536;
                if n > family_name.len() + 1
                    && name[family_name.len()] == b'.'
                    && let Some(v) = parse_decimal(&name[family_name.len() + 1..n], 65535)
                {
                    priority = v;
                }
                let mut at = count;
                while at > 0 && priorities[at - 1] > priority {
                    parts[at] = parts[at - 1];
                    priorities[at] = priorities[at - 1];
                    at -= 1;
                }
                parts[at] = index;
                priorities[at] = priority;
                count += 1;
            }
        }
        let mut k = 0;
        while k < count {
            self.add_to_section(id, parts[k])?;
            k += 1;
        }
        Ok(())
    }

    fn synthetic_part(
        &mut self,
        id: u32,
        kind: u8,
        size: u64,
        align: u64,
        nobits: bool,
    ) -> Result<(), Stop> {
        let mut p = Part::new(NONE);
        p.kind = if nobits {
            SectionType::Nobits.number()
        } else {
            SectionType::Progbits.number()
        };
        p.flags = if nobits {
            Flags::ALLOC | Flags::WRITE
        } else {
            Flags::ALLOC
        };
        p.size = size;
        p.align = align;
        p.state = LIVE;
        p.synthetic = kind;
        let index = self.add_part(&p)?;
        self.add_to_section(id, index)
    }

    fn round_section(&mut self, id: u32, align: u64) -> Result<(), Stop> {
        let mut s = self.section(id)?;
        s.size = align_up(s.size, align);
        self.set_section(id, &s)
    }

    fn representable_section(&mut self, id: u32) -> Result<(), Stop> {
        let mut s = self.section(id)?;
        if s.size == 0 {
            return Ok(());
        }
        let len =
            cap_common_riscv::capability::cheriot::Capability::representable_length(s.size as u32);
        let mask = cap_common_riscv::capability::cheriot::Capability::representable_mask(len);
        let align = u64::from((!mask).wrapping_add(1));
        s.size = u64::from(len);
        if align > s.align {
            s.align = align;
        }
        self.set_section(id, &s)
    }

    fn fix(&mut self, name: &[u8], at: u64) -> Result<(), Stop> {
        if self
            .options
            .entry(&mut self.system, SECTION_START, name, at, b"", true)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(())
    }

    fn lay_out(&mut self, fw: &mut Firmware) -> Result<(), Stop> {
        let code = Flags::ALLOC | Flags::EXECUTE;
        let data = Flags::ALLOC | Flags::WRITE;
        let progbits = SectionType::Progbits;
        let loader = fw.components[fw.with_role(Role::Loader)].object;
        let switcher = fw.components[fw.with_role(Role::Switcher)].object;
        if self
            .options
            .entry(
                &mut self.system,
                DISCARD,
                b".note.cheriot.compartment-name",
                0,
                b"",
                false,
            )
            .is_err()
        {
            return Err(self.window());
        }
        let origin = if fw.code.given {
            fw.code.origin
        } else {
            fw.ram.origin
        };
        fw.loader_code = self.ordered(fw, b".loader_code_persistent", progbits, code, 8)?;
        self.fix(b".loader_code_persistent", origin)?;
        self.place(
            loader,
            fw.loader_code,
            &[b".code_persistent", b".loader_start"],
        )?;
        let exports = self.ordered(fw, b".compartment_export_tables", progbits, Flags::ALLOC, 8)?;
        let mut k = 0;
        while k < 4 + fw.ordinary_count {
            let c = self.nth_part(fw, k);
            k += 1;
            if c != usize::MAX && !fw.components[c].library {
                self.place_exports(fw, c, exports)?;
            }
        }
        fw.switcher_code = self.ordered(fw, b"cheriot_switcher_code", progbits, code, 8)?;
        self.place(switcher, fw.switcher_code, &[b".text"])?;
        self.representable_section(fw.switcher_code)?;
        fw.last_code = fw.switcher_code;
        let mut k = 0;
        while k < 4 + fw.ordinary_count {
            let c = self.nth_part(fw, k);
            k += 1;
            if c != usize::MAX {
                self.place_code(fw, c)?;
            }
        }
        fw.rw_first = fw.order_count;
        fw.trusted_stack = self.ordered(fw, b".loader_trusted_stack", progbits, data, 8)?;
        if fw.data.given {
            self.fix(b".loader_trusted_stack", fw.data.origin)?;
        }
        self.place(
            loader,
            fw.trusted_stack,
            &[b".trusted_stack", b".loader_trusted_stack"],
        )?;
        self.representable_section(fw.trusted_stack)?;
        let (base, frame) = self.trusted_stack_sizes()?;
        let mut t = 0;
        while t < fw.thread_count {
            let mut name = [0u8; NAME];
            let n = numbered(&mut name, b".thread_trusted_stack_", t as u64, b"");
            let id = self.ordered(fw, &name[..n], SectionType::Nobits, data, 8)?;
            let size = base.wrapping_add(frame.wrapping_mul(fw.threads[t].frames));
            self.synthetic_part(id, RESERVED, size, 8, true)?;
            self.representable_section(id)?;
            fw.threads[t].trusted = id;
            t += 1;
        }
        fw.last_stack = self.ordered(fw, b".loader_stack", progbits, data, 16)?;
        self.place(loader, fw.last_stack, &[b".stack", b".loader_stack"])?;
        self.representable_section(fw.last_stack)?;
        let mut t = 0;
        while t < fw.thread_count {
            if !fw.threads[t].stack_size.is_multiple_of(16) {
                return Err(self.error(
                    b"K003",
                    &[
                        b"thread `",
                        fw.threads[t].entry.get(),
                        b"`: a stack size that is not a multiple of 16",
                    ],
                ));
            }
            if fw.threads[t].guard_page {
                let mut label = Label::new();
                if fw.threads[t].name.length > 0 {
                    label = fw.threads[t].name;
                } else {
                    label.length = decimal(t as u64, &mut label.bytes);
                }
                let mut gname = [0u8; NAME];
                let mut gn = append(&mut gname, 0, b".guard_stack_");
                gn = append(&mut gname, gn, label.get());
                if let Ok(Some(_)) = self.section_names.find(&mut self.system, &gname[..gn]) {
                    let mut suffix = [0u8; LABEL];
                    let sn = append(&mut suffix, 0, label.get());
                    let sn = append(&mut suffix, sn, b"_");
                    let mut digits = [0u8; 24];
                    let dn = decimal(t as u64, &mut digits);
                    let sn = append(&mut suffix, sn, &digits[..dn]);
                    label.bytes[..sn].copy_from_slice(&suffix[..sn]);
                    label.length = sn;
                    gn = append(&mut gname, 0, b".guard_stack_");
                    gn = append(&mut gname, gn, label.get());
                }
                let gid =
                    self.ordered(fw, &gname[..gn], SectionType::Nobits, data, GUARD_PAGE_SIZE)?;
                self.synthetic_part(gid, RESERVED, GUARD_PAGE_SIZE, GUARD_PAGE_SIZE, true)?;
                fw.threads[t].guard = gid;
                fw.threads[t].guard_label = label;
            }
            let mut name = [0u8; NAME];
            let n = numbered(&mut name, b".thread_stack_", t as u64, b"");
            let id = self.ordered(fw, &name[..n], SectionType::Nobits, data, 16)?;
            self.synthetic_part(id, RESERVED, fw.threads[t].stack_size, 16, true)?;
            self.representable_section(id)?;
            fw.threads[t].stack = id;
            fw.last_stack = id;
            t += 1;
        }
        let mut k = 0;
        while k < 4 + fw.ordinary_count {
            let c = self.nth_part(fw, k);
            k += 1;
            if c == usize::MAX || fw.components[c].library {
                continue;
            }
            if fw.components[c].role == Role::Allocator {
                let id = self.ordered(fw, b".allocator_sealed_objects", progbits, data, 8)?;
                fw.components[c].sealed_section = id;
                fw.components[c].sealed_size =
                    self.place(fw.components[c].object, id, &[b".sealed_objects"])?;
            }
            self.place_globals(fw, c)?;
        }
        fw.sealed = self.ordered(fw, b".sealed_objects", progbits, data, 8)?;
        let mut k = 0;
        while k < 4 + fw.ordinary_count {
            let c = self.nth_part(fw, k);
            k += 1;
            if c == usize::MAX || fw.components[c].role == Role::Allocator {
                continue;
            }
            let before = self.section(fw.sealed)?.size;
            let after = self.place(fw.components[c].object, fw.sealed, &[b".sealed_objects"])?;
            fw.components[c].sealed_section = fw.sealed;
            fw.components[c].sealed_at = before;
            fw.components[c].sealed_size = after - before;
        }
        self.order_name(fw, b".got", NONE)?;
        let mut s = 0;
        while s < fw.shared_count {
            let mut name = [0u8; NAME];
            let n = append(&mut name, 0, b"__cheriot_shared_object_section_");
            let n = append(&mut name, n, fw.shared[s].name.get());
            let size = fw.shared[s].size;
            let align = if size < 8 {
                if size == 0 { 1 } else { size }
            } else {
                8
            };
            let id = self.ordered(fw, &name[..n], SectionType::Nobits, data, align)?;
            self.synthetic_part(id, RESERVED, size, align, true)?;
            self.representable_section(id)?;
            fw.shared[s].section = id;
            s += 1;
        }
        fw.initialisers = self.ordered(
            fw,
            b".cheriot_compartment_initialisers",
            progbits,
            Flags::ALLOC,
            8,
        )?;
        self.place_by_priority(fw, fw.initialisers, crate::cheriot::INITIALISER)?;
        fw.heap_start = self.ordered(fw, b".cheriot_heap_start", progbits, Flags::ALLOC, 64)?;
        self.order_name(fw, b"__cap_relocs", NONE)?;
        fw.headers = self.ordered(fw, b".compartment_headers", progbits, Flags::ALLOC, 4)?;
        let head = self.firmware_bytes_of(fw, HEAD)?;
        self.synthetic_part(fw.headers, HEAD, head, 1, false)?;
        let after = self.place(switcher, fw.headers, &[b".cheriot_compartment_header"])?;
        if after != head + fw.record_size(b"switcher") {
            return Err(self.error(
                b"K004",
                &[b"the switcher's .cheriot_compartment_header is missing, misaligned or not the loader's 24 bytes"],
            ));
        }
        let tail = self.firmware_bytes_of(fw, TAIL)?;
        self.synthetic_part(fw.headers, TAIL, tail, 1, false)?;
        fw.thread_config = self.ordered(fw, b".thread_config", progbits, Flags::ALLOC, 1)?;
        let table = self.firmware_bytes_of(fw, THREADS_TABLE)?;
        self.synthetic_part(fw.thread_config, THREADS_TABLE, table, 1, false)?;
        fw.ephemeral_code = self.ordered(fw, b".loader_ephemeral_code", progbits, code, 8)?;
        self.place(
            loader,
            fw.ephemeral_code,
            &[
                b".code_ephemeral",
                b".text",
                b".rodata",
                b".srodata",
                b".data.rel.ro",
            ],
        )?;
        self.representable_section(fw.ephemeral_code)?;
        fw.ephemeral_data = self.ordered(fw, b".loader_ephemeral_data", progbits, data, 8)?;
        self.place(
            loader,
            fw.ephemeral_data,
            &[b".data_ephemeral", b".data", b".sdata", b".sbss", b".bss"],
        )?;
        self.representable_section(fw.ephemeral_data)?;
        let libraries = self.ordered(fw, b".library_export_tables", progbits, Flags::ALLOC, 8)?;
        let token = fw.with_role(Role::TokenLibrary);
        self.place_exports(fw, token, libraries)?;
        self.place(switcher, libraries, &[b".cheriot_export_table"])?;
        let mut k = 0;
        while k < fw.ordinary_count {
            let c = fw.ordinary[k];
            k += 1;
            if fw.components[c].library {
                self.place_exports(fw, c, libraries)?;
            }
        }
        Ok(())
    }

    fn nth_part(&self, fw: &Firmware, k: usize) -> usize {
        if k < 4 {
            return match fw.privileged(k) {
                Some(role) => fw.with_role(role),
                None => usize::MAX,
            };
        }
        if k - 4 < fw.ordinary_count {
            fw.ordinary[k - 4]
        } else {
            usize::MAX
        }
    }

    fn place_exports(&mut self, fw: &mut Firmware, c: usize, id: u32) -> Result<(), Stop> {
        let s = self.section(id)?;
        let before = align_up(s.size, 8);
        let after = self.place(fw.components[c].object, id, &[b".compartment_export_table"])?;
        fw.components[c].export_section = id;
        fw.components[c].export_at = before;
        fw.components[c].export_size = after.saturating_sub(before);
        Ok(())
    }

    fn place_code(&mut self, fw: &mut Firmware, c: usize) -> Result<(), Stop> {
        let k = fw.components[c];
        let mut name = [0u8; NAME];
        let n = match k.role.sections() {
            Some((code, _)) => copy(&mut name, code),
            None => section_of(&mut name, k.name.get(), b"_code"),
        };
        let id = self.ordered(
            fw,
            &name[..n],
            SectionType::Progbits,
            Flags::ALLOC | Flags::EXECUTE,
            8,
        )?;
        self.place(
            k.object,
            id,
            &[
                b".compartment_sealing_keys",
                b".sealing_key1",
                b".sealing_key2",
                b".sealing_key3",
            ],
        )?;
        let before = self.section(id)?.size;
        if k.role == Role::SoftwareRevoker && k.object != NONE {
            let o = self.object(k.object)?;
            let mut i = 1;
            while i < o.section_count {
                let index = o.parts as u32 + i;
                i += 1;
                let mut p = self.part(index)?;
                if p.special() || !p.live() || p.output != NONE {
                    continue;
                }
                let mut sname = [0u8; NAME];
                let sn = self.part_name(index, &mut sname)?;
                if &sname[..sn] == b".compartment_import_table" {
                    p.size = 0;
                    self.set_part(index, &p)?;
                }
            }
        }
        let after = self.place(k.object, id, &[b".compartment_import_table"])?;
        self.place(k.object, id, &[b".text"])?;
        self.place(k.object, id, &[b".init_array"])?;
        self.place(k.object, id, &[b".rodata", b".srodata", b".data.rel.ro"])?;
        self.round_section(id, 8)?;
        self.representable_section(id)?;
        fw.components[c].code = id;
        fw.components[c].imports_at = before;
        fw.components[c].imports_size = after - before;
        fw.last_code = id;
        Ok(())
    }

    fn place_globals(&mut self, fw: &mut Firmware, c: usize) -> Result<(), Stop> {
        let k = fw.components[c];
        let mut name = [0u8; NAME];
        let n = match k.role.sections() {
            Some((_, globals)) => copy(&mut name, globals),
            None => section_of(&mut name, k.name.get(), b"_globals"),
        };
        let align = if fw.cgps_first == NONE { 64 } else { 8 };
        let id = self.ordered(
            fw,
            &name[..n],
            SectionType::Progbits,
            Flags::ALLOC | Flags::WRITE,
            align,
        )?;
        let bss = self.place(k.object, id, &[b".data", b".sdata"])?;
        self.place(k.object, id, &[b".sbss", b".bss"])?;
        self.round_section(
            id,
            if k.role == Role::SoftwareRevoker {
                8
            } else {
                4
            },
        )?;
        self.representable_section(id)?;
        fw.components[c].globals = id;
        fw.components[c].bss_offset = bss;
        if fw.cgps_first == NONE {
            fw.cgps_first = id;
        }
        fw.cgps_last = id;
        Ok(())
    }

    fn check_placed(&mut self, fw: &Firmware) -> Result<(), Stop> {
        let mut c = 0;
        while c < fw.component_count {
            let k = fw.components[c];
            c += 1;
            if k.object == NONE {
                continue;
            }
            let o = self.object(k.object)?;
            let mut i = 1;
            while i < o.section_count {
                let index = o.parts as u32 + i;
                i += 1;
                let mut p = self.part(index)?;
                if p.special()
                    || !p.live()
                    || p.output != NONE
                    || p.flags & Flags::ALLOC == 0
                    || p.kind == SectionType::Note.number()
                {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n = self.part_name(index, &mut name)?;
                if self.listed(DISCARD, &name[..n])? {
                    continue;
                }
                if k.role == Role::Loader || k.role == Role::Switcher || p.size == 0 {
                    p.state &= !LIVE;
                    self.set_part(index, &p)?;
                    continue;
                }
                let mut what = [0u8; NAME];
                let w = self.object_name(&o, &mut what);
                return Err(self.error(
                    b"K004",
                    &[
                        &what[..w],
                        b": `",
                        &name[..n],
                        b"` is a section the firmware layout does not place",
                    ],
                ));
            }
        }
        Ok(())
    }

    fn trusted_stack_sizes(&mut self) -> Result<(u64, u64), Stop> {
        let names: [&[u8]; 2] = [
            b"__cheriot_switcher_trusted_stack_base_size",
            b"__cheriot_switcher_trusted_stack_frame_size",
        ];
        let mut values = [0u64; 2];
        let mut i = 0;
        while i < 2 {
            let found = match self.symbols.find(&mut self.system, names[i]) {
                Some(id) => {
                    let g = self.global(id)?;
                    if g.def == ABSOLUTE {
                        values[i] = g.value;
                        true
                    } else {
                        false
                    }
                }
                None => false,
            };
            if !found {
                return Err(self.error(
                    b"K001",
                    &[
                        b"`",
                        names[i],
                        b"`, an absolute symbol of the switcher, sizes the trusted stacks",
                    ],
                ));
            }
            i += 1;
        }
        Ok((values[0], values[1]))
    }

    fn declare_threads(&mut self, fw: &mut Firmware) -> Result<(), Stop> {
        let mut t = 0;
        while t < fw.thread_count {
            let th = fw.threads[t];
            let mut mangled = [0u8; NAME];
            let n = append(&mut mangled, 0, b"__export_");
            let n = append(&mut mangled, n, th.compartment.get());
            let n = append(&mut mangled, n, b"__Z");
            let mut digits = [0u8; 24];
            let d = decimal(th.entry.length as u64, &mut digits);
            let n = append(&mut mangled, n, &digits[..d]);
            let n = append(&mut mangled, n, th.entry.get());
            let n = append(&mut mangled, n, b"v");
            let mut plain = [0u8; NAME];
            let m = append(&mut plain, 0, b"__export_");
            let m = append(&mut plain, m, th.compartment.get());
            let m = append(&mut plain, m, b"_");
            let m = append(&mut plain, m, th.entry.get());
            let mut chosen = NONE;
            let candidates: [&[u8]; 2] = [&mangled[..n], &plain[..m]];
            let mut i = 0;
            while i < 2 && chosen == NONE {
                if let Some(id) = self.symbols.find(&mut self.system, candidates[i])
                    && self.global(id)?.def != UNDEFINED
                {
                    chosen = id;
                }
                i += 1;
            }
            if chosen == NONE {
                return Err(self.error(
                    b"K001",
                    &[
                        b"thread entry `",
                        th.entry.get(),
                        b"`: neither `",
                        &mangled[..n],
                        b"` nor `",
                        &plain[..m],
                        b"` is defined",
                    ],
                ));
            }
            fw.threads[t].entry_symbol = chosen;
            t += 1;
        }
        Ok(())
    }

    pub fn firmware_symbols(&mut self) -> Result<(), Stop> {
        let fw = match self.firmware.take() {
            Some(f) => f,
            None => return Ok(()),
        };
        let r = self.fill_and_check(&fw);
        self.firmware = Some(fw);
        r
    }

    fn fill_and_check(&mut self, fw: &Firmware) -> Result<(), Stop> {
        self.each_symbol(fw, true)?;
        let (heap_end, data_region) = self.heap_end(fw);
        if fw.code.given && fw.data.given {
            let mut end = 0;
            let mut k = 0;
            while k < fw.rw_first {
                end = end.max(self.section_end(fw.order[k])?);
                k += 1;
            }
            self.region_fits(b"code", &fw.code, end)?;
        }
        let end = self.image_end()?;
        self.region_fits(
            data_region,
            if fw.data.given { &fw.data } else { &fw.ram },
            end,
        )?;
        let heap = self.section(fw.heap_start)?.address;
        if heap >= heap_end {
            return Err(self.error(
                b"K003",
                &[
                    b"the heap has no room: the static data reaches the end of region `",
                    data_region,
                    b"`",
                ],
            ));
        }
        if fw.heap > heap_end - heap {
            let mut a = [0u8; 20];
            let an = decimal(fw.heap, &mut a);
            let mut b = [0u8; 20];
            let bn = decimal(heap_end - heap, &mut b);
            return Err(self.error(
                b"K003",
                &[
                    b"the firmware's :heap (",
                    &a[..an],
                    b" bytes) is larger than the ",
                    &b[..bn],
                    b" bytes left in region `",
                    data_region,
                    b"`",
                ],
            ));
        }
        let heap_end = if fw.heap > 0 {
            heap + fw.heap
        } else {
            heap_end
        };
        let allocator = fw.components[fw.with_role(Role::Allocator)].code;
        if self.section(allocator)?.size != 0 && fw.heap > 0 && heap_end - heap > HEAP_MAXIMUM {
            return Err(self.error(
                b"K003",
                &[b"the heap is larger than the allocator's 512 KiB"],
            ));
        }
        if let Ok(Some(n)) = self.section_names.find(&mut self.system, b"__cap_relocs")
            && self.section(n.index)?.size % 4 != 0
        {
            return Err(self.error(b"K003", &[b"__cap_relocs is not a multiple of 4 bytes"]));
        }
        Ok(())
    }

    fn heap_end(&self, fw: &Firmware) -> (u64, &'static [u8]) {
        if fw.data.given {
            (fw.data.origin + fw.data.size, b"data")
        } else {
            (fw.ram.origin + fw.ram.size, b"ram")
        }
    }

    fn section_end(&mut self, id: u32) -> Result<u64, Stop> {
        if id == NONE {
            return Ok(0);
        }
        let s = self.section(id)?;
        Ok(s.address + s.size)
    }

    fn image_end(&mut self) -> Result<u64, Stop> {
        let mut end = 0;
        let mut id = 0;
        while (id as u64) < self.sections.length() {
            let s = self.section(id)?;
            if s.alloc() && s.address + s.size > end {
                end = s.address + s.size;
            }
            id += 1;
        }
        Ok(end)
    }

    fn region_fits(&mut self, name: &[u8], region: &Region, end: u64) -> Result<(), Stop> {
        if end <= region.origin + region.size {
            return Ok(());
        }
        let mut size = [0u8; 24];
        let s = hex(region.size, b"0x", &mut size);
        let mut at = [0u8; 24];
        let a = hex(region.origin, b"0x", &mut at);
        let mut need = [0u8; 24];
        let n = hex(end - region.origin, b"0x", &mut need);
        Err(self.error(
            b"K003",
            &[
                b"region `",
                name,
                b"` (",
                &size[..s],
                b" bytes at ",
                &at[..a],
                b") is too small: the firmware needs ",
                &need[..n],
            ],
        ))
    }

    fn each_symbol(&mut self, fw: &Firmware, fill: bool) -> Result<(), Stop> {
        let mut mmio_start = u64::MAX;
        let mut mmio_end = 0;
        let mut d = 0;
        while d < fw.device_count {
            let dev = fw.devices[d];
            d += 1;
            self.named_symbol(b"__export_mem_", dev.name.get(), b"", dev.address, fill)?;
            self.named_symbol(
                b"__export_mem_",
                dev.name.get(),
                b"_end",
                dev.address + dev.size,
                fill,
            )?;
            mmio_start = mmio_start.min(dev.address);
            mmio_end = mmio_end.max(dev.address + dev.size);
        }
        if fw.device_count == 0 {
            mmio_start = 0;
        }
        self.symbol(b"__mmio_region_start", mmio_start, fill, false)?;
        self.symbol(b"__mmio_region_end", mmio_end, fill, false)?;
        let mut heap_start = self.section(fw.heap_start)?.address;
        let region_end = self.heap_end(fw).0;
        let allocator = fw.components[fw.with_role(Role::Allocator)].code;
        let mut heap_end = if fw.heap > 0 && heap_start + fw.heap <= region_end {
            heap_start + fw.heap
        } else if self.section(allocator)?.size != 0
            && region_end > heap_start
            && region_end - heap_start > HEAP_MAXIMUM
        {
            heap_start + HEAP_MAXIMUM
        } else {
            region_end
        };
        if heap_end > heap_start {
            let mask = cap_common_riscv::capability::cheriot::Capability::representable_mask(
                (heap_end - heap_start) as u32,
            );
            let align = u64::from((!mask).wrapping_add(1));
            if align > 1 {
                let aligned_start = (heap_start + align - 1) & !(align - 1);
                let aligned_end = heap_end & !(align - 1);
                if aligned_end > aligned_start {
                    heap_start = aligned_start;
                    heap_end = aligned_end;
                }
            }
        }
        self.symbol(b"__export_mem_heap_end", heap_end, fill, false)?;
        self.symbol(b"__export_mem_heap", heap_start, fill, false)?;
        self.symbol(b"__export_mem_heap_maximum_size", 512 * 1024, fill, false)?;
        let v = self.section(fw.loader_code)?.address;
        self.symbol(b"_start", v, fill, true)?;
        let v = self.section(fw.switcher_code)?.address;
        self.symbol(b"__compart_pccs", v, fill, false)?;
        let v = self.section_end(fw.last_code)?;
        self.symbol(b"__compart_pccs_end", v, fill, false)?;
        let v = self.section(fw.cgps_first)?.address;
        self.symbol(b"__compart_cgps", v, fill, false)?;
        let v = self.section_end(fw.cgps_last)?;
        self.symbol(b"__compart_cgps_end", v, fill, false)?;
        let v = self.section(fw.trusted_stack)?.address;
        self.symbol(b"__revoker_scan_start", v, fill, false)?;
        self.symbol(b"__stack_space_start", v, fill, false)?;
        let v = self.section_end(fw.last_stack)?;
        self.symbol(b"__stack_space_end", v, fill, false)?;
        let (first, last) = if fw.shared_count > 0 {
            (fw.shared[0].section, fw.shared[fw.shared_count - 1].section)
        } else {
            (NONE, NONE)
        };
        let sealed_end = self.section_end(fw.sealed)?;
        let v = if first == NONE {
            sealed_end
        } else {
            self.section(first)?.address
        };
        self.symbol(b"__shared_objects_start", v, fill, false)?;
        let v = if last == NONE {
            sealed_end
        } else {
            self.section_end(last)?
        };
        self.symbol(b"__shared_objects_end", v, fill, false)?;
        let start = self.section(fw.headers)?.address;
        let end = self.section_end(fw.thread_config)?;
        self.symbol(b"__compart_headers", start, fill, false)?;
        self.symbol(b"__compart_headers_end", end, fill, false)?;
        self.symbol(
            b"__compart_headers_size",
            end.wrapping_sub(start),
            fill,
            false,
        )?;
        let v = self.section(fw.thread_config)?.address;
        self.symbol(b"__thread_count", v, fill, false)?;
        let s = self.section(fw.ephemeral_code)?;
        self.symbol(b".code_ephemeral_start", s.address, fill, false)?;
        self.symbol(b".code_ephemeral_size", s.size, fill, false)?;
        let s = self.section(fw.ephemeral_data)?;
        self.symbol(b".data_ephemeral_start", s.address, fill, false)?;
        self.symbol(b".data_ephemeral_size", s.size, fill, false)?;
        let mut i = 0;
        while i < fw.shared_count {
            let sh = fw.shared[i];
            i += 1;
            let s = self.section(sh.section)?;
            self.named_symbol(
                b"__cheriot_shared_object_",
                sh.name.get(),
                b"",
                s.address,
                fill,
            )?;
            self.named_symbol(
                b"__cheriot_shared_object_",
                sh.name.get(),
                b"_end",
                s.address + s.size,
                fill,
            )?;
        }
        let mut t = 0;
        while t < fw.thread_count {
            let th = fw.threads[t];
            let pairs = [
                (th.stack, &b"_stack"[..]),
                (th.trusted, &b"_trusted_stack"[..]),
            ];
            let mut p = 0;
            while p < 2 {
                let (id, what) = pairs[p];
                p += 1;
                let s = self.section(id)?;
                let mut name = [0u8; NAME];
                let n = numbered(&mut name, b".thread_", t as u64, what);
                let n2 = append(&mut name, n, b"_start");
                self.symbol(&name[..n2], s.address, fill, false)?;
                let n2 = append(&mut name, n, b"_end");
                self.symbol(&name[..n2], s.address + s.size, fill, false)?;
            }
            if th.guard != NONE {
                let s = self.section(th.guard)?;
                let mut full = [0u8; NAME];
                let n = append(&mut full, 0, b"__guard_stack_");
                let n = append(&mut full, n, th.guard_label.get());
                let n2 = append(&mut full, n, b"_start");
                self.symbol(&full[..n2], s.address, fill, true)?;
                let n2 = append(&mut full, n, b"_end");
                self.symbol(&full[..n2], s.address + s.size, fill, true)?;
            }
            t += 1;
        }
        Ok(())
    }

    fn named_symbol(
        &mut self,
        prefix: &[u8],
        name: &[u8],
        suffix: &[u8],
        value: u64,
        fill: bool,
    ) -> Result<(), Stop> {
        let mut full = [0u8; NAME];
        let n = append(&mut full, 0, prefix);
        let n = append(&mut full, n, name);
        let n = append(&mut full, n, suffix);
        self.symbol(&full[..n], value, fill, false)
    }

    fn symbol(&mut self, name: &[u8], value: u64, fill: bool, always: bool) -> Result<(), Stop> {
        let id = match self.symbols.find(&mut self.system, name) {
            Some(id) => id,
            None => {
                if !always || fill {
                    return Ok(());
                }
                let dir = self.dir();
                match self
                    .symbols
                    .add(&mut self.system, &dir[..self.directory_length], name)
                {
                    Some(id) => id,
                    None => return Err(self.window()),
                }
            }
        };
        let mut g = self.global(id)?;
        if fill {
            if g.def == ABSOLUTE && g.at == DECLARED {
                g.value = value;
                self.set_global(id, &g)?;
            }
            return Ok(());
        }
        if g.def != UNDEFINED {
            return Ok(());
        }
        g.def = ABSOLUTE;
        g.at = DECLARED;
        g.value = 0;
        g.binding = 1;
        g.object = NONE;
        g.section = Symbol::ABSOLUTE;
        self.set_global(id, &g)
    }

    pub fn firmware_cgp(&mut self, o: &Object, target: &Target) -> Result<Option<u64>, Stop> {
        if self.firmware.is_none() {
            return Ok(None);
        }
        let id = self.target_output(o, target)?;
        if id == NONE {
            return Ok(None);
        }
        let s = self.section(id)?;
        Ok(Some(s.address + s.size / 2))
    }

    pub fn firmware_bytes(&mut self, kind: u8, out: &mut [u8]) -> Result<usize, Stop> {
        let fw = match self.firmware.take() {
            Some(f) => f,
            None => {
                return Err(self.error(b"C006", &[b"internal: firmware bytes without --firmware"]));
            }
        };
        let r = self.write_part(&fw, kind, Some(out));
        self.firmware = Some(fw);
        match r {
            Ok(n) => Ok(n as usize),
            Err(e) => Err(e),
        }
    }

    fn firmware_bytes_of(&mut self, fw: &Firmware, kind: u8) -> Result<u64, Stop> {
        self.write_part(fw, kind, None)
    }

    fn write_part(
        &mut self,
        fw: &Firmware,
        kind: u8,
        mut out: Option<&mut [u8]>,
    ) -> Result<u64, Stop> {
        let mut at = 0usize;
        match kind {
            HEAD => at = self.put_record(fw, b"header", usize::MAX, Span::Head, &mut out, at)?,
            TAIL => {
                at = self.put_record(fw, b"header", usize::MAX, Span::Tail, &mut out, at)?;
                let mut k = 0;
                while k < fw.ordinary_count {
                    at = self.put_record(
                        fw,
                        b"compartment-header",
                        fw.ordinary[k],
                        Span::Whole,
                        &mut out,
                        at,
                    )?;
                    k += 1;
                }
            }
            _ => {
                at = self.put_record(fw, b"thread-info", usize::MAX, Span::Whole, &mut out, at)?;
                let mut t = 0;
                while t < fw.thread_count {
                    at = self.put_record(fw, b"thread-config", t, Span::Whole, &mut out, at)?;
                    t += 1;
                }
            }
        }
        Ok(at as u64)
    }

    fn put_record(
        &mut self,
        fw: &Firmware,
        record: &[u8],
        who: usize,
        span: Span,
        out: &mut Option<&mut [u8]>,
        mut at: usize,
    ) -> Result<usize, Stop> {
        let mut in_span = span != Span::Tail;
        let mut f = 0;
        while f < fw.field_count {
            let field = fw.fields[f];
            f += 1;
            if field.record.get() != record {
                continue;
            }
            if field.kind.get() == b":record" && field.value.get() == b"switcher" {
                if span == Span::Head {
                    return Ok(at);
                }
                in_span = true;
                continue;
            }
            if !in_span || (field.when_revoker && !fw.software_revoker) {
                continue;
            }
            if field.kind.get() == b":record" {
                let c = fw.find(field.compartment.get());
                if c == usize::MAX || fw.components[c].object == NONE {
                    return Err(self.error(
                        b"K004",
                        &[
                            b"--firmware: no object for `",
                            field.compartment.get(),
                            b"`",
                        ],
                    ));
                }
                at = self.put_record(fw, field.value.get(), c, Span::Whole, out, at)?;
                continue;
            }
            let w = width(fw, &field) as usize;
            let buffer = match out {
                Some(b) => b,
                None => {
                    at += w;
                    continue;
                }
            };
            if at + w > buffer.len() {
                return Err(self.error(
                    b"C006",
                    &[b"internal: the loader metadata outgrew its buffer"],
                ));
            }
            let (value, size) = self.field_value(fw, &field, who)?;
            let who_name = self.who_name(fw, record, who);
            match field.kind.get() {
                b":u8" => self.put_number(buffer, at, 1, value, &who_name, &field)?,
                b":u16" => self.put_number(buffer, at, 2, value, &who_name, &field)?,
                b":u32" => self.put_number(buffer, at, 4, value, &who_name, &field)?,
                _ => {
                    self.put_number(buffer, at, 4, value, &who_name, &field)?;
                    let unit = 1u64 << field.shift;
                    if size % unit != 0 && !field.round_up {
                        return Err(self.field_error(
                            &who_name,
                            &field,
                            b"'s size is not a whole number of units",
                        ));
                    }
                    let scaled = (size + unit - 1) >> field.shift;
                    self.put_number(buffer, at + 4, 2, scaled, &who_name, &field)?;
                }
            }
            at += w;
        }
        Ok(at)
    }

    fn who_name(&self, fw: &Firmware, record: &[u8], who: usize) -> Label {
        if record == b"thread-config" && who < fw.thread_count {
            return fw.threads[who].entry;
        }
        if who < fw.component_count {
            return fw.components[who].name;
        }
        Label::of(b"the image")
    }

    fn put_number(
        &mut self,
        buffer: &mut [u8],
        at: usize,
        width: usize,
        value: u64,
        who: &Label,
        field: &LoaderField,
    ) -> Result<(), Stop> {
        if width < 8 && value >> (8 * width) != 0 {
            return Err(self.field_error(who, field, b" does not fit its field"));
        }
        let mut i = 0;
        while i < width {
            buffer[at + i] = (value >> (8 * i)) as u8;
            i += 1;
        }
        Ok(())
    }

    fn field_error(&mut self, who: &Label, field: &LoaderField, what: &[u8]) -> Stop {
        self.error(
            b"K003",
            &[
                who.get(),
                b": ",
                field.record.get(),
                b" ",
                field.name.get(),
                what,
            ],
        )
    }

    fn field_value(
        &mut self,
        fw: &Firmware,
        field: &LoaderField,
        who: usize,
    ) -> Result<(u64, u64), Stop> {
        let value = field.value.get();
        if value.is_empty() {
            return Ok((field.integer, 0));
        }
        let component = if who < fw.component_count {
            Some(fw.components[who])
        } else {
            None
        };
        if let Some(k) = component
            && field.library_zero
            && k.library
        {
            return Ok((0, 0));
        }
        match value {
            b":zero" => return Ok((0, 0)),
            b":image-cap-relocs" | b":cap-relocs" => {
                let (address, size) =
                    match self.section_names.find(&mut self.system, b"__cap_relocs") {
                        Ok(Some(n)) => {
                            let s = self.section(n.index)?;
                            (s.address, s.size)
                        }
                        _ => (0, 0),
                    };
                return Ok((address, if value == b":cap-relocs" { 0 } else { size }));
            }
            b":initialisers" => return self.range(fw.initialisers),
            b":library-count" => return Ok((fw.library_count, 0)),
            b":compartment-count" => return Ok((fw.compartment_count, 0)),
            b":thread-count" => return Ok((fw.thread_count as u64, 0)),
            _ => {}
        }
        if record_is_thread(value) {
            if who >= fw.thread_count {
                return Err(self.error(b"C006", &[b"internal: a thread field outside a thread"]));
            }
            let th = fw.threads[who];
            return match value {
                b":priority" => Ok((th.priority, 0)),
                b":entry-export-entry" => Ok((self.global(th.entry_symbol)?.address, 0)),
                b":stack" => self.range(th.stack),
                _ => self.range(th.trusted),
            };
        }
        let k = match component {
            Some(k) => k,
            None => {
                return Err(self.error(
                    b"C006",
                    &[
                        b"tables/make/loader.lisp: `",
                        value,
                        b"` outside a compartment",
                    ],
                ));
            }
        };
        match value {
            b":code-bytes" | b":code" => self.range(k.code),
            b":globals" => self.range(k.globals),
            b":imports" => Ok((self.section(k.code)?.address + k.imports_at, k.imports_size)),
            b":imports-end" => Ok((k.imports_at + k.imports_size, 0)),
            b":export-table" => {
                if k.export_section == NONE {
                    return Ok((0, 0));
                }
                Ok((
                    self.section(k.export_section)?.address + k.export_at,
                    k.export_size,
                ))
            }
            b":sealed" => {
                if k.sealed_section == NONE {
                    return Ok((0, 0));
                }
                Ok((
                    self.section(k.sealed_section)?.address + k.sealed_at,
                    k.sealed_size,
                ))
            }
            b":bss-offset" => Ok((k.bss_offset, 0)),
            _ => Err(self.error(
                b"C006",
                &[b"tables/make/loader.lisp: unknown :value `", value, b"`"],
            )),
        }
    }

    fn range(&mut self, id: u32) -> Result<(u64, u64), Stop> {
        if id == NONE {
            return Ok((0, 0));
        }
        let s = self.section(id)?;
        Ok((s.address, s.size))
    }
}

fn record_is_thread(value: &[u8]) -> bool {
    value == b":priority"
        || value == b":entry-export-entry"
        || value == b":stack"
        || value == b":trusted-stack"
}

fn width(fw: &Firmware, field: &LoaderField) -> u64 {
    match field.kind.get() {
        b":u8" => 1,
        b":u16" => 2,
        b":u32" => 4,
        b":range" => 6,
        _ => fw.record_size(field.value.get()),
    }
}

fn numbered(out: &mut [u8], prefix: &[u8], n: u64, suffix: &[u8]) -> usize {
    let mut digits = [0u8; 24];
    let d = decimal(n, &mut digits);
    let at = append(out, 0, prefix);
    let at = append(out, at, &digits[..d]);
    append(out, at, suffix)
}

fn section_of(out: &mut [u8], name: &[u8], suffix: &[u8]) -> usize {
    let at = append(out, 0, b".");
    let at = append(out, at, name);
    append(out, at, suffix)
}
