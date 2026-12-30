// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod addresses;
pub mod arithmetic;
pub mod bus;
pub mod capability_kind;
pub mod core_timing;
pub mod csr;
pub mod decode_cache;
pub mod end_reason;
pub mod fdt;
pub mod float;
pub mod float_arithmetic;
pub mod hart;
pub mod machine_options;
pub mod memory;
pub mod processor;
pub mod protection;
pub mod sbi;
pub mod status;
pub mod timing;
pub mod translation;
pub mod trap;
pub mod triggers;
pub mod vector;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number;

use crate::debug::elf::ElfFile;
use crate::devices::platform;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::isa::Extension;
use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::isa::decode::InstructionDecoder;
use crate::isa::instructions::Operation;
use crate::machine::addresses as address;
use crate::machine::bus::Bus;
pub use crate::machine::capability_kind::CapabilityKind;
use crate::machine::core_timing::CoreTiming;
use crate::machine::csr::ENVIRONMENT_STCE;
use crate::machine::csr::FetchWindow;
use crate::machine::decode_cache::DecodeCache;
pub use crate::machine::end_reason::EndReason;
use crate::machine::fdt::FdtBlob;
use crate::machine::fdt::FdtConfig;
use crate::machine::hart::Hart;
use crate::machine::hart::RetireRecord;
pub use crate::machine::machine_options::MachineOptions;
use crate::machine::processor::AccessKind;
use crate::machine::processor::Processor;
use crate::machine::processor::RESERVATION_SHIFT;
use crate::machine::protection::GuardRegion;
pub use crate::machine::timing::Timing;
use crate::machine::trap::CapabilityException;
use crate::machine::trap::DebugCause;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;
use crate::machine::trap::TrapCause;
use crate::machine::triggers::TriggerPayload;
use crate::protocol::message::Stamp;
use crate::protocol::sizes;
use crate::transport::Outbox;

pub const BREAKPOINTS: usize = 64;
pub const HARTS: usize = 64;

const HART_MESSAGES: usize = 3;

pub struct Machine {
    pub breakpoint_hit: bool,
    breakpoints: [u64; BREAKPOINTS],
    breakpoint_count: usize,
    pub bus: Bus,
    current: usize,
    pub cycle: u64,
    pub debug_entry: Option<(usize, DebugCause)>,
    decode_cache: DecodeCache,
    pub dtb_addr: Option<u64>,
    pub end: Option<EndReason>,
    decoder: InstructionDecoder,
    harts: [Hart; HARTS],
    hart_count: usize,
    pub initrd_range: Option<(u64, u64)>,
    pub instructions: u64,
    pub kernel_end: u64,
    pub last_fault: Option<(Trap, u64, u32, usize)>,
    last_word: u32,
    pub options: MachineOptions,
    pub pending_fault: Option<(Trap, u64, u32, usize)>,
    record: RetireRecord,
    resume_hart: usize,
    resume_waiting: Option<u64>,
    run_until: u64,
    skip: [u64; HARTS],
    skip_count: usize,
    pub stopped_hart: usize,
    pub waiting_for_answer: bool,
}

impl Machine {
    pub const BLANK: Machine = Machine {
        breakpoint_hit: false,
        breakpoints: [0; BREAKPOINTS],
        breakpoint_count: 0,
        bus: Bus::BLANK,
        current: 0,
        cycle: 0,
        debug_entry: None,
        decode_cache: DecodeCache::BLANK,
        dtb_addr: None,
        end: None,
        decoder: InstructionDecoder::BLANK,
        harts: [Hart::BLANK; HARTS],
        hart_count: 0,
        initrd_range: None,
        instructions: 0,
        kernel_end: 0,
        last_fault: None,
        last_word: 0,
        options: MachineOptions::BLANK,
        pending_fault: None,
        record: RetireRecord::BLANK,
        resume_hart: 0,
        resume_waiting: None,
        run_until: 0,
        skip: [0; HARTS],
        skip_count: 0,
        stopped_hart: 0,
        waiting_for_answer: false,
    };

    pub fn add_breakpoint(&mut self, address: u64) -> bool {
        let mut position = 0;
        while position < self.breakpoint_count && self.breakpoints[position] < address {
            position += 1;
        }
        if position < self.breakpoint_count && self.breakpoints[position] == address {
            return true;
        }
        if self.breakpoint_count == BREAKPOINTS {
            return false;
        }
        let mut index = self.breakpoint_count;
        while index > position {
            self.breakpoints[index] = self.breakpoints[index - 1];
            index -= 1;
        }
        self.breakpoints[position] = address;
        self.breakpoint_count += 1;
        true
    }

    pub fn add_guard(&mut self, guard: GuardRegion) -> Result<(), Error> {
        self.invalidate_decode_cache();
        self.bus.add_guard(guard)
    }

    pub fn all_waiting(&self) -> bool {
        if self.hart_count == 0 || self.end.is_some() {
            return false;
        }
        let mut index = 0;
        let mut any_running = false;
        while index < self.hart_count {
            let hart = &self.harts[index];
            index += 1;
            if hart.stopped {
                continue;
            }
            any_running = true;
            if hart.waiting_until.is_none() {
                return false;
            }
        }
        any_running
    }

    pub fn build(&mut self, options: &MachineOptions) -> Result<(), Error> {
        self.release();
        let mut timebase = options.timebase;
        if timebase < 1 {
            timebase = 1;
        }
        let mut cycles_per_tick = options.clock / timebase;
        if cycles_per_tick < 1 {
            cycles_per_tick = 1;
        }
        let granule = if options.isa.has(Extension::Y) {
            Some(cap_common_riscv::capability::y::GRANULE_BYTES)
        } else if options.isa.has(Extension::Xcheriot) {
            Some(cap_common_riscv::capability::cheriot::GRANULE_BYTES)
        } else {
            None
        };
        platform::build_board(
            &mut self.bus,
            options.board,
            options.isa.xlen,
            options.memory,
            granule,
            options.harts,
            cycles_per_tick,
            options.uart_register_spacing,
        )?;
        self.bus.watching_stores = options.harts > 1;
        let mut guard_index = 0;
        while guard_index < options.guard_count {
            self.bus.add_guard(options.guards[guard_index])?;
            guard_index += 1;
        }
        self.decoder.init(&options.isa, b".")?;
        self.breakpoint_hit = false;
        self.breakpoint_count = 0;
        self.current = 0;
        self.cycle = 0;
        self.debug_entry = None;
        self.decode_cache.clear();
        self.bus.memory.clear_exec_pages();
        self.dtb_addr = None;
        self.end = None;
        self.initrd_range = None;
        self.instructions = 0;
        let ram_base = options.board.ram_base();
        self.kernel_end = ram_base;
        self.last_fault = None;
        self.last_word = 0;
        self.options = *options;
        self.pending_fault = None;
        self.record = RetireRecord::BLANK;
        self.resume_hart = 0;
        self.resume_waiting = None;
        self.run_until = 0;
        self.skip_count = 0;
        self.stopped_hart = 0;
        self.waiting_for_answer = false;
        let mut count = options.harts;
        if count > HARTS {
            count = HARTS;
        }
        self.hart_count = count;
        let mut index = 0;
        while index < count {
            self.harts[index] = Hart::new(index as u64, &options.isa, ram_base);
            self.harts[index].set_vlen(options.vlen);
            if let Some(triggers) = self.harts[index].csrs.triggers.as_mut() {
                triggers.uses_tcontrol = options.tcontrol;
            }
            index += 1;
        }
        Ok(())
    }

