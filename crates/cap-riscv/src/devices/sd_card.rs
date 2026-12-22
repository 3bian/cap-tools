// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;

pub const BLOCK_SIZE: usize = 512;
pub const CAPACITY_UNIT: u64 = 512 * 1024;
pub const DATA_ACCEPTED: u8 = 0x05;
pub const DATA_CRC_ERROR: u8 = 0x0b;
pub const DATA_WRITE_ERROR: u8 = 0x0d;
pub const ERROR_TOKEN_ERROR: u8 = 0x01;
pub const ERROR_TOKEN_OUT_OF_RANGE: u8 = 0x08;
pub const MAXIMUM_CAPACITY_UNITS: u64 = 1 << 22;
pub const R1_COMMAND_CRC: u8 = 1 << 3;
pub const R1_IDLE: u8 = 1 << 0;
pub const R1_ILLEGAL_COMMAND: u8 = 1 << 2;
pub const R1_PARAMETER: u8 = 1 << 6;
pub const STATUS_ERROR: u8 = 1 << 2;
pub const STATUS_OUT_OF_RANGE: u8 = 1 << 7;
pub const STATUS_WRITE_PROTECT: u8 = 1 << 5;
pub const TOKEN_MULTIPLE_WRITE: u8 = 0xfc;
pub const TOKEN_START: u8 = 0xfe;
pub const TOKEN_STOP: u8 = 0xfd;

const ACCEPTED_BUSY: usize = 8;
const CID: [u8; 15] = [
    0x00, b'R', b'V', b'R', b'V', b'E', b'S', b'D', 0x10, 0x00, 0x00, 0x00, 0x01, 0x01, 0xac,
];
const HIGH_CAPACITY: u32 = 1 << 30;
const OCR_VOLTAGES: u32 = 0x00ff_8000;
const POWERED_UP: u32 = 1 << 31;
const REFUSED_BUSY: usize = 1;
const STOP_BUSY: usize = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CardStorage {
    blocks: u64,
    file: Option<File>,
    region: Option<u32>,
    overlay: Option<u32>,
    overlay_capacity: usize,
    overlay_count: usize,
}

const OVERLAY_START: usize = 256;

impl CardStorage {
    pub fn file(file: File, blocks: u64) -> CardStorage {
        CardStorage {
            blocks,
            file: Some(file),
            region: None,
            overlay: None,
            overlay_capacity: 0,
            overlay_count: 0,
        }
    }

    pub fn snapshot(file: File, blocks: u64) -> Option<CardStorage> {
        let overlay = CardStorage::overlay_region(OVERLAY_START)?;
        Some(CardStorage {
            blocks,
            file: Some(file),
            region: None,
            overlay: Some(overlay),
            overlay_capacity: OVERLAY_START,
            overlay_count: 0,
        })
    }

    pub fn memory(blocks: u64) -> Option<CardStorage> {
        let region = region::create(blocks as usize * BLOCK_SIZE)?;
        Some(CardStorage {
            blocks,
            file: None,
            region: Some(region),
            overlay: None,
            overlay_capacity: 0,
            overlay_count: 0,
        })
    }

    pub fn region(&self) -> Option<u32> {
        self.region
    }

    pub fn release(&mut self) {
        if let Some(region) = self.region {
            region::free(region);
        }
        self.region = None;
        if let Some(overlay) = self.overlay {
            region::free(overlay);
        }
        self.overlay = None;
    }

    pub fn block_count(&self) -> u64 {
        self.blocks
    }

    fn overlay_region(capacity: usize) -> Option<u32> {
        let region_handle = region::create(capacity * (8 + BLOCK_SIZE))?;
        region::fill(region_handle, 0, capacity * 8, 0);
        Some(region_handle)
    }

