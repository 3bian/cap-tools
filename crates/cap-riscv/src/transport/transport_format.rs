// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TransportFormat {
    Messages,
    Raw,
}

impl TransportFormat {
    pub fn choose(
        given: Option<&[u8]>,
        default: TransportFormat,
    ) -> Result<TransportFormat, Error> {
        match given {
            Some(text) => TransportFormat::parse(text),
            None => Ok(default),
        }
    }

    pub fn is_messages(&self) -> bool {
        *self == TransportFormat::Messages
    }

    pub fn parse(text: &[u8]) -> Result<TransportFormat, Error> {
        if text == b"messages" {
            return Ok(TransportFormat::Messages);
        }
        if text == b"raw" {
            return Ok(TransportFormat::Raw);
        }
        Err(Error::of(
            ExitStatus::Refused,
            &[b"`", text, b"` is not a transport format"],
        )
        .with_help(b"use `messages` or `raw`"))
    }

    pub fn refuse_raw(&self, what: &[u8]) -> Result<(), Error> {
        if *self == TransportFormat::Raw {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`raw` carries a device's bytes alone, and ",
                    what,
                    b" has none",
                ],
            )
            .with_help(b"`raw` is for uart and spi devices"));
        }
        Ok(())
    }
}
