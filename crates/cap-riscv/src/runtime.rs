// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod early;
pub mod machine_stage;

use cap_common::system::system::System;

use crate::cli;
use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::cli::Status;
use crate::debug::dap::DapStage;
use crate::debug::gdb::GdbStage;
use crate::devices::stage::Backend;
use crate::devices::stage::DeviceStage;
use crate::error::Error;
use crate::error::Phrase;
use crate::isa::Isa;
use crate::machines::MachineChoice;
use crate::protocol::message::InputItem;
use crate::protocol::message::SLOTS;
use crate::protocol::stream::MessageDecoder;
use crate::runtime::machine_stage::MachineStage;
use crate::trace::Recorder;
use crate::trace::Tracer;
use crate::trace::replay::ReplayStage;
use crate::transport::CHUNK_BYTES;
use crate::transport::CHUNKS;
use crate::transport::Direction;
use crate::transport::Io;
use crate::transport::Outbox;
use crate::transport::Transport;
use crate::transport::address::TransportAddress;

pub const MAXIMUM_STAGES: usize = 16;
pub const QUEUE: usize = SLOTS + CHUNKS + 16;

pub const MACHINE_MAXIMUM: usize = 8;
pub const DEVICE_MAXIMUM: usize = 4;
pub const REPLAY_MAXIMUM: usize = 1;
pub const TRACER_MAXIMUM: usize = 0;
pub const RECORDER_MAXIMUM: usize = 0;
pub const GDB_MAXIMUM: usize = 4;
pub const DAP_MAXIMUM: usize = 8;
pub const CONTROL_MAXIMUM: usize = 1;

pub const DEVICE_KINDS: &[&[u8]] = &[
    b"block",
    b"ethernet",
    b"gpio",
    b"i2c",
    b"sdcard",
    b"spi",
    b"uart",
    b"usb",
];

pub enum Stage {
    Empty,
    Machine,
    Control(ControlLink),
    Dap(DapStage),
    Device(DeviceStage),
    Gdb(GdbStage),
    Recorder(Recorder),
    Replay(ReplayStage),
    Tracer(Tracer),
}

const EMPTY: Stage = Stage::Empty;

impl Stage {
    pub fn maximum(&self) -> usize {
        match self {
            Stage::Empty => 0,
            Stage::Machine => MACHINE_MAXIMUM,
            Stage::Control(_) => CONTROL_MAXIMUM,
            Stage::Dap(_) => DAP_MAXIMUM,
            Stage::Device(_) => DEVICE_MAXIMUM,
            Stage::Gdb(_) => GDB_MAXIMUM,
            Stage::Recorder(_) => RECORDER_MAXIMUM,
            Stage::Replay(_) => REPLAY_MAXIMUM,
            Stage::Tracer(_) => TRACER_MAXIMUM,
        }
    }

    pub fn is_live(&self) -> bool {
        match self {
            Stage::Device(stage) => stage.is_live(),
            Stage::Gdb(stage) => stage.is_live(),
            Stage::Dap(stage) => stage.is_live(),
            _ => false,
        }
    }
}

struct DeviceArguments {
    bytes: [u8; 2048],
    ends: [usize; 64],
    count: usize,
}

impl DeviceArguments {
    fn add(&mut self, parts: &[&[u8]]) -> Result<(), Error> {
        let mut start = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        };
        let mut index = 0;
        while index < parts.len() {
            let part = parts[index];
            if start + part.len() > self.bytes.len() || self.count >= self.ends.len() {
                return Err(Error::refused(b"a `--device` spec is too long"));
            }
            self.bytes[start..start + part.len()].copy_from_slice(part);
            start += part.len();
            index += 1;
        }
        self.ends[self.count] = start;
        self.count += 1;
        Ok(())
    }

    fn get(&self, index: usize) -> &[u8] {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start..self.ends[index]]
    }
}