    fn overlay_entry(overlay: u32, capacity: usize, block: u64) -> (usize, bool) {
        let mut entry = (block.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & (capacity - 1);
        loop {
            let key = region::load(overlay, entry * 8, 8);
            if key == 0 {
                return (entry, false);
            }
            if key == block + 1 {
                return (entry, true);
            }
            entry = (entry + 1) & (capacity - 1);
        }
    }

    fn grow_overlay(&mut self) -> bool {
        let old = match self.overlay {
            Some(old) => old,
            None => return false,
        };
        let capacity = self.overlay_capacity * 2;
        let new = match CardStorage::overlay_region(capacity) {
            Some(new) => new,
            None => return false,
        };
        let mut block = [0u8; BLOCK_SIZE];
        let mut entry = 0;
        while entry < self.overlay_capacity {
            let key = region::load(old, entry * 8, 8);
            if key != 0 {
                region::read(
                    old,
                    self.overlay_capacity * 8 + entry * BLOCK_SIZE,
                    &mut block,
                );
                let (to, _) = CardStorage::overlay_entry(new, capacity, key - 1);
                region::store(new, to * 8, 8, key);
                region::write(new, capacity * 8 + to * BLOCK_SIZE, &block);
            }
            entry += 1;
        }
        region::free(old);
        self.overlay = Some(new);
        self.overlay_capacity = capacity;
        true
    }

    pub fn read_block(&mut self, system: &mut System, block: u64, bytes: &mut [u8]) -> bool {
        if let Some(overlay) = self.overlay {
            let (entry, found) = CardStorage::overlay_entry(overlay, self.overlay_capacity, block);
            if found {
                let at = self.overlay_capacity * 8 + entry * BLOCK_SIZE;
                return region::read(overlay, at, bytes) == bytes.len();
            }
        }
        if let Some(region) = self.region {
            return region::read(region, block as usize * BLOCK_SIZE, bytes) == bytes.len();
        }
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, block * BLOCK_SIZE as u64).is_err() {
            return false;
        }
        let mut got = 0;
        while got < bytes.len() {
            match system.read(file, &mut bytes[got..]) {
                Ok(0) => return false,
                Ok(count) => got += count,
                Err(_) => return false,
            }
        }
        true
    }

    pub fn write_block(&mut self, system: &mut System, block: u64, bytes: &[u8]) -> bool {
        if self.overlay.is_some() {
            if (self.overlay_count + 1) * 4 > self.overlay_capacity * 3 && !self.grow_overlay() {
                return false;
            }
            let overlay = match self.overlay {
                Some(overlay) => overlay,
                None => return false,
            };
            let (entry, found) = CardStorage::overlay_entry(overlay, self.overlay_capacity, block);
            if !found {
                region::store(overlay, entry * 8, 8, block + 1);
                self.overlay_count += 1;
            }
            let at = self.overlay_capacity * 8 + entry * BLOCK_SIZE;
            return region::write(overlay, at, bytes) == bytes.len();
        }
        if let Some(region) = self.region {
            return region::write(region, block as usize * BLOCK_SIZE, bytes) == bytes.len();
        }
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, block * BLOCK_SIZE as u64).is_err() {
            return false;
        }
        system.write(file, bytes).is_ok()
    }
}

const OUTPUT: usize = 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Activity {
    Commands,
    Reading { next: u64 },
    AwaitingToken { block: u64, multiple: bool },
    Receiving { block: u64, multiple: bool },
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate part of the card's state in the specification"
)]
pub struct SdCard {
    activity: Activity,
    application: bool,
    attempts: u32,
    busy: bool,
    command: [u8; 6],
    command_length: usize,
    condition_checked: bool,
    crc_on: bool,
    received: [u8; BLOCK_SIZE + 2],
    received_length: usize,
    output: [u8; OUTPUT],
    output_head: usize,
    output_count: usize,
    ready: bool,
    read_only: bool,
    spi_mode: bool,
    status: u8,
    pub storage: CardStorage,
}

impl SdCard {
    pub fn new(storage: CardStorage, read_only: bool) -> SdCard {
        SdCard {
            activity: Activity::Commands,
            application: false,
            attempts: 0,
            busy: false,
            command: [0; 6],
            command_length: 0,
            condition_checked: false,
            crc_on: false,
            received: [0; BLOCK_SIZE + 2],
            received_length: 0,
            output: [0; OUTPUT],
            output_head: 0,
            output_count: 0,
            ready: false,
            read_only,
            spi_mode: false,
            status: 0,
            storage,
        }
    }