    pub fn enter_debug(&mut self, stopped: usize, cause: DebugCause) {
        let mut index = 0;
        while index < self.hart_count {
            let hart = &mut self.harts[index];
            let pc = hart.pc;
            let privilege = hart.privilege;
            if let Some(debug) = hart.csrs.debug.as_mut() {
                debug.cause = if index == stopped {
                    cause.code()
                } else {
                    DebugCause::Group.code()
                };
                debug.pc = pc;
                debug.privilege = privilege;
                hart.csrs.debug_mode = true;
                if let Some(triggers) = hart.csrs.triggers.as_mut() {
                    triggers.debug_mode = true;
                }
            }
            index += 1;
        }
    }

    pub fn hart(&self, index: usize) -> &Hart {
        &self.harts[index]
    }

    pub fn hart_count(&self) -> usize {
        self.hart_count
    }

    pub fn hart_mut(&mut self, index: usize) -> &mut Hart {
        &mut self.harts[index]
    }

    pub fn is_linux_image_header(header: &[u8]) -> bool {
        header.len() >= 64
            && (&header[0x30..0x38] == b"RISCV\0\0\0"
                || &header[0x38..0x3c] == b"RSC\x05"
                || &header[0x30..0x35] == b"RISC\x05")
    }

    pub fn leave_debug(&mut self) {
        let mut index = 0;
        while index < self.hart_count {
            let hart = &mut self.harts[index];
            if hart.csrs.debug_mode {
                let saved = match hart.csrs.debug.as_ref() {
                    Some(debug) => Some((debug.pc, debug.privilege)),
                    None => None,
                };
                if let Some((pc, privilege)) = saved {
                    hart.pc = pc;
                    hart.privilege = privilege;
                    if privilege != Privilege::Machine {
                        hart.csrs.mstatus &= !status::MPRV;
                    }
                    hart.csrs.debug_mode = false;
                    if let Some(triggers) = hart.csrs.triggers.as_mut() {
                        triggers.debug_mode = false;
                    }
                }
            }
            index += 1;
        }
    }

    pub fn load_dtb_file(&mut self, system: &mut System, path: &[u8]) -> Result<u64, Error> {
        let mut after = self.kernel_end;
        if let Some((_, initrd_end)) = self.initrd_range
            && initrd_end > after
        {
            after = initrd_end;
        }
        let ram_base = self.options.board.ram_base();
        let addr = Machine::align_up(
            if after > ram_base {
                after
            } else {
                ram_base + sizes::PAGE_SIZE
            },
            sizes::PAGE_SIZE,
        );
        let _ = self.load_raw_file_at(system, path, addr)?;
        self.dtb_addr = Some(addr);
        Ok(addr)
    }

    pub fn load_elf(&mut self, elf: &ElfFile) -> Result<(), Error> {
        if elf.class != self.options.isa.xlen {
            let mut text = Phrase::of(&[b"the ELF file is "]);
            text.decimal(elf.class.bits() as u64);
            text.add(b"-bit, and this machine is ");
            text.decimal(self.options.isa.xlen.bits() as u64);
            text.add(b"-bit");
            return Err(Error::refused(text.bytes()).with_code(codes::FIRMWARE_FIT));
        }
        let mut piece = [0u8; 4096];
        let mut highest = self.kernel_end;
        let mut index = 0;
        while index < elf.segment_count() {
            let vaddr = elf.segment_address(index);
            let paddr = elf.segment_physical(index);
            let size = elf.segment_file_size(index);
            let mem_size = elf.segment_memory_size(index);
            let check = if size > 0 { size } else { 1 };
            let at = if paddr != 0 && self.bus.memory.contains(paddr, check) {
                paddr
            } else {
                vaddr
            };
            if size > 0 {
                if !self.bus.memory.contains(at, size) {
                    return Err(Machine::outside_ram(size, at));
                }
                let mut offset = 0u64;
                while offset < size {
                    let count = elf.segment_bytes(index, offset, &mut piece);
                    if count == 0 {
                        break;
                    }
                    self.load_memory(at + offset, &piece[..count])?;
                    offset += count as u64;
                }
            }
            if mem_size > size
                && self
                    .bus
                    .memory
                    .contains(at.saturating_add(size), mem_size - size)
            {
                self.bus.memory.zero(at + size, mem_size - size);
            }
            let span = if mem_size > size { mem_size } else { size };
            if span > 0 && self.bus.memory.contains(at, 1) {
                let seg_end = at.saturating_add(span);
                if seg_end > highest {
                    highest = seg_end;
                }
            }
            index += 1;
        }
        self.kernel_end = highest;
        let entry = self.map_elf_address(elf, elf.entry);
        self.set_entry(entry);
        if let Some(tohost) = elf.symbol(b"tohost") {
            self.bus.tohost = Some(self.map_elf_address(elf, tohost));
        }
        Ok(())
    }

    pub fn load_initrd_file(
        &mut self,
        system: &mut System,
        path: &[u8],
    ) -> Result<(u64, u64), Error> {
        let ram_base = self.options.board.ram_base();
        let start = Machine::align_up(
            if self.kernel_end > ram_base {
                self.kernel_end
            } else {
                ram_base + sizes::PAGE_SIZE
            },
            sizes::PAGE_SIZE,
        );
        let length = self.load_raw_file_at(system, path, start)?;
        let end = start.saturating_add(length);
        self.initrd_range = Some((start, end));
        Ok((start, end))
    }

