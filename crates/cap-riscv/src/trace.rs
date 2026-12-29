// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod path;
pub mod recorder;
pub mod replay;
pub mod tracer;

use cap_common::system::access::Access;
use cap_common::system::file::File;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
pub use crate::trace::path::Path;
pub use crate::trace::recorder::Recorder;
pub use crate::trace::tracer::Tracer;
use crate::transport::Io;

pub const PATH_LIMIT: usize = 512;

pub fn destination(io: &mut Io<'_>, path: &Path) -> Result<File, Error> {
    if path.bytes() == b"-" {
        return Ok(File::OUTPUT);
    }
    match io.system.open(path.bytes(), Access::Write) {
        Ok(file) => {
            io.opened(file);
            Ok(file)
        }
        Err(code) => {
            let mut number = Number::new();
            number.signed(i64::from(code));
            Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`",
                    path.bytes(),
                    b"` could not be written (error ",
                    number.bytes(),
                    b")",
                ],
            )
            .with_code(codes::FILE))
        }
    }
}