    pub fn csd(&self) -> [u8; 16] {
        let units = self.storage.block_count() * BLOCK_SIZE as u64 / CAPACITY_UNIT;
        let size = if units > 1 { units } else { 1 } - 1;
        let mut csd = [
            0x40,
            0x0e,
            0x00,
            0x32,
            0x5b,
            0x59,
            0x00,
            ((size >> 16) & 0x3f) as u8,
            (size >> 8) as u8,
            size as u8,
            0x7f,
            0x80,
            0x0a,
            0x40,
            if self.read_only { 0x10 } else { 0x00 },
            0,
        ];
        csd[15] = (crc7(&csd[..15]) << 1) | 1;
        csd
    }

    pub fn cid() -> [u8; 16] {
        let mut cid = [0; 16];
        cid[..15].copy_from_slice(&CID);
        cid[15] = (crc7(&CID) << 1) | 1;
        cid
    }

    fn push(&mut self, byte: u8) {
        if self.output_count < OUTPUT {
            self.output[(self.output_head + self.output_count) % OUTPUT] = byte;
            self.output_count += 1;
        }
    }

    fn push_all(&mut self, bytes: &[u8]) {
        let mut index = 0;
        while index < bytes.len() {
            self.push(bytes[index]);
            index += 1;
        }
    }

    fn push_repeated(&mut self, byte: u8, count: usize) {
        let mut index = 0;
        while index < count {
            self.push(byte);
            index += 1;
        }
    }

    fn pop(&mut self) -> Option<u8> {
        if self.output_count == 0 {
            return None;
        }
        let byte = self.output[self.output_head];
        self.output_head = (self.output_head + 1) % OUTPUT;
        self.output_count -= 1;
        Some(byte)
    }

    fn clear_output(&mut self) {
        self.output_head = 0;
        self.output_count = 0;
    }

    pub fn deselect(&mut self) {
        self.command_length = 0;
        if let Activity::Receiving { .. } = self.activity {
            self.received_length = 0;
            self.activity = Activity::Commands;
        }
    }

    pub fn exchange(&mut self, system: &mut System, mosi: u8) -> u8 {
        if self.output_count == 0 {
            self.busy = false;
            if let Activity::Reading { next } = self.activity {
                self.queue_block(system, next);
            }
        }
        let miso = match self.pop() {
            Some(byte) => byte,
            None => 0xff,
        };
        if !self.busy {
            self.take(system, mosi);
        }
        miso
    }

    pub fn exchange_all(&mut self, system: &mut System, bytes: &[u8], out: &mut [u8]) {
        let mut index = 0;
        while index < bytes.len() && index < out.len() {
            out[index] = self.exchange(system, bytes[index]);
            index += 1;
        }
    }

    fn block_in_range(&self, block: u64) -> bool {
        block < self.storage.block_count()
    }

    fn finish_block(&mut self, system: &mut System, block: u64, multiple: bool) {
        let received = self.received;
        let data = &received[..BLOCK_SIZE];
        let crc = (u16::from(received[BLOCK_SIZE]) << 8) | u16::from(received[BLOCK_SIZE + 1]);
        let token = if self.crc_on && crc16(data) != crc {
            DATA_CRC_ERROR
        } else if self.read_only {
            self.status |= STATUS_WRITE_PROTECT;
            DATA_WRITE_ERROR
        } else if !self.block_in_range(block) {
            self.status |= STATUS_OUT_OF_RANGE;
            DATA_WRITE_ERROR
        } else if !self.storage.write_block(system, block, data) {
            self.status |= STATUS_ERROR;
            DATA_WRITE_ERROR
        } else {
            DATA_ACCEPTED
        };
        self.received_length = 0;
        self.push(token);
        let busy = if token == DATA_ACCEPTED {
            ACCEPTED_BUSY
        } else {
            REFUSED_BUSY
        };
        self.push_repeated(0x00, busy);
        self.busy = true;
        self.activity = if multiple {
            Activity::AwaitingToken {
                block: block + 1,
                multiple,
            }
        } else {
            Activity::Commands
        };
    }