    pub fn load_linux_image(&mut self, bytes: &[u8]) -> Result<u64, Error> {
        if !Machine::is_linux_image_header(bytes) {
            return Err(
                Error::input(b"not a RISC-V Linux Image file").with_code(codes::MALFORMED_OBJECT)
            );
        }
        let (text_offset, image_size) = Machine::linux_image_layout(bytes, self.options.isa.xlen);
        let load_addr = self.options.board.ram_base().saturating_add(text_offset);
        self.load_memory(load_addr, bytes)?;
        let span = if image_size > bytes.len() as u64 {
            image_size
        } else {
            bytes.len() as u64
        };
        let end = load_addr.saturating_add(span);
        if end > self.kernel_end {
            self.kernel_end = end;
        }
        self.set_entry(load_addr);
        Ok(load_addr)
    }

    pub fn load_linux_image_file(
        &mut self,
        system: &mut System,
        path: &[u8],
    ) -> Result<u64, Error> {
        let file = Machine::open_input(system, path)?;
        let mut header = [0u8; 64];
        let mut got = 0usize;
        while got < 64 {
            match system.read(file, &mut header[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(code) => {
                    system.close(file);
                    return Err(Machine::read_error(path, code));
                }
            }
        }
        if got < 64 || !Machine::is_linux_image_header(&header) {
            system.close(file);
            return Err(Error::input(
                Phrase::of(&[b"`", path, b"` is not a RISC-V Linux Image"]).bytes(),
            )
            .with_code(codes::MALFORMED_OBJECT));
        }
        let (text_offset, image_size) = Machine::linux_image_layout(&header, self.options.isa.xlen);
        let load_addr = self.options.board.ram_base().saturating_add(text_offset);
        if let Err(err) = self.load_memory(load_addr, &header) {
            system.close(file);
            return Err(err);
        }
        let mut written = 64u64;
        let mut buf = [0u8; 4096];
        loop {
            match system.read(file, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(err) = self.load_memory(load_addr + written, &buf[..n]) {
                        system.close(file);
                        return Err(err);
                    }
                    written += n as u64;
                }
                Err(code) => {
                    system.close(file);
                    return Err(Machine::read_error(path, code));
                }
            }
        }
        system.close(file);
        let span = if image_size > written {
            image_size
        } else {
            written
        };
        let end = load_addr.saturating_add(span);
        if end > self.kernel_end {
            self.kernel_end = end;
        }
        self.set_entry(load_addr);
        Ok(load_addr)
    }

    pub fn load_memory(&mut self, address: u64, bytes: &[u8]) -> Result<(), Error> {
        if !self.bus.memory.contains(address, bytes.len() as u64) {
            return Err(Machine::outside_ram(bytes.len() as u64, address));
        }
        self.bus.memory.write_bytes(address, bytes);
        Ok(())
    }

    pub fn mid_cycle(&self) -> bool {
        self.resume_hart != 0
    }

    pub fn prepare_sbi_boot(
        &mut self,
        cmdline: &[u8],
        custom_dtb: Option<&[u8]>,
    ) -> Result<u64, Error> {
        let dtb_addr = if let Some(bytes) = custom_dtb {
            self.place_dtb(bytes)?
        } else if let Some(addr) = self.dtb_addr {
            addr
        } else {
            let mut blob = FdtBlob::EMPTY;
            let config = FdtConfig {
                isa: self.options.isa,
                harts: self.hart_count,
                memory_base: self.bus.memory.base,
                memory_size: self.bus.memory.size,
                timebase: self.options.timebase,
                uart_register_spacing: self.options.uart_register_spacing,
                cmdline: if cmdline.is_empty() {
                    sbi::DEFAULT_CMDLINE
                } else {
                    cmdline
                },
                initrd: self.initrd_range,
            };
            fdt::generate(&config, &self.bus, &mut blob)?;
            self.place_dtb(blob.bytes())?
        };
        sbi::boot_setup(
            &mut self.harts,
            self.hart_count,
            &mut self.bus,
            self.options.isa.xlen,
            dtb_addr,
        );
        Ok(dtb_addr)
    }

    pub fn release(&mut self) {
        self.bus.release();
        self.decoder.clear();
    }

    pub fn remove_breakpoint(&mut self, address: u64) {
        let mut position = 0;
        while position < self.breakpoint_count {
            if self.breakpoints[position] == address {
                let mut index = position;
                while index + 1 < self.breakpoint_count {
                    self.breakpoints[index] = self.breakpoints[index + 1];
                    index += 1;
                }
                self.breakpoint_count -= 1;
                return;
            }
            position += 1;
        }
    }

    pub fn run(&mut self, cycles: u64, outbox: &mut Outbox) {
        let until = self.cycle.saturating_add(cycles);
        if self.resume_hart == 0 {
            self.run_until = until;
        }
        loop {
            if self.resume_hart == 0 && self.can_run_fast() {
                self.run_fast(until, outbox);
            }
            if self.resume_hart == 0
                && (self.end.is_some()
                    || self.breakpoint_hit
                    || self.debug_entry.is_some()
                    || self.waiting_for_answer
                    || self.cycle >= until)
            {
                break;
            }
            if outbox.room() < HART_MESSAGES {
                break;
            }
            self.step(outbox);
            if self.resume_hart != 0 {
                break;
            }
        }
        self.bus.drain(self.cycle, outbox);
    }

    pub fn set_entry(&mut self, entry: u64) {
        let mut hart = 0;
        while hart < self.hart_count {
            self.harts[hart].pc = entry;
            if self.harts[hart].capabilities {
                self.harts[hart].capability_registers.pcc = self.harts[hart]
                    .capability_registers
                    .pcc
                    .set_address(entry as u32)
                    .capability;
            }
            if self.harts[hart].y {
                self.harts[hart].y_registers.pcc.address = entry;
                self.harts[hart].y_registers.fetch_window = None;
            }
            hart += 1;
        }
    }

    pub fn skip_breakpoints_here(&mut self) {
        let mut index = 0;
        while index < self.hart_count {
            self.skip[index] = self.harts[index].pc;
            index += 1;
        }
        self.skip_count = self.hart_count;
    }