pub fn device(system: &mut System, spec: &[u8]) -> Result<DeviceStage, Error> {
    let mut arguments = DeviceArguments {
        bytes: [0; 2048],
        ends: [0; 64],
        count: 0,
    };
    let mut kind: &[u8] = spec;
    let mut start = 0;
    let mut first = true;
    let mut index = 0;
    while index <= spec.len() {
        if index == spec.len() || spec[index] == b',' {
            let part = &spec[start..index];
            if first {
                kind = part;
                first = false;
            } else if !part.is_empty() {
                let mut equals = 0;
                while equals < part.len() && part[equals] != b'=' {
                    equals += 1;
                }
                let key = &part[..equals];
                let long: &[u8] = if key == b"at" {
                    b"address"
                } else if key == b"transport" {
                    b"io"
                } else {
                    key
                };
                arguments.add(&[b"--", long])?;
                if equals < part.len() {
                    arguments.add(&[&part[equals + 1..]])?;
                }
            }
            start = index + 1;
        }
        index += 1;
    }
    let backend = match Backend::parse(kind) {
        Some(backend) => backend,
        None => return Err(cli::similarity::refuse_value(b"device", kind, DEVICE_KINDS)),
    };
    let mut list: [&[u8]; 64] = [b""; 64];
    let mut at = 0;
    while at < arguments.count {
        list[at] = arguments.get(at);
        at += 1;
    }
    let description = DeviceStage::describe(backend);
    let built = match CommandLine::parse(&description, &list[..arguments.count]) {
        Ok(command_line) => DeviceStage::build(system, backend, &command_line),
        Err(error) => Err(error),
    };
    match built {
        Ok(stage) => Ok(stage),
        Err(error) => {
            let refusal = Error::of(
                ExitStatus::Refused,
                &[b"`--device ", spec, b"`: ", error.text()],
            );
            match error.help() {
                Some(help) => Err(refusal.with_help(help)),
                None => Err(refusal.with_help(device_help(backend, kind).bytes())),
            }
        }
    }
}

fn device_help(backend: Backend, kind: &[u8]) -> Phrase {
    let description = DeviceStage::describe(backend);
    let mut keys: [&[u8]; 32] = [b""; 32];
    let mut count = 0;
    let mut group = 0;
    while group < description.group_count {
        let options = description.groups[group];
        let mut index = 0;
        while index < options.len() && count < keys.len() {
            let long = options[index].long;
            keys[count] = if long == b"address" { b"at" } else { long };
            count += 1;
            index += 1;
        }
        group += 1;
    }
    let mut index = 1;
    while index < count {
        let mut at = index;
        while at > 0 && greater(keys[at - 1], keys[at]) {
            keys.swap(at - 1, at);
            at -= 1;
        }
        index += 1;
    }
    let mut phrase = Phrase::of(&[b"`", kind, b"` takes "]);
    let mut index = 0;
    while index < count {
        if index > 0 {
            phrase.add(b", ");
        }
        phrase.add(keys[index]);
        index += 1;
    }
    phrase
}

fn greater(a: &[u8], b: &[u8]) -> bool {
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] > b[index];
        }
        index += 1;
    }
    a.len() > b.len()
}

pub fn main(system: &mut System) -> i32 {
    let mut store = cli::ArgumentStore::new();
    store.load(system);
    if store.overflowed() {
        let printer = Status::new(system, false, false);
        let error = Error::refused(b"the command line is too long")
            .with_help(b"cap-riscv takes at most 512 arguments and 64 KiB of them");
        printer.error(system, &error);
        return i32::from(error.status.code());
    }
    let mut list: [&[u8]; cli::ARGUMENTS] = [b""; cli::ARGUMENTS];
    let count = store.list(&mut list);
    if count > 0 && list[0] == b"bridge" {
        return crate::bridge::run(system, &list[1..count]);
    }
    let mut noted = [0u8; crate::debug::elf::TARGET_NAME];
    let noted_length = noted_target(system, &list[..count], &mut noted);
    let mut joined: [&[u8]; cli::ARGUMENTS + 2] = [b""; cli::ARGUMENTS + 2];
    let arguments: &[&[u8]] = if noted_length > 0 {
        joined[0] = b"--target";
        joined[1] = &noted[..noted_length];
        let mut index = 0;
        while index < count {
            joined[index + 2] = list[index];
            index += 1;
        }
        &joined[..count + 2]
    } else {
        &list[..count]
    };
    let choice = crate::machines::choose(arguments);
    let description = MachineStage::describe(choice);
    let printer = printer(system, arguments);
    let privileges = crate::machines::privileges(arguments);
    let known_privileges = privileges == b"m" || privileges == b"mu" || privileges == b"msu";
    if noted_length > 0
        && known_privileges
        && let Err(error) = MachineStage::machine_isa(choice, &noted[..noted_length], privileges)
    {
        let error = error.prefixed(
            Phrase::of(&[
                b"the firmware's Cap note names `",
                &noted[..noted_length],
                b"`, which is refused: ",
            ])
            .bytes(),
        );
        printer.error(system, &error);
        return i32::from(error.status.code());
    }
    let status = match run_machine(system, choice, &description, arguments, &printer) {
        Ok(status) => status,
        Err((error, from_command_line)) => {
            if from_command_line {
                let usage = CommandLine::usage(&description, printer.is_colored());
                printer.usage_error(system, &error, usage.bytes());
            } else {
                printer.error(system, &error);
            }
            error.status
        }
    };
    i32::from(status.code())
}