    fn queue_block(&mut self, system: &mut System, block: u64) {
        self.push(0xff);
        if !self.block_in_range(block) {
            self.push(ERROR_TOKEN_OUT_OF_RANGE);
            self.status |= STATUS_OUT_OF_RANGE;
            self.activity = Activity::Commands;
            return;
        }
        let mut data = [0; BLOCK_SIZE];
        if !self.storage.read_block(system, block, &mut data) {
            self.push(ERROR_TOKEN_ERROR);
            self.status |= STATUS_ERROR;
            self.activity = Activity::Commands;
            return;
        }
        self.queue_data(&data);
        if let Activity::Reading { next } = &mut self.activity {
            *next = block + 1;
        }
    }

    fn queue_data(&mut self, data: &[u8]) {
        self.push(TOKEN_START);
        self.push_all(data);
        let crc = crc16(data);
        self.push((crc >> 8) as u8);
        self.push(crc as u8);
    }

    fn r1(&self, errors: u8) -> u8 {
        errors | if self.ready { 0 } else { R1_IDLE }
    }

    fn reset(&mut self) {
        self.activity = Activity::Commands;
        self.application = false;
        self.attempts = 0;
        self.condition_checked = false;
        self.crc_on = false;
        self.ready = false;
        self.spi_mode = true;
    }

    fn respond(&mut self, bytes: &[u8]) {
        self.push(0xff);
        self.push_all(bytes);
    }

    fn run(&mut self, system: &mut System, index: u8, argument: u32, crc_good: bool) {
        let stuff = if self.output_count > 0 {
            self.output[self.output_head]
        } else {
            0xff
        };
        self.clear_output();
        if let Activity::Reading { .. } = self.activity {
            self.activity = Activity::Commands;
        }
        let application = self.application;
        self.application = false;
        if !self.spi_mode {
            if index == 0 && crc_good {
                self.reset();
                self.respond(&[R1_IDLE]);
            }
            return;
        }
        if !crc_good && (self.crc_on || index == 0 || index == 8) {
            let r1 = self.r1(R1_COMMAND_CRC);
            self.respond(&[r1]);
            return;
        }
        let refused_application = match index {
            6 | 13 | 18 | 22 | 23 | 25 | 26 | 38 | 42..=49 | 51 => true,
            _ => false,
        };
        if application && refused_application {
            let r1 = self.r1(R1_ILLEGAL_COMMAND);
            self.respond(&[r1]);
            return;
        }
        let application = application && index == 41;
        let allowed_idle = match (application, index) {
            (false, 0 | 8 | 55 | 58 | 59) => true,
            (true, 41) => true,
            _ => false,
        };
        if !self.ready && !allowed_idle {
            let r1 = self.r1(R1_ILLEGAL_COMMAND);
            self.respond(&[r1]);
            return;
        }
        match (application, index) {
            (false, 9 | 10 | 12 | 17 | 18 | 24 | 25) => {
                self.transfer(system, index, argument, stuff)
            }
            (false, 0) => {
                self.reset();
                self.respond(&[R1_IDLE]);
            }
            (false, 8) => {
                let voltage = ((argument >> 8) & 0xf) as u8;
                self.condition_checked = voltage == 1;
                let r1 = self.r1(0);
                self.respond(&[r1, 0x00, 0x00, u8::from(voltage == 1), argument as u8]);
            }
            (false, 13) => {
                let status = self.status;
                self.status = 0;
                let r1 = self.r1(0);
                self.respond(&[r1, status]);
            }
            (false, 16 | 59) => {
                if index == 59 {
                    self.crc_on = argument & 1 != 0;
                }
                let r1 = self.r1(0);
                self.respond(&[r1]);
            }
            (false, 55) => {
                self.application = true;
                let r1 = self.r1(0);
                self.respond(&[r1]);
            }
            (false, 58) => {
                let mut ocr = OCR_VOLTAGES;
                if self.ready {
                    ocr |= POWERED_UP | HIGH_CAPACITY;
                }
                let r1 = self.r1(0);
                self.respond(&[
                    r1,
                    (ocr >> 24) as u8,
                    (ocr >> 16) as u8,
                    (ocr >> 8) as u8,
                    ocr as u8,
                ]);
            }
            (true, 41) => {
                if self.condition_checked && argument & HIGH_CAPACITY != 0 {
                    self.attempts += 1;
                    if self.attempts >= 2 {
                        self.ready = true;
                    }
                }
                let r1 = self.r1(0);
                self.respond(&[r1]);
            }
            _ => {
                let r1 = self.r1(R1_ILLEGAL_COMMAND);
                self.respond(&[r1]);
            }
        }
    }