    pub fn step(&mut self, outbox: &mut Outbox) {
        if self.resume_hart == 0 {
            if !self.begin_cycle() {
                return;
            }
            self.resume_waiting = Some(u64::MAX);
        }
        while self.resume_hart < self.hart_count {
            let index = self.resume_hart;
            if index > 0 && outbox.room() < HART_MESSAGES {
                return;
            }
            self.current = index;
            let before = (
                self.instructions,
                self.harts[index].pc,
                self.harts[index].privilege,
            );
            let waiting = self.step_hart(outbox);
            let outputs = self.harts[index].trigger_outputs;
            self.harts[index].trigger_outputs = 0;
            let mut output = 0;
            while output < 64 {
                if outputs & (1u64 << output) != 0 {
                    let slot = outbox.send(Stamp::Count(self.cycle), b"trigger", b"output");
                    outbox.integer(slot, b"hart", index as u64);
                    outbox.integer(slot, b"output", output as u64);
                }
                output += 1;
            }
            let hart = &self.harts[index];
            let progressed = before != (self.instructions, hart.pc, hart.privilege);
            let stepping = match hart.csrs.debug.as_ref() {
                Some(debug) => debug.step,
                None => false,
            };
            if progressed && self.debug_entry.is_none() && stepping {
                self.debug_entry = Some((index, DebugCause::Step));
            }
            self.resume_waiting = match (self.resume_waiting, waiting) {
                (Some(a), Some(b)) => Some(if a < b { a } else { b }),
                _ => None,
            };
            self.clear_reservations();
            if let Some(code) = self.bus.end_code.take() {
                self.end = Some(EndReason::Firmware(code));
            }
            let steps_done = match self.options.steps {
                Some(steps) => self.instructions >= steps,
                None => false,
            };
            let cycles_done = match self.options.cycles {
                Some(cycles) => self.cycle >= cycles,
                None => false,
            };
            if (steps_done || cycles_done) && self.end.is_none() {
                self.end = Some(EndReason::Limit);
            }
            self.resume_hart = index + 1;
            if self.end.is_some() {
                self.resume_hart = 0;
                return;
            }
        }
        self.resume_hart = 0;
        if let Some(until) = self.resume_waiting {
            self.skip_waiting(until);
        }
    }

    fn align_up(value: u64, align: u64) -> u64 {
        value.div_ceil(align) * align
    }

    fn begin_cycle(&mut self) -> bool {
        if self.breakpoint_count > 0 {
            let mut index = 0;
            let mut stopped = None;
            while index < self.hart_count {
                let pc = self.harts[index].pc;
                if !self.is_skipped(pc) && self.is_breakpoint(pc) {
                    stopped = Some(index);
                    break;
                }
                index += 1;
            }
            self.skip_count = 0;
            if let Some(stopped) = stopped {
                self.stopped_hart = stopped;
                self.breakpoint_hit = true;
                return false;
            }
        }
        self.bus.cycle = self.cycle;
        let mut index = 0;
        while index < self.hart_count {
            self.harts[index].csrs.cycle = self.cycle;
            index += 1;
        }
        let due = match self.bus.next_event {
            Some(event) => event <= self.cycle,
            None => false,
        };
        if self.bus.touched || due {
            self.bus.tick(self.cycle);
            self.bus.touched = false;
            let (cycles_per_tick, time_offset) = self.bus.clock();
            index = 0;
            while index < self.hart_count {
                let pending = self.bus.hardware_interrupts(index);
                let csrs = &mut self.harts[index].csrs;
                csrs.hardware_interrupts = pending;
                csrs.cycles_per_tick = cycles_per_tick;
                csrs.time_offset = time_offset;
                index += 1;
            }
            if let Some(code) = self.bus.end_code.take() {
                self.end = Some(EndReason::Firmware(code));
                return false;
            }
            let overdue = match self.bus.deadline {
                Some(deadline) => deadline <= self.cycle,
                None => false,
            };
            if !self.bus.live && overdue {
                self.waiting_for_answer = true;
                return false;
            }
        }
        self.cycle += 1;
        true
    }

    fn can_run_fast(&self) -> bool {
        let hart = &self.harts[0];
        self.hart_count == 1
            && !hart.stopped
            && self.breakpoint_count == 0
            && self.debug_entry.is_none()
            && !self.breakpoint_hit
            && !self.waiting_for_answer
            && !self.options.trace
            && self.options.core == CoreTiming::Plain
            && hart.csrs.triggers.is_none()
            && hart.csrs.debug.is_none()
    }

    fn clear_reservations(&mut self) {
        if self.bus.store_count == 0 && !self.bus.stores_overflowed {
            return;
        }
        let mut index = 0;
        while index < self.hart_count {
            if index != self.current
                && let Some(granule) = self.harts[index].reservation
            {
                let mut hit = self.bus.stores_overflowed;
                let mut store = 0;
                while !hit && store < self.bus.store_count {
                    let (first, last) = self.bus.stores[store];
                    hit = granule >= first >> RESERVATION_SHIFT
                        && granule <= last >> RESERVATION_SHIFT;
                    store += 1;
                }
                if hit {
                    self.harts[index].reservation = None;
                }
            }
            index += 1;
        }
        self.bus.store_count = 0;
        self.bus.stores_overflowed = false;
    }

    fn counted(record: &RetireRecord) -> bool {
        let mut index = 0;
        while index < record.csr_writes.count() {
            let csr = record.csr_writes.entry(index).0;
            if csr == address::MINSTRET || csr == address::MINSTRETH {
                return false;
            }
            index += 1;
        }
        true
    }

    fn decode_cache_key(&self, pc: u64) -> Option<(u64, u8, u64, u64)> {
        let hart = &self.harts[0];
        let mut tag_bits = hart.privilege.bits() as u8;
        if hart.y {
            let window = hart.y_registers.fetch_window?;
            let pcc = hart.y_registers.pcc;
            let mut top = window.top;
            if top > 1u128 << 64 {
                top = 1u128 << 64;
            }
            if !pcc.tag
                || window.metadata != pcc.metadata
                || pcc.address < window.base
                || (pcc.address as u128) >= window.top
                || pc < window.base
                || (pc as u128) + 4 > top
            {
                return None;
            }
            if hart.capability_mode() {
                tag_bits |= 4;
            }
            Some((hart.csrs.satp, tag_bits, pcc.metadata, 0))
        } else if hart.capabilities {
            let pcc = hart.capability_registers.pcc;
            if !pcc.tag || !pcc.in_bounds(pc as u32, 4) {
                return None;
            }
            let bounds = pcc.bounds();
            Some((hart.csrs.satp, tag_bits, bounds.base, u64::from(bounds.top)))
        } else {
            Some((hart.csrs.satp, tag_bits, 0, 0))
        }
    }