fn has_target(arguments: &[&[u8]]) -> bool {
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            return false;
        }
        if argument == b"--target" || argument.starts_with(b"--target=") {
            return true;
        }
        index += 1;
    }
    false
}

fn noted_target(
    system: &mut System,
    arguments: &[&[u8]],
    out: &mut [u8; crate::debug::elf::TARGET_NAME],
) -> usize {
    if has_target(arguments) {
        return 0;
    }
    let description = MachineStage::describe(MachineChoice::Rv32);
    let command_line = match CommandLine::parse(&description, arguments) {
        Ok(command_line) => command_line,
        Err(_) => return 0,
    };
    if command_line.positional_count() == 0
        || command_line.flag(b"help")
        || command_line.flag(b"version")
    {
        return 0;
    }
    let length = match crate::debug::elf::target_of(system, command_line.positional(0), out) {
        Ok(length) => length,
        Err(_) => return 0,
    };
    without_softcaps(out, length)
}

fn without_softcaps(out: &mut [u8; crate::debug::elf::TARGET_NAME], length: usize) -> usize {
    let variant: &[u8] = b"-softcaps";
    let mut at = 0;
    while at + variant.len() <= length {
        let ends = at + variant.len() == length || out[at + variant.len()] == b'-';
        if &out[at..at + variant.len()] == variant && ends {
            let mut index = at;
            while index + variant.len() < length {
                out[index] = out[index + variant.len()];
                index += 1;
            }
            return length - variant.len();
        }
        at += 1;
    }
    length
}

fn printer(system: &System, arguments: &[&[u8]]) -> Status {
    let mut quiet = false;
    let mut verbose = false;
    let color = cli::scan_color(arguments);
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            break;
        }
        if argument == b"--color" {
            index += 2;
            continue;
        }
        if argument == b"--quiet" {
            quiet = true;
        } else if argument == b"--verbose" {
            verbose = true;
        } else if argument.len() > 1 && argument[0] == b'-' && argument[1] != b'-' {
            let mut at = 1;
            while at < argument.len() {
                if argument[at] == b'q' {
                    quiet = true;
                }
                if argument[at] == b'v' {
                    verbose = true;
                }
                at += 1;
            }
        }
        index += 1;
    }
    Status::with_color(system, quiet, verbose, color)
}