    fn take(&mut self, system: &mut System, mosi: u8) {
        match self.activity {
            Activity::Receiving { block, multiple } => {
                self.received[self.received_length] = mosi;
                self.received_length += 1;
                if self.received_length == BLOCK_SIZE + 2 {
                    self.finish_block(system, block, multiple);
                }
                return;
            }
            Activity::AwaitingToken { block, multiple } if self.command_length == 0 => match mosi {
                TOKEN_START if !multiple => {
                    self.activity = Activity::Receiving { block, multiple };
                    return;
                }
                TOKEN_MULTIPLE_WRITE if multiple => {
                    self.activity = Activity::Receiving { block, multiple };
                    return;
                }
                TOKEN_STOP if multiple => {
                    self.activity = Activity::Commands;
                    self.push(0xff);
                    self.push_repeated(0x00, ACCEPTED_BUSY);
                    self.busy = true;
                    return;
                }
                _ if mosi & 0xc0 != 0x40 => return,
                _ => self.activity = Activity::Commands,
            },
            _ => {}
        }
        if self.command_length == 0 && mosi & 0xc0 != 0x40 {
            return;
        }
        self.command[self.command_length] = mosi;
        self.command_length += 1;
        if self.command_length == 6 {
            let bytes = self.command;
            self.command_length = 0;
            let index = bytes[0] & 0x3f;
            let argument = (u32::from(bytes[1]) << 24)
                | (u32::from(bytes[2]) << 16)
                | (u32::from(bytes[3]) << 8)
                | u32::from(bytes[4]);
            let crc_good = bytes[5] == (crc7(&bytes[..5]) << 1) | 1;
            self.run(system, index, argument, crc_good);
        }
    }
    fn transfer(&mut self, system: &mut System, index: u8, argument: u32, stuff: u8) {
        let block = u64::from(argument);
        match index {
            9 => {
                let csd = self.csd();
                self.respond(&[0x00, 0xff]);
                self.queue_data(&csd);
            }
            10 => {
                self.respond(&[0x00, 0xff]);
                self.queue_data(&SdCard::cid());
            }
            12 => {
                self.push(stuff);
                self.push(0x00);
                self.push_repeated(0x00, STOP_BUSY);
                self.busy = true;
            }
            _ if !self.block_in_range(block) => {
                self.status |= STATUS_OUT_OF_RANGE;
                self.respond(&[R1_PARAMETER]);
            }
            17 => {
                self.respond(&[0x00]);
                self.queue_block(system, block);
            }
            18 => {
                self.respond(&[0x00]);
                self.activity = Activity::Reading { next: block };
                self.queue_block(system, block);
            }
            _ => {
                self.respond(&[0x00]);
                self.activity = Activity::AwaitingToken {
                    block,
                    multiple: index == 25,
                };
            }
        }
    }
}

pub fn crc7(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        let mut bit = 8;
        while bit > 0 {
            bit -= 1;
            let incoming = (byte >> bit) & 1;
            let top = (crc >> 6) & 1;
            crc = (crc << 1) & 0x7f;
            if incoming ^ top != 0 {
                crc ^= 0x09;
            }
        }
        index += 1;
    }
    crc
}

pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    let mut index = 0;
    while index < bytes.len() {
        crc ^= u16::from(bytes[index]) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
            bit += 1;
        }
        index += 1;
    }
    crc
}
