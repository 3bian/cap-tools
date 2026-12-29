// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod replay_stage;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
pub use crate::trace::replay::replay_stage::ReplayStage;

fn refused(path: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::Refused,
        &[
            b"`",
            path,
            b"` could not be read (error ",
            number.bytes(),
            b")",
        ],
    )
    .with_code(codes::FILE)
}
