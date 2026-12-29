// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::protocol::message::Stamp;
use crate::transport::Outbox;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Attachment {
    pub(super) names: [&'static [u8]; 12],
    pub(super) values: [u64; 12],
    pub(super) count: usize,
    pub(super) device: &'static [u8],
    pub(super) role: Option<&'static [u8]>,
}

impl Attachment {
    pub fn add(&mut self, name: &'static [u8], value: u64) {
        if self.count < self.names.len() {
            self.names[self.count] = name;
            self.values[self.count] = value;
            self.count += 1;
        }
    }

    pub fn integer(&self, name: &[u8]) -> Option<u64> {
        let mut index = 0;
        while index < self.count {
            if self.names[index] == name {
                return Some(self.values[index]);
            }
            index += 1;
        }
        None
    }

    pub fn new(device: &'static [u8], at: u64) -> Attachment {
        let mut attachment = Attachment {
            names: [b""; 12],
            values: [0; 12],
            count: 0,
            device,
            role: None,
        };
        attachment.add(b"at", at);
        attachment
    }

    pub fn set_role(&mut self, role: &'static [u8]) {
        self.role = Some(role);
    }

    pub(super) fn send(&self, outbox: &mut Outbox) -> u16 {
        let slot = outbox.send(Stamp::Next, b"*", b"attach");
        let mut index = 0;
        while index < self.count {
            outbox.integer(slot, self.names[index], self.values[index]);
            index += 1;
        }
        outbox.text(slot, b"device", self.device);
        if let Some(role) = self.role {
            outbox.text(slot, b"role", role);
        }
        slot
    }
}
