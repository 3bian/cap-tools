// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_json::emitter::Emitter;
use cap_common_json::reader::Reader;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::debug::capability::{CapKind, cap_reg_name, decode_from_message, message_cap_info, push_hex_u64, push_hex_u128};
use crate::debug::dwarf::ADDRESSES;
use crate::debug::dwarf::FILE_NAME;
use crate::debug::dwarf::SourceStep;
use crate::debug::dwarf::StepMode;
use crate::debug::elf::ElfFile;
use crate::debug::elf::ElfSymbol;
use crate::debug::elf::NAME;
use crate::debug::gdb::DebugListener;
use crate::debug::gdb::Requests;
use crate::debug::gdb::integer_or;
use crate::devices::byte_queue::ByteQueue;
use crate::devices::stage::AnswerPurpose;
use crate::error::Error;
use crate::error::Phrase;
use crate::protocol::control::ControlRequest;
use crate::protocol::control::MAXIMUM_MEMORY_LENGTH;
use crate::protocol::message::InputItem;
use crate::protocol::message::Name;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::transport::CHUNK_BYTES;
use crate::transport::Io;
use crate::transport::Outbox;
use crate::transport::base64;

use super::BODY;
use super::CAP_REFERENCE_BASE;
use super::CAP_REFERENCE_STRIDE;
use super::INSTRUCTION_BREAKPOINTS;
use super::LISTEN;
use super::MAXIMUM_STEPS;
use super::OUTPUT_PIECE;
use super::PLACED;
use super::REGISTERS_REFERENCE;
use super::REQUEST_MOST;
use super::SOURCE_BREAKPOINTS;
use super::WRITER_BUF;
use super::address;
use super::argument;
use super::argument_integer;
use super::argument_path;
use super::clamp_u64;
use super::contains;
use super::damaged_json;
use super::encode_frame;
use super::insert_sorted;
use super::numbered;
use super::take_frame;

pub struct DapStage {
    pub(super) began: bool,
    pub(super) embedded: bool,
    pub(super) incoming: ByteQueue,
    pub(super) console: Name,
    pub(super) elf: ElfFile,
    pub(super) hart: u64,
    pub(super) harts: u64,
    pub(super) instruction_breakpoints: [u64; INSTRUCTION_BREAKPOINTS],
    pub(super) instruction_count: usize,
    pub(super) listen: [u8; LISTEN],
    pub(super) listen_length: usize,
    pub(super) listener: Option<DebugListener>,
    pub(super) pause_asked: bool,
    pub(super) placed: [u64; PLACED],
    pub(super) placed_count: usize,
    pub(super) requests: Requests,
    pub(super) run_when_begun: bool,
    pub(super) sequence: u64,
    pub(super) sources: [(u32, u64); SOURCE_BREAKPOINTS],
    pub(super) source_count: usize,
    pub(super) paths: ByteQueue,
    pub(super) step_asked: bool,
    pub(super) stepping: Option<SourceStep>,
    pub(super) stop_on_entry: bool,
}

