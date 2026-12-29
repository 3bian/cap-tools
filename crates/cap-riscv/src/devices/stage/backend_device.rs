// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::backends::block::BlockDevice;
use crate::devices::backends::sdcard::SdCardDevice;
use crate::devices::backends::usb::UsbDevice;

pub enum BackendDevice {
    None,
    Block(BlockDevice),
    SdCard(SdCardDevice),
    Usb(UsbDevice),
}
