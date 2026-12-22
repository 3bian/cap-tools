// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::HARTS;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::transport::Outbox;

const MACHINE_SOFTWARE_INTERRUPT: u64 = 0x0;
const MACHINE_TIME: u64 = 0xbff8;
const MACHINE_TIME_COMPARE: u64 = 0x4000;
pub const MAXIMUM_HARTS: u64 = (MACHINE_TIME - MACHINE_TIME_COMPARE) / 8;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Clint {
    cycles_per_tick: u64,
    harts: usize,
    machine_time: u64,
    machine_time_offset: u64,
    software_interrupts: [u32; HARTS],
    time_compares: [u64; HARTS],
}

fn read_sixty_four(value: u64, offset: u64, length: u64) -> u64 {
    let shifted = value >> (8 * (offset & 7));
    if length >= 8 {
        shifted
    } else {
        shifted & ((1u64 << (8 * length)) - 1)
    }
}

fn write_sixty_four(old: u64, offset: u64, length: u64, value: u64) -> u64 {
    let shift = 8 * (offset & 7);
    let mask = if length >= 8 {
        u64::MAX
    } else {
        ((1u64 << (8 * length)) - 1) << shift
    };
    (old & !mask) | ((value << shift) & mask)
}

impl Clint {
    pub const KIND: &'static [u8] = b"clint";
    pub const SIZE: u64 = 0x1_0000;

    pub fn cycles_per_tick(&self) -> u64 {
        self.cycles_per_tick
    }

    pub fn machine_time(&self) -> u64 {
        self.machine_time
    }

    pub fn machine_time_offset(&self) -> u64 {
        self.machine_time_offset
    }

    pub fn new(harts: usize, cycles_per_tick: u64) -> Clint {
        Clint {
            cycles_per_tick: if cycles_per_tick < 1 {
                1
            } else {
                cycles_per_tick
            },
            harts: if harts > HARTS { HARTS } else { harts },
            machine_time: 0,
            machine_time_offset: 0,
            software_interrupts: [0; HARTS],
            time_compares: [0; HARTS],
        }
    }

    pub fn set_time_compare(&mut self, hart: usize, value: u64) {
        if hart < self.harts {
            self.time_compares[hart] = value;
        }
    }

    pub fn software_pending(&self, hart: usize) -> bool {
        hart < self.harts && self.software_interrupts[hart] & 1 != 0
    }

    pub fn timer_pending(&self, hart: usize) -> bool {
        hart < self.harts && self.machine_time >= self.time_compares[hart]
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, _channel: &[u8], _cycle: u64, _outbox: &mut Outbox) -> bool {
        true
    }

    pub fn give_up(&mut self) {}

    pub fn hello_count(&self) -> usize {
        1
    }

    pub fn hello(
        &self,
        _part: usize,
        channel: &[u8],
        base: u64,
        _interrupt: u32,
        outbox: &mut Outbox,
    ) {
        let slot = outbox.send(Stamp::Count(0), channel, b"hello");
        outbox.integer(slot, b"at", base);
        outbox.text(slot, b"model", Clint::KIND);
    }

    pub fn interrupt_pending(&self) -> bool {
        false
    }

    pub fn next_event(&self) -> Option<u64> {
        let mut best: Option<u64> = None;
        let mut hart = 0;
        while hart < self.harts {
            let compare = self.time_compares[hart];
            hart += 1;
            if compare <= self.machine_time {
                continue;
            }
            let event = compare
                .wrapping_sub(self.machine_time_offset)
                .saturating_mul(self.cycles_per_tick);
            best = match best {
                Some(earlier) if earlier <= event => Some(earlier),
                _ => Some(event),
            };
        }
        best
    }

    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        let harts = self.harts as u64;
        if offset < MACHINE_SOFTWARE_INTERRUPT + 4 * harts {
            return self.software_interrupts[(offset / 4) as usize] as u64;
        }
        if offset >= MACHINE_TIME_COMPARE && offset < MACHINE_TIME_COMPARE + 8 * harts {
            let hart = ((offset - MACHINE_TIME_COMPARE) / 8) as usize;
            return read_sixty_four(self.time_compares[hart], offset, length);
        }
        if offset >= MACHINE_TIME && offset < MACHINE_TIME + 8 {
            return read_sixty_four(self.machine_time, offset, length);
        }
        0
    }

    pub fn receive(&mut self, _messages: &Messages, _slot: u16) {}

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, cycle: u64) {
        self.machine_time = (cycle / self.cycles_per_tick).wrapping_add(self.machine_time_offset);
    }

    pub fn write(&mut self, offset: u64, length: u64, value: u64) {
        let harts = self.harts as u64;
        if offset < MACHINE_SOFTWARE_INTERRUPT + 4 * harts {
            self.software_interrupts[(offset / 4) as usize] = (value & 1) as u32;
        } else if offset >= MACHINE_TIME_COMPARE && offset < MACHINE_TIME_COMPARE + 8 * harts {
            let hart = ((offset - MACHINE_TIME_COMPARE) / 8) as usize;
            self.time_compares[hart] =
                write_sixty_four(self.time_compares[hart], offset, length, value);
        } else if offset >= MACHINE_TIME && offset < MACHINE_TIME + 8 {
            let wanted = write_sixty_four(self.machine_time, offset, length, value);
            self.machine_time_offset = self
                .machine_time_offset
                .wrapping_add(wanted.wrapping_sub(self.machine_time));
            self.machine_time = wanted;
        }
    }
}