    fn enter_trap(&mut self, trap: Trap, outbox: &mut Outbox) {
        let mut trap = trap;
        if let TrapCause::Debug(cause) = trap.cause {
            if self.debug_entry.is_none() {
                self.debug_entry = Some((self.current, cause));
            }
            return;
        }
        let current = self.current;
        if self.options.sbi
            && trap.cause == TrapCause::Exception(ExceptionCause::EnvironmentCallFromSupervisor)
        {
            if self.harts[current].registers[17] == 0x5246_4e43 {
                self.invalidate_decode_cache();
            }
            sbi::handle_ecall(
                &mut self.harts,
                self.hart_count,
                current,
                &mut self.bus,
                &mut self.end,
            );
            self.instructions += 1;
            if self.harts[current].csrs.mcountinhibit & 4 == 0 {
                self.harts[current].csrs.minstret =
                    self.harts[current].csrs.minstret.wrapping_add(1);
            }
            return;
        }
        let pc = self.harts[current].pc;
        if trap.cause == TrapCause::Exception(ExceptionCause::IllegalInstruction)
            && !self.options.illegal_instruction_value
        {
            trap.value = 0;
        }
        if !trap.cause.is_interrupt() {
            let record = (trap, pc, self.last_word, current);
            self.last_fault = Some(record);
            if self.options.symbolize && is_capability_trap(trap.cause) {
                self.pending_fault = Some(record);
            }
        }
        if self.options.trace {
            let slot = outbox.send(Stamp::Count(self.cycle), b"trace", b"trap");
            outbox.integer(slot, b"cause", trap.cause.code());
            outbox.integer(slot, b"hart", current as u64);
            outbox.boolean(slot, b"interrupt", trap.cause.is_interrupt());
            outbox.text(slot, b"name", trap.cause.name());
            outbox.integer(slot, b"pc", pc);
            outbox.text(slot, b"privilege", self.harts[current].privilege.letter());
            outbox.integer(slot, b"value", self.options.isa.xlen.unsigned(trap.value));
        }
        let hart = &mut self.harts[current];
        if !trap.cause.is_interrupt() && hart.trap_target(&trap) == pc {
            self.pending_fault = Some((trap, pc, self.last_word, current));
            self.end = Some(EndReason::TrapLoop);
            return;
        }
        hart.take_trap(trap);
        if let Some(triggers) = hart.csrs.triggers.as_mut() {
            triggers.update();
        }
    }

    fn fetch(&mut self) -> Result<(Option<u32>, u64, u32), Trap> {
        let (word, length, encoding, _, _) = self.fetch_with_phys()?;
        Ok((word, length, encoding))
    }

    fn fetch_allowed(&self, physical: u64) -> bool {
        let hart = &self.harts[self.current];
        self.bus.memory.contains(physical, 2)
            && self.bus.allows_guard(physical, 2, AccessKind::Execute)
            && hart.csrs.physical_memory_protection.allows(
                physical,
                2,
                AccessKind::Execute,
                hart.privilege,
            )
    }

    fn fetch_check(&mut self, address: u64, first: bool) -> Result<(), Trap> {
        let current = self.current;
        if !self.harts[current].capabilities {
            if self.harts[current].y {
                return self.fetch_check_y(address, first);
            }
            return Ok(());
        }
        let registers = &mut self.harts[current].capability_registers;
        let failure = if first && !registers.pcc.tag {
            if !registers.mtcc.tag {
                self.end = Some(EndReason::TrapLoop);
            }
            CapabilityException::Tag
        } else if !registers.pcc.in_bounds(address as u32, 2) {
            registers.pcc.tag = false;
            CapabilityException::Bounds
        } else {
            return Ok(());
        };
        Err(Trap::exception(
            ExceptionCause::Cheri,
            failure.value(CapabilityException::PROGRAM_COUNTER),
        ))
    }

    fn fetch_check_y(&mut self, address: u64, first: bool) -> Result<(), Trap> {
        let current = self.current;
        let registers = &mut self.harts[current].y_registers;
        if let Some(window) = registers.fetch_window {
            let mut top = window.top;
            if top > 1u128 << 64 {
                top = 1u128 << 64;
            }
            if window.metadata == registers.pcc.metadata
                && registers.pcc.tag
                && registers.pcc.address >= window.base
                && (registers.pcc.address as u128) < window.top
                && address >= window.base
                && address as u128 + 2 <= top
            {
                if first {
                    registers.pcc.address = address;
                }
                return Ok(());
            }
        }
        if first && registers.pcc.address != address {
            registers.pcc = registers.pcc.set_address_checked(address, false);
        }
        let pcc = registers.pcc;
        let allowed = if first {
            pcc.tag
                && !pcc.is_malformed()
                && !pcc.is_sealed()
                && pcc.permissions().execute
                && pcc.in_bounds(address, 2)
        } else {
            pcc.in_bounds(address, 2)
        };
        if allowed {
            if first && let Some(bounds) = pcc.bounds() {
                registers.fetch_window = Some(FetchWindow {
                    base: bounds.base,
                    metadata: pcc.metadata,
                    top: bounds.top,
                });
            }
            return Ok(());
        }
        if first && !registers.mtvec.tag {
            self.end = Some(EndReason::TrapLoop);
        }
        Err(Trap::exception(ExceptionCause::CheriInstructionAccess, 0))
    }

    fn fetch_physical(&mut self, address: u64) -> Result<u64, Trap> {
        let current = self.current;
        let physical = translation::translate(
            &mut self.bus,
            &self.harts[current].csrs,
            self.harts[current].privilege,
            address,
            AccessKind::Execute,
        )?;
        if !self.fetch_allowed(physical) {
            return Err(Trap::exception(AccessKind::Execute.access_fault(), address));
        }
        Ok(physical)
    }