fn run_machine(
    system: &mut System,
    choice: MachineChoice,
    description: &StageDescription,
    arguments: &[&[u8]],
    printer: &Status,
) -> Result<ExitStatus, (Error, bool)> {
    if let Err(error) = crate::machines::refuse_isa(arguments) {
        return Err((error, true));
    }
    let command_line = match CommandLine::parse(description, arguments) {
        Ok(command_line) => command_line,
        Err(error) => return Err((error, true)),
    };
    let color = match command_line.value(b"color") {
        Some(v) => match cap_common::report::color::Color::parse(v) {
            Some(c) => c,
            None => {
                return Err((
                    crate::cli::similarity::refuse_value(
                        b"color",
                        v,
                        &[b"auto", b"always", b"never"],
                    ),
                    true,
                ));
            }
        },
        None => cap_common::report::color::Color::Automatic,
    };
    if command_line.flag(b"help") {
        let colored = color.enabled(system, cap_common::system::file::File::OUTPUT);
        let help = CommandLine::help(&MachineStage::describe(MachineChoice::Rv32), colored);
        let _ = system.write(cap_common::system::file::File::OUTPUT, help.bytes());
        return Ok(ExitStatus::Success);
    }
    if command_line.flag(b"version") {
        let line = Phrase::of(&[description.name, b" ", cli::VERSION, b"\n"]);
        let _ = system.write(cap_common::system::file::File::OUTPUT, line.bytes());
        return Ok(ExitStatus::Success);
    }
    if command_line.flag(b"quiet") && command_line.flag(b"verbose") {
        return Err((
            Error::refused(b"the argument '--verbose...' cannot be used with '--quiet'"),
            true,
        ));
    }
    if command_line.positional_count() > 1 {
        return Err((
            Error::of(
                ExitStatus::Refused,
                &[
                    b"unexpected argument '",
                    command_line.positional(1),
                    b"' found",
                ],
            )
            .with_help(b"a machine runs one firmware file"),
            true,
        ));
    }
    let timeout = match command_line.duration(b"timeout") {
        Ok(timeout) => timeout,
        Err(error) => return Err((error, false)),
    };
    let mut runtime = Runtime {
        machine: MachineStage::BLANK,
        stages: [EMPTY; MAXIMUM_STAGES],
        count: 0,
        deadline: None,
        printer: *printer,
        queues: Queues::new(),
        finished: [None; MAXIMUM_STAGES],
    };
    if let Err(error) = runtime.assemble(system, choice, &command_line) {
        runtime.release();
        return Err((error, false));
    }
    let mut settings = cli::Settings::new();
    runtime.settings(description, &command_line, &mut settings);
    if command_line.flag(b"dry-run") {
        let mut index = 0;
        while index < command_line.positional_count() {
            settings.add(command_line.positional(index));
            index += 1;
        }
        let plan = cli::plan_text(description.name, &settings);
        let _ = system.write(cap_common::system::file::File::OUTPUT, plan.bytes());
        runtime.release();
        return Ok(ExitStatus::Success);
    }
    if command_line.positional_count() == 0 {
        runtime.release();
        return Err((
            Error::refused(b"the following required arguments were not provided:\n  <FIRMWARE>"),
            true,
        ));
    }
    let path = command_line.positional(0);
    printer.status(system, b"Running", path);
    printer.status(system, b"Settings", settings.joined().bytes());
    let started = system.clock();
    if let Some(limit) = timeout {
        runtime.deadline = Some(started.saturating_add(limit));
    }
    let outcome = runtime.run(system, path);
    runtime.release();
    let status = match outcome {
        Ok(status) => status,
        Err(error) => return Err((error, false)),
    };
    let elapsed = system.clock().saturating_sub(started);
    let hundredths = elapsed / 10_000_000;
    let mut phrase = Phrase::of(&[b"in "]);
    phrase.decimal(hundredths / 100);
    phrase.byte(b'.');
    if hundredths % 100 < 10 {
        phrase.byte(b'0');
    }
    phrase.decimal(hundredths % 100);
    phrase.byte(b's');
    printer.status(system, b"Finished", phrase.bytes());
    Ok(status)
}

pub struct Queues {
    items: [[InputItem; QUEUE]; MAXIMUM_STAGES],
    head: [usize; MAXIMUM_STAGES],
    count: [usize; MAXIMUM_STAGES],
}

impl Queues {
    pub fn new() -> Queues {
        Queues {
            items: [[InputItem::Ended; QUEUE]; MAXIMUM_STAGES],
            head: [0; MAXIMUM_STAGES],
            count: [0; MAXIMUM_STAGES],
        }
    }

    pub fn push(&mut self, stage: usize, item: InputItem) -> bool {
        if stage >= MAXIMUM_STAGES || self.count[stage] >= QUEUE {
            return false;
        }
        let at = (self.head[stage] + self.count[stage]) % QUEUE;
        self.items[stage][at] = item;
        self.count[stage] += 1;
        true
    }

    pub fn front(&self, stage: usize) -> Option<InputItem> {
        if self.count[stage] == 0 {
            return None;
        }
        Some(self.items[stage][self.head[stage]])
    }

    pub fn pop(&mut self, stage: usize) {
        if self.count[stage] > 0 {
            self.head[stage] = (self.head[stage] + 1) % QUEUE;
            self.count[stage] -= 1;
        }
    }

    pub fn is_empty(&self, stage: usize) -> bool {
        self.count[stage] == 0
    }
}

pub struct ControlLink {
    address: TransportAddress,
    decoder: MessageDecoder,
    transport: Option<Transport>,
    backlog: bool,
}

impl ControlLink {
    pub fn new(address: TransportAddress) -> Result<ControlLink, Error> {
        Ok(ControlLink {
            address,
            decoder: MessageDecoder::create()?,
            transport: None,
            backlog: false,
        })
    }

    pub fn release(&mut self) {
        self.decoder.release();
    }