impl DapStage {
    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        let before = self.requests.count();
        loop {
            let queued = self.requests.count();
            let waiting = self.incoming.len();
            self.requests.pump(outbox);
            self.frames()?;
            if self.requests.count() == queued && self.incoming.len() == waiting {
                break;
            }
        }
        if let Some(listener) = &mut self.listener {
            listener.flush(outbox);
        }
        if self.requests.count() > 0 {
            if self.requests.count() == before && outbox.room() == 0 {
                return Ok(Progress::Blocked);
            }
            return Ok(Progress::Running);
        }
        Ok(Progress::Waiting)
    }

    pub fn build(listen: &[u8], console: &[u8], file: &[u8]) -> Result<DapStage, Error> {
        if file.is_empty() {
            return Err(Error::refused(b"name the ELF file being debugged")
                .with_help(b"give the same firmware file the machine runs"));
        }
        if listen.len() > LISTEN {
            return Err(Error::refused(b"the DAP address is too long"));
        }
        let mut system = System::new();
        let elf = ElfFile::load(&mut system, file, true)?;
        let mut stage = DapStage {
            began: false,
            embedded: false,
            incoming: ByteQueue::EMPTY,
            console: Name::new(console),
            elf,
            hart: 0,
            harts: 1,
            instruction_breakpoints: [0; INSTRUCTION_BREAKPOINTS],
            instruction_count: 0,
            listen: [0; LISTEN],
            listen_length: listen.len(),
            listener: None,
            pause_asked: false,
            placed: [0; PLACED],
            placed_count: 0,
            requests: Requests::new(),
            run_when_begun: false,
            sequence: 0,
            sources: [(0, 0); SOURCE_BREAKPOINTS],
            source_count: 0,
            paths: ByteQueue::EMPTY,
            step_asked: false,
            stepping: None,
            stop_on_entry: false,
        };
        stage.listen[..listen.len()].copy_from_slice(listen);
        Ok(stage)
    }

    pub fn finish(&mut self, outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        if let Some(listener) = &mut self.listener {
            listener.flush(outbox);
        }
        Ok(ExitStatus::Success)
    }

    pub fn is_live(&self) -> bool {
        false
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        match item {
            InputItem::Message(slot) => {
                if self.requests.free() < REQUEST_MOST {
                    return Ok(Disposition::Keep);
                }
                self.receive_message(slot, outbox);
                self.requests.pump(outbox);
                Ok(Disposition::Pass)
            }
            InputItem::Transport { chunk, length } => {
                let mut bytes = [0u8; CHUNK_BYTES];
                let count = outbox.chunk(chunk, length, &mut bytes);
                if !self.incoming.push(&bytes[..count]) {
                    return Err(Error::internal(b"the DAP stage could not keep its input"));
                }
                self.frames()?;
                self.requests.pump(outbox);
                Ok(Disposition::Take)
            }
            InputItem::Mark => Ok(Disposition::Take),
            InputItem::Ended => Ok(Disposition::Pass),
        }
    }

    pub fn release(&mut self) {
        self.elf.release();
        self.incoming.release();
        self.paths.release();
        if let Some(listener) = &mut self.listener {
            listener.release();
        }
        self.listener = None;
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        let listen = self.listen;
        let listen = &listen[..self.listen_length];
        let listener = if listen == b"stdio" {
            DebugListener::stdio(io)?
        } else {
            DebugListener::open(listen, b"Debug Adapter Protocol", io, printer)?
        };
        self.listener = Some(listener);
        Ok(())
    }

    pub(super) fn answer(&mut self, slot: u16, outbox: &mut Outbox) {
        let request = match outbox.messages.integer_of(slot, b"request") {
            Some(request) => request,
            None => return,
        };
        let purpose = match self.requests.take_pending(request) {
            Some(purpose) => purpose,
            None => return,
        };
        let refused = outbox.messages.kind(slot).is(b"refused");
        if purpose == AnswerPurpose::Stepping {
            if refused {
                self.stop(b"step");
                return;
            }
            let pc = integer_or(outbox, slot, b"pc", 0);
            let stack = integer_or(outbox, slot, b"x2", 0);
            let return_address = integer_or(outbox, slot, b"x1", 0);
            self.check_step(pc, stack, return_address);
            return;
        }
        let (sequence, command): (u64, &[u8]) = match purpose {
            AnswerPurpose::CapabilityFor(sequence, _) => (sequence, b"variables"),
            AnswerPurpose::MemoryFor(sequence) => (sequence, b"readMemory"),
            AnswerPurpose::StackFor(sequence) => (sequence, b"stackTrace"),
            AnswerPurpose::VariablesFor(sequence) => (sequence, b"variables"),
            _ => return,
        };
        if refused {
            let mut text = [0u8; 1024];
            let length = match outbox.messages.text_of(slot, b"text", &mut text) {
                Some(length) => length,
                None => 0,
            };
            self.respond_failure(sequence, command, &text[..length]);
            return;
        }
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.response_head(&mut writer, sequence, command);
        writer.begin_object();
        match purpose {
            AnswerPurpose::MemoryFor(_) => {
                writer.key(b"address");
                writer.hex_string(integer_or(outbox, slot, b"address", 0));
                let mut bytes = [0u8; MAXIMUM_MEMORY_LENGTH as usize];
                let count = match outbox.messages.bytes_of(slot, b"bytes", &mut bytes) {
                    Some(count) => count,
                    None => 0,
                };
                let mut encoded = [0u8; (MAXIMUM_MEMORY_LENGTH as usize) / 3 * 4 + 4];
                let length = base64::encode(&bytes[..count], &mut encoded);
                writer.string_member(b"data", &encoded[..length]);
            }
            AnswerPurpose::StackFor(_) => {
                let pc = integer_or(outbox, slot, b"pc", 0);
                writer.key(b"stackFrames");
                writer.begin_array();
                writer.begin_object();
                writer.u64_member(b"id", integer_or(outbox, slot, b"hart", 0) + 1);
                writer.key(b"name");
                match self.symbol_containing(pc) {
                    Some(symbol) => {
                        let mut name = [0u8; NAME];
                        let length = self.elf.symbol_name(&symbol, &mut name);
                        writer.string_value(&name[..length]);
                    }
                    None => writer.hex_string(pc),
                }
                writer.u64_member(b"column", 0);
                writer.key(b"instructionPointerReference");
                writer.hex_string(pc);
                match self.elf.lines.location(pc) {
                    Some(row) => {
                        let mut file = [0u8; FILE_NAME];
                        let length = self.elf.lines.file_name(row.file, &mut file);
                        let file = &file[..length];
                        let mut start = file.len();
                        while start > 0 && file[start - 1] != b'/' {
                            start -= 1;
                        }
                        writer.u64_member(b"line", row.line);
                        writer.key(b"source");
                        writer.begin_object();
                        writer.string_member(b"name", &file[start..]);
                        writer.string_member(b"path", file);
                        writer.end_object();
                    }
                    None => writer.u64_member(b"line", 0),
                }
                writer.end_object();
                writer.end_array();
                writer.u64_member(b"totalFrames", 1);
            }
            AnswerPurpose::CapabilityFor(_, cap_index) => {
                writer.key(b"variables");
                writer.begin_array();
                if let Some(decoded) =
                    decode_from_message(&outbox.messages, slot, cap_index as usize)
                {
                    DapStage::text_variable(
                        &mut writer,
                        b"tag",
                        if decoded.tag { b"1" } else { b"0" },
                        b"bool",
                    );
                    let mut buf = [0u8; 40];
                    let mut n = 0;
                    push_hex_u64(&mut buf, &mut n, decoded.addr);
                    DapStage::text_variable(&mut writer, b"addr", &buf[..n], b"uint64");
                    n = 0;
                    push_hex_u64(&mut buf, &mut n, decoded.base);
                    DapStage::text_variable(&mut writer, b"base", &buf[..n], b"uint64");
                    n = 0;
                    push_hex_u128(&mut buf, &mut n, decoded.top);
                    DapStage::text_variable(&mut writer, b"top", &buf[..n], b"uint128");
                    n = 0;
                    push_hex_u128(&mut buf, &mut n, decoded.length);
                    DapStage::text_variable(&mut writer, b"length", &buf[..n], b"uint128");
                    DapStage::text_variable(
                        &mut writer,
                        b"perms",
                        decoded.perms_bytes(),
                        b"string",
                    );
                    n = 0;
                    push_hex_u64(&mut buf, &mut n, u64::from(decoded.otype));
                    DapStage::text_variable(&mut writer, b"otype", &buf[..n], b"uint32");
                    DapStage::text_variable(
                        &mut writer,
                        b"sealed",
                        if decoded.sealed { b"true" } else { b"false" },
                        b"bool",
                    );
                    let rlen = decoded.format_raw_hex(&mut buf);
                    DapStage::text_variable(&mut writer, b"raw", &buf[..rlen], b"hex");
                }
                writer.end_array();
            }
            _ => {
                let hart_id = integer_or(outbox, slot, b"hart", 0);
                writer.key(b"variables");
                writer.begin_array();
                DapStage::variable(&mut writer, b"pc", integer_or(outbox, slot, b"pc", 0));
                let mut name = [0u8; 8];
                let mut index = 0;
                while index < 32 {
                    let length = numbered(b'x', index, &mut name);
                    if let Some(value) = outbox.messages.integer_of(slot, &name[..length]) {
                        DapStage::variable(&mut writer, &name[..length], value);
                    }
                    index += 1;
                }
                let (msg_kind, msg_count) = message_cap_info(&outbox.messages, slot);
                if msg_kind != CapKind::None && msg_count > 0 {
                    let mut cname = [0u8; 12];
                    let mut summary = [0u8; 256];
                    let mut cidx = 0usize;
                    while cidx < msg_count {
                        if let Some(decoded) = decode_from_message(&outbox.messages, slot, cidx) {
                            let clen = cap_reg_name(msg_kind, self.embedded, cidx, &mut cname);
                            if clen > 0 {
                                let slen = decoded.format_summary(&mut summary);
                                writer.begin_object();
                                writer.string_member(b"name", &cname[..clen]);
                                writer.string_member(b"value", &summary[..slen]);
                                writer.string_member(b"type", msg_kind.type_name());
                                writer.u64_member(
                                    b"variablesReference",
                                    CAP_REFERENCE_BASE
                                        + hart_id * CAP_REFERENCE_STRIDE
                                        + cidx as u64,
                                );
                                writer.end_object();
                            }
                        }
                        cidx += 1;
                    }
                } else {
                    let mut text = [0u8; 512];
                    index = 0;
                    while index < 34 {
                        let length = if index < 32 {
                            numbered(b'c', index, &mut name)
                        } else {
                            let given: &[u8] = if index == 32 { b"pcc" } else { b"ddc" };
                            name[..3].copy_from_slice(given);
                            3
                        };
                        if let Some(count) =
                            outbox.messages.text_of(slot, &name[..length], &mut text)
                        {
                            writer.begin_object();
                            writer.string_member(b"name", &name[..length]);
                            writer.string_member(b"value", &text[..count]);
                            writer.u64_member(b"variablesReference", 0);
                            writer.end_object();
                        }
                        index += 1;
                    }
                }
                writer.end_array();
            }
        }
        writer.end_object();
        self.message_end(&mut writer);
    }

    pub(super) fn breakpoint_kind(&self, pc: u64) -> &'static [u8] {
        let mut index = 0;
        while index < self.source_count {
            if self.sources[index].1 == pc {
                return b"breakpoint";
            }
            index += 1;
        }
        b"instruction breakpoint"
    }

    pub(super) fn check_step(&mut self, pc: u64, stack: u64, return_address: u64) {
        let mut step = match self.stepping.take() {
            Some(step) => step,
            None => return,
        };
        let here = match self.elf.lines.location(pc) {
            Some(row) => Some((row.file, row.line)),
            None => None,
        };
        if step.steps == 0 {
            step.origin = here;
            step.function = match self.symbol_containing(pc) {
                Some(symbol) => Some((symbol.address, symbol.address + symbol.size)),
                None => None,
            };
            step.stack = Some(stack);
            step.previous_pc = pc;
            step.steps = 1;
            self.stepping = Some(step);
            self.send(ControlRequest::Step { count: 1 }, AnswerPurpose::Ignore);
            return;
        }
        let start_stack = match step.stack {
            Some(start) => start,
            None => stack,
        };
        if step.return_to == Some(pc) {
            if stack < start_stack {
                self.stepping = Some(step);
                self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
                return;
            }
            step.return_to = None;
        }
        let called =
            self.is_function_start(pc) && pc != step.previous_pc + 2 && pc != step.previous_pc + 4;
        let step_over =
            called && stack <= start_stack && (step.mode != StepMode::In || here.is_none());
        step.previous_pc = pc;
        step.steps += 1;
        if step_over {
            step.return_to = Some(return_address);
            self.stepping = Some(step);
            self.place_breakpoints();
            self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
            return;
        }
        let left = match step.function {
            Some((start, end)) => pc < start || pc >= end,
            None => true,
        };
        let returned = stack > start_stack && left;
        if returned && step.mode == StepMode::Out {
            self.stepping = Some(step);
            self.end_step();
            self.stop(b"step");
            return;
        }
        if returned && step.mode == StepMode::Over {
            step.mode = StepMode::In;
            step.origin = None;
        }
        if called && step.mode == StepMode::In {
            step.origin = here;
        }
        let at_statement = self.is_statement(pc);
        let moved = here.is_some() && here != step.origin;
        let done =
            (step.mode != StepMode::Out && moved && at_statement) || step.steps >= MAXIMUM_STEPS;
        self.stepping = Some(step);
        if done {
            self.end_step();
            self.stop(b"step");
            return;
        }
        self.place_breakpoints();
        self.send(ControlRequest::Step { count: 1 }, AnswerPurpose::Ignore);
    }

    pub(super) fn choose_thread(&mut self, reader: &Reader<'_>, arguments: Option<usize>) {
        if let Some(thread) = argument_integer(reader, arguments, b"threadId") {
            let hart = thread.saturating_sub(1);
            if hart < self.harts {
                self.hart = hart;
            }
        }
    }

    pub(super) fn end_step(&mut self) {
        self.stepping = None;
        self.place_breakpoints();
    }

    pub(super) fn event_empty(&mut self, name: &[u8]) {
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.event_head(&mut writer, name);
        self.event_end(&mut writer);
    }

    pub(super) fn event_end(&mut self, writer: &mut Emitter<'_>) {
        writer.end_object();
        self.message_end(writer);
    }

    pub(super) fn event_head(&mut self, writer: &mut Emitter<'_>, name: &[u8]) {
        self.sequence += 1;
        writer.begin_object();
        writer.u64_member(b"seq", self.sequence);
        writer.string_member(b"type", b"event");
        writer.string_member(b"event", name);
        writer.key(b"body");
        writer.begin_object();
    }

    pub(super) fn frames(&mut self) -> Result<(), Error> {
        let mut body = [0u8; BODY];
        while self.requests.free() >= REQUEST_MOST {
            let length = match take_frame(&mut self.incoming, &mut body)? {
                Some(length) => length,
                None => return Ok(()),
            };
            let text = &body[..length];
            let _ = Reader::check(text).map_err(damaged_json)?;
            let reader = Reader::new(text);
            let is_request = match reader.find_member(0, b"type") {
                Some(span) => reader.string_equals(span.start, b"request"),
                None => false,
            };
            if is_request {
                self.handle(text);
            }
        }
        Ok(())
    }

    pub(super) fn halted(&mut self, slot: u16, outbox: &mut Outbox) {
        self.hart = integer_or(outbox, slot, b"hart", 0);
        let pc = integer_or(outbox, slot, b"pc", 0);
        let mut reason = [0u8; 32];
        let length = match outbox.messages.text_of(slot, b"reason", &mut reason) {
            Some(length) => length,
            None => 0,
        };
        let reason = &reason[..length];
        if let Some(step) = self.stepping {
            let returning = step.return_to == Some(pc);
            if reason == b"step" || (reason == b"breakpoint" && returning) {
                self.send(ControlRequest::ReadRegisters, AnswerPurpose::Stepping);
            } else if reason == b"breakpoint" {
                self.end_step();
                let kind = self.breakpoint_kind(pc);
                self.stop(kind);
            } else if reason == b"request" {
                self.end_step();
                self.stop(b"pause");
            } else if reason == b"ebreak" || reason == b"trigger" {
                self.end_step();
                self.stop(b"breakpoint");
            } else {
                self.end_step();
            }
            self.pause_asked = false;
            return;
        }
        let shown: Option<&'static [u8]> = if reason == b"breakpoint" {
            Some(self.breakpoint_kind(pc))
        } else if reason == b"ebreak" || reason == b"trigger" {
            Some(b"breakpoint")
        } else if reason == b"step" && self.step_asked {
            Some(b"step")
        } else if reason == b"request" && self.pause_asked {
            Some(b"pause")
        } else {
            None
        };
        self.step_asked = false;
        self.pause_asked = false;
        if let Some(shown) = shown {
            self.stop(shown);
        }
    }

    pub(super) fn handle(&mut self, text: &[u8]) {
        let reader = Reader::new(text);
        let sequence = match reader.find_member(0, b"seq") {
            Some(span) => match clamp_u64(&reader, span.start) {
                Some(sequence) => sequence,
                None => 0,
            },
            None => 0,
        };
        let mut command = [0u8; 64];
        let command_length = match reader.find_member(0, b"command") {
            Some(span) => match reader.decode_string(span.start, &mut command) {
                Some(length) => length,
                None => 0,
            },
            None => 0,
        };
        let command = &command[..command_length];
        let arguments = match reader.find_member(0, b"arguments") {
            Some(span) => Some(span.start),
            None => None,
        };
        if command == b"attach" || command == b"launch" {
            self.stop_on_entry = match argument(&reader, arguments, b"stopOnEntry") {
                Some(at) => match reader.decode_bool(at) {
                    Some(value) => value,
                    None => false,
                },
                None => false,
            };
            self.respond_empty(sequence, command);
        } else if command == b"configurationDone" {
            self.respond_empty(sequence, command);
            if self.stop_on_entry {
                self.stop(b"entry");
            } else if self.began {
                self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
            } else {
                self.run_when_begun = true;
            }
        } else if command == b"continue" {
            self.stepping = None;
            self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
            let mut buf = [0u8; WRITER_BUF];
            let mut writer = Emitter::new(&mut buf);
            self.response_head(&mut writer, sequence, command);
            writer.begin_object();
            writer.bool_member(b"allThreadsContinued", true);
            writer.end_object();
            self.message_end(&mut writer);
        } else if command == b"disconnect" {
            self.requests.stop();
            self.respond_empty(sequence, command);
        } else if command == b"initialize" {
            let mut buf = [0u8; WRITER_BUF];
            let mut writer = Emitter::new(&mut buf);
            self.response_head(&mut writer, sequence, command);
            writer.begin_object();
            writer.bool_member(b"supportsConfigurationDoneRequest", true);
            writer.bool_member(b"supportsInstructionBreakpoints", true);
            writer.bool_member(b"supportsReadMemoryRequest", true);
            writer.bool_member(b"supportsSteppingGranularity", true);
            writer.bool_member(b"supportsStepInTargetsRequest", false);
            writer.end_object();
            self.message_end(&mut writer);
            self.event_empty(b"initialized");
        } else if command == b"next" || command == b"stepIn" || command == b"stepOut" {
            self.choose_thread(&reader, arguments);
            let by_instruction = match argument(&reader, arguments, b"granularity") {
                Some(at) => reader.string_equals(at, b"instruction"),
                None => false,
            } || self.elf.lines.is_empty();
            if by_instruction && command != b"stepOut" {
                self.step_asked = true;
                self.send(ControlRequest::Step { count: 1 }, AnswerPurpose::Ignore);
            } else {
                let mode = if command == b"next" {
                    StepMode::Over
                } else if command == b"stepIn" {
                    StepMode::In
                } else {
                    StepMode::Out
                };
                self.stepping = Some(SourceStep {
                    function: None,
                    mode,
                    origin: None,
                    previous_pc: 0,
                    return_to: None,
                    stack: None,
                    steps: 0,
                });
                self.send(ControlRequest::ReadRegisters, AnswerPurpose::Stepping);
            }
            self.respond_empty(sequence, command);
        } else if command == b"pause" {
            self.choose_thread(&reader, arguments);
            self.pause_asked = true;
            self.send(ControlRequest::Halt, AnswerPurpose::Ignore);
            self.respond_empty(sequence, command);
        } else if command == b"readMemory" {
            let base = match argument(&reader, arguments, b"memoryReference") {
                Some(at) => address(&reader, at),
                None => None,
            };
            let base = match base {
                Some(base) => base,
                None => {
                    self.respond_failure(
                        sequence,
                        command,
                        b"the memory reference is not an address",
                    );
                    return;
                }
            };
            let offset = match argument(&reader, arguments, b"offset") {
                Some(at) => match reader.decode_i64(at) {
                    Some(offset) => offset,
                    None => 0,
                },
                None => 0,
            };
            let count = match argument_integer(&reader, arguments, b"count") {
                Some(count) => count,
                None => 0,
            };
            self.send(
                ControlRequest::ReadMemory {
                    address: base.wrapping_add(offset as u64),
                    length: count.min(MAXIMUM_MEMORY_LENGTH),
                },
                AnswerPurpose::MemoryFor(sequence),
            );
        } else if command == b"scopes" {
            let frame = match argument_integer(&reader, arguments, b"frameId") {
                Some(frame) => frame,
                None => 1,
            };
            let mut buf = [0u8; WRITER_BUF];
            let mut writer = Emitter::new(&mut buf);
            self.response_head(&mut writer, sequence, command);
            writer.begin_object();
            writer.key(b"scopes");
            writer.begin_array();
            writer.begin_object();
            writer.string_member(b"name", b"Registers");
            writer.u64_member(
                b"variablesReference",
                REGISTERS_REFERENCE + frame.saturating_sub(1),
            );
            writer.bool_member(b"expensive", false);
            writer.end_object();
            writer.end_array();
            writer.end_object();
            self.message_end(&mut writer);
        } else if command == b"setBreakpoints" {
            self.set_breakpoints(&reader, arguments, sequence, command);
        } else if command == b"setInstructionBreakpoints" {
            self.set_instruction_breakpoints(&reader, arguments, sequence, command);
        } else if command == b"stackTrace" {
            let thread = match argument_integer(&reader, arguments, b"threadId") {
                Some(thread) => thread,
                None => 1,
            };
            self.requests.send(
                ControlRequest::ReadRegisters,
                AnswerPurpose::StackFor(sequence),
                thread.saturating_sub(1),
            );
        } else if command == b"threads" {
            let mut buf = [0u8; WRITER_BUF];
            let mut writer = Emitter::new(&mut buf);
            self.response_head(&mut writer, sequence, command);
            writer.begin_object();
            writer.key(b"threads");
            writer.begin_array();
            let mut hart = 0;
            while hart < self.harts {
                let mut name = Phrase::of(&[b"hart "]);
                name.decimal(hart);
                writer.begin_object();
                writer.u64_member(b"id", hart + 1);
                writer.string_member(b"name", name.bytes());
                writer.end_object();
                hart += 1;
            }
            writer.end_array();
            writer.end_object();
            self.message_end(&mut writer);
        } else if command == b"variables" {
            let reference = match argument_integer(&reader, arguments, b"variablesReference") {
                Some(reference) => reference,
                None => REGISTERS_REFERENCE,
            };
            if reference >= CAP_REFERENCE_BASE {
                let rel = reference - CAP_REFERENCE_BASE;
                let hart = rel / CAP_REFERENCE_STRIDE;
                let cap_idx = (rel % CAP_REFERENCE_STRIDE) as u32;
                self.requests.send(
                    ControlRequest::ReadRegisters,
                    AnswerPurpose::CapabilityFor(sequence, cap_idx),
                    hart,
                );
            } else {
                self.requests.send(
                    ControlRequest::ReadRegisters,
                    AnswerPurpose::VariablesFor(sequence),
                    reference.saturating_sub(REGISTERS_REFERENCE),
                );
            }
        } else {
            let failure = Phrase::of(&[b"`", command, b"` is not a request cap-riscv answers"]);
            self.respond_failure(sequence, command, failure.bytes());
        }
    }

    pub(super) fn intern_path(&mut self, path: &[u8]) -> Option<u32> {
        let mut at = 0;
        let mut stored = [0u8; FILE_NAME];
        while at < self.paths.len() {
            let mut length = [0u8; 2];
            self.paths.peek(at, &mut length);
            let length = usize::from(length[0]) | (usize::from(length[1]) << 8);
            if length == path.len() {
                self.paths.peek(at + 2, &mut stored[..length]);
                if &stored[..length] == path {
                    return Some(at as u32);
                }
            }
            at += 2 + length;
        }
        let id = self.paths.len();
        let length = [(path.len() & 0xff) as u8, (path.len() >> 8) as u8];
        if !self.paths.push(&length) || !self.paths.push(path) {
            return None;
        }
        Some(id as u32)
    }

    pub(super) fn is_function_start(&self, pc: u64) -> bool {
        let mut at = 0;
        let mut index = 0;
        while index < self.elf.symbol_count() {
            let symbol = self.elf.symbol_at(at);
            if symbol.address == pc && symbol.size > 0 {
                return true;
            }
            at = self.elf.next_symbol(&symbol);
            index += 1;
        }
        false
    }

    pub(super) fn is_statement(&self, pc: u64) -> bool {
        let lines = &self.elf.lines;
        let mut index = 0;
        while index < lines.row_count() {
            let row = lines.row(index);
            if row.address == pc && row.statement && !row.end_sequence {
                return true;
            }
            index += 1;
        }
        false
    }

    pub(super) fn message_end(&mut self, writer: &mut Emitter<'_>) {
        writer.end_object();
        if writer.overflowed() {
            return;
        }
        if let Some(listener) = &mut self.listener {
            encode_frame(writer.as_slice(), listener);
        }
    }

    pub(super) fn place_breakpoints(&mut self) {
        let mut wanted = [0u64; PLACED];
        let mut count = 0;
        if let Some(step) = self.stepping
            && let Some(address) = step.return_to
        {
            insert_sorted(&mut wanted, &mut count, address);
        }
        let mut index = 0;
        while index < self.instruction_count {
            insert_sorted(&mut wanted, &mut count, self.instruction_breakpoints[index]);
            index += 1;
        }
        index = 0;
        while index < self.source_count {
            insert_sorted(&mut wanted, &mut count, self.sources[index].1);
            index += 1;
        }
        index = 0;
        while index < self.placed_count {
            let address = self.placed[index];
            if !contains(&wanted[..count], address) {
                self.send(
                    ControlRequest::RemoveBreakpoint { address },
                    AnswerPurpose::Ignore,
                );
            }
            index += 1;
        }
        index = 0;
        while index < count {
            let address = wanted[index];
            if !contains(&self.placed[..self.placed_count], address) {
                self.send(
                    ControlRequest::AddBreakpoint { address },
                    AnswerPurpose::Ignore,
                );
            }
            index += 1;
        }
        self.placed = wanted;
        self.placed_count = count;
    }

    pub(super) fn receive_message(&mut self, slot: u16, outbox: &mut Outbox) {
        if outbox.messages.stamp(slot).is_to_center() {
            return;
        }
        let channel = outbox.messages.channel(slot);
        let kind = outbox.messages.kind(slot);
        if channel.is(b"*") {
            if kind.is(b"hello") {
                let harts = integer_or(outbox, slot, b"harts", 1);
                self.harts = if harts == 0 { 1 } else { harts };
                let mut isa = [0u8; 512];
                if let Some(len) = outbox.messages.text_of(slot, b"isa", &mut isa) {
                    let text = &isa[..len];
                    self.embedded = text.len() > 4 && text[4] == b'e';
                }
            } else if kind.is(b"begin") {
                self.began = true;
                crate::protocol::pipeline::stage(outbox, b"*", b"dap");
                if !self.run_when_begun {
                    self.send(ControlRequest::Halt, AnswerPurpose::Ignore);
                }
            } else if kind.is(b"end") {
                let code = integer_or(outbox, slot, b"code", 0);
                let mut buf = [0u8; WRITER_BUF];
                let mut writer = Emitter::new(&mut buf);
                self.event_head(&mut writer, b"exited");
                writer.u64_member(b"exitCode", code);
                self.event_end(&mut writer);
                self.event_empty(b"terminated");
            }
        } else if channel.is(b"control") {
            if kind.is(b"halted") {
                self.halted(slot, outbox);
            } else {
                self.answer(slot, outbox);
            }
        } else if channel == self.console && kind.is(b"data") {
            let mut bytes = [0u8; 64 * 1024];
            let count = match outbox.messages.bytes_of(slot, b"bytes", &mut bytes) {
                Some(count) => count,
                None => 0,
            };
            let mut done = 0;
            while done < count {
                let end = if count - done > OUTPUT_PIECE {
                    done + OUTPUT_PIECE
                } else {
                    count
                };
                let mut buf = [0u8; WRITER_BUF];
                let mut writer = Emitter::new(&mut buf);
                self.event_head(&mut writer, b"output");
                writer.string_member(b"category", b"stdout");
                writer.string_member(b"output", &bytes[done..end]);
                self.event_end(&mut writer);
                done = end;
            }
        }
    }

    pub(super) fn respond_empty(&mut self, request_sequence: u64, command: &[u8]) {
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.response_head(&mut writer, request_sequence, command);
        writer.begin_object();
        writer.end_object();
        self.message_end(&mut writer);
    }

    pub(super) fn respond_failure(&mut self, request_sequence: u64, command: &[u8], text: &[u8]) {
        self.sequence += 1;
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        writer.begin_object();
        writer.u64_member(b"seq", self.sequence);
        writer.string_member(b"type", b"response");
        writer.u64_member(b"request_seq", request_sequence);
        writer.bool_member(b"success", false);
        writer.string_member(b"command", command);
        writer.string_member(b"message", text);
        self.message_end(&mut writer);
    }

    pub(super) fn response_head(&mut self, writer: &mut Emitter<'_>, request_sequence: u64, command: &[u8]) {
        self.sequence += 1;
        writer.begin_object();
        writer.u64_member(b"seq", self.sequence);
        writer.string_member(b"type", b"response");
        writer.u64_member(b"request_seq", request_sequence);
        writer.bool_member(b"success", true);
        writer.string_member(b"command", command);
        writer.key(b"body");
    }

    pub(super) fn send(&mut self, request: ControlRequest, purpose: AnswerPurpose) {
        self.requests.send(request, purpose, self.hart);
    }

    pub(super) fn set_breakpoints(
        &mut self,
        reader: &Reader<'_>,
        arguments: Option<usize>,
        sequence: u64,
        command: &[u8],
    ) {
        let mut path = [0u8; FILE_NAME];
        let path_length = match argument_path(reader, arguments, &[b"source", b"path"]) {
            Some(at) => match reader.decode_string(at, &mut path) {
                Some(length) => length,
                None => 0,
            },
            None => 0,
        };
        let path = &path[..path_length];
        let id = self.intern_path(path);
        let mut index = 0;
        while index < self.source_count {
            if Some(self.sources[index].0) == id {
                self.sources[index] = self.sources[self.source_count - 1];
                self.source_count -= 1;
            } else {
                index += 1;
            }
        }
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.response_head(&mut writer, sequence, command);
        writer.begin_object();
        writer.key(b"breakpoints");
        writer.begin_array();
        let mut item = match argument(reader, arguments, b"breakpoints") {
            Some(at) => reader.array_first(at),
            None => None,
        };
        while let Some(span) = item {
            let at = span.start;
            let line = match reader.find_member(at, b"line") {
                Some(value) => match clamp_u64(reader, value.start) {
                    Some(line) => line,
                    None => 0,
                },
                None => 0,
            };
            let mut addresses = [0u64; ADDRESSES];
            let found = self.elf.lines.addresses(path, line, &mut addresses);
            writer.begin_object();
            match found {
                Some((found, count)) if count > 0 => {
                    let mut kept = 0;
                    while kept < count && self.source_count < SOURCE_BREAKPOINTS {
                        if let Some(id) = id {
                            self.sources[self.source_count] = (id, addresses[kept]);
                            self.source_count += 1;
                        }
                        kept += 1;
                    }
                    writer.bool_member(b"verified", true);
                    writer.u64_member(b"line", found);
                    writer.key(b"instructionReference");
                    writer.hex_string(addresses[0]);
                }
                _ => {
                    let mut message = Phrase::of(&[b"there is no code at or after line "]);
                    message.decimal(line);
                    message.add(b" of `");
                    message.add(path);
                    message.add(b"`");
                    writer.bool_member(b"verified", false);
                    writer.string_member(b"message", message.bytes());
                }
            }
            writer.end_object();
            item = reader.array_next(at);
        }
        writer.end_array();
        writer.end_object();
        self.place_breakpoints();
        self.message_end(&mut writer);
    }

    pub(super) fn set_instruction_breakpoints(
        &mut self,
        reader: &Reader<'_>,
        arguments: Option<usize>,
        sequence: u64,
        command: &[u8],
    ) {
        self.instruction_count = 0;
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.response_head(&mut writer, sequence, command);
        writer.begin_object();
        writer.key(b"breakpoints");
        writer.begin_array();
        let mut item = match argument(reader, arguments, b"breakpoints") {
            Some(at) => reader.array_first(at),
            None => None,
        };
        while let Some(span) = item {
            let at = span.start;
            let offset = match reader.find_member(at, b"offset") {
                Some(value) => match reader.decode_i64(value.start) {
                    Some(offset) => offset,
                    None => 0,
                },
                None => 0,
            };
            let base = match reader.find_member(at, b"instructionReference") {
                Some(value) => address(reader, value.start),
                None => None,
            };
            writer.begin_object();
            match base {
                Some(base) => {
                    let place = base.wrapping_add(offset as u64);
                    if self.instruction_count < INSTRUCTION_BREAKPOINTS {
                        self.instruction_breakpoints[self.instruction_count] = place;
                        self.instruction_count += 1;
                    }
                    writer.bool_member(b"verified", true);
                    writer.key(b"instructionReference");
                    writer.hex_string(place);
                }
                None => {
                    writer.bool_member(b"verified", false);
                    writer.string_member(b"message", b"the reference is not an address");
                }
            }
            writer.end_object();
            item = reader.array_next(at);
        }
        writer.end_array();
        writer.end_object();
        self.place_breakpoints();
        self.message_end(&mut writer);
    }

    pub(super) fn stop(&mut self, reason: &[u8]) {
        let thread = self.hart + 1;
        let mut buf = [0u8; WRITER_BUF];
        let mut writer = Emitter::new(&mut buf);
        self.event_head(&mut writer, b"stopped");
        writer.string_member(b"reason", reason);
        writer.u64_member(b"threadId", thread);
        writer.bool_member(b"allThreadsStopped", true);
        self.event_end(&mut writer);
    }

    pub(super) fn symbol_containing(&self, pc: u64) -> Option<ElfSymbol> {
        let mut at = 0;
        let mut index = 0;
        while index < self.elf.symbol_count() {
            let symbol = self.elf.symbol_at(at);
            if pc >= symbol.address && pc < symbol.address + symbol.size {
                return Some(symbol);
            }
            at = self.elf.next_symbol(&symbol);
            index += 1;
        }
        None
    }

    pub(super) fn text_variable(writer: &mut Emitter<'_>, name: &[u8], value: &[u8], kind: &[u8]) {
        writer.begin_object();
        writer.string_member(b"name", name);
        writer.string_member(b"value", value);
        writer.string_member(b"type", kind);
        writer.u64_member(b"variablesReference", 0);
        writer.end_object();
    }

    pub(super) fn variable(writer: &mut Emitter<'_>, name: &[u8], value: u64) {
        writer.begin_object();
        writer.string_member(b"name", name);
        writer.key(b"value");
        writer.hex_string(value);
        writer.u64_member(b"variablesReference", 0);
        writer.end_object();
    }
}
