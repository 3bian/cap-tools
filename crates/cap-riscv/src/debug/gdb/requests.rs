// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::stage::AnswerPurpose;
use crate::protocol::control::ControlRequest;
use crate::protocol::message::Stamp;
use crate::transport::Outbox;

use super::{PACKET, PENDING, QUEUE};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Outgoing {
    request: Option<ControlRequest>,
    id: u64,
    hart: u64,
}

pub struct Requests {
    next_request: u64,
    pending: [(u64, AnswerPurpose); PENDING],
    pending_count: usize,
    queue: [Outgoing; QUEUE],
    queue_head: usize,
    queue_count: usize,
    payload: [u8; PACKET / 2],
    payload_length: usize,
    pub payload_queued: bool,
}

impl Outgoing {
    const EMPTY: Outgoing = Outgoing {
        request: None,
        id: 0,
        hart: 0,
    };
}

impl Requests {
    pub fn count(&self) -> usize {
        self.queue_count
    }

    pub fn free(&self) -> usize {
        QUEUE - self.queue_count
    }

    pub fn new() -> Requests {
        Requests {
            next_request: 0,
            pending: [(0, AnswerPurpose::Ignore); PENDING],
            pending_count: 0,
            queue: [Outgoing::EMPTY; QUEUE],
            queue_head: 0,
            queue_count: 0,
            payload: [0; PACKET / 2],
            payload_length: 0,
            payload_queued: false,
        }
    }

    pub fn pump(&mut self, outbox: &mut Outbox) {
        while self.queue_count > 0 && outbox.room() > 0 {
            let outgoing = self.queue[self.queue_head];
            self.queue_head = (self.queue_head + 1) % QUEUE;
            self.queue_count -= 1;
            match outgoing.request {
                Some(request) => {
                    let slot = request.to_message(outbox, b"control", outgoing.id);
                    outbox.integer(slot, b"hart", outgoing.hart);
                    if let ControlRequest::WriteMemory { .. } = request {
                        outbox.bytes(slot, b"bytes", &self.payload[..self.payload_length]);
                        self.payload_queued = false;
                    }
                }
                None => {
                    outbox.send(Stamp::Next, b"*", b"stop");
                }
            }
        }
    }

    pub fn send(&mut self, request: ControlRequest, purpose: AnswerPurpose, hart: u64) {
        self.next_request += 1;
        if purpose != AnswerPurpose::Ignore {
            self.add_pending(self.next_request, purpose);
        }
        self.enqueue(Outgoing {
            request: Some(request),
            id: self.next_request,
            hart,
        });
    }

    pub fn set_payload(&mut self, bytes: &[u8]) {
        let count = if bytes.len() < self.payload.len() {
            bytes.len()
        } else {
            self.payload.len()
        };
        self.payload[..count].copy_from_slice(&bytes[..count]);
        self.payload_length = count;
        self.payload_queued = true;
    }

    pub fn stop(&mut self) {
        self.enqueue(Outgoing {
            request: None,
            id: 0,
            hart: 0,
        });
    }

    pub fn take_pending(&mut self, request: u64) -> Option<AnswerPurpose> {
        let mut index = 0;
        while index < self.pending_count {
            if self.pending[index].0 == request {
                let purpose = self.pending[index].1;
                let mut next = index + 1;
                while next < self.pending_count {
                    self.pending[next - 1] = self.pending[next];
                    next += 1;
                }
                self.pending_count -= 1;
                return Some(purpose);
            }
            index += 1;
        }
        None
    }

    fn add_pending(&mut self, request: u64, purpose: AnswerPurpose) {
        if self.pending_count == PENDING {
            let mut index = 1;
            while index < PENDING {
                self.pending[index - 1] = self.pending[index];
                index += 1;
            }
            self.pending_count -= 1;
        }
        self.pending[self.pending_count] = (request, purpose);
        self.pending_count += 1;
    }

    fn enqueue(&mut self, outgoing: Outgoing) {
        if self.queue_count == QUEUE {
            return;
        }
        let at = (self.queue_head + self.queue_count) % QUEUE;
        self.queue[at] = outgoing;
        self.queue_count += 1;
    }
}