    fn drain(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        self.backlog = false;
        loop {
            if outbox.room() == 0 {
                self.backlog = true;
                return Ok(());
            }
            let slot = match self.decoder.next(&mut outbox.messages)? {
                Some(slot) => slot,
                None => return Ok(()),
            };
            let ours = outbox.messages.channel(slot).is(b"control");
            if ours && outbox.messages.stamp(slot).is_to_center() {
                outbox.push(slot);
            } else {
                outbox.messages.free(slot);
            }
        }
    }

    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        if self.backlog {
            self.drain(outbox)?;
            if self.backlog {
                return Ok(Progress::Blocked);
            }
            return Ok(Progress::Running);
        }
        Ok(Progress::Waiting)
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        Ok(ExitStatus::Success)
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        match item {
            InputItem::Mark => {
                self.decoder.restart();
                Ok(Disposition::Take)
            }
            InputItem::Transport { chunk, length } => {
                if self.backlog {
                    return Ok(Disposition::Keep);
                }
                let mut buffer = [0u8; CHUNK_BYTES];
                let count = outbox.chunk(chunk, length, &mut buffer);
                self.decoder.push(&buffer[..count])?;
                self.drain(outbox)?;
                Ok(Disposition::Take)
            }
            InputItem::Message(slot) => {
                let messages = &outbox.messages;
                if messages.channel(slot).is(b"control")
                    && !messages.stamp(slot).is_to_center()
                    && let Some(transport) = &self.transport
                {
                    transport.write_message(outbox, slot);
                }
                Ok(Disposition::Pass)
            }
            InputItem::Ended => Ok(Disposition::Pass),
        }
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        self.transport = Some(Transport::open(
            self.address,
            Direction::InOut,
            b"control",
            io,
            printer,
        )?);
        Ok(())
    }
}

pub struct Runtime {
    pub machine: MachineStage,
    pub stages: [Stage; MAXIMUM_STAGES],
    pub count: usize,
    pub deadline: Option<u64>,
    printer: Status,
    queues: Queues,
    finished: [Option<ExitStatus>; MAXIMUM_STAGES],
}

impl Runtime {
    fn add(&mut self, stage: Stage) -> Result<(), Error> {
        if self.count >= MAXIMUM_STAGES {
            return Err(Error::refused(b"a run has at most 16 stages"));
        }
        self.stages[self.count] = stage;
        self.count += 1;
        Ok(())
    }

    pub fn assemble(
        &mut self,
        system: &mut System,
        choice: MachineChoice,
        command_line: &CommandLine,
    ) -> Result<(), Error> {
        self.machine.build(choice, command_line)?;
        self.add(Stage::Machine)?;
        if let Some(path) = command_line.value(b"replay") {
            self.add(Stage::Replay(ReplayStage::build(path)?))?;
        }
        let mut console = true;
        let count = command_line.value_count(b"device");
        let mut index = 0;
        while index < count {
            let spec = command_line.value_at(b"device", index);
            let uart = spec == b"uart"
                || (spec.len() > 5 && &spec[..5] == b"uart," && !contains(spec, b"at="));
            if uart {
                console = false;
            }
            self.add(Stage::Device(device(system, spec)?))?;
            index += 1;
        }
        if console && !command_line.flag(b"dap-stdio") {
            let spec: &[u8] = if command_line.flag(b"sbi") {
                b"uart,io=stdio"
            } else {
                b"uart,out=stdio"
            };
            self.add(Stage::Device(device(system, spec)?))?;
        }
        if let Some(address) = command_line.value(b"gdb-listen") {
            self.add(Stage::Gdb(GdbStage::build(address, b"uart0")?))?;
        }
        if command_line.flag(b"dap-stdio") {
            let file = if command_line.positional_count() > 0 {
                command_line.positional(0)
            } else {
                b"" as &[u8]
            };
            self.add(Stage::Dap(DapStage::build(b"stdio", b"uart0", file)?))?;
        }
        if let Some(address) = command_line.value(b"control") {
            self.add(Stage::Control(ControlLink::new(TransportAddress::parse(
                address,
            )?)?))?;
        }
        if let Some(path) = command_line.value(b"trace") {
            self.add(Stage::Tracer(Tracer::build(path)?))?;
        }
        if let Some(path) = command_line.value(b"record") {
            self.add(Stage::Recorder(Recorder::build(path)?))?;
        }
        Ok(())
    }

