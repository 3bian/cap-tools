// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod machine_phase;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common_riscv::capability::Text;
use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;

use crate::cli::COMMON_OPTIONS;
use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::cli::Status;
use crate::cli::similarity;
use crate::debug::elf::ElfFile;
use crate::debug::symbolizer::Symbolizer;
use crate::devices::DeviceModel;
use crate::devices::MappedDevice;
use crate::devices::gpio_block::GpioBlock;
use crate::devices::i2c_controller::I2cController;
use crate::devices::spi_controller::SpiController;
use crate::devices::uart16550::Uart16550;
use crate::devices::usb_device_controller::UsbDeviceController;
use crate::devices::virtio_block::VirtioBlock;
use crate::devices::virtio_network::VirtioNetwork;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::CapabilityKind;
use crate::machine::EndReason;
use crate::machine::HARTS;
use crate::machine::Machine;
use crate::machine::MachineOptions;
use crate::machine::Timing;
use crate::machine::addresses as address;
use crate::machine::core_timing::CoreTiming;
use crate::machine::protection::GUARDS;
use crate::machine::protection::GuardRegion;
use crate::machine::trap::DebugCause;
use crate::machines;
use crate::machines::MachineChoice;
use crate::protocol::control::ControlRequest;
use crate::protocol::message::InputItem;
use crate::protocol::message::Name;
use crate::protocol::message::PAYLOAD;
use crate::protocol::message::SLOTS;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::pipeline;
use crate::runtime::Disposition;
use crate::runtime::MACHINE_MAXIMUM;
use crate::runtime::Progress;
use crate::runtime::StageDescription;
use crate::runtime::early::EarlyInputs;
pub use crate::runtime::machine_stage::machine_phase::MachinePhase;
use crate::transport::Io;
use crate::transport::Outbox;

pub const MACHINE_OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"board", b"NAME", b"Board: default or ibex")
        .with_default(b"default"),
    OptionDefinition::value(b"clock", b"HZ", b"Guest cycles per second").with_default(b"100000000"),
    OptionDefinition::value(b"cmdline", b"TEXT", b"Kernel boot command line"),
    OptionDefinition::value(
        b"control",
        b"TRANSPORT",
        b"Carry control messages over a transport",
    ),
    OptionDefinition::value(b"core", b"MODEL", b"Pipeline: plain, ibex or cva6")
        .with_default(b"plain"),
    OptionDefinition::value(b"cycles", b"N", b"Stop after this many cycles"),
    OptionDefinition::flag(b"dap-stdio", b"Serve the Debug Adapter Protocol on stdio"),
    OptionDefinition::value(
        b"device",
        b"SPEC",
        b"Attach a device: KIND[,KEY[=VALUE]]...",
    )
    .repeated(),
    OptionDefinition::flag(
        b"dry-run",
        b"Check the options, print the plan, run nothing",
    ),
    OptionDefinition::value(b"dtb", b"FILE", b"Device tree binary (.dtb)"),
    OptionDefinition::value(
        b"gdb-listen",
        b"ADDRESS",
        b"Serve GDB's remote protocol on [HOST:]PORT",
    ),
    OptionDefinition::value(
        b"guard",
        b"SPEC",
        b"Guard region: ADDR,SIZE[,perm=none|r|rx]",
    )
    .repeated(),
    OptionDefinition::value(b"harts", b"N", b"Number of harts, 1 to 64").with_default(b"1"),
    OptionDefinition::value(b"initrd", b"FILE", b"Initial ramdisk image"),
    OptionDefinition::value(b"memory", b"SIZE", b"RAM size").with_default(b"128MiB"),
    OptionDefinition::flag(
        b"no-decode-cache",
        b"Disable the decoded instruction cache",
    ),
    OptionDefinition::value(b"privileges", b"LEVELS", b"Privilege modes: m, mu or msu")
        .with_default(b"m"),
    OptionDefinition::value(
        b"record",
        b"FILE",
        b"Record the machine's inputs, with their cycles",
    ),
    OptionDefinition::value(
        b"replay",
        b"FILE",
        b"Feed the machine the inputs of a recording",
    ),
    OptionDefinition::flag(b"sbi", b"Boot S-mode kernel with built-in SBI"),
    OptionDefinition::value(b"steps", b"N", b"Stop after this many instructions"),
    OptionDefinition::value(
        b"symbolize",
        b"FILE",
        b"Symbolize traps using an ELF",
    ),
    OptionDefinition::value(b"target", b"TARGET", b"The machine"),
    OptionDefinition::value(b"timebase", b"HZ", b"How fast mtime counts"),
    OptionDefinition::value(b"timeout", b"DURATION", b"Stop after this long on the host"),
    OptionDefinition::value(b"timing", b"MODE", b"Pace: exact, live or auto").with_default(b"auto"),
    OptionDefinition::value(
        b"trace",
        b"FILE",
        b"Write each instruction, trap and input to FILE",
    ),
    OptionDefinition::value(b"trigger-reentrancy", b"WAY", b"Trigger guard")
        .with_default(b"interrupt-enables"),
    OptionDefinition::value(b"vlen", b"BITS", b"Vector width: 128, 256 or 512"),
];

const AFTER_HELP: &[u8] =
    b"The target is ISA[-VARIANT], read as Cap reads it; `-hybrid` adds `zyhybrid`.
It chooses the machine: CHERIoT when it has `xcheriot`, RV64Y when it has `y`,
and otherwise RV64 or RV32 by its width. CHERIoT's `--timebase` is 1000000.

Devices: block, ethernet, gpio, i2c, sdcard, spi, uart and usb. Without
`--device uart`, the built-in UART's output goes to standard output, as does
`--trace -`. `--trigger-reentrancy` keeps triggers out of trap handlers by
interrupt-enables or tcontrol.

Exit status: 0 when the firmware passes, its own code from 1 to 120, 121 at a
limit, 122 at a trap loop, 123 when input or output fails, 2 when the command
line or a device is refused, and 125 for an internal error.";
const INPUT_MESSAGES: usize = 3;
const LINKS: usize = 8;
const QUANTUM: u64 = 10_000;
const REQUEST_MESSAGES: usize = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Link {
    name: Name,
    horizon: u64,
    latency: u64,
}

pub struct MachineStage {
    choice: MachineChoice,
    cmdline: [u8; 1024],
    cmdline_len: usize,
    dtb_path: [u8; 512],
    dtb_path_len: usize,
    entry_given: bool,
    initrd_path: [u8; 512],
    initrd_path_len: usize,
    input_ended: bool,
    links: [Option<Link>; LINKS],
    replay_horizon: Option<u64>,
    live: bool,
    live_attached: bool,
    loaded: bool,
    pub machine: Machine,
    origin_time: u64,
    origin_cycle: u64,
    phase: MachinePhase,
    hello_next: usize,
    closing: bool,
    requests: [u16; SLOTS],
    request_count: usize,
    stamped_cycles: [u64; SLOTS],
    stamped_slots: [u16; SLOTS],
    stamped_count: usize,
    early: EarlyInputs,
    steps_remaining: u64,
    symbolize_path: [u8; 512],
    symbolize_path_len: usize,
    symbolizer: Symbolizer,
    budget: usize,
}

