// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;
use cap_common::system::system::System;
use cap_riscv::devices::sd_card::CardStorage;
use cap_riscv::devices::sd_card::SdCard;
use cap_riscv::devices::sd_card::crc7;
use cap_riscv::devices::sd_card::crc16;

const BLOCKS: u64 = 2048;

fn pattern(index: usize) -> u8 {
    (index / 512) as u8 ^ (index % 251) as u8
}

fn fresh_block(block: u64) -> Vec<u8> {
    let start = block as usize * 512;
    (start..start + 512).map(pattern).collect()
}

struct Card {
    system: System,
    card: SdCard,
}

impl Card {
    fn new(read_only: bool) -> Card {
        let storage = CardStorage::memory(BLOCKS).expect("a region");
        let region = storage.region().expect("a memory card");
        let bytes: Vec<u8> = (0..BLOCKS as usize * 512).map(pattern).collect();
        region::write(region, 0, &bytes);
        Card {
            system: System::new(),
            card: SdCard::new(storage, read_only),
        }
    }

    fn exchange(&mut self, byte: u8) -> u8 {
        self.card.exchange(&mut self.system, byte)
    }

    fn exchange_all(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; bytes.len()];
        self.card.exchange_all(&mut self.system, bytes, &mut out);
        out
    }

    fn block(&self, block: u64) -> Vec<u8> {
        let mut out = vec![0u8; 512];
        let region = self.card.storage.region().expect("a memory card");
        region::read(region, block as usize * 512, &mut out);
        out
    }

    fn release(mut self) {
        self.card.storage.release();
    }
}

fn command(index: u8, argument: u32) -> Vec<u8> {
    let mut bytes = vec![0x40 | index];
    bytes.extend(argument.to_be_bytes());
    bytes.push((crc7(&bytes) << 1) | 1);
    bytes
}

fn send(card: &mut Card, index: u8, argument: u32, answer: usize) -> Vec<u8> {
    card.exchange_all(&command(index, argument));
    card.exchange_all(&vec![0xff; answer])
}

fn r1(card: &mut Card, index: u8, argument: u32) -> u8 {
    let answer = send(card, index, argument, 2);
    assert_eq!(answer[0], 0xff, "one byte before the response");
    answer[1]
}

fn initialised(read_only: bool) -> Card {
    let mut card = Card::new(read_only);
    assert_eq!(r1(&mut card, 0, 0), 0x01);
    assert_eq!(send(&mut card, 8, 0x1aa, 6)[1..6], [0x01, 0, 0, 0x01, 0xaa]);
    assert_eq!(r1(&mut card, 55, 0), 0x01);
    assert_eq!(r1(&mut card, 41, 1 << 30), 0x01);
    assert_eq!(r1(&mut card, 55, 0), 0x01);
    assert_eq!(r1(&mut card, 41, 1 << 30), 0x00);
    card
}

fn read_data(card: &mut Card, length: usize) -> Vec<u8> {
    let mut token = 0xff;
    for _ in 0..16 {
        token = card.exchange(0xff);
        if token != 0xff {
            break;
        }
    }
    assert_eq!(token, 0xfe);
    let bytes = card.exchange_all(&vec![0xff; length + 2]);
    let (data, crc) = bytes.split_at(length);
    assert_eq!(crc16(data).to_be_bytes(), crc);
    data.to_vec()
}

fn wait_not_busy(card: &mut Card) -> usize {
    let mut busy = 0;
    while card.exchange(0xff) == 0x00 {
        busy += 1;
        assert!(busy < 100);
    }
    busy
}

fn write_block(card: &mut Card, token: u8, data: &[u8]) -> u8 {
    card.exchange(token);
    card.exchange_all(data);
    card.exchange_all(&crc16(data).to_be_bytes());
    let response = card.exchange(0xff);
    wait_not_busy(card);
    response
}

#[test]
fn the_crc7_of_cmd0_and_cmd8() {
    assert_eq!(command(0, 0)[5], 0x95);
    assert_eq!(command(8, 0x1aa)[5], 0x87);
    assert_eq!(crc16(&[0xff; 512]), 0x7fa1);
}

#[test]
fn a_card_ignores_everything_before_cmd0() {
    let mut card = Card::new(false);
    assert!(
        send(&mut card, 8, 0x1aa, 8)
            .iter()
            .all(|byte| *byte == 0xff)
    );
    let mut bad = command(0, 0);
    bad[5] = 0x01;
    card.exchange_all(&bad);
    assert!(
        card.exchange_all(&[0xff; 8])
            .iter()
            .all(|byte| *byte == 0xff)
    );
    assert_eq!(r1(&mut card, 0, 0), 0x01);
    card.release();
}

