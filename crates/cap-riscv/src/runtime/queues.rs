// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::protocol::message::InputItem;

use super::MAXIMUM_STAGES;
use super::QUEUE;

pub struct Queues {
    pub(super) items: [[InputItem; QUEUE]; MAXIMUM_STAGES],
    pub(super) head: [usize; MAXIMUM_STAGES],
    pub(super) count: [usize; MAXIMUM_STAGES],
}

impl Queues {
    pub fn front(&self, stage: usize) -> Option<InputItem> {
        if self.count[stage] == 0 {
            return None;
        }
        Some(self.items[stage][self.head[stage]])
    }

    pub fn is_empty(&self, stage: usize) -> bool {
        self.count[stage] == 0
    }

    pub fn new() -> Queues {
        Queues {
            items: [[InputItem::Ended; QUEUE]; MAXIMUM_STAGES],
            head: [0; MAXIMUM_STAGES],
            count: [0; MAXIMUM_STAGES],
        }
    }

    pub fn pop(&mut self, stage: usize) {
        if self.count[stage] > 0 {
            self.head[stage] = (self.head[stage] + 1) % QUEUE;
            self.count[stage] -= 1;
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
}
