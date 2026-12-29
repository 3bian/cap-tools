// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;

use super::{MAX_MSG, MAX_NAME};

#[derive(Clone, Copy)]
pub struct BoundaryFinding {
    pub code_idx: u8,
    pub file_idx: usize,
    pub pos: Position,
    pub subject: [u8; MAX_NAME],
    pub subject_len: usize,
    pub msg: [u8; MAX_MSG],
    pub msg_len: usize,
}

impl BoundaryFinding {
    pub fn empty() -> BoundaryFinding {
        BoundaryFinding {
            code_idx: 11,
            file_idx: 0,
            pos: Position::new(),
            subject: [0u8; MAX_NAME],
            subject_len: 0,
            msg: [0u8; MAX_MSG],
            msg_len: 0,
        }
    }

    pub fn msg_slice(&self) -> &[u8] {
        &self.msg[..self.msg_len]
    }

    pub(super) fn put_msg(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.msg_len < MAX_MSG {
            self.msg[self.msg_len] = s[i];
            self.msg_len += 1;
            i += 1;
        }
    }

    pub(super) fn set_subject(&mut self, s: &[u8]) {
        let n = if s.len() > MAX_NAME {
            MAX_NAME
        } else {
            s.len()
        };
        self.subject[..n].copy_from_slice(&s[..n]);
        self.subject_len = n;
    }

    pub fn subject_slice(&self) -> &[u8] {
        &self.subject[..self.subject_len]
    }
}
