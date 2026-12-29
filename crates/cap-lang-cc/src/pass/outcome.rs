// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::writer::Writer;
use cap_common::text::name_buf::NameBuf;

use crate::cpp::state::WARNINGS;
use crate::error::Error;
use crate::options::PATH;

pub struct Outcome {
    pub error: Option<Error>,
    pub file: [u8; PATH],
    pub file_length: usize,
    pub macro_name: NameBuf,
    pub defined: u32,
    pub used: u32,
    pub warnings: [Error; WARNINGS],
    pub warning_files: [NameBuf; WARNINGS],
    pub warning_count: usize,
    pub warnings_dropped: usize,
    pub writer: Option<Writer>,
}

impl Outcome {
    pub fn new() -> Outcome {
        Outcome {
            error: None,
            file: [0; PATH],
            file_length: 0,
            macro_name: NameBuf::new(),
            defined: 0,
            used: 0,
            warnings: [Error::new(b"W017", &[]); WARNINGS],
            warning_files: [NameBuf::new(); WARNINGS],
            warning_count: 0,
            warnings_dropped: 0,
            writer: None,
        }
    }
}