impl MachineStage {
    pub const BLANK: MachineStage = MachineStage {
        choice: MachineChoice::Rv32,
        cmdline: [0; 1024],
        cmdline_len: 0,
        dtb_path: [0; 512],
        dtb_path_len: 0,
        entry_given: false,
        initrd_path: [0; 512],
        initrd_path_len: 0,
        input_ended: false,
        links: [None; LINKS],
        replay_horizon: None,
        live: false,
        live_attached: false,
        loaded: false,
        machine: Machine::BLANK,
        origin_time: 0,
        origin_cycle: 0,
        phase: MachinePhase::RollCall,
        hello_next: 0,
        closing: false,
        requests: [0; SLOTS],
        request_count: 0,
        stamped_cycles: [0; SLOTS],
        stamped_slots: [0; SLOTS],
        stamped_count: 0,
        early: EarlyInputs::BLANK,
        steps_remaining: 0,
        symbolize_path: [0; 512],
        symbolize_path_len: 0,
        symbolizer: Symbolizer::EMPTY,
        budget: 0,
    };

    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        self.budget = outbox.room();
        if self.closing {
            if !self.end(outbox) {
                return Ok(Progress::Blocked);
            }
            if self.input_ended {
                return Ok(Progress::Finished(self.status()));
            }
            return Ok(Progress::Waiting);
        }
        match self.phase {
            MachinePhase::Ending if self.input_ended => Ok(Progress::Finished(self.status())),
            MachinePhase::Ending | MachinePhase::RollCall => Ok(Progress::Waiting),
            MachinePhase::Finished => Ok(Progress::Finished(self.status())),
            MachinePhase::Starting => {
                if self.continue_start(outbox) {
                    Ok(Progress::Running)
                } else {
                    Ok(Progress::Blocked)
                }
            }
            MachinePhase::Halted => {
                if !self.serve_requests(outbox) {
                    return Ok(Progress::Blocked);
                }
                if self.phase != MachinePhase::Halted {
                    return Ok(Progress::Running);
                }
                if self.input_ended && self.request_count == 0 {
                    if self.machine.end.is_none() {
                        self.machine.end = Some(EndReason::Stopped);
                    }
                    if !self.end(outbox) {
                        return Ok(Progress::Blocked);
                    }
                    return Ok(Progress::Finished(self.status()));
                }
                Ok(Progress::Waiting)
            }
            MachinePhase::Running => self.run_chunk(outbox),
        }
    }

    pub fn build(
        &mut self,
        choice: MachineChoice,
        command_line: &CommandLine,
    ) -> Result<(), Error> {
        let options = MachineStage::options(choice, command_line)?;
        self.choice = choice;
        let cmdline = match command_line.value(b"cmdline") {
            Some(text) => text,
            None if options.sbi => crate::machine::sbi::DEFAULT_CMDLINE,
            None => b"",
        };
        self.cmdline_len = copy_bounded(cmdline, &mut self.cmdline);
        self.dtb_path_len = match command_line.value(b"dtb") {
            Some(path) => copy_bounded(path, &mut self.dtb_path),
            None => 0,
        };
        self.initrd_path_len = match command_line.value(b"initrd") {
            Some(path) => copy_bounded(path, &mut self.initrd_path),
            None => 0,
        };
        self.symbolize_path_len = match command_line.value(b"symbolize") {
            Some(path) => copy_bounded(path, &mut self.symbolize_path),
            None => 0,
        };
        self.symbolizer.release();
        self.entry_given = false;
        self.input_ended = false;
        self.links = [None; LINKS];
        self.replay_horizon = None;
        self.live = false;
        self.live_attached = false;
        self.loaded = false;
        self.origin_time = 0;
        self.origin_cycle = 0;
        self.phase = MachinePhase::RollCall;
        self.hello_next = 0;
        self.closing = false;
        self.request_count = 0;
        self.stamped_count = 0;
        self.early.release();
        self.steps_remaining = 0;
        self.machine.build(&options)
    }

    pub fn describe(choice: MachineChoice) -> StageDescription {
        let mut description = StageDescription::new(machines::PROGRAM, machines::ABOUT)
            .with_arguments(b"FIRMWARE", b"The ELF file to run")
            .with_options(MACHINE_OPTIONS)
            .with_options(COMMON_OPTIONS)
            .with_default(b"target", machines::DEFAULT_TARGET)
            .with_default(b"timebase", choice.timebase_text());
        description.after_help = Some(AFTER_HELP);
        description
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        Ok(self.status())
    }

    pub fn load(&mut self, elf: &ElfFile) -> Result<(), Error> {
        self.machine.load_elf(elf)?;
        self.loaded = true;
        Ok(())
    }

    pub fn load_firmware(&mut self, system: &mut System, path: &[u8]) -> Result<(), Error> {
        let mut header = [0u8; 64];
        let mut is_image = false;
        if let Ok(file) = system.open(path, Access::Read) {
            let mut got = 0usize;
            while got < 64 {
                match system.read(file, &mut header[got..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got += n,
                }
            }
            system.close(file);
            if got >= 64 && &header[..4] != b"\x7fELF" && Machine::is_linux_image_header(&header) {
                is_image = true;
            }
        }
        if is_image {
            self.machine.load_linux_image_file(system, path)?;
            self.loaded = true;
        } else {
            let mut elf = ElfFile::load(system, path, false)?;
            let loaded = self.load(&elf);
            elf.release();
            loaded?;
        }
        self.symbolizer.release();
        if self.symbolize_path_len > 0 {
            let mut sym_path = [0u8; 512];
            let len = self.symbolize_path_len;
            sym_path[..len].copy_from_slice(&self.symbolize_path[..len]);
            self.symbolizer = Symbolizer::load(system, &sym_path[..len])?;
        } else if !is_image {
            self.symbolizer = Symbolizer::load_optional(system, path);
        }
        if self.initrd_path_len > 0 {
            let mut initrd = [0u8; 512];
            let len = self.initrd_path_len;
            initrd[..len].copy_from_slice(&self.initrd_path[..len]);
            self.machine.load_initrd_file(system, &initrd[..len])?;
        }
        if self.dtb_path_len > 0 {
            let mut dtb = [0u8; 512];
            let len = self.dtb_path_len;
            dtb[..len].copy_from_slice(&self.dtb_path[..len]);
            self.machine.load_dtb_file(system, &dtb[..len])?;
        }
        Ok(())
    }

    pub fn machine_isa(
        choice: MachineChoice,
        target: &[u8],
        privileges: &[u8],
    ) -> Result<Isa, Error> {
        let isa = Isa::parse_target(target, privileges)?;
        let cheriot = choice.capabilities() == CapabilityKind::Cheriot;
        if cheriot && (!isa.has(Extension::Xcheriot) || isa.xlen != Xlen::Rv32) {
            return Err(Error::of(
                ExitStatus::Refused,
                &[b"`", target, b"` is not a CHERIoT target"],
            )
            .with_code(codes::TARGET)
            .with_help(
                b"a CHERIoT target is `rv32e` with `xcheriot`, as `rv32emc_zicsr_xcheriot`",
            ));
        }
        if cheriot && isa.has(Extension::Sdtrig) {
            return Err(Error::not_built(b"`sdtrig` on `cheriot`"));
        }
        if cheriot && isa.has(Extension::F) {
            return Err(Error::not_built(b"`f` on `cheriot`"));
        }
        Ok(isa)
    }

    pub fn options(
        choice: MachineChoice,
        command_line: &CommandLine,
    ) -> Result<MachineOptions, Error> {
        let target = text_value(command_line, b"target")?;
        let sbi = command_line.flag(b"sbi");
        let privileges = if sbi && !command_line.is_given(b"privileges") {
            b"msu" as &[u8]
        } else {
            text_value(command_line, b"privileges")?
        };
        let isa = MachineStage::machine_isa(choice, target, privileges)?;
        if sbi && !isa.has(Extension::S) {
            return Err(Error::refused(
                b"`--sbi` requires supervisor mode (`--privileges msu`)",
            ));
        }
        let core = CoreTiming::parse(text_value(command_line, b"core")?)?;
        let reentrancy = text_value(command_line, b"trigger-reentrancy")?;
        let tcontrol = if reentrancy == b"interrupt-enables" {
            false
        } else if reentrancy == b"tcontrol" {
            if !isa.has(Extension::Sdtrig) {
                return Err(Error::refused(
                    b"`--trigger-reentrancy tcontrol` needs `sdtrig` in the ISA",
                ));
            }
            true
        } else {
            return Err(similarity::refuse_value(
                b"trigger-reentrancy",
                reentrancy,
                &[b"interrupt-enables", b"tcontrol"],
            ));
        };
        core.check(&isa, choice.capabilities())?;
        let harts = required_value(command_line, b"harts")?;
        if harts < 1 || harts > HARTS as u64 {
            let mut help = Phrase::of(&[b"use 1 to "]);
            help.decimal(HARTS as u64);
            help.add(b": a machine holds at most that many harts");
            let mut text = Phrase::of(&[b"`--harts "]);
            text.decimal(harts);
            text.add(b"` is out of range");
            return Err(Error::refused(text.bytes()).with_help(help.bytes()));
        }
        let memory = match command_line.size(b"memory")? {
            Some(memory) => memory,
            None => return Err(needs_value(b"memory")),
        };
        let vlen_raw = match command_line.integer(b"vlen")? {
            Some(value) => value,
            None => u64::from(crate::machine::vector::DEFAULT_VLEN),
        };
        if vlen_raw != 128 && vlen_raw != 256 && vlen_raw != 512 {
            let mut text = Phrase::of(&[b"`--vlen "]);
            text.decimal(vlen_raw);
            text.add(b"` is not supported");
            return Err(Error::refused(text.bytes()).with_help(b"use 128, 256 or 512"));
        }
        let guard_total = command_line.value_count(b"guard");
        if guard_total > GUARDS {
            let mut help = Phrase::of(&[b"a machine holds at most "]);
            help.decimal(GUARDS as u64);
            help.add(b" guard regions");
            return Err(Error::refused(b"too many `--guard` regions")
                .with_code(codes::FLAG_VALUE)
                .with_help(help.bytes()));
        }
        let mut guards = [GuardRegion::BLANK; GUARDS];
        let mut guard_index = 0;
        while guard_index < guard_total {
            guards[guard_index] = GuardRegion::parse(command_line.value_at(b"guard", guard_index))?;
            guard_index += 1;
        }
        Ok(MachineOptions {
            board: crate::devices::platform::Board::parse(text_value(command_line, b"board")?)?,
            capabilities: choice.capabilities(),
            clock: required_value(command_line, b"clock")?,
            core,
            cycles: command_line.integer(b"cycles")?,
            decode_cache: !command_line.flag(b"no-decode-cache"),
            guards,
            guard_count: guard_total,
            harts: harts as usize,
            illegal_instruction_value: choice.illegal_instruction_value(),
            isa,
            memory,
            quantum: QUANTUM,
            record: command_line.value(b"record").is_some(),
            sbi,
            steps: command_line.integer(b"steps")?,
            symbolize: command_line.value(b"symbolize").is_some(),
            tcontrol,
            timebase: required_value(command_line, b"timebase")?,
            timing: Timing::parse(text_value(command_line, b"timing")?)?,
            trace: command_line.value(b"trace").is_some(),
            uart_register_spacing: choice.uart_register_spacing(),
            vlen: vlen_raw as u32,
        })
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        self.budget = MACHINE_MAXIMUM;
        match item {
            InputItem::Ended => {
                self.input_ended = true;
                self.machine.bus.live = false;
                self.machine.bus.touched = true;
                if self.phase == MachinePhase::RollCall {
                    self.begin_running(outbox)?;
                }
                Ok(Disposition::Take)
            }
            InputItem::Transport { .. } => Ok(Disposition::Take),
            InputItem::Mark => Ok(Disposition::Take),
            InputItem::Message(slot) => self.receive_message(slot, outbox),
        }
    }

    pub fn release(&mut self) {
        self.symbolizer.release();
        self.early.release();
        self.machine.release();
    }

    pub fn start(
        &mut self,
        _io: &mut Io<'_>,
        outbox: &mut Outbox,
        _printer: &Status,
    ) -> Result<(), Error> {
        let isa = self.machine.options.isa;
        pipeline::version(outbox, b"*");
        let hello = outbox.send(Stamp::Count(0), b"*", b"hello");
        outbox.integer(hello, b"clock", self.machine.options.clock);
        outbox.text(hello, b"core", self.machine.options.core.name());
        outbox.integer(hello, b"harts", self.machine.hart_count() as u64);
        let mut canonical = Phrase::new();
        isa.canonical(&mut canonical);
        outbox.text(hello, b"isa", canonical.bytes());
        outbox.text(hello, b"machine", self.choice.name());
        let privileges: &[u8] = if isa.has(Extension::S) {
            b"msu"
        } else if isa.has(Extension::U) {
            b"mu"
        } else {
            b"m"
        };
        outbox.text(hello, b"privileges", privileges);
        pipeline::begin(outbox, b"*");
        Ok(())
    }

    pub fn take_fault_report(&mut self, out: &mut [u8]) -> usize {
        let (trap, pc, word, hart_index) = match self.machine.pending_fault.take() {
            Some(fault) => fault,
            None => return 0,
        };
        if !self.machine.options.symbolize && !self.symbolizer.is_loaded() {
            return 0;
        }
        let hart = self.machine.hart(hart_index);
        self.symbolizer
            .format_trap(hart, trap.cause, pc, trap.value, word, out)
    }

    fn act(&mut self, slot: u16, outbox: &mut Outbox) {
        let (request, parsed) = match ControlRequest::from_message(&outbox.messages, slot) {
            Ok(parsed) => parsed,
            Err(error) => {
                let request = match outbox.messages.integer_of(slot, b"request") {
                    Some(request) => request,
                    None => 0,
                };
                self.refuse(outbox, request, error.text());
                return;
            }
        };
        let hart = match outbox.messages.integer_of(slot, b"hart") {
            Some(hart) => hart as usize,
            None => 0,
        };
        if hart >= self.machine.hart_count() {
            let mut text = Phrase::of(&[b"there is no hart "]);
            text.decimal(hart as u64);
            self.refuse(outbox, request, text.bytes());
            return;
        }
        let xlen = self.machine.options.isa.xlen;
        match parsed {
            ControlRequest::AddBreakpoint { address } => {
                if self.machine.add_breakpoint(address) {
                    self.answer(outbox, b"done", request);
                } else {
                    self.refuse(outbox, request, b"there are too many breakpoints");
                }
            }
            ControlRequest::Halt => {
                self.answer(outbox, b"done", request);
                if self.phase == MachinePhase::Running {
                    self.steps_remaining = 0;
                    self.machine.stopped_hart = hart;
                    self.halt(b"request", DebugCause::HaltRequest, outbox);
                }
            }
            ControlRequest::ReadCsr { number } => {
                let read = self
                    .machine
                    .hart_mut(hart)
                    .csrs
                    .read(number as u16, Privilege::Machine);
                match read {
                    Some(value) => {
                        let answer = self.answer(outbox, b"csr", request);
                        outbox.integer(answer, b"number", number);
                        outbox.integer(answer, b"value", xlen.unsigned(value));
                    }
                    None => {
                        let mut text = Phrase::of(&[b"there is no CSR "]);
                        text.hex(number);
                        self.refuse(outbox, request, text.bytes());
                    }
                }
            }
            ControlRequest::ReadMemory { address, length } => {
                self.read_memory(outbox, request, address, length)
            }
            ControlRequest::ReadRegisters => self.read_registers(outbox, request, hart),
            ControlRequest::RemoveBreakpoint { address } => {
                self.machine.remove_breakpoint(address);
                self.answer(outbox, b"done", request);
            }
            ControlRequest::Resume => {
                if self.phase == MachinePhase::Halted {
                    self.machine.leave_debug();
                }
                self.machine.skip_breakpoints_here();
                self.answer(outbox, b"done", request);
                if self.phase == MachinePhase::Halted {
                    self.origin_time = outbox.now;
                    self.origin_cycle = self.machine.cycle;
                    self.phase = MachinePhase::Running;
                    self.notice(outbox, b"resumed");
                }
            }
            ControlRequest::Step { count } => {
                self.answer(outbox, b"done", request);
                if count > 0 {
                    self.machine.stopped_hart = hart;
                    if self.phase == MachinePhase::Halted {
                        self.machine.leave_debug();
                    }
                    self.machine.skip_breakpoints_here();
                    self.steps_remaining = count;
                    if self.phase == MachinePhase::Halted {
                        self.origin_time = outbox.now;
                        self.origin_cycle = self.machine.cycle;
                    }
                    self.phase = MachinePhase::Running;
                }
            }
            ControlRequest::WriteCsr { number, value } => {
                if self
                    .machine
                    .hart_mut(hart)
                    .csrs
                    .write(number as u16, value, Privilege::Machine)
                {
                    if number as u16 == address::DPC {
                        let debug_pc = match &self.machine.hart(hart).csrs.debug {
                            Some(debug) => Some(debug.pc),
                            None => None,
                        };
                        if let Some(pc) = debug_pc {
                            self.machine.hart_mut(hart).pc = pc;
                        }
                    }
                    self.answer(outbox, b"done", request);
                } else {
                    let mut text = Phrase::of(&[b"CSR "]);
                    text.hex(number);
                    text.add(b" cannot be written");
                    self.refuse(outbox, request, text.bytes());
                }
            }
            ControlRequest::WriteMemory { address } => {
                self.write_memory(outbox, request, slot, address)
            }
            ControlRequest::WriteRegister { name, value } => {
                self.write_register(outbox, request, hart, name, value)
            }
        }
    }

    fn add_link(&mut self, outbox: &mut Outbox, slot: u16) -> Result<(), Error> {
        let mut name = [0u8; 32];
        let length = outbox.messages.required_text(slot, b"link", &mut name)?;
        let horizon = outbox.messages.required_integer(slot, b"horizon")?;
        let mut latency = outbox.messages.required_integer(slot, b"latency")?;
        if latency < 2 {
            latency = 2;
        }
        let link = Link {
            name: Name::new(&name[..length]),
            horizon,
            latency,
        };
        let mut free = None;
        let mut index = 0;
        while index < LINKS {
            match self.links[index] {
                Some(existing) if existing.name.is(&name[..length]) => {
                    self.links[index] = Some(link);
                    return Ok(());
                }
                None if free.is_none() => free = Some(index),
                _ => {}
            }
            index += 1;
        }
        match free {
            Some(index) => {
                self.links[index] = Some(link);
                Ok(())
            }
            None => Err(Error::refused(b"a run has at most 8 links")),
        }
    }

    fn answer(&mut self, outbox: &mut Outbox, kind: &[u8], request: u64) -> u16 {
        self.spend(1);
        let slot = outbox.send(Stamp::Count(self.machine.cycle), b"control", kind);
        outbox.integer(slot, b"request", request);
        slot
    }

    fn attach(&mut self, outbox: &mut Outbox, slot: u16) -> Result<(), Error> {
        let mut kind_buffer = [0u8; 32];
        let kind_length = outbox
            .messages
            .required_text(slot, b"device", &mut kind_buffer)?;
        let kind = &kind_buffer[..kind_length];
        let base = outbox.messages.required_integer(slot, b"at")?;
        if outbox.messages.integer_of(slot, b"live") == Some(1) {
            self.live_attached = true;
        }
        let target = match outbox.messages.integer_of(slot, b"target") {
            Some(target) if target & 0x8000 != 0 => Some((target & 0x83ff) as u16),
            Some(target) => Some((target & 0x7f) as u16),
            None => None,
        };
        let chip_select = match outbox.messages.integer_of(slot, b"chip-select") {
            Some(chip_select) => Some((chip_select & 3) as u8),
            None => None,
        };
        let device_count = self.machine.bus.device_count();
        let mut index = 0;
        while index < device_count {
            let device = self.machine.bus.device_mut(index);
            if device.base == base && device.model.kind() == kind {
                match &mut device.model {
                    DeviceModel::I2cController(controller) if target.is_some() => {
                        if let Some(target) = target {
                            controller.add_target(target);
                        }
                        return Ok(());
                    }
                    DeviceModel::SpiController(controller) if chip_select.is_some() => {
                        if let Some(chip_select) = chip_select {
                            controller.add_chip_select(chip_select);
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
            index += 1;
        }
        let mut count: u64 = 0;
        let mut high_interrupts: u32 = 0;
        index = 0;
        while index < device_count {
            let device = self.machine.bus.device(index);
            if device.model.kind() == kind {
                count += 1;
            }
            if device.interrupt >= 11 {
                high_interrupts += 1;
            }
            index += 1;
        }
        let interrupt = match outbox.messages.integer_of(slot, b"interrupt") {
            Some(interrupt) => interrupt as u32,
            None => 11 + high_interrupts,
        };
        let clock = self.machine.options.clock;
        let model = if kind == b"gpio" {
            let pins = match outbox.messages.integer_of(slot, b"pin-count") {
                Some(pins) => pins,
                None => 32,
            };
            DeviceModel::GpioBlock(GpioBlock::new(pins as u32))
        } else if kind == b"i2c" {
            let mut controller = I2cController::new(clock);
            if let Some(target) = target {
                controller.add_target(target);
            }
            DeviceModel::I2cController(controller)
        } else if kind == b"spi" {
            let mut controller = SpiController::new(clock);
            if let Some(chip_select) = chip_select {
                controller.add_chip_select(chip_select);
            }
            DeviceModel::SpiController(controller)
        } else if kind == b"block" {
            DeviceModel::VirtioBlock(VirtioBlock::new(
                clock,
                integer_or(outbox, slot, b"capacity", 0),
                integer_or(outbox, slot, b"read-only", 0) != 0,
                integer_or(outbox, slot, b"latency", 0),
                integer_or(outbox, slot, b"rate", u64::MAX),
            ))
        } else if kind == b"ethernet" {
            let mac = integer_or(outbox, slot, b"mac", 0);
            DeviceModel::VirtioNetwork(VirtioNetwork::new([
                (mac >> 40) as u8,
                (mac >> 32) as u8,
                (mac >> 24) as u8,
                (mac >> 16) as u8,
                (mac >> 8) as u8,
                mac as u8,
            ]))
        } else if kind == b"uart" {
            DeviceModel::Uart16550(Uart16550::new(self.machine.options.uart_register_spacing))
        } else if kind == b"usb" {
            if outbox.messages.text_is(slot, b"role", b"host") {
                return Err(Error::not_built(b"the `usb` host role"));
            }
            DeviceModel::UsbDeviceController(UsbDeviceController::new())
        } else {
            return Err(Error::not_built(
                Phrase::of(&[b"the `", kind, b"` device"]).bytes(),
            ));
        };
        let mut channel = Phrase::of(&[kind]);
        channel.decimal(count);
        self.machine
            .bus
            .attach(MappedDevice::new(base, channel.bytes(), interrupt, model))
    }

    fn begin_running(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        if !self.loaded {
            return Err(
                Error::refused(b"no firmware was loaded").with_help(b"name an ELF file to run")
            );
        }
        let _ = self.entry_given;
        if self.machine.options.sbi {
            let mut cmd = [0u8; 1024];
            let len = self.cmdline_len;
            cmd[..len].copy_from_slice(&self.cmdline[..len]);
            self.machine.prepare_sbi_boot(&cmd[..len], None)?;
        }
        self.live = match self.machine.options.timing {
            Timing::Auto => self.live_attached,
            Timing::Exact => false,
            Timing::Live => true,
        };
        self.spend(1);
        let timing: &[u8] = if self.live { b"live" } else { b"exact" };
        pipeline::start(outbox, b"*", timing);
        self.phase = MachinePhase::Starting;
        self.hello_next = 0;
        self.continue_start(outbox);
        Ok(())
    }

    fn continue_start(&mut self, outbox: &mut Outbox) -> bool {
        while self.hello_next < self.machine.bus.hello_count() {
            if self.budget == 0 {
                return false;
            }
            self.spend(1);
            self.machine.bus.hello(self.hello_next, outbox);
            self.hello_next += 1;
        }
        self.machine.bus.live = self.live && !self.input_ended;
        self.origin_time = outbox.now;
        self.origin_cycle = self.machine.cycle;
        self.phase = MachinePhase::Running;
        self.serve_requests(outbox);
        true
    }

    fn deliver_stamped(&mut self, outbox: &mut Outbox) -> Result<bool, Error> {
        loop {
            let early = match (self.early.first(), self.first_stamped()) {
                (Some(a), Some(b)) => a <= b,
                (Some(_), None) => true,
                (None, _) => false,
            };
            let due = match self.first_held() {
                Some(cycle) => cycle <= self.machine.cycle,
                None => false,
            };
            if !due {
                return Ok(true);
            }
            let needed = if early {
                INPUT_MESSAGES + 1
            } else {
                INPUT_MESSAGES
            };
            if self.budget < needed || (early && outbox.messages.free_count() == 0) {
                return Ok(false);
            }
            let slot = if early {
                self.spend(1);
                self.early.take(&mut outbox.messages)?
            } else {
                self.take_stamped()
            };
            let disposition = self.receive_to_machine(slot, outbox)?;
            if disposition != Disposition::Hold {
                outbox.messages.free(slot);
            }
        }
    }

    fn end(&mut self, outbox: &mut Outbox) -> bool {
        let reason = match self.machine.end {
            Some(reason) => reason,
            None => return true,
        };
        self.phase = MachinePhase::Ending;
        self.closing = true;
        if !self.machine.bus.drain(self.machine.cycle, outbox) {
            return false;
        }
        if self.budget < 2 && outbox.room() < 2 {
            return false;
        }
        self.spend(2);
        pipeline::end(
            outbox,
            b"*",
            self.machine.cycle,
            reason.name(),
            reason.code(),
            self.machine.instructions,
        );
        pipeline::bye(outbox, b"*", self.machine.cycle);
        self.closing = false;
        true
    }

    fn first_held(&self) -> Option<u64> {
        match (self.first_stamped(), self.early.first()) {
            (Some(a), Some(b)) => Some(smaller(a, b)),
            (Some(a), None) => Some(a),
            (None, b) => b,
        }
    }

    fn first_stamped(&self) -> Option<u64> {
        if self.stamped_count > 0 {
            Some(self.stamped_cycles[0])
        } else {
            None
        }
    }

    fn halt(&mut self, reason: &[u8], cause: DebugCause, outbox: &mut Outbox) {
        self.phase = MachinePhase::Halted;
        let stopped = self.machine.stopped_hart;
        self.machine.enter_debug(stopped, cause);
        let pc = self.machine.hart(stopped).pc;
        let slot = self.notice(outbox, b"halted");
        outbox.integer(slot, b"hart", stopped as u64);
        outbox.integer(slot, b"pc", pc);
        outbox.text(slot, b"reason", reason);
    }

    fn has_links(&self) -> bool {
        let mut index = 0;
        while index < LINKS {
            if self.links[index].is_some() {
                return true;
            }
            index += 1;
        }
        false
    }

    fn horizon(&self) -> Option<u64> {
        if self.live || self.input_ended {
            return None;
        }
        let mut lowest = None;
        let mut index = 0;
        while index < LINKS {
            if let Some(link) = self.links[index] {
                lowest = match lowest {
                    Some(low) if low <= link.horizon => Some(low),
                    _ => Some(link.horizon),
                };
            }
            index += 1;
        }
        lowest
    }

    fn insert_stamped(&mut self, cycle: u64, slot: u16) {
        let mut at = self.stamped_count;
        while at > 0 && self.stamped_cycles[at - 1] > cycle {
            self.stamped_cycles[at] = self.stamped_cycles[at - 1];
            self.stamped_slots[at] = self.stamped_slots[at - 1];
            at -= 1;
        }
        self.stamped_cycles[at] = cycle;
        self.stamped_slots[at] = slot;
        self.stamped_count += 1;
    }

    fn load_memory(&mut self, outbox: &Outbox, slot: u16) -> Result<(), Error> {
        let address = outbox.messages.required_integer(slot, b"address")?;
        let (start, length) = match outbox.messages.find(slot, b"bytes") {
            Some(Value::Bytes { start, length }) => (start, length),
            _ => return Err(Error::message(b"`memory` needs `bytes`")),
        };
        let mut piece = [0u8; 4096];
        let mut offset = 0;
        while offset < length as usize {
            let count = outbox
                .messages
                .payload(slot, start, length, offset, &mut piece);
            if count == 0 {
                break;
            }
            self.machine
                .load_memory(address.wrapping_add(offset as u64), &piece[..count])?;
            offset += count;
        }
        Ok(())
    }

    fn lowest_latency(&self) -> Option<u64> {
        let mut lowest = None;
        let mut index = 0;
        while index < LINKS {
            if let Some(link) = self.links[index] {
                lowest = match lowest {
                    Some(low) if low <= link.latency => Some(low),
                    _ => Some(link.latency),
                };
            }
            index += 1;
        }
        lowest
    }

    fn notice(&mut self, outbox: &mut Outbox, kind: &[u8]) -> u16 {
        self.spend(1);
        outbox.send(Stamp::Count(self.machine.cycle), b"control", kind)
    }

    fn read_memory(&mut self, outbox: &mut Outbox, request: u64, address: u64, length: u64) {
        if length > PAYLOAD as u64 {
            let mut text = Phrase::of(&[b"a read of more than "]);
            text.decimal(PAYLOAD as u64);
            text.add(b" bytes");
            self.refuse(outbox, request, text.bytes());
            return;
        }
        let answer = self.answer(outbox, b"memory", request);
        outbox.integer(answer, b"address", address);
        let offset = outbox
            .messages
            .reserve_bytes(answer, b"bytes", length as usize);
        let mut piece = [0u8; 256];
        let mut done: u64 = 0;
        while done < length {
            let count = smaller(length - done, piece.len() as u64) as usize;
            let mut index = 0;
            while index < count {
                let at = address.wrapping_add(done + index as u64);
                match self.machine.bus.read(at, 1) {
                    Some(byte) => piece[index] = byte as u8,
                    None => {
                        outbox.messages.begin(
                            answer,
                            Stamp::Count(self.machine.cycle),
                            b"control",
                            b"refused",
                        );
                        outbox.integer(answer, b"request", request);
                        let mut text = Phrase::of(&[b"there is nothing at "]);
                        text.hex(at);
                        outbox.text(answer, b"text", text.bytes());
                        return;
                    }
                }
                index += 1;
            }
            outbox
                .messages
                .put_bytes(answer, offset + done as usize, &piece[..count]);
            done += count as u64;
        }
    }

    fn read_registers(&mut self, outbox: &mut Outbox, request: u64, hart: usize) {
        let xlen = self.machine.options.isa.xlen;
        let answer = self.answer(outbox, b"registers", request);
        let target = self.machine.hart(hart);
        let count = if target.embedded { 16 } else { 32 };
        outbox.integer(answer, b"hart", hart as u64);
        outbox.integer(answer, b"pc", target.pc);
        outbox.text(answer, b"privilege", target.privilege.letter());
        let mut name = [0u8; 4];
        let mut index = 0;
        while index < count {
            let length = register_name(b'x', index, &mut name);
            outbox.integer(
                answer,
                &name[..length],
                xlen.unsigned(target.registers[index]),
            );
            index += 1;
        }
        if target.y {
            let mut text = Text::new();
            let mut raw = [0u8; crate::debug::capability::MAX_RAW_BYTES];
            let mut rpos = 0usize;
            index = 0;
            while index < 32 {
                let tag = target.tags & (1 << index) != 0;
                let capability = Y128 {
                    address: target.registers[index],
                    metadata: target.metadata[index],
                    tag,
                };
                text.clear();
                capability.describe(&mut text);
                let length = register_name(b'c', index, &mut name);
                outbox.text(answer, &name[..length], text.bytes());
                raw[rpos] = u8::from(tag);
                raw[rpos + 1..rpos + 9].copy_from_slice(&capability.address.to_le_bytes());
                raw[rpos + 9..rpos + 17].copy_from_slice(&capability.metadata.to_le_bytes());
                rpos += crate::debug::capability::RVY_ENTRY_BYTES;
                index += 1;
            }
            let mut pcc = target.y_registers.pcc;
            pcc.address = target.pc;
            text.clear();
            pcc.describe(&mut text);
            outbox.text(answer, b"pcc", text.bytes());
            raw[rpos] = u8::from(pcc.tag);
            raw[rpos + 1..rpos + 9].copy_from_slice(&pcc.address.to_le_bytes());
            raw[rpos + 9..rpos + 17].copy_from_slice(&pcc.metadata.to_le_bytes());
            rpos += crate::debug::capability::RVY_ENTRY_BYTES;
            let ddc = target.y_registers.ddc;
            if target.zyhybrid {
                text.clear();
                ddc.describe(&mut text);
                outbox.text(answer, b"ddc", text.bytes());
            }
            raw[rpos] = u8::from(ddc.tag);
            raw[rpos + 1..rpos + 9].copy_from_slice(&ddc.address.to_le_bytes());
            raw[rpos + 9..rpos + 17].copy_from_slice(&ddc.metadata.to_le_bytes());
            rpos += crate::debug::capability::RVY_ENTRY_BYTES;
            outbox.text(answer, b"cap-format", b"rvy");
            outbox.bytes(answer, b"cap-raw", &raw[..rpos]);
        } else if target.capabilities {
            let mut text = Text::new();
            let mut raw = [0u8; crate::debug::capability::MAX_RAW_BYTES];
            let mut rpos = 0usize;
            index = 0;
            while index < count {
                let tag = target.tags & (1 << index) != 0;
                let capability =
                    CheriotCap::from_parts(tag, target.metadata[index], target.registers[index]);
                text.clear();
                capability.describe(&mut text);
                let length = register_name(b'c', index, &mut name);
                outbox.text(answer, &name[..length], text.bytes());
                raw[rpos] = u8::from(capability.tag);
                raw[rpos + 1..rpos + 9].copy_from_slice(&capability.encode().to_le_bytes());
                rpos += crate::debug::capability::CHERIOT_ENTRY_BYTES;
                index += 1;
            }
            let mut pcc = target.capability_registers.pcc;
            pcc.address = target.pc as u32;
            let specials: [(&[u8], CheriotCap); 5] = [
                (b"pcc", pcc),
                (b"mtcc", target.capability_registers.mtcc),
                (b"mtdc", target.capability_registers.mtdc),
                (b"mepcc", target.capability_registers.mepcc),
                (b"mscratchc", target.capability_registers.mscratchc),
            ];
            let mut si = 0;
            while si < specials.len() {
                let (sname, scap) = specials[si];
                text.clear();
                scap.describe(&mut text);
                outbox.text(answer, sname, text.bytes());
                raw[rpos] = u8::from(scap.tag);
                raw[rpos + 1..rpos + 9].copy_from_slice(&scap.encode().to_le_bytes());
                rpos += crate::debug::capability::CHERIOT_ENTRY_BYTES;
                si += 1;
            }
            outbox.text(answer, b"cap-format", b"cheriot");
            outbox.bytes(answer, b"cap-raw", &raw[..rpos]);
        }
        if let Some(format) = target.float_format {
            index = 0;
            while index < 32 {
                let length = register_name(b'f', index, &mut name);
                outbox.integer(
                    answer,
                    &name[..length],
                    target.float_registers[index] & format.mask(),
                );
                index += 1;
            }
            outbox.integer(answer, b"fcsr", target.csrs.fcsr);
        }
    }

    fn receive_message(&mut self, slot: u16, outbox: &mut Outbox) -> Result<Disposition, Error> {
        let channel = outbox.messages.channel(slot);
        if !is_ours(channel.as_bytes()) {
            return Ok(Disposition::Pass);
        }
        let stamp = outbox.messages.stamp(slot);
        if !stamp.is_to_center() {
            if channel.is(b"*") {
                let kind = outbox.messages.kind(slot);
                if kind.is(b"begin") && self.phase == MachinePhase::RollCall {
                    self.begin_running(outbox)?;
                }
                if kind.is(b"bye") && self.phase == MachinePhase::Ending && !self.closing {
                    self.phase = MachinePhase::Finished;
                }
            }
            return Ok(Disposition::Take);
        }
        let device_input = !channel.is(b"*") && !channel.is(b"control");
        let early = self.phase == MachinePhase::RollCall || self.phase == MachinePhase::Starting;
        if stamp == Stamp::Next && device_input && early {
            self.early
                .hold(self.machine.cycle, &outbox.messages, slot)?;
            return Ok(Disposition::Take);
        }
        if let Stamp::At(cycle) = stamp {
            if early {
                self.early.hold(cycle, &outbox.messages, slot)?;
                return Ok(Disposition::Take);
            }
            let acting = self.phase == MachinePhase::Running || self.phase == MachinePhase::Halted;
            if cycle > self.machine.cycle || !acting {
                self.insert_stamped(cycle, slot);
                return Ok(Disposition::Hold);
            }
        }
        self.receive_to_machine(slot, outbox)
    }

    fn receive_to_machine(&mut self, slot: u16, outbox: &mut Outbox) -> Result<Disposition, Error> {
        let channel = outbox.messages.channel(slot);
        let kind = outbox.messages.kind(slot);
        if channel.is(b"*") {
            if kind.is(b"attach") {
                self.attach(outbox, slot)?;
            } else if kind.is(b"entry") {
                let address = outbox.messages.required_integer(slot, b"address")?;
                let mut index = 0;
                while index < self.machine.hart_count() {
                    self.machine.hart_mut(index).pc = address;
                    index += 1;
                }
                self.entry_given = true;
            } else if kind.is(b"error") {
                let mut text = [0u8; 512];
                let length = match outbox.messages.text_of(slot, b"text", &mut text) {
                    Some(length) => length,
                    None => 0,
                };
                return Err(Error::of(
                    ExitStatus::InputOutputFailed,
                    &[b"a stage failed: ", &text[..length]],
                ));
            } else if kind.is(b"memory") {
                self.load_memory(outbox, slot)?;
                self.loaded = true;
            } else if kind.is(b"horizon") {
                let mut name = [0u8; 32];
                let length = outbox.messages.required_text(slot, b"link", &mut name)?;
                let cycle = outbox.messages.required_integer(slot, b"cycle")?;
                let mut index = 0;
                while index < LINKS {
                    if let Some(link) = &mut self.links[index]
                        && link.name.is(&name[..length])
                        && cycle > link.horizon
                    {
                        link.horizon = cycle;
                    }
                    index += 1;
                }
            } else if kind.is(b"link") {
                self.add_link(outbox, slot)?;
            } else if kind.is(b"replay-horizon") {
                let cycle = outbox.messages.required_integer(slot, b"cycle")?;
                self.replay_horizon = match self.replay_horizon {
                    Some(horizon) if horizon > cycle => Some(horizon),
                    _ => Some(cycle),
                };
            } else if kind.is(b"stop") {
                if self.machine.end.is_none() {
                    self.machine.end = Some(EndReason::Stopped);
                }
                if self.phase == MachinePhase::Running || self.phase == MachinePhase::Halted {
                    self.end(outbox);
                }
            } else if kind.is(b"tohost") {
                self.machine.bus.tohost = Some(outbox.messages.required_integer(slot, b"address")?);
            }
            return Ok(Disposition::Take);
        }
        if channel.is(b"control") {
            self.requests[self.request_count] = slot;
            self.request_count += 1;
            self.serve_requests(outbox);
            return Ok(Disposition::Hold);
        }
        if self.machine.bus.receive(&outbox.messages, slot) {
            if self.machine.options.trace || self.machine.options.record {
                self.spend(1);
                let record = outbox.send(Stamp::Count(self.machine.cycle), b"trace", b"input");
                outbox.text(record, b"input-channel", channel.as_bytes());
                outbox.text(record, b"input-kind", kind.as_bytes());
                let count = outbox.messages.count(slot);
                let mut index = 0;
                while index < count {
                    outbox.messages.copy_field(slot, index, record);
                    index += 1;
                }
            }
            return Ok(Disposition::Take);
        }
        if is_ours(channel.as_bytes()) {
            return Ok(Disposition::Take);
        }
        Ok(Disposition::Pass)
    }

    fn refuse(&mut self, outbox: &mut Outbox, request: u64, text: &[u8]) {
        let slot = self.answer(outbox, b"refused", request);
        outbox.text(slot, b"text", text);
    }

    fn run_chunk(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        if self.machine.mid_cycle() {
            if outbox.room() == 0 {
                return Ok(Progress::Blocked);
            }
            self.machine.run(0, outbox);
            self.budget = outbox.room();
            return Ok(Progress::Running);
        }
        if !self.deliver_stamped(outbox)? || !self.serve_requests(outbox) {
            return Ok(Progress::Blocked);
        }
        if self.phase != MachinePhase::Running || self.closing {
            return Ok(Progress::Running);
        }
        let quantum = self.machine.options.quantum;
        let cycle = self.machine.cycle;
        let mut cycles = if self.steps_remaining > 0 {
            smaller(quantum, self.steps_remaining)
        } else if self.machine.all_waiting() && self.horizon().is_none() {
            let idle = self.machine.options.clock / 100;
            if idle > quantum { idle } else { quantum }
        } else {
            quantum
        };
        if let Some(next) = self.first_held() {
            let gap = next.saturating_sub(cycle);
            cycles = smaller(cycles, if gap < 1 { 1 } else { gap });
        }
        if !self.input_ended
            && let Some(horizon) = self.replay_horizon
        {
            if cycle >= horizon {
                return Ok(Progress::Waiting);
            }
            cycles = smaller(cycles, horizon - cycle);
        }
        if let Some(horizon) = self.horizon() {
            let latency = match self.lowest_latency() {
                Some(latency) => latency,
                None => quantum,
            };
            let mut grid = smaller(quantum, latency / 2);
            if grid < 1 {
                grid = 1;
            }
            let next_grid = (cycle / grid + 1) * grid;
            cycles = smaller(cycles, next_grid - cycle);
            if cycle + cycles > horizon {
                return Ok(Progress::Waiting);
            }
        }
        if self.live {
            let ahead = (cycle + cycles).saturating_sub(self.origin_cycle);
            let clock = if self.machine.options.clock < 1 {
                1
            } else {
                self.machine.options.clock
            };
            let nanoseconds = (ahead as u128) * 1_000_000_000 / (clock as u128);
            let delay = if nanoseconds > u64::MAX as u128 {
                u64::MAX
            } else {
                nanoseconds as u64
            };
            let due = self.origin_time.saturating_add(delay);
            if due > outbox.now {
                return Ok(Progress::WaitUntil(due));
            }
        }
        if outbox.room() == 0 {
            return Ok(Progress::Blocked);
        }
        self.machine.run(cycles, outbox);
        self.budget = outbox.room();
        let ran = self.machine.cycle - cycle;
        if self.has_links() && self.machine.end.is_none() {
            self.spend(1);
            outbox.send(Stamp::Count(self.machine.cycle), b"*", b"progress");
        }
        self.deliver_stamped(outbox)?;
        if self.steps_remaining > 0 {
            self.steps_remaining = self.steps_remaining.saturating_sub(ran);
            if self.steps_remaining == 0 && self.machine.end.is_none() {
                self.halt(b"step", DebugCause::Step, outbox);
            }
        }
        if self.machine.breakpoint_hit {
            self.machine.breakpoint_hit = false;
            self.steps_remaining = 0;
            self.halt(b"breakpoint", DebugCause::Ebreak, outbox);
        }
        if let Some((hart, cause)) = self.machine.debug_entry {
            self.machine.debug_entry = None;
            self.machine.stopped_hart = hart;
            if self.phase != MachinePhase::Halted {
                self.steps_remaining = 0;
                self.halt(cause.reason(), cause, outbox);
            }
        }
        self.serve_requests(outbox);
        if self.machine.waiting_for_answer {
            self.machine.waiting_for_answer = false;
            if self.input_ended {
                self.machine.bus.give_up();
                return Ok(Progress::Running);
            }
            return Ok(Progress::Waiting);
        }
        if self.machine.end.is_some() {
            if !self.end(outbox) {
                return Ok(Progress::Blocked);
            }
            if self.input_ended {
                return Ok(Progress::Finished(self.status()));
            }
            return Ok(Progress::Waiting);
        }
        if ran == 0 {
            return Ok(Progress::Blocked);
        }
        Ok(Progress::Running)
    }

    fn serve_requests(&mut self, outbox: &mut Outbox) -> bool {
        while self.steps_remaining == 0
            && (self.phase == MachinePhase::Running || self.phase == MachinePhase::Halted)
            && self.request_count > 0
        {
            if self.budget < REQUEST_MESSAGES {
                return false;
            }
            let slot = self.take_request();
            self.act(slot, outbox);
            outbox.messages.free(slot);
        }
        true
    }

    fn spend(&mut self, count: usize) {
        self.budget = self.budget.saturating_sub(count);
    }

    fn status(&self) -> ExitStatus {
        match self.machine.end {
            Some(reason) => reason.status(),
            None => ExitStatus::Success,
        }
    }

    fn take_request(&mut self) -> u16 {
        let slot = self.requests[0];
        let mut at = 1;
        while at < self.request_count {
            self.requests[at - 1] = self.requests[at];
            at += 1;
        }
        self.request_count -= 1;
        slot
    }

    fn take_stamped(&mut self) -> u16 {
        let slot = self.stamped_slots[0];
        let mut at = 1;
        while at < self.stamped_count {
            self.stamped_cycles[at - 1] = self.stamped_cycles[at];
            self.stamped_slots[at - 1] = self.stamped_slots[at];
            at += 1;
        }
        self.stamped_count -= 1;
        slot
    }

    fn write_memory(&mut self, outbox: &mut Outbox, request: u64, slot: u16, address: u64) {
        let (start, length) = match outbox.messages.find(slot, b"bytes") {
            Some(Value::Bytes { start, length }) => (start, length),
            _ => (0, 0),
        };
        let mut piece = [0u8; 256];
        let mut offset = 0;
        while offset < length as usize {
            let count = outbox
                .messages
                .payload(slot, start, length, offset, &mut piece);
            if count == 0 {
                break;
            }
            let mut index = 0;
            while index < count {
                let at = address.wrapping_add((offset + index) as u64);
                if !self.machine.bus.write(at, 1, piece[index] as u64) {
                    let mut text = Phrase::of(&[b"there is nothing at "]);
                    text.hex(at);
                    self.refuse(outbox, request, text.bytes());
                    return;
                }
                index += 1;
            }
            offset += count;
        }
        self.answer(outbox, b"done", request);
    }

    fn write_register(
        &mut self,
        outbox: &mut Outbox,
        request: u64,
        hart: usize,
        name: Name,
        value: u64,
    ) {
        let xlen = self.machine.options.isa.xlen;
        let name = name.as_bytes();
        let count = if self.machine.hart(hart).embedded {
            16
        } else {
            32
        };
        if let (Some(index), Some(format)) = (
            register_number(name, b'f'),
            self.machine.hart(hart).float_format,
        ) && index < 32
        {
            self.machine.hart_mut(hart).float_registers[index] = value & format.mask();
            self.answer(outbox, b"done", request);
            return;
        }
        if name == b"pc" {
            let value = xlen.unsigned(value);
            let target = self.machine.hart_mut(hart);
            target.pc = value;
            if target.csrs.debug_mode
                && let Some(debug) = &mut target.csrs.debug
            {
                debug.pc = value;
            }
            self.answer(outbox, b"done", request);
            return;
        }
        if let Some(index) = register_number(name, b'x')
            && index < count
        {
            if index != 0 {
                let target = self.machine.hart_mut(hart);
                target.registers[index] = xlen.normalize(value);
                target.metadata[index] = 0;
                target.tags &= !(1 << index);
            }
            self.answer(outbox, b"done", request);
            return;
        }
        let text = Phrase::of(&[b"there is no register `", name, b"`"]);
        self.refuse(outbox, request, text.bytes());
    }
}

fn copy_bounded(src: &[u8], dst: &mut [u8]) -> usize {
    let len = if src.len() < dst.len() {
        src.len()
    } else {
        dst.len()
    };
    let mut i = 0;
    while i < len {
        dst[i] = src[i];
        i += 1;
    }
    len
}

fn integer_or(outbox: &Outbox, slot: u16, name: &[u8], default: u64) -> u64 {
    match outbox.messages.integer_of(slot, name) {
        Some(value) => value,
        None => default,
    }
}

fn is_ours(channel: &[u8]) -> bool {
    let mut index = 0;
    while index < channel.len() && channel[index] != b'/' {
        if channel[index] == b'.' {
            return false;
        }
        index += 1;
    }
    true
}

fn needs_value(long: &[u8]) -> Error {
    Error::of(ExitStatus::Refused, &[b"`--", long, b"` needs a value"])
}

fn register_name(prefix: u8, index: usize, out: &mut [u8; 4]) -> usize {
    out[0] = prefix;
    if index < 10 {
        out[1] = b'0' + index as u8;
        return 2;
    }
    out[1] = b'0' + (index / 10) as u8;
    out[2] = b'0' + (index % 10) as u8;
    3
}

fn register_number(name: &[u8], prefix: u8) -> Option<usize> {
    if name.len() < 2 || name.len() > 4 || name[0] != prefix {
        return None;
    }
    let mut value = 0;
    let mut index = 1;
    while index < name.len() {
        let digit = name[index];
        if digit < b'0' || digit > b'9' {
            return None;
        }
        value = value * 10 + (digit - b'0') as usize;
        index += 1;
    }
    Some(value)
}

fn required_value(command_line: &CommandLine, long: &[u8]) -> Result<u64, Error> {
    match command_line.integer(long)? {
        Some(value) => Ok(value),
        None => Err(needs_value(long)),
    }
}

fn smaller(a: u64, b: u64) -> u64 {
    if a < b { a } else { b }
}

fn text_value<'a>(command_line: &'a CommandLine, long: &[u8]) -> Result<&'a [u8], Error> {
    match command_line.value(long) {
        Some(value) => Ok(value),
        None => Err(needs_value(long)),
    }
}
