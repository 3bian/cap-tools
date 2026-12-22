// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::machine::HARTS;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::transport::Outbox;

const CLAIM_COMPLETE: u64 = 4;
const CONTEXT_BASE: u64 = 0x20_0000;
const CONTEXT_STRIDE: u64 = 0x1000;
const ENABLE_BASE: u64 = 0x2000;
const ENABLE_STRIDE: u64 = 0x80;
const PENDING_BASE: u64 = 0x1000;
const SOURCE_COUNT: usize = 1024;
const WORDS: usize = SOURCE_COUNT / 32;
const CONTEXTS: usize = 2 * HARTS;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Plic {
    claimed: [bool; SOURCE_COUNT],
    contexts: usize,
    enables: [[u32; WORDS]; CONTEXTS],
    levels: [bool; SOURCE_COUNT],
    pending: [bool; SOURCE_COUNT],
    pub pending_count: usize,
    priorities: [u32; SOURCE_COUNT],
    thresholds: [u32; CONTEXTS],
}

impl Plic {
    pub const KIND: &'static [u8] = b"plic";
    pub const SIZE: u64 = 0x400_0000;

    pub fn context_pending(&self, context: usize) -> bool {
        self.best(context).is_some()
    }

    pub fn new(harts: usize) -> Plic {
        let contexts = 2 * harts;
        Plic {
            claimed: [false; SOURCE_COUNT],
            contexts: if contexts > CONTEXTS {
                CONTEXTS
            } else {
                contexts
            },
            enables: [[0; WORDS]; CONTEXTS],
            levels: [false; SOURCE_COUNT],
            pending: [false; SOURCE_COUNT],
            pending_count: 0,
            priorities: [0; SOURCE_COUNT],
            thresholds: [0; CONTEXTS],
        }
    }

    pub fn pending_sources(&self) -> usize {
        let mut count = 0;
        let mut source = 0;
        while source < SOURCE_COUNT {
            if self.pending[source] {
                count += 1;
            }
            source += 1;
        }
        count
    }

    pub fn set_level(&mut self, source: u32, level: bool) {
        let source = source as usize;
        if source == 0 || source >= SOURCE_COUNT {
            return;
        }
        self.levels[source] = level;
        if level && !self.claimed[source] {
            self.set_pending(source, true);
        }
    }

    fn set_pending(&mut self, source: usize, pending: bool) {
        if self.pending[source] != pending {
            self.pending[source] = pending;
            if pending {
                self.pending_count += 1;
            } else {
                self.pending_count -= 1;
            }
        }
    }

    fn best(&self, context: usize) -> Option<usize> {
        if context >= self.contexts || self.pending_count == 0 {
            return None;
        }
        let threshold = self.thresholds[context];
        let mut best: Option<usize> = None;
        let mut highest = 0;
        let mut source = 1;
        while source < SOURCE_COUNT {
            let is_enabled = self.enables[context][source / 32] & (1 << (source % 32)) != 0;
            let priority = self.priorities[source];
            if self.pending[source]
                && is_enabled
                && priority > threshold
                && (best.is_none() || priority > highest)
            {
                best = Some(source);
                highest = priority;
            }
            source += 1;
        }
        best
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
        devices::hello(channel, base, Plic::KIND, outbox);
    }

    pub fn interrupt_pending(&self) -> bool {
        false
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let contexts = self.contexts as u64;
        if offset < PENDING_BASE {
            let source = (offset / 4) as usize;
            return if source < SOURCE_COUNT {
                self.priorities[source] as u64
            } else {
                0
            };
        }
        if offset < ENABLE_BASE {
            let word = ((offset - PENDING_BASE) / 4) as usize;
            let mut value = 0u64;
            let mut bit = 0;
            while bit < 32 {
                let source = word * 32 + bit;
                if source < SOURCE_COUNT && self.pending[source] {
                    value |= 1 << bit;
                }
                bit += 1;
            }
            return value;
        }
        if offset < ENABLE_BASE + ENABLE_STRIDE * contexts {
            let context = ((offset - ENABLE_BASE) / ENABLE_STRIDE) as usize;
            let word = (((offset - ENABLE_BASE) % ENABLE_STRIDE) / 4) as usize;
            return self.enables[context][word] as u64;
        }
        if offset >= CONTEXT_BASE && offset < CONTEXT_BASE + CONTEXT_STRIDE * contexts {
            let context = ((offset - CONTEXT_BASE) / CONTEXT_STRIDE) as usize;
            if (offset - CONTEXT_BASE) % CONTEXT_STRIDE == CLAIM_COMPLETE {
                let source = match self.best(context) {
                    Some(source) => source,
                    None => return 0,
                };
                self.set_pending(source, false);
                self.claimed[source] = true;
                return source as u64;
            }
            return self.thresholds[context] as u64;
        }
        0
    }

    pub fn receive(&mut self, _messages: &Messages, _slot: u16) {}

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let contexts = self.contexts as u64;
        let value = value as u32;
        if offset < PENDING_BASE {
            let source = (offset / 4) as usize;
            if source < SOURCE_COUNT {
                self.priorities[source] = value & 7;
            }
        } else if offset >= ENABLE_BASE && offset < ENABLE_BASE + ENABLE_STRIDE * contexts {
            let context = ((offset - ENABLE_BASE) / ENABLE_STRIDE) as usize;
            let word = (((offset - ENABLE_BASE) % ENABLE_STRIDE) / 4) as usize;
            self.enables[context][word] = if word == 0 { value & !1 } else { value };
        } else if offset >= CONTEXT_BASE && offset < CONTEXT_BASE + CONTEXT_STRIDE * contexts {
            let context = ((offset - CONTEXT_BASE) / CONTEXT_STRIDE) as usize;
            if (offset - CONTEXT_BASE) % CONTEXT_STRIDE == CLAIM_COMPLETE {
                let source = value as usize;
                if source > 0 && source < SOURCE_COUNT && self.claimed[source] {
                    self.claimed[source] = false;
                    if self.levels[source] {
                        self.set_pending(source, true);
                    }
                }
            } else {
                self.thresholds[context] = value & 7;
            }
        }
    }
}
