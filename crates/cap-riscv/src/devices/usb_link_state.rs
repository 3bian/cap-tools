// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum UsbLinkState {
    Active,
    ActiveNoFrame,
    Disconnected,
    Powered,
    PoweredSuspended,
    Resuming,
    Suspended,
}

impl UsbLinkState {
    pub fn is_suspended(self) -> bool {
        match self {
            UsbLinkState::PoweredSuspended | UsbLinkState::Suspended => true,
            _ => false,
        }
    }

    pub fn value(self) -> u32 {
        match self {
            UsbLinkState::Disconnected => 0,
            UsbLinkState::Powered => 1,
            UsbLinkState::PoweredSuspended => 2,
            UsbLinkState::Active => 3,
            UsbLinkState::Suspended => 4,
            UsbLinkState::ActiveNoFrame => 5,
            UsbLinkState::Resuming => 6,
        }
    }
}