#[test]
fn initialisation_needs_cmd8_and_hcs() {
    let mut card = Card::new(false);
    assert_eq!(r1(&mut card, 0, 0), 0x01);
    for _ in 0..4 {
        assert_eq!(r1(&mut card, 55, 0), 0x01);
        assert_eq!(r1(&mut card, 41, 1 << 30), 0x01);
    }
    assert_eq!(send(&mut card, 8, 0x1aa, 6)[1..6], [0x01, 0, 0, 0x01, 0xaa]);
    for _ in 0..4 {
        assert_eq!(r1(&mut card, 55, 0), 0x01);
        assert_eq!(r1(&mut card, 41, 0), 0x01);
    }
    assert_eq!(
        send(&mut card, 58, 0, 6)[1..6],
        [0x01, 0x00, 0xff, 0x80, 0x00]
    );
    assert_eq!(r1(&mut card, 17, 0), 0x05);
    card.release();
    let mut card = initialised(false);
    assert_eq!(
        send(&mut card, 58, 0, 6)[1..6],
        [0x00, 0xc0, 0xff, 0x80, 0x00]
    );
    card.release();
}

#[test]
fn cmd8_checks_its_crc_and_voltage() {
    let mut card = Card::new(false);
    assert_eq!(r1(&mut card, 0, 0), 0x01);
    let mut bad = command(8, 0x1aa);
    bad[5] ^= 0x02;
    card.exchange_all(&bad);
    assert_eq!(card.exchange_all(&[0xff; 2])[1], 0x09);
    assert_eq!(send(&mut card, 8, 0x2aa, 6)[1..6], [0x01, 0, 0, 0x00, 0xaa]);
    card.release();
}

#[test]
fn unknown_and_early_commands_are_illegal() {
    let mut card = Card::new(false);
    assert_eq!(r1(&mut card, 0, 0), 0x01);
    assert_eq!(r1(&mut card, 9, 0), 0x05);
    assert_eq!(r1(&mut card, 1, 0), 0x05);
    card.release();
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 32, 0), 0x04);
    assert_eq!(r1(&mut card, 55, 0), 0x00);
    assert_eq!(r1(&mut card, 51, 0), 0x04);
    assert_eq!(r1(&mut card, 55, 0), 0x00);
    assert_eq!(r1(&mut card, 16, 512), 0x00);
    assert_eq!(r1(&mut card, 41, 1 << 30), 0x04);
    assert_eq!(r1(&mut card, 16, 512), 0x00);
    card.release();
}

#[test]
fn the_csd_states_the_capacity() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 9, 0), 0x00);
    let csd = read_data(&mut card, 16);
    assert_eq!(csd[..7], [0x40, 0x0e, 0x00, 0x32, 0x5b, 0x59, 0x00]);
    let size = (u32::from(csd[7] & 0x3f) << 16) | (u32::from(csd[8]) << 8) | u32::from(csd[9]);
    assert_eq!(u64::from(size + 1) * 1024, BLOCKS);
    assert_eq!(csd[14], 0x00);
    assert_eq!(csd[15], (crc7(&csd[..15]) << 1) | 1);
    assert_eq!(r1(&mut card, 10, 0), 0x00);
    card.release();
    let card = initialised(true);
    assert_eq!(card.card.csd()[14], 0x10);
    card.release();
}

#[test]
fn a_block_is_read() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 17, 5), 0x00);
    assert_eq!(read_data(&mut card, 512), fresh_block(5));
    assert_eq!(r1(&mut card, 17, BLOCKS as u32), 0x40);
    assert_eq!(send(&mut card, 13, 0, 3)[1..3], [0x00, 0x80]);
    assert_eq!(send(&mut card, 13, 0, 3)[1..3], [0x00, 0x00]);
    card.release();
}

#[test]
fn blocks_are_read_until_cmd12() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 18, 7), 0x00);
    for block in 7..10 {
        assert_eq!(read_data(&mut card, 512), fresh_block(block));
    }
    card.exchange_all(&command(12, 0));
    let answer = card.exchange_all(&[0xff; 2]);
    assert_eq!(answer[1], 0x00);
    assert!(wait_not_busy(&mut card) >= 1);
    assert_eq!(card.exchange_all(&[0xff; 4]), [0xff; 4]);
    assert_eq!(r1(&mut card, 13, 0), 0x00);
    card.release();
}

#[test]
fn a_multiple_read_stops_at_the_end() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 18, BLOCKS as u32 - 1), 0x00);
    assert_eq!(read_data(&mut card, 512), fresh_block(BLOCKS - 1));
    let after = card.exchange_all(&[0xff; 4]);
    assert_eq!(after[..2], [0xff, 0x08]);
    assert_eq!(send(&mut card, 12, 0, 2)[1], 0x00);
    wait_not_busy(&mut card);
    assert_eq!(send(&mut card, 13, 0, 3)[1..3], [0x00, 0x80]);
    card.release();
}