    fn fetch_with_phys(&mut self) -> Result<(Option<u32>, u64, u32, u64, u64), Trap> {
        let current = self.current;
        let pc = self.harts[current].pc;
        self.fetch_check(pc, true)?;
        let address = self.options.isa.xlen.unsigned(pc);
        let physical = self.fetch_physical(address)?;
        let low = self.bus.memory.read(physical, 2) as u32;
        if low & 3 != 3 {
            let hart = &self.harts[current];
            if hart.y && hart.capability_mode() {
                return Ok((
                    self.decoder.expand_capability_mode(low as u16),
                    2,
                    low,
                    physical,
                    physical,
                ));
            }
            return Ok((self.decoder.expand(low as u16), 2, low, physical, physical));
        }
        self.fetch_check(pc.wrapping_add(2), false)?;
        let next = self.options.isa.xlen.unsigned(address.wrapping_add(2));
        let high_physical = if next & 0xfff != 0 {
            let high_physical = physical.wrapping_add(2);
            if !self.fetch_allowed(high_physical) {
                return Err(Trap::exception(AccessKind::Execute.access_fault(), next));
            }
            high_physical
        } else {
            self.fetch_physical(next)?
        };
        let word = low | ((self.bus.memory.read(high_physical, 2) as u32) << 16);
        Ok((Some(word), 4, word, physical, high_physical))
    }

    fn invalidate_decode_cache(&mut self) {
        self.decode_cache.clear();
        self.bus.memory.clear_exec_pages();
    }

    fn is_breakpoint(&self, address: u64) -> bool {
        let mut index = 0;
        while index < self.breakpoint_count {
            if self.breakpoints[index] == address {
                return true;
            }
            index += 1;
        }
        false
    }

    fn is_skipped(&self, address: u64) -> bool {
        let mut index = 0;
        while index < self.skip_count {
            if self.skip[index] == address {
                return true;
            }
            index += 1;
        }
        false
    }

    fn linux_image_layout(header: &[u8], xlen: Xlen) -> (u64, u64) {
        let raw_offset = u64::from_le_bytes([
            header[0x08],
            header[0x09],
            header[0x0a],
            header[0x0b],
            header[0x0c],
            header[0x0d],
            header[0x0e],
            header[0x0f],
        ]);
        let default_offset = match xlen {
            Xlen::Rv64 => 0x20_0000u64,
            Xlen::Rv32 => 0x40_0000u64,
        };
        let text_offset = if raw_offset == 0 {
            default_offset
        } else {
            raw_offset
        };
        let image_size = u64::from_le_bytes([
            header[0x10],
            header[0x11],
            header[0x12],
            header[0x13],
            header[0x14],
            header[0x15],
            header[0x16],
            header[0x17],
        ]);
        (text_offset, image_size)
    }

