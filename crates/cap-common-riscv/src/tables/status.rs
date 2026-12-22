// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Draft,
    Frozen,
    Ratified,
    Unratified,
    Vendor,
}

impl Status {
    pub fn parse(text: &[u8]) -> Option<Status> {
        match text {
            b"draft" => Some(Status::Draft),
            b"frozen" => Some(Status::Frozen),
            b"ratified" => Some(Status::Ratified),
            b"unratified" => Some(Status::Unratified),
            b"vendor" => Some(Status::Vendor),
            _ => None,
        }
    }

    pub fn gated(self) -> bool {
        self == Status::Draft || self == Status::Unratified
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Status::Draft => b"draft",
            Status::Frozen => b"frozen",
            Status::Ratified => b"ratified",
            Status::Unratified => b"unratified",
            Status::Vendor => b"vendor",
        }
    }
}