    fn settings(
        &self,
        description: &StageDescription,
        command_line: &CommandLine,
        settings: &mut cli::Settings,
    ) {
        let mut live = false;
        let mut index = 0;
        while index < self.count {
            if self.stages[index].is_live() {
                live = true;
            }
            index += 1;
        }
        let mut group = 0;
        while group < description.group_count {
            let options = description.groups[group];
            let mut index = 0;
            while index < options.len() {
                let definition = options[index];
                index += 1;
                let long = definition.long;
                if long == b"dry-run"
                    || long == b"help"
                    || long == b"quiet"
                    || long == b"verbose"
                    || long == b"version"
                {
                    continue;
                }
                if definition.value_name.is_none() {
                    if command_line.flag(long) {
                        settings.add_parts(&[b"--", long]);
                    }
                    continue;
                }
                let count = command_line.value_count(long);
                let mut at = 0;
                while at < count {
                    let mut value = command_line.value_at(long, at);
                    if long == b"privileges"
                        && command_line.flag(b"sbi")
                        && !command_line.is_given(b"privileges")
                    {
                        value = b"msu";
                    }
                    if long == b"timing" && value == b"auto" {
                        value = if live { b"live" } else { b"exact" };
                    }
                    let mut canonical = Phrase::new();
                    if long == b"target"
                        && let Ok(isa) = Isa::parse_target(value, b"m")
                    {
                        isa.canonical(&mut canonical);
                    }
                    if !canonical.bytes().is_empty() {
                        settings.add_parts(&[b"--", long, b" ", canonical.bytes()]);
                    } else {
                        settings.add_parts(&[b"--", long, b" ", value]);
                    }
                    at += 1;
                }
            }
            group += 1;
        }
    }

    pub fn release(&mut self) {
        self.machine.release();
        let mut index = 0;
        while index < self.count {
            match &mut self.stages[index] {
                Stage::Control(stage) => stage.release(),
                Stage::Dap(stage) => stage.release(),
                Stage::Device(stage) => stage.release(),
                Stage::Gdb(stage) => stage.release(),
                Stage::Recorder(stage) => stage.release(),
                Stage::Replay(stage) => stage.release(),
                Stage::Tracer(stage) => stage.release(),
                Stage::Machine => {}
                Stage::Empty => {}
            }
            index += 1;
        }
    }

    fn start_stage(
        &mut self,
        index: usize,
        io: &mut Io<'_>,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        let printer = self.printer;
        match &mut self.stages[index] {
            Stage::Machine => self.machine.start(io, outbox, &printer),
            Stage::Control(stage) => stage.start(io, outbox, &printer),
            Stage::Dap(stage) => stage.start(io, outbox, &printer),
            Stage::Device(stage) => stage.start(io, outbox, &printer),
            Stage::Gdb(stage) => stage.start(io, outbox, &printer),
            Stage::Recorder(stage) => stage.start(io, outbox, &printer),
            Stage::Replay(stage) => stage.start(io, outbox, &printer),
            Stage::Tracer(stage) => stage.start(io, outbox, &printer),
            Stage::Empty => Ok(()),
        }
    }

    fn receive(
        &mut self,
        index: usize,
        item: InputItem,
        outbox: &mut Outbox,
        io: &mut Io<'_>,
    ) -> Result<Disposition, Error> {
        match &mut self.stages[index] {
            Stage::Machine => self.machine.receive(item, outbox),
            Stage::Control(stage) => stage.receive(item, outbox),
            Stage::Dap(stage) => stage.receive(item, outbox),
            Stage::Device(stage) => stage.receive(item, outbox, io),
            Stage::Gdb(stage) => stage.receive(item, outbox),
            Stage::Recorder(stage) => stage.receive(item, outbox),
            Stage::Replay(stage) => stage.receive(item, outbox),
            Stage::Tracer(stage) => stage.receive(item, outbox),
            Stage::Empty => Ok(Disposition::Pass),
        }
    }

    fn advance(&mut self, index: usize, outbox: &mut Outbox) -> Result<Progress, Error> {
        match &mut self.stages[index] {
            Stage::Machine => self.machine.advance(outbox),
            Stage::Control(stage) => stage.advance(outbox),
            Stage::Dap(stage) => stage.advance(outbox),
            Stage::Device(stage) => stage.advance(outbox),
            Stage::Gdb(stage) => stage.advance(outbox),
            Stage::Recorder(stage) => stage.advance(outbox),
            Stage::Replay(stage) => stage.advance(outbox),
            Stage::Tracer(stage) => stage.advance(outbox),
            Stage::Empty => Ok(Progress::Waiting),
        }
    }

    fn finish(&mut self, index: usize, outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        match &mut self.stages[index] {
            Stage::Machine => self.machine.finish(outbox),
            Stage::Control(stage) => stage.finish(outbox),
            Stage::Dap(stage) => stage.finish(outbox),
            Stage::Device(stage) => stage.finish(outbox),
            Stage::Gdb(stage) => stage.finish(outbox),
            Stage::Recorder(stage) => stage.finish(outbox),
            Stage::Replay(stage) => stage.finish(outbox),
            Stage::Tracer(stage) => stage.finish(outbox),
            Stage::Empty => Ok(ExitStatus::Success),
        }
    }