#[test]
fn a_block_is_written() {
    let mut card = initialised(false);
    let data: Vec<u8> = (0..512).map(|index| (index * 7) as u8).collect();
    assert_eq!(r1(&mut card, 24, 3), 0x00);
    assert_eq!(write_block(&mut card, 0xfe, &data), 0x05);
    assert_eq!(card.block(3), data);
    assert_eq!(r1(&mut card, 17, 3), 0x00);
    assert_eq!(read_data(&mut card, 512), data);
    card.release();
}

#[test]
fn blocks_are_written_until_the_stop_token() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 25, 10), 0x00);
    for block in 10..13u64 {
        let data = vec![block as u8; 512];
        assert_eq!(write_block(&mut card, 0xfc, &data), 0x05);
    }
    card.exchange(0xfd);
    assert_eq!(card.exchange(0xff), 0xff);
    assert!(wait_not_busy(&mut card) > 0);
    for block in 10..13u64 {
        assert_eq!(card.block(block), vec![block as u8; 512]);
    }
    assert_eq!(card.block(13), fresh_block(13));
    assert_eq!(r1(&mut card, 13, 0), 0x00);
    card.release();
}

#[test]
fn a_multiple_write_stops_at_the_end() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 25, BLOCKS as u32 - 1), 0x00);
    assert_eq!(write_block(&mut card, 0xfc, &[1; 512]), 0x05);
    assert_eq!(write_block(&mut card, 0xfc, &[2; 512]), 0x0d);
    card.exchange(0xfd);
    card.exchange(0xff);
    wait_not_busy(&mut card);
    assert_eq!(send(&mut card, 13, 0, 3)[1..3], [0x00, 0x80]);
    assert_eq!(r1(&mut card, 24, BLOCKS as u32), 0x40);
    card.release();
}

#[test]
fn a_read_only_card_refuses_writes() {
    let mut card = initialised(true);
    assert_eq!(r1(&mut card, 24, 3), 0x00);
    assert_eq!(write_block(&mut card, 0xfe, &[0xaa; 512]), 0x0d);
    assert_eq!(card.block(3), fresh_block(3));
    assert_eq!(send(&mut card, 13, 0, 3)[1..3], [0x00, 0x20]);
    card.release();
}

#[test]
fn crc_on_checks_commands_and_blocks() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 59, 1), 0x00);
    let mut bad = command(17, 0);
    bad[5] = 0x01;
    card.exchange_all(&bad);
    assert_eq!(card.exchange_all(&[0xff; 2])[1], 0x08);
    assert_eq!(r1(&mut card, 24, 4), 0x00);
    card.exchange(0xfe);
    card.exchange_all(&[0x33; 512]);
    card.exchange_all(&[0x00, 0x00]);
    assert_eq!(card.exchange(0xff), 0x0b);
    wait_not_busy(&mut card);
    assert_eq!(card.block(4), fresh_block(4));
    assert_eq!(r1(&mut card, 59, 0), 0x00);
    card.exchange_all(&bad);
    assert_eq!(card.exchange_all(&[0xff; 2])[1], 0x00);
    card.release();
}

#[test]
fn every_byte_in_gives_one_byte_out_across_bursts() {
    let mut card = initialised(false);
    let mut stream = command(17, 2);
    stream.extend([0xff; 600]);
    let mut out = Vec::new();
    for burst in stream.chunks(16) {
        let answer = card.exchange_all(burst);
        assert_eq!(answer.len(), burst.len());
        out.extend(answer);
    }
    let start = out
        .iter()
        .position(|byte| *byte == 0xfe)
        .expect("a start token");
    assert_eq!(out[start + 1..start + 513], fresh_block(2)[..]);
    card.release();
}

#[test]
fn deselecting_abandons_a_half_written_block() {
    let mut card = initialised(false);
    assert_eq!(r1(&mut card, 24, 6), 0x00);
    card.exchange(0xfe);
    card.exchange_all(&[0x11; 100]);
    card.card.deselect();
    assert_eq!(r1(&mut card, 13, 0), 0x00);
    card.exchange_all(&[0x22; 600]);
    assert_eq!(card.block(6), fresh_block(6));
    card.release();
}

#[test]
fn deselecting_drops_half_a_command() {
    let mut card = initialised(false);
    card.exchange_all(&command(17, 0)[..3]);
    card.card.deselect();
    assert_eq!(r1(&mut card, 13, 0), 0x00);
    card.release();
}