    fn load_raw_file_at(
        &mut self,
        system: &mut System,
        path: &[u8],
        address: u64,
    ) -> Result<u64, Error> {
        let file = Machine::open_input(system, path)?;
        let mut written = 0u64;
        let mut buf = [0u8; 4096];
        loop {
            match system.read(file, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(err) = self.load_memory(address + written, &buf[..n]) {
                        system.close(file);
                        return Err(err);
                    }
                    written += n as u64;
                }
                Err(code) => {
                    system.close(file);
                    return Err(Machine::read_error(path, code));
                }
            }
        }
        system.close(file);
        Ok(written)
    }

    fn map_elf_address(&self, elf: &ElfFile, address: u64) -> u64 {
        if self.bus.memory.contains(address, 4) {
            return address;
        }
        let mut index = 0;
        while index < elf.segment_count() {
            let seg = elf.segment(index);
            let span = if seg.memory_size > seg.file_size {
                seg.memory_size
            } else {
                seg.file_size
            };
            if seg.physical != 0
                && address >= seg.address
                && address < seg.address.saturating_add(span)
            {
                let mapped = seg.physical.wrapping_add(address.wrapping_sub(seg.address));
                if self.bus.memory.contains(mapped, 1) {
                    return mapped;
                }
            }
            index += 1;
        }
        address
    }

    fn open_input(
        system: &mut System,
        path: &[u8],
    ) -> Result<cap_common::system::file::File, Error> {
        match system.open(path, Access::Read) {
            Ok(file) => Ok(file),
            Err(code) => Err(Machine::read_error(path, code)),
        }
    }

    fn outside_ram(length: u64, at: u64) -> Error {
        let mut text = Phrase::new();
        text.decimal(length);
        text.add(b" bytes at ");
        text.hex(at);
        text.add(b" are outside RAM");
        Error::refused(text.bytes())
            .with_code(codes::FIRMWARE_FIT)
            .with_help(b"RAM starts at 0x80000000; use `--memory` to make it larger")
    }

    fn pending_trigger(&mut self) -> Option<Trap> {
        let hart = &mut self.harts[self.current];
        hart.csrs.triggers?;
        let privilege = hart.privilege;
        let context = hart.csrs.trigger_context();
        let firing = {
            let triggers = hart.csrs.triggers.as_mut()?;
            triggers.pending(privilege, context)
        };
        hart.trigger_outputs |= firing.outputs;
        firing.trap()
    }

    fn place_dtb(&mut self, bytes: &[u8]) -> Result<u64, Error> {
        let ram_base = self.bus.memory.base;
        let ram_end = ram_base.saturating_add(self.bus.memory.size);
        let cap = ram_base.saturating_add(1u64 << 30);
        let ceiling = if ram_end < cap { ram_end } else { cap };
        let aligned_len = Machine::align_up(bytes.len() as u64, sizes::PAGE_SIZE);
        let mut min_addr = self.kernel_end;
        if let Some((_, initrd_end)) = self.initrd_range
            && initrd_end > min_addr
        {
            min_addr = initrd_end;
        }
        min_addr = Machine::align_up(min_addr, sizes::PAGE_SIZE);
        let dtb_addr = ceiling.saturating_sub(aligned_len) & !(sizes::PAGE_SIZE - 1);
        if dtb_addr < min_addr || !self.bus.memory.contains(dtb_addr, bytes.len() as u64) {
            return Err(Error::refused(b"not enough RAM to place the device tree")
                .with_code(codes::FIRMWARE_FIT)
                .with_help(b"use `--memory` to give the machine more RAM"));
        }
        self.load_memory(dtb_addr, bytes)?;
        self.dtb_addr = Some(dtb_addr);
        Ok(dtb_addr)
    }

    fn read_error(path: &[u8], code: i32) -> Error {
        let mut number = Number::new();
        number.signed(i64::from(code));
        let text = Phrase::of(&[
            b"could not read `",
            path,
            b"` (error ",
            number.bytes(),
            b")",
        ]);
        Error::input(text.bytes())
    }

    fn retire_fields(&self, outbox: &mut Outbox, slot: u16) {
        let record = &self.record;
        let xlen = self.options.isa.xlen;
        let mut name = [0u8; 32];
        if let Some((register, value)) = record.register_write {
            let length = register_name(b'x', register as u64, &mut name);
            outbox.integer(slot, &name[..length], xlen.unsigned(value));
            if let Some((metadata, tag)) = record.register_capability {
                name[length..length + 9].copy_from_slice(b"-metadata");
                outbox.integer(slot, &name[..length + 9], metadata);
                name[length..length + 4].copy_from_slice(b"-tag");
                outbox.boolean(slot, &name[..length + 4], tag);
            }
        }
        if let Some((register, value)) = record.float_register_write {
            let length = register_name(b'f', register as u64, &mut name);
            outbox.integer(slot, &name[..length], value);
        }
        let mut index = 0;
        while index < record.csr_writes.count() {
            let (csr, value) = record.csr_writes.entry(index);
            name[..4].copy_from_slice(b"csr-");
            let mut digit = 0;
            while digit < 3 {
                let nibble = ((csr as u64) >> (4 * (2 - digit))) & 0xf;
                name[4 + digit] = b"0123456789abcdef"[nibble as usize];
                digit += 1;
            }
            outbox.integer(slot, &name[..7], value);
            index += 1;
        }
    }

    fn run_fast(&mut self, until: u64, outbox: &mut Outbox) {
        let limit = match self.options.cycles {
            Some(cycles) => {
                let floor = if cycles > self.cycle {
                    cycles
                } else {
                    self.cycle
                };
                if until < floor { until } else { floor }
            }
            None => until,
        };
        let steps = match self.options.steps {
            Some(steps) => steps,
            None => u64::MAX,
        };
        self.current = 0;
        while self.cycle < limit && self.end.is_none() && self.instructions < steps {
            let event = match self.bus.next_event {
                Some(event) => event,
                None => u64::MAX,
            };
            let hart = &self.harts[0];
            if self.bus.touched
                || event <= self.cycle
                || hart.stall != 0
                || hart.waiting_until.is_some()
                || hart.csrs.pending_interrupts() & hart.csrs.mie != 0
                || self.pending_fault.is_some()
            {
                return;
            }
            self.bus.cycle = self.cycle;
            self.harts[0].csrs.cycle = self.cycle;
            self.cycle += 1;
            if self.harts[0].csrs.mcountinhibit & 1 == 0 {
                self.harts[0].csrs.mcycle = self.harts[0].csrs.mcycle.wrapping_add(1);
            }
            let use_cache = self.options.decode_cache;
            if use_cache && self.bus.memory.exec_dirty {
                self.invalidate_decode_cache();
            }
            let pc = self.harts[0].pc;
            let cached = if use_cache {
                match self.decode_cache_key(pc) {
                    Some((satp, tag_bits, pcc_lo, pcc_hi)) => {
                        self.decode_cache
                            .lookup(pc, satp, tag_bits, pcc_lo, pcc_hi)
                    }
                    None => None,
                }
            } else {
                None
            };
            let (operation, word, encoding, length) = match cached {
                Some(hit) => {
                    if self.harts[0].y {
                        self.harts[0].y_registers.pcc.address = pc;
                    }
                    hit
                }
                None => {
                    let (word, length, encoding, phys_low, phys_high) = match self.fetch_with_phys()
                    {
                        Ok(fetched) => fetched,
                        Err(trap) => {
                            if self.end.is_some() {
                                return;
                            }
                            self.last_word = 0;
                            self.enter_trap(trap, outbox);
                            continue;
                        }
                    };
                    let operation = match word {
                        Some(word) => self.decoder.decode(word),
                        None => None,
                    };
                    let operation = match operation {
                        Some(operation) => operation,
                        None => {
                            self.last_word = encoding;
                            self.enter_trap(Trap::illegal(encoding), outbox);
                            continue;
                        }
                    };
                    let word = match word {
                        Some(word) => word,
                        None => encoding,
                    };
                    if use_cache
                        && let Some((satp, tag_bits, pcc_lo, pcc_hi)) = self.decode_cache_key(pc)
                    {
                        self.bus.memory.mark_exec_page(phys_low);
                        if (phys_high >> 12) != (phys_low >> 12) {
                            self.bus.memory.mark_exec_page(phys_high);
                        }
                        self.decode_cache.insert(
                            pc,
                            satp,
                            tag_bits,
                            pcc_lo,
                            pcc_hi,
                            operation,
                            word,
                            encoding,
                            length,
                        );
                    }
                    (operation, word, encoding, length)
                }
            };
            self.last_word = word;
            let mut processor = Processor::new(
                &mut self.bus,
                &mut self.harts[0],
                &mut self.record,
                encoding,
                length,
            );
            let mut result = operation.execute(&mut processor, word);
            if processor.invalid_register {
                result = Err(Trap::illegal(encoding));
            }
            let next_pc = processor.next_pc;
            if use_cache
                && (operation == Operation::FenceI
                    || operation == Operation::SfenceVma
                    || !self.record.csr_writes.is_empty())
            {
                self.invalidate_decode_cache();
            }
            match result {
                Ok(()) => {
                    self.harts[0].pc = next_pc;
                    self.instructions += 1;
                    if Machine::counted(&self.record) && self.harts[0].csrs.mcountinhibit & 4 == 0 {
                        self.harts[0].csrs.minstret = self.harts[0].csrs.minstret.wrapping_add(1);
                    }
                }
                Err(trap) => self.enter_trap(trap, outbox),
            }
            if let Some(code) = self.bus.end_code.take() {
                self.end = Some(EndReason::Firmware(code));
            }
        }
        let cycles_done = match self.options.cycles {
            Some(cycles) => self.cycle >= cycles,
            None => false,
        };
        if self.end.is_none() && (self.instructions >= steps || cycles_done) {
            self.end = Some(EndReason::Limit);
        }
    }

    fn skip_waiting(&mut self, until: u64) {
        let csrs = &self.harts[0].csrs;
        let mut cycles_per_tick = csrs.cycles_per_tick;
        if cycles_per_tick < 1 {
            cycles_per_tick = 1;
        }
        let wake = until
            .wrapping_sub(csrs.time_offset)
            .saturating_mul(cycles_per_tick);
        let mut next = wake;
        if let Some(event) = self.bus.next_event
            && event < next
        {
            next = event;
        }
        let mut h = 0;
        while h < self.hart_count {
            let hart = &self.harts[h];
            h += 1;
            if !hart.stopped
                && hart.csrs.supervisor
                && hart.csrs.menvcfg & ENVIRONMENT_STCE != 0
                && hart.csrs.stimecmp > hart.csrs.time()
            {
                let event = hart
                    .csrs
                    .stimecmp
                    .wrapping_sub(hart.csrs.time_offset)
                    .saturating_mul(cycles_per_tick);
                if event < next {
                    next = event;
                }
            }
        }
        if self.run_until < next {
            next = self.run_until;
        }
        if next <= self.cycle {
            return;
        }
        let skipped = next - self.cycle;
        self.cycle = next;
        let mut index = 0;
        while index < self.hart_count {
            let csrs = &mut self.harts[index].csrs;
            if csrs.mcountinhibit & 1 == 0 {
                csrs.mcycle = csrs.mcycle.wrapping_add(skipped);
            }
            index += 1;
        }
    }

    fn step_hart(&mut self, outbox: &mut Outbox) -> Option<u64> {
        let current = self.current;
        if self.harts[current].stopped {
            return None;
        }
        {
            let csrs = &mut self.harts[current].csrs;
            if csrs.mcountinhibit & 1 == 0 {
                csrs.mcycle = csrs.mcycle.wrapping_add(1);
            }
        }
        if self.harts[current].stall > 0 {
            self.harts[current].stall -= 1;
            return None;
        }
        if self.harts[current].waiting_until.is_none()
            && let Some(trap) = self.pending_trigger()
        {
            self.enter_trap(trap, outbox);
            return None;
        }
        let masked = match self.harts[current].csrs.debug.as_ref() {
            Some(debug) => debug.step && !debug.step_interrupts,
            None => false,
        };
        if !masked && let Some(cause) = self.harts[current].pending_interrupt() {
            self.enter_trap(
                Trap {
                    cause: TrapCause::Interrupt(cause),
                    value: 0,
                },
                outbox,
            );
            return None;
        }
        if let Some(until) = self.harts[current].waiting_until {
            let hart = &self.harts[current];
            let woken = hart.csrs.pending_interrupts() & hart.csrs.mie != 0;
            if !woken && hart.csrs.time() < until {
                return Some(until);
            }
            self.harts[current].waiting_until = None;
        }
        let pc = self.harts[current].pc;
        if let Some(trap) = self.trigger_before(TriggerPayload::FetchAddress { address: pc }) {
            self.enter_trap(trap, outbox);
            return None;
        }
        let (word, length, encoding) = match self.fetch() {
            Ok(fetched) => fetched,
            Err(trap) => {
                if self.end.is_some() {
                    return None;
                }
                self.enter_trap(trap, outbox);
                return None;
            }
        };
        if let Some(trap) = self.trigger_before(TriggerPayload::FetchInstruction {
            address: pc,
            bits: encoding as u64,
            width: length,
        }) {
            self.enter_trap(trap, outbox);
            return None;
        }
        let word = match word {
            Some(word) => word,
            None => {
                self.enter_trap(Trap::illegal(encoding), outbox);
                return None;
            }
        };
        let operation = match self.decoder.decode(word) {
            Some(operation) => operation,
            None => {
                self.enter_trap(Trap::illegal(encoding), outbox);
                return None;
            }
        };
        let first = self.harts[current].registers[((word >> 15) & 31) as usize];
        let divisor = self.harts[current].registers[((word >> 20) & 31) as usize];
        let privilege = self.harts[current].privilege;
        let prevented = self.harts[current].csrs.triggers.is_some()
            && self.harts[current]
                .csrs
                .trigger_context()
                .is_prevented(privilege);
        let mut processor = Processor::new(
            &mut self.bus,
            &mut self.harts[current],
            &mut self.record,
            encoding,
            length,
        );
        self.last_word = word;
        let mut result = operation.execute(&mut processor, word);
        if processor.invalid_register {
            result = Err(Trap::illegal(encoding));
        }
        let next_pc = processor.next_pc;
        match result {
            Ok(()) => {
                let xlen = self.options.isa.xlen;
                if self.options.core != CoreTiming::Plain {
                    let taken = CoreTiming::branch_taken(
                        word,
                        xlen.normalize(first),
                        xlen.normalize(divisor),
                    );
                    self.harts[current].stall = self.options.core.stall(
                        word,
                        taken,
                        xlen.unsigned(divisor) == 0,
                        !self.record.csr_writes.is_empty(),
                    );
                }
                self.harts[current].pc = next_pc;
                self.instructions += 1;
                if Machine::counted(&self.record) && self.harts[current].csrs.mcountinhibit & 4 == 0
                {
                    let csrs = &mut self.harts[current].csrs;
                    csrs.minstret = csrs.minstret.wrapping_add(1);
                }
                if self.options.trace {
                    let slot = outbox.send(Stamp::Count(self.cycle), b"trace", b"retire");
                    outbox.integer(slot, b"hart", current as u64);
                    outbox.integer(slot, b"instruction", encoding as u64);
                    outbox.integer(slot, b"pc", pc);
                    outbox.text(slot, b"privilege", privilege.letter());
                    self.retire_fields(outbox, slot);
                }
                let hart = &mut self.harts[current];
                if hart.csrs.triggers.is_some() {
                    let context = hart.csrs.trigger_context();
                    if let Some(triggers) = hart.csrs.triggers.as_mut() {
                        triggers.match_instructions(privilege, prevented, context);
                        triggers.update();
                    }
                }
            }
            Err(trap) => self.enter_trap(trap, outbox),
        }
        None
    }

    fn trigger_before(&mut self, payload: TriggerPayload) -> Option<Trap> {
        let hart = &mut self.harts[self.current];
        hart.csrs.triggers?;
        let privilege = hart.privilege;
        let context = hart.csrs.trigger_context();
        let firing = {
            let triggers = hart.csrs.triggers.as_mut()?;
            let firing = triggers.match_before(payload, privilege, context);
            if firing.is_empty() {
                return None;
            }
            triggers.fire_before();
            firing
        };
        hart.trigger_outputs |= firing.outputs;
        firing.trap()
    }
}

fn is_capability_trap(cause: TrapCause) -> bool {
    match cause {
        TrapCause::Exception(
            ExceptionCause::Cheri
            | ExceptionCause::CheriInstructionAccess
            | ExceptionCause::CheriLoadAccess
            | ExceptionCause::CheriLoadPageFault
            | ExceptionCause::CheriStoreAccess
            | ExceptionCause::CheriStorePageFault,
        ) => true,
        _ => false,
    }
}

fn register_name(letter: u8, register: u64, out: &mut [u8; 32]) -> usize {
    out[0] = letter;
    1 + number::decimal(register, &mut out[1..])
}