    pub fn run(&mut self, system: &mut System, firmware: &[u8]) -> Result<ExitStatus, Error> {
        let mut outbox = Outbox::create()?;
        let mut io = Io::new(system, self.printer);
        let status = self.run_with(&mut io, &mut outbox, firmware);
        io.close_all();
        outbox.release();
        status
    }

    fn run_with(
        &mut self,
        io: &mut Io<'_>,
        outbox: &mut Outbox,
        firmware: &[u8],
    ) -> Result<ExitStatus, Error> {
        let count = self.count;
        self.machine.load_firmware(io.system, firmware)?;
        let mut index = 0;
        while index < count {
            io.stage = index;
            outbox.now = io.system.clock();
            self.start_stage(index, io, outbox)?;
            self.route(index, outbox, io)?;
            index += 1;
        }
        let mut ended = false;
        loop {
            let now = io.system.clock();
            if let Some(deadline) = self.deadline
                && now >= deadline
            {
                self.finish_all(outbox, 0, io)?;
                return Ok(ExitStatus::Limit);
            }
            outbox.now = now;
            let mut active = false;
            let mut moved = false;
            let mut blocked = false;
            let mut wake: Option<u64> = None;
            let mut index = 0;
            while index < count {
                self.turn(index, outbox, io, &mut active, &mut moved, &mut blocked)?;
                if self.finished[index].is_none() {
                    match self.advance(index, outbox)? {
                        Progress::Finished(status) => {
                            self.finished[index] = Some(status);
                            active = true;
                            moved = true;
                        }
                        Progress::Running => {
                            active = true;
                            moved = true;
                        }
                        Progress::Blocked => blocked = true,
                        Progress::WaitUntil(until) => {
                            wake = match wake {
                                Some(earlier) => {
                                    Some(if earlier < until { earlier } else { until })
                                }
                                None => Some(until),
                            };
                        }
                        Progress::Waiting => {}
                    }
                    self.route(index, outbox, io)?;
                }
                index += 1;
            }
            if outbox.overflowed || outbox.messages.overflowed {
                return Err(Error::internal(b"the message ring or a queue overflowed"));
            }
            let quiet = self.is_quiet();
            if let Some(status) = self.finished[0]
                && quiet
            {
                self.finish_all(outbox, 1, io)?;
                return Ok(status);
            }
            let stalled = blocked && !moved;
            if active || (!quiet && !stalled) {
                io.poll(0, &mut self.queues, outbox)?;
                if io.quit_requested {
                    return self.quit_by_escape(outbox, io);
                }
                continue;
            }
            let disconnected = !io.is_waiting();
            if stalled && disconnected && wake.is_none() {
                return Err(Error::internal(
                    b"the message ring is full and no stage can take a message",
                ));
            }
            if disconnected && !stalled {
                if ended && wake.is_none() {
                    let status = self.finish(0, outbox)?;
                    io.flush(outbox)?;
                    outbox.discard();
                    self.finish_all(outbox, 1, io)?;
                    return Ok(status);
                }
                if !ended {
                    ended = true;
                    let mut index = 0;
                    while index < count {
                        if !self.queues.push(index, InputItem::Ended) {
                            return Err(Error::internal(b"a stage's input queue overflowed"));
                        }
                        index += 1;
                    }
                    continue;
                }
            }
            let limit = match (wake, self.deadline) {
                (Some(wake), Some(deadline)) => Some(if wake < deadline { wake } else { deadline }),
                (Some(only), None) => Some(only),
                (None, Some(only)) => Some(only),
                (None, None) => None,
            };
            let timeout = match limit {
                Some(limit) => limit.saturating_sub(io.system.clock()),
                None => {
                    if disconnected {
                        0
                    } else {
                        u64::MAX
                    }
                }
            };
            io.poll(timeout, &mut self.queues, outbox)?;
            if io.quit_requested {
                return self.quit_by_escape(outbox, io);
            }
        }
    }

    fn quit_by_escape(&mut self, outbox: &mut Outbox, io: &mut Io<'_>) -> Result<ExitStatus, Error> {
        if let Some(file) = io.raw_input_file() {
            let _ = io.system.terminal_mode(file, false);
        }
        let _ = io.system.write(
            cap_common::system::file::File::ERROR,
            b"\ncap-riscv: stopped by console escape (Ctrl-A X)\n",
        );
        self.finish_all(outbox, 0, io)?;
        Ok(ExitStatus::Success)
    }

