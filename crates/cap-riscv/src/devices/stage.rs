// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod answer_purpose;
pub mod attachment;
pub mod backend;
pub mod backend_device;
pub mod device_stage;

use crate::cli::OptionDefinition;
pub use crate::devices::stage::answer_purpose::AnswerPurpose;
pub use crate::devices::stage::attachment::Attachment;
pub use crate::devices::stage::backend::Backend;
pub use crate::devices::stage::backend_device::BackendDevice;
pub use crate::devices::stage::device_stage::DeviceStage;
use crate::transport;

pub const DEVICE_OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"address", b"ADDRESS", b"Where the device's registers are"),
    OptionDefinition::value(
        b"interrupt",
        b"N",
        b"Its interrupt source [default: by address, from 11]",
    ),
    OptionDefinition::value(b"in", b"TRANSPORT", b"Feed the device from the transport"),
    OptionDefinition::value(b"io", b"TRANSPORT", b"Both ways"),
    OptionDefinition::value(
        b"out",
        b"TRANSPORT",
        b"Send what the device puts out to the transport",
    ),
    OptionDefinition::flag(
        b"copy",
        b"Pass the device's messages on as well as acting on them",
    ),
    OptionDefinition::flag(b"live", b"Mark the transport as moving in real time"),
    transport::OPTION,
];

const WAITING_LIMIT: usize = 1 << 20;

fn starts_with(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && &text[..prefix.len()] == prefix
}