    fn turn(
        &mut self,
        index: usize,
        outbox: &mut Outbox,
        io: &mut Io<'_>,
        active: &mut bool,
        moved: &mut bool,
        blocked: &mut bool,
    ) -> Result<(), Error> {
        let maximum = self.stages[index].maximum();
        loop {
            let item = match self.queues.front(index) {
                Some(item) => item,
                None => return Ok(()),
            };
            if outbox.messages.free_count() < maximum {
                *blocked = true;
                return Ok(());
            }
            *active = true;
            let disposition = self.receive(index, item, outbox, io)?;
            if disposition == Disposition::Keep {
                *blocked = true;
                self.route(index, outbox, io)?;
                return Ok(());
            }
            *moved = true;
            self.queues.pop(index);
            match item {
                InputItem::Message(slot) => {
                    if disposition == Disposition::Pass {
                        outbox.push(slot);
                    } else if disposition == Disposition::Take {
                        outbox.messages.free(slot);
                    }
                }
                InputItem::Transport { chunk, .. } => outbox.chunks.free(chunk),
                InputItem::Mark => {}
                InputItem::Ended => {}
            }
            self.route(index, outbox, io)?;
        }
    }

    fn is_quiet(&self) -> bool {
        let mut index = 0;
        while index < self.count {
            if !self.queues.is_empty(index) {
                return false;
            }
            index += 1;
        }
        true
    }

    fn finish_all(
        &mut self,
        outbox: &mut Outbox,
        from: usize,
        io: &mut Io<'_>,
    ) -> Result<(), Error> {
        let mut index = from;
        while index < self.count {
            self.finish(index, outbox)?;
            io.flush(outbox)?;
            outbox.discard();
            index += 1;
        }
        Ok(())
    }

    fn route(&mut self, index: usize, outbox: &mut Outbox, io: &mut Io<'_>) -> Result<(), Error> {
        io.flush(outbox)?;
        let next = (index + 1) % self.count;
        let mut at = 0;
        while at < outbox.outgoing_count() {
            if !self
                .queues
                .push(next, InputItem::Message(outbox.outgoing(at)))
            {
                outbox.messages.free(outbox.outgoing(at));
                outbox.overflowed = true;
            }
            at += 1;
        }
        outbox.clear_outgoing();
        Ok(())
    }
}

fn contains(text: &[u8], part: &[u8]) -> bool {
    if part.len() > text.len() {
        return false;
    }
    let mut index = 0;
    while index + part.len() <= text.len() {
        if &text[index..index + part.len()] == part {
            return true;
        }
        index += 1;
    }
    false
}

#[derive(Clone, Copy)]
pub struct StageDescription {
    pub about: &'static [u8],
    pub after_help: Option<&'static [u8]>,
    pub arguments: Option<(&'static [u8], &'static [u8])>,
    pub name: &'static [u8],
    pub groups: [&'static [OptionDefinition]; 4],
    pub group_count: usize,
    pub defaults: [(&'static [u8], &'static [u8]); 4],
    pub default_count: usize,
}

impl StageDescription {
    pub const fn new(name: &'static [u8], about: &'static [u8]) -> StageDescription {
        StageDescription {
            about,
            after_help: None,
            arguments: None,
            name,
            groups: [&[], &[], &[], &[]],
            group_count: 0,
            defaults: [(b"", b""); 4],
            default_count: 0,
        }
    }

    pub fn with_arguments(
        self,
        value_name: &'static [u8],
        help: &'static [u8],
    ) -> StageDescription {
        let mut description = self;
        description.arguments = Some((value_name, help));
        description
    }

    pub fn with_options(self, options: &'static [OptionDefinition]) -> StageDescription {
        let mut description = self;
        if description.group_count < 4 {
            description.groups[description.group_count] = options;
            description.group_count += 1;
        }
        description
    }

    pub fn with_default(self, long: &'static [u8], value: &'static [u8]) -> StageDescription {
        let mut description = self;
        if description.default_count < 4 {
            description.defaults[description.default_count] = (long, value);
            description.default_count += 1;
        }
        description
    }

    pub fn default_of(&self, long: &[u8]) -> Option<&'static [u8]> {
        let mut index = 0;
        while index < self.default_count {
            if self.defaults[index].0 == long {
                return Some(self.defaults[index].1);
            }
            index += 1;
        }
        None
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Progress {
    Finished(ExitStatus),
    Running,
    Blocked,
    WaitUntil(u64),
    Waiting,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Disposition {
    Pass,
    Take,
    Keep,
    Hold,
}
